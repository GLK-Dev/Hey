// Copyright (c) Vitaly Golik (mjojo)

//! Dockable panels: a pure-data layout (split tree of tabbed groups, plus floating roots that
//! live in their own windows) and a function that renders one root as `View`s.
//!
//! The model knows nothing about windows: a floating root is tagged with a `u32` the app
//! chooses (the same number it passes to `Command::open_window`). Dragging is left to the app;
//! it calls `Dock::move_panel` / `Dock::float` from its `update`.

use crate::a11y::{A11y, Role};
use crate::select_fx::{mark, FxState, SelectFx};
use crate::ui::{Env, Ui, Widget};
use crate::view::View;
use crate::widgets::{text_style, Tabs};
use hey_core::{Callback, Color, Modifiers, MsgSink, NodeId, Point, Rect, Size};
use hey_draw::{BlendMode, Border, DisplayList, DrawCmd, Shadow};
use hey_layout::{Axis, Style};
use hey_style::WidgetState;
use hey_text::layout;
use std::cell::Cell;
use std::mem;

/// Application-chosen panel identifier.
pub type PanelId = u32;

/// Where a dragged panel lands relative to a target panel's group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropZone {
    /// Added as a tab of the target's group.
    Center,
    /// Split: the dragged panel goes to the left of the target group.
    Left,
    /// Split: to the right.
    Right,
    /// Split: above.
    Top,
    /// Split: below.
    Bottom,
}

/// One node of the layout tree.
#[derive(Clone, Debug, PartialEq)]
pub enum DockNode {
    /// Two children side by side (`Row`) or stacked (`Column`); `ratio` is the first child's share.
    Split {
        /// Direction of the split.
        axis: Axis,
        /// Share of the first child, `0.1..=0.9`.
        ratio: f32,
        /// Left or top child.
        first: Box<DockNode>,
        /// Right or bottom child.
        second: Box<DockNode>,
    },
    /// Tabbed panels, one visible.
    Group {
        /// Panels in tab order.
        panels: Vec<PanelId>,
        /// Index of the visible panel.
        active: usize,
    },
}

enum Removed {
    NotFound,
    Done,
    /// The node became empty and must be dropped by the parent.
    Empty,
}

impl DockNode {
    /// A tab group; the first panel is active.
    pub fn group(panels: impl IntoIterator<Item = PanelId>) -> Self {
        DockNode::Group { panels: panels.into_iter().collect(), active: 0 }
    }

    /// A split with the given share for `first` (clamped to 0.1..0.9).
    pub fn split(axis: Axis, ratio: f32, first: DockNode, second: DockNode) -> Self {
        DockNode::Split { axis, ratio: ratio.clamp(0.1, 0.9), first: Box::new(first), second: Box::new(second) }
    }

    /// Every panel in the subtree, in layout order.
    pub fn panels(&self) -> Vec<PanelId> {
        match self {
            DockNode::Group { panels, .. } => panels.clone(),
            DockNode::Split { first, second, .. } => {
                let mut v = first.panels();
                v.extend(second.panels());
                v
            }
        }
    }

    fn empty() -> Self {
        DockNode::Group { panels: Vec::new(), active: 0 }
    }

    fn contains(&self, p: PanelId) -> bool {
        match self {
            DockNode::Group { panels, .. } => panels.contains(&p),
            DockNode::Split { first, second, .. } => first.contains(p) || second.contains(p),
        }
    }

    fn remove(&mut self, p: PanelId) -> Removed {
        match self {
            DockNode::Group { panels, active } => {
                let Some(i) = panels.iter().position(|x| *x == p) else { return Removed::NotFound };
                panels.remove(i);
                if panels.is_empty() {
                    return Removed::Empty;
                }
                if i < *active {
                    *active -= 1;
                }
                *active = (*active).min(panels.len() - 1);
                Removed::Done
            }
            DockNode::Split { first, second, .. } => {
                match first.remove(p) {
                    Removed::Empty => {
                        let rest = mem::replace(&mut **second, DockNode::empty());
                        *self = rest;
                        return Removed::Done;
                    }
                    Removed::Done => return Removed::Done,
                    Removed::NotFound => {}
                }
                match second.remove(p) {
                    Removed::Empty => {
                        let rest = mem::replace(&mut **first, DockNode::empty());
                        *self = rest;
                        Removed::Done
                    }
                    other => other,
                }
            }
        }
    }

    /// Inserts `p` next to `target`; false if `target` is not in this subtree.
    fn insert(&mut self, target: PanelId, p: PanelId, zone: DropZone) -> bool {
        match self {
            DockNode::Group { panels, active } => {
                if !panels.contains(&target) {
                    return false;
                }
                if zone == DropZone::Center {
                    panels.push(p);
                    *active = panels.len() - 1;
                    return true;
                }
                let old = mem::replace(self, DockNode::empty());
                let new = DockNode::group([p]);
                let (axis, new_first) = match zone {
                    DropZone::Left => (Axis::Row, true),
                    DropZone::Right => (Axis::Row, false),
                    DropZone::Top => (Axis::Column, true),
                    _ => (Axis::Column, false),
                };
                *self = if new_first { DockNode::split(axis, 0.5, new, old) } else { DockNode::split(axis, 0.5, old, new) };
                true
            }
            DockNode::Split { first, second, .. } => first.insert(target, p, zone) || second.insert(target, p, zone),
        }
    }

    fn select(&mut self, p: PanelId) -> bool {
        match self {
            DockNode::Group { panels, active } => match panels.iter().position(|x| *x == p) {
                Some(i) => {
                    *active = i;
                    true
                }
                None => false,
            },
            DockNode::Split { first, second, .. } => first.select(p) || second.select(p),
        }
    }

    fn set_ratio_at(&mut self, path: &[bool], r: f32) -> bool {
        match (self, path.split_first()) {
            (DockNode::Split { ratio, .. }, None) => {
                *ratio = r.clamp(0.1, 0.9);
                true
            }
            (DockNode::Split { first, second, .. }, Some((go_second, rest))) => {
                if *go_second {
                    second.set_ratio_at(rest, r)
                } else {
                    first.set_ratio_at(rest, r)
                }
            }
            _ => false,
        }
    }
}

/// The whole docking state: the main layout and the roots floating in extra windows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dock {
    main: Option<DockNode>,
    floating: Vec<(u32, DockNode)>,
}

impl Dock {
    /// A dock whose main window shows `root`.
    pub fn new(root: DockNode) -> Self {
        Dock { main: Some(root), floating: Vec::new() }
    }

    /// The main window's layout (`None` when every panel was floated or closed).
    pub fn main(&self) -> Option<&DockNode> {
        self.main.as_ref()
    }

    /// The layout floating in window `window`.
    pub fn floating(&self, window: u32) -> Option<&DockNode> {
        self.floating.iter().find(|(w, _)| *w == window).map(|(_, n)| n)
    }

    /// Window numbers that currently hold floating panels.
    pub fn floating_windows(&self) -> Vec<u32> {
        self.floating.iter().map(|(w, _)| *w).collect()
    }

    /// Every panel, main layout first.
    pub fn panels(&self) -> Vec<PanelId> {
        let mut v = self.main.as_ref().map(DockNode::panels).unwrap_or_default();
        for (_, n) in &self.floating {
            v.extend(n.panels());
        }
        v
    }

    /// Makes `panel` the visible tab of its group.
    pub fn select(&mut self, panel: PanelId) -> bool {
        self.main.as_mut().is_some_and(|n| n.select(panel)) || self.floating.iter_mut().any(|(_, n)| n.select(panel))
    }

    /// Removes `panel` from the layout. Emptied groups collapse; an emptied floating root disappears
    /// (the app should close that window, see `Dock::floating_windows`).
    pub fn close(&mut self, panel: PanelId) -> bool {
        let mut found = false;
        if let Some(n) = &mut self.main {
            match n.remove(panel) {
                Removed::NotFound => {}
                Removed::Done => found = true,
                Removed::Empty => {
                    self.main = None;
                    found = true;
                }
            }
        }
        if !found {
            for (_, n) in &mut self.floating {
                match n.remove(panel) {
                    Removed::NotFound => {}
                    Removed::Done => {
                        found = true;
                        break;
                    }
                    Removed::Empty => {
                        *n = DockNode::empty();
                        found = true;
                        break;
                    }
                }
            }
            self.floating.retain(|(_, n)| !matches!(n, DockNode::Group { panels, .. } if panels.is_empty()));
        }
        found
    }

    /// Moves `panel` next to `target` (as a tab or a split). False, and nothing changes, if either is
    /// unknown or they are the same panel.
    pub fn move_panel(&mut self, panel: PanelId, target: PanelId, zone: DropZone) -> bool {
        if panel == target || !self.has(panel) || !self.has(target) {
            return false;
        }
        self.close(panel);
        let placed = self.main.as_mut().is_some_and(|n| n.insert(target, panel, zone))
            || self.floating.iter_mut().any(|(_, n)| n.insert(target, panel, zone));
        debug_assert!(placed, "target vanished while moving");
        true
    }

    /// Tears `panel` off into its own floating root tagged `window` (a fresh number, or one that
    /// already holds floating panels: then it becomes a tab there).
    pub fn float(&mut self, panel: PanelId, window: u32) -> bool {
        if !self.has(panel) {
            return false;
        }
        // Already alone in that window: nothing to do.
        if self.floating(window).is_some_and(|n| n.panels() == [panel]) {
            return true;
        }
        self.close(panel);
        match self.floating.iter_mut().find(|(w, _)| *w == window) {
            Some((_, n)) => {
                if let Some(first) = n.panels().first().copied() {
                    n.insert(first, panel, DropZone::Center);
                }
            }
            None => self.floating.push((window, DockNode::group([panel]))),
        }
        true
    }

    /// Puts everything floating in `window` back into the main layout (call it when the window is
    /// closed). Panels join the first group, or become the root if the main layout is empty.
    pub fn dock_back(&mut self, window: u32) -> bool {
        let Some(i) = self.floating.iter().position(|(w, _)| *w == window) else { return false };
        let (_, node) = self.floating.remove(i);
        let moved = node.panels();
        match &mut self.main {
            None => self.main = Some(DockNode::group(moved)),
            Some(root) => {
                let anchor = root.panels().first().copied();
                match anchor {
                    Some(a) => {
                        for p in moved {
                            root.insert(a, p, DropZone::Center);
                        }
                    }
                    None => *root = DockNode::group(moved),
                }
            }
        }
        true
    }

    /// Sets the split ratio at `path` (false = first child, true = second) of the main layout.
    pub fn set_ratio(&mut self, path: &[bool], ratio: f32) -> bool {
        self.main.as_mut().is_some_and(|n| n.set_ratio_at(path, ratio))
    }

    /// Applies a [`DockEvent`] emitted by [`dock_view_interactive`]; returns `true` when the dock changed.
    pub fn apply(&mut self, event: DockEvent) -> bool {
        match event {
            DockEvent::Select(panel) => self.select(panel),
            DockEvent::Move { panel, target, zone } => self.move_panel(panel, target, zone),
        }
    }

    fn has(&self, p: PanelId) -> bool {
        self.main.as_ref().is_some_and(|n| n.contains(p)) || self.floating.iter().any(|(_, n)| n.contains(p))
    }
}

/// Interaction emitted by [`dock_view_interactive`] on tab click, keyboard navigation, or pointer tab drag-and-drop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockEvent {
    /// Make `PanelId` the active tab in its group (see [`Dock::select`]).
    Select(PanelId),
    /// Move `panel` relative to `target`'s group into `zone` (see [`Dock::move_panel`]).
    Move {
        /// The dragged panel tab.
        panel: PanelId,
        /// Target panel identifying the destination group.
        target: PanelId,
        /// Destination zone (`Center` to join tabs, or `Left`/`Right`/`Top`/`Bottom` to split).
        zone: DropZone,
    },
}

const DRAG_THRESHOLD_PX: f32 = 5.0;
const SPLIT_EDGE_RATIO: f32 = 0.24;

#[derive(Clone, Debug)]
pub(crate) struct GroupRegion {
    panels: Vec<PanelId>,
    rect: Rect,
    rtl: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct ActiveTabDrag {
    panel: PanelId,
    label: String,
    origin: Point,
    pos: Point,
    active: bool,
}

#[derive(Default)]
pub(crate) struct DockDragBoard {
    pub(crate) groups: Vec<GroupRegion>,
    pub(crate) drag: Option<ActiveTabDrag>,
    pub(crate) suppress_click: Option<PanelId>,
}

impl DockDragBoard {
    fn hit_drop(&self, dragged: PanelId, pos: Point) -> Option<(PanelId, DropZone, Rect)> {
        let g = self.groups.iter().rev().find(|g| g.rect.contains(pos))?;
        let target = g.panels.iter().copied().find(|&p| p != dragged)?;
        let r = g.rect;
        let nx = ((pos.x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0);
        let ny = ((pos.y - r.y) / r.h.max(1.0)).clamp(0.0, 1.0);
        let d_left = nx;
        let d_right = 1.0 - nx;
        let d_top = ny;
        let d_bottom = 1.0 - ny;
        let min_d = d_left.min(d_right).min(d_top).min(d_bottom);

        let (logical_zone, preview) = if min_d < SPLIT_EDGE_RATIO {
            if min_d == d_left {
                let z = if g.rtl { DropZone::Right } else { DropZone::Left };
                (z, Rect::new(r.x, r.y, r.w * 0.5, r.h))
            } else if min_d == d_right {
                let z = if g.rtl { DropZone::Left } else { DropZone::Right };
                (z, Rect::new(r.x + r.w * 0.5, r.y, r.w * 0.5, r.h))
            } else if min_d == d_top {
                (DropZone::Top, Rect::new(r.x, r.y, r.w, r.h * 0.5))
            } else {
                (DropZone::Bottom, Rect::new(r.x, r.y + r.h * 0.5, r.w, r.h * 0.5))
            }
        } else {
            // Dropping in Center onto the dragged tab's own group only makes sense if reordering to end;
            // still valid when the group has >= 2 panels (`target != dragged`).
            (DropZone::Center, r)
        };
        Some((target, logical_zone, preview))
    }
}

struct DockReset;
impl<Msg> Widget<Msg> for DockReset {
    fn paint(&self, env: &Env, _rect: Rect, _state: WidgetState, _out: &mut DisplayList) {
        env.dock_drag.borrow_mut().groups.clear();
    }
}

struct DockGroupBox {
    panels: Vec<PanelId>,
}
impl<Msg> Widget<Msg> for DockGroupBox {
    fn paint(&self, env: &Env, rect: Rect, _state: WidgetState, _out: &mut DisplayList) {
        env.dock_drag.borrow_mut().groups.push(GroupRegion { panels: self.panels.clone(), rect, rtl: env.rtl() });
    }
}

struct DockDragOverlay;
impl<Msg> Widget<Msg> for DockDragOverlay {
    fn paint(&self, env: &Env, _rect: Rect, _state: WidgetState, out: &mut DisplayList) {
        let board = env.dock_drag.borrow();
        let Some(drag) = board.drag.as_ref().filter(|d| d.active) else { return };
        let t = &env.theme;
        let p = &t.palette;

        if let Some((_, _, preview)) = board.hit_drop(drag.panel, drag.pos) {
            out.push(DrawCmd::Rect {
                rect: preview.deflate(hey_core::Insets::all(2.0)),
                fill: p.accent.with_alpha(46),
                border: Some(Border { width: 2.0, color: p.accent }),
                chamfer: t.chamfer_medium(),
                shadow: None,
            });
        }

        // Floating ghost tab pill following the cursor.
        let l = layout(&env.fonts, &drag.label, &text_style(env, None, false));
        let pad_x = t.space(14.0);
        let pad_y = t.space(6.0);
        let (gw, gh) = (l.width.ceil() + 2.0 * pad_x, l.height.ceil() + 2.0 * pad_y);
        let ghost = Rect::new(drag.pos.x - gw * 0.35, drag.pos.y - gh * 0.5, gw, gh);
        out.push(DrawCmd::PushLayer { opacity: 0.92, blend: BlendMode::Normal });
        out.push(DrawCmd::Rect {
            rect: ghost,
            fill: p.panel,
            border: Some(Border { width: 1.5, color: p.accent }),
            chamfer: t.chamfer_small(),
            shadow: Some(Shadow { offset: Point::new(0.0, 4.0), blur: 10.0, color: Color::rgba(0, 0, 0, 120) }),
        });
        let origin = Point::new(ghost.x + (ghost.w - l.width) / 2.0, ghost.y + (ghost.h - l.height) / 2.0);
        for run in l.to_runs(origin, p.text) {
            out.push(DrawCmd::Text(run));
        }
        out.push(DrawCmd::PopLayer);
    }
}

struct DraggableDockTabs<Msg> {
    panels: Vec<PanelId>,
    labels: Vec<String>,
    active: usize,
    on_event: Callback<Msg, DockEvent>,
    fx: SelectFx,
    rtl: Cell<bool>,
}

fn dock_tab_widths(env: &Env, labels: &[String]) -> Vec<f32> {
    labels.iter().map(|s| layout(&env.fonts, s, &text_style(env, None, false)).width.ceil() + 2.0 * env.theme.space(14.0)).collect()
}

impl<Msg: 'static> DraggableDockTabs<Msg> {
    fn add(
        ui: &mut Ui<Msg>,
        parent: NodeId,
        panels: Vec<PanelId>,
        labels: Vec<String>,
        active: usize,
        on_event: Callback<Msg, DockEvent>,
    ) -> NodeId {
        let env = ui.env.clone();
        let l2 = labels.clone();
        let measure = move |_w: Option<f32>| {
            let h = layout(&env.fonts, "Ag", &text_style(&env, None, false)).height.ceil() + 2.0 * env.theme.space(7.0);
            Size::new(dock_tab_widths(&env, &l2).iter().sum(), h)
        };
        let active = active.min(labels.len().saturating_sub(1));
        let w = Self { panels, labels, active, on_event, fx: SelectFx::default(), rtl: Cell::new(false) };
        ui.add_widget(parent, Style::leaf(), w, measure)
    }

    fn tab_rects(&self, env: &Env, rect: Rect) -> Vec<Rect> {
        let mut x = rect.x;
        dock_tab_widths(env, &self.labels)
            .into_iter()
            .map(|w| {
                let r = env.flip(Rect::new(x, rect.y, w, rect.h), rect);
                x += w;
                r
            })
            .collect()
    }

    fn current(&self) -> Option<usize> {
        (self.active < self.labels.len()).then_some(self.active)
    }

    fn select_idx(&mut self, i: usize, sink: &MsgSink<Msg>) {
        if i != self.active && i < self.panels.len() {
            self.active = i;
            self.on_event.emit(sink, DockEvent::Select(self.panels[i]));
        }
    }
}

impl<Msg: 'static> Widget<Msg> for DraggableDockTabs<Msg> {
    fn save_state(&self) -> Option<Box<dyn std::any::Any>> {
        Some(Box::new(self.fx.save(Some)))
    }

    fn load_state(&mut self, state: Box<dyn std::any::Any>) {
        if let Ok(s) = state.downcast::<FxState<usize>>() {
            let n = self.labels.len();
            self.fx.load(*s, |i| (i < n).then_some(i));
        }
    }

    fn a11y(&self) -> Option<A11y> {
        Some(A11y::new(Role::TabList, "").value(self.labels.get(self.active).cloned().unwrap_or_default()))
    }

    fn cursor(&self) -> hey_core::CursorIcon {
        hey_core::CursorIcon::Pointer
    }

    fn transitioning(&self, env: &Env) -> bool {
        self.fx.transitioning(env, self.current())
    }

    fn paint(&self, env: &Env, rect: Rect, state: WidgetState, out: &mut DisplayList) {
        let p = &env.theme.palette;
        self.rtl.set(env.rtl());
        let tabs = self.tab_rects(env, rect);
        let current = self.current();
        let mv = self.fx.observe(env, current);
        let m = current.map(|a| mark(env, mv.map_or(tabs[a], |(f, _)| tabs[f]), tabs[a], mv.map(|(_, t)| t)));
        let dragged_panel = env.dock_drag.borrow().drag.as_ref().filter(|d| d.active).map(|d| d.panel);

        for (i, tab) in tabs.iter().enumerate() {
            let lit = mv.is_none() && current == Some(i);
            let is_dragged = self.panels.get(i).copied() == dragged_panel;
            let fill = if is_dragged {
                p.tab_inactive.with_alpha(140)
            } else if lit {
                p.panel
            } else {
                p.tab_inactive
            };
            out.push(DrawCmd::fill(*tab, fill));
        }
        if let (Some(m), Some(a), Some(_)) = (&m, current, mv) {
            if let Some(r) = m.rect {
                out.push(DrawCmd::fill(r, p.panel));
            }
            if m.flash {
                out.push(DrawCmd::fill(tabs[a], p.focus.with_alpha(p.focus.a / 3)));
            }
        }
        let (top, bottom) = (rect.y + 0.5, rect.bottom() - 0.5);
        for (i, (label, tab)) in self.labels.iter().zip(&tabs).enumerate() {
            let l = layout(&env.fonts, label, &text_style(env, None, false));
            let is_dragged = self.panels.get(i).copied() == dragged_panel;
            let color = if is_dragged {
                p.text_disabled
            } else if current == Some(i) {
                p.text
            } else {
                p.text_muted
            };
            let origin = Point::new(tab.x + (tab.w - l.width) / 2.0, rect.y + (rect.h - l.height) / 2.0);
            for run in l.to_runs(origin, color) {
                out.push(DrawCmd::Text(run));
            }
            let (l_, r_) = (tab.x + 0.5, tab.right() - 0.5);
            for (a, b) in [
                (Point::new(l_, bottom), Point::new(l_, top)),
                (Point::new(l_, top), Point::new(r_, top)),
                (Point::new(r_, top), Point::new(r_, bottom)),
            ] {
                out.push(DrawCmd::Line { a, b, width: 1.0, color: p.line });
            }
        }
        if let (Some(a), true) = (current, state.focused()) {
            let t = tabs[a];
            out.push(DrawCmd::Rect {
                rect: Rect::new(t.x + 3.0, rect.y + 3.0, t.w - 6.0, rect.h - 6.0),
                fill: Color::TRANSPARENT,
                border: Some(Border { width: env.theme.focus_width, color: p.focus }),
                chamfer: 0.0,
                shadow: None,
            });
        }
        let lo = tabs.iter().fold(rect.x, |a, t| a.min(t.x));
        let hi = tabs.iter().fold(rect.right(), |a, t| a.max(t.right()));
        let (g0, g1) = m.and_then(|m| m.rect).map_or((lo, lo), |r| (r.x + 1.0, r.right() - 1.0));
        let y = rect.bottom() - 0.5;
        for (a, b) in [(lo, g0), (g1, hi)] {
            if b > a {
                out.push(DrawCmd::Line { a: Point::new(a, y), b: Point::new(b, y), width: 1.0, color: p.line });
            }
        }
    }

    fn focusable(&self) -> bool {
        true
    }

    fn press(&mut self, env: &Env, rect: Rect, pos: Point, _clicks: u32, _sink: &MsgSink<Msg>) {
        if let Some((i, _)) = self.tab_rects(env, rect).iter().enumerate().find(|(_, r)| r.contains(pos)) {
            if let (Some(&panel), Some(label)) = (self.panels.get(i), self.labels.get(i)) {
                let mut board = env.dock_drag.borrow_mut();
                board.suppress_click = None;
                board.drag = Some(ActiveTabDrag { panel, label: label.clone(), origin: pos, pos, active: false });
            }
        }
    }

    fn drag(&mut self, env: &Env, _rect: Rect, pos: Point, _sink: &MsgSink<Msg>) {
        let mut board = env.dock_drag.borrow_mut();
        if let Some(d) = &mut board.drag {
            d.pos = pos;
            if !d.active && (pos.x - d.origin.x).hypot(pos.y - d.origin.y) >= DRAG_THRESHOLD_PX {
                d.active = true;
            }
        }
    }

    fn release(&mut self, env: &Env, _rect: Rect, pos: Point, sink: &MsgSink<Msg>) {
        let outcome = {
            let mut board = env.dock_drag.borrow_mut();
            let drag = board.drag.take();
            match drag {
                Some(d) if d.active => {
                    board.suppress_click = Some(d.panel);
                    board.hit_drop(d.panel, pos).map(|(target, zone, _)| (d.panel, target, zone))
                }
                _ => None,
            }
        };
        if let Some((panel, target, zone)) = outcome {
            self.on_event.emit(sink, DockEvent::Move { panel, target, zone });
        }
    }

    fn click(&mut self, env: &Env, rect: Rect, pos: Point, sink: &MsgSink<Msg>) {
        if env.dock_drag.borrow_mut().suppress_click.take().is_some() {
            return;
        }
        if let Some((i, _)) = self.tab_rects(env, rect).iter().enumerate().find(|(_, r)| r.contains(pos)) {
            self.select_idx(i, sink);
        }
    }

    fn key(&mut self, code: &str, _mods: Modifiers, sink: &MsgSink<Msg>) -> bool {
        let n = self.labels.len();
        if n == 0 {
            return false;
        }
        let (prev, next) = if self.rtl.get() { ("ArrowRight", "ArrowLeft") } else { ("ArrowLeft", "ArrowRight") };
        let i = match code {
            c if c == prev => self.active.saturating_sub(1),
            c if c == next => (self.active + 1).min(n - 1),
            "Home" => 0,
            "End" => n - 1,
            _ => return false,
        };
        self.select_idx(i, sink);
        true
    }
}

/// Renders one layout root. `title` names a panel's tab, `content` builds the visible panel's
/// views, `on_select` turns a tab click into a message (call `Dock::select` there).
pub fn dock_view<Msg: 'static>(
    root: &DockNode,
    title: &dyn Fn(PanelId) -> String,
    content: &dyn Fn(PanelId) -> Vec<View<Msg>>,
    on_select: &Callback<Msg, PanelId>,
) -> View<Msg> {
    node_view(root, "dock", 1.0, title, content, on_select)
}

/// Renders an interactive docking root with live pointer drag-and-drop of tabs across groups and
/// split zones (`Center`, `Left`, `Right`, `Top`, `Bottom`), drop-zone preview highlights, and a
/// floating ghost tab pill. Handle [`DockEvent`] via [`Dock::apply`] in your `update` function.
pub fn dock_view_interactive<Msg: 'static>(
    root: &DockNode,
    title: &dyn Fn(PanelId) -> String,
    content: &dyn Fn(PanelId) -> Vec<View<Msg>>,
    on_event: &Callback<Msg, DockEvent>,
) -> View<Msg> {
    let body = node_view_interactive(root, "dock_tree", 1.0, title, content, on_event);
    let overlay = View::leaf("dock_drag_overlay", (), |ui, parent| {
        let mut st = Style::leaf().size(0.0, 0.0);
        st.hit = false;
        ui.add_widget(parent, st, DockDragOverlay, |_| Size::new(0.0, 0.0))
    });
    View::widget("dock", Style::column().grow(1.0), (), |_| DockReset, vec![body, overlay])
}

fn node_view<Msg: 'static>(
    node: &DockNode,
    key: &str,
    grow: f32,
    title: &dyn Fn(PanelId) -> String,
    content: &dyn Fn(PanelId) -> Vec<View<Msg>>,
    on_select: &Callback<Msg, PanelId>,
) -> View<Msg> {
    match node {
        DockNode::Split { axis, ratio, first, second } => {
            let style = if *axis == Axis::Row { Style::row() } else { Style::column() }.grow(grow);
            let a = node_view(first, "a", *ratio, title, content, on_select);
            let b = node_view(second, "b", 1.0 - *ratio, title, content, on_select);
            View::container(key, style, vec![a, b])
        }
        DockNode::Group { panels, active } => {
            let active = (*active).min(panels.len().saturating_sub(1));
            let labels: Vec<String> = panels.iter().map(|p| title(*p)).collect();
            let ids = panels.clone();
            let cb = on_select.clone();
            let mut kids = Vec::new();
            kids.push(View::leaf("tabs", (labels.clone(), active), move |ui, parent| {
                let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                let ids = ids.clone();
                let cb = cb.clone();
                Tabs::add(ui, parent, &refs, active, Callback::new(move |i: usize| cb.call(ids[i.min(ids.len() - 1)])))
            }));
            if let Some(&p) = panels.get(active) {
                kids.push(View::container(
                    "body",
                    Style::column().grow(1.0),
                    vec![View::container(u64::from(p), Style::column().grow(1.0), content(p))],
                ));
            }
            View::container(key, Style::column().grow(grow), kids)
        }
    }
}

fn node_view_interactive<Msg: 'static>(
    node: &DockNode,
    key: &str,
    grow: f32,
    title: &dyn Fn(PanelId) -> String,
    content: &dyn Fn(PanelId) -> Vec<View<Msg>>,
    on_event: &Callback<Msg, DockEvent>,
) -> View<Msg> {
    match node {
        DockNode::Split { axis, ratio, first, second } => {
            let style = if *axis == Axis::Row { Style::row() } else { Style::column() }.grow(grow);
            let a = node_view_interactive(first, "a", *ratio, title, content, on_event);
            let b = node_view_interactive(second, "b", 1.0 - *ratio, title, content, on_event);
            View::container(key, style, vec![a, b])
        }
        DockNode::Group { panels, active } => {
            let active = (*active).min(panels.len().saturating_sub(1));
            let labels: Vec<String> = panels.iter().map(|p| title(*p)).collect();
            let ids = panels.clone();
            let group_ids = panels.clone();
            let cb = on_event.clone();
            let mut kids = Vec::new();
            kids.push(View::leaf("tabs", (ids.clone(), labels.clone(), active), move |ui, parent| {
                DraggableDockTabs::add(ui, parent, ids, labels, active, cb)
            }));
            if let Some(&p) = panels.get(active) {
                kids.push(View::container(
                    "body",
                    Style::column().grow(1.0),
                    vec![View::container(u64::from(p), Style::column().grow(1.0), content(p))],
                ));
            }
            View::widget(key, Style::column().grow(grow), group_ids.clone(), move |_| DockGroupBox { panels: group_ids }, kids)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Dock {
        Dock::new(DockNode::split(Axis::Row, 0.3, DockNode::group([1, 2]), DockNode::group([3])))
    }

    #[test]
    fn close_collapses_split() {
        let mut d = sample();
        assert!(d.close(3));
        assert_eq!(d.main(), Some(&DockNode::group([1, 2])));
        assert!(d.close(1) && d.close(2));
        assert!(d.main().is_none());
        assert!(!d.close(9));
    }

    #[test]
    fn move_as_tab_and_as_split() {
        let mut d = sample();
        assert!(d.move_panel(3, 1, DropZone::Center));
        assert_eq!(d.main(), Some(&DockNode::Group { panels: vec![1, 2, 3], active: 2 }));
        assert!(d.move_panel(2, 1, DropZone::Bottom));
        assert_eq!(d.panels(), vec![1, 3, 2]);
        assert!(matches!(d.main(), Some(DockNode::Split { axis: Axis::Column, .. })));
        assert!(!d.move_panel(1, 1, DropZone::Left));
        assert!(!d.move_panel(1, 99, DropZone::Left));
    }

    #[test]
    fn float_and_dock_back() {
        let mut d = sample();
        assert!(d.float(2, 7));
        assert_eq!(d.floating(7), Some(&DockNode::group([2])));
        assert_eq!(d.main().unwrap().panels(), vec![1, 3]);
        // Dragging a floating panel onto a main panel moves it back; the empty window disappears.
        assert!(d.move_panel(2, 3, DropZone::Center));
        assert!(d.floating_windows().is_empty());
        // Window closed by the user: its panels return.
        assert!(d.float(1, 8));
        assert!(d.dock_back(8));
        assert_eq!(d.panels().len(), 3);
        assert!(d.floating_windows().is_empty());
        // Floating the only panel of a window is a no-op; closing the main root keeps floats.
        assert!(d.float(3, 9) && d.float(3, 9));
        assert!(d.close(1) && d.close(2));
        assert!(d.main().is_none());
        assert!(d.dock_back(9));
        assert_eq!(d.main(), Some(&DockNode::group([3])));
    }

    #[test]
    fn select_and_ratio() {
        let mut d = sample();
        assert!(d.select(2));
        assert!(matches!(d.main().unwrap(), DockNode::Split { first, .. } if **first == DockNode::Group { panels: vec![1, 2], active: 1 }));
        assert!(d.set_ratio(&[], 2.0));
        assert!(matches!(d.main().unwrap(), DockNode::Split { ratio, .. } if *ratio == 0.9));
        assert!(!d.set_ratio(&[false], 0.5));
    }
}
