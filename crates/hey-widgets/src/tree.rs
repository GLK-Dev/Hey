// Copyright (c) Vitaly Golik (mjojo)

//! Tree view: expand and collapse, keyed and lazily loaded children.

use crate::a11y::{A11y, Role};
use crate::overlay::row_height;
use crate::select_fx::{mark, FxState, SelectFx};
use crate::ui::{Env, Ui, Widget};
use crate::view::View;
use crate::widgets::text_style;
use hey_core::{Callback, Key, Modifiers, MsgSink, NodeId, Point, Rect, Size};
use hey_draw::{Border, DisplayList, DrawCmd};
use hey_layout::Style;
use hey_style::WidgetState;
use hey_text::layout;
use std::any::Any;
use std::cell::Cell;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

/// An item of a [`TreeView`]: a stable id, a label and maybe children.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TreeItem {
    id: String,
    label: String,
    children: Children,
    open: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Children {
    None,
    Loaded(Vec<TreeItem>),
    Lazy,
}

impl TreeItem {
    /// An item without children. `id` identifies it in events and across rebuilds (a file path,
    /// a database key); it must be unique in the tree.
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        TreeItem { id: id.into(), label: label.into(), children: Children::None, open: false }
    }

    /// The item's children.
    pub fn children(mut self, items: Vec<TreeItem>) -> Self {
        self.children = Children::Loaded(items);
        self
    }

    /// The item has children that are not loaded yet. Expanding it sends [`TreeEvent::Expand`];
    /// the app loads the children and rebuilds the tree with [`TreeItem::children`]. Until then
    /// the item shows that it is loading.
    pub fn lazy(mut self) -> Self {
        self.children = Children::Lazy;
        self
    }

    /// Expanded when the tree first shows it. Later the user's expand and collapse win.
    pub fn open(mut self) -> Self {
        self.open = true;
        self
    }

    fn walk<'a>(&'a self, f: &mut dyn FnMut(&'a TreeItem)) {
        f(self);
        if let Children::Loaded(kids) = &self.children {
            for k in kids {
                k.walk(f);
            }
        }
    }
}

/// What the user did with a [`TreeView`]. Items are named by their id.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TreeEvent {
    /// The selected item changed.
    Select(String),
    /// Enter or a double click on an item.
    Activate(String),
    /// The user expanded an item. Load its children now if it is [`TreeItem::lazy`].
    Expand(String),
    /// The user collapsed an item.
    Collapse(String),
}

/// A tree of items with a single selection.
///
/// Mouse: click an item to select it, click the arrow to expand or collapse, double-click to
/// activate (and expand or collapse). Keyboard: Up, Down, Page Up/Down, Home and End move;
/// Right expands, then goes to the first child; Left collapses, then goes to the parent (the two
/// are swapped in right-to-left layouts); Enter activates; typing a letter jumps to the next
/// visible item starting with it.
///
/// ```no_run
/// # use hey_widgets::{TreeEvent, TreeItem, TreeView, View};
/// # use hey_core::Callback;
/// # enum Msg { Tree(TreeEvent) }
/// let view: View<Msg> = TreeView::new(vec![
///     TreeItem::new("/home", "home").open().children(vec![TreeItem::new("/home/docs", "docs").lazy()]),
///     TreeItem::new("/tmp", "tmp"),
/// ])
/// .label("Folders")
/// .view("tree", Callback::new(Msg::Tree));
/// ```
#[derive(Clone, Debug)]
pub struct TreeView {
    items: Source,
    label: String,
    selected: Option<String>,
    visible: usize,
    width: f32,
    style: Style,
}

/// Where a tree gets its items.
#[derive(Clone)]
enum Source {
    Items(Vec<TreeItem>),
    /// Built only when the view is rebuilt, which happens when `revision` changes.
    Cached {
        revision: u64,
        make: Rc<dyn Fn() -> Vec<TreeItem>>,
    },
}

impl std::fmt::Debug for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Source::Items(v) => f.debug_tuple("Items").field(&v.len()).finish(),
            Source::Cached { revision, .. } => f.debug_struct("Cached").field("revision", revision).finish(),
        }
    }
}

impl TreeView {
    /// A tree whose items are built by `items` only when the tree is actually rebuilt. The tree cannot
    /// see inside `items`, so it is rebuilt when `revision` changes (and when the options change): bump
    /// `revision` whenever an item, a label or the children of an item change. Until then the app builds
    /// and hashes nothing, however large the tree is. Use [`TreeItem::lazy`] as well to load the children
    /// of a folder only when it is expanded.
    pub fn cached(revision: u64, items: impl Fn() -> Vec<TreeItem> + 'static) -> Self {
        let mut t = TreeView::new(Vec::new());
        t.items = Source::Cached { revision, make: Rc::new(items) };
        t
    }

    /// A tree with top-level `items`.
    pub fn new(items: Vec<TreeItem>) -> Self {
        let items = Source::Items(items);
        TreeView { items, label: "Tree".into(), selected: None, visible: 10, width: 240.0, style: Style::leaf() }
    }

    /// Accessible name ("Tree" by default).
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    /// Selects the item with `id` and expands its ancestors so that it shows. Rebuilding with the
    /// same `id` keeps whatever the user selected since; a different `id` moves the selection
    /// there (the app followed something else, e.g. a folder opened elsewhere).
    pub fn selected(mut self, id: impl Into<String>) -> Self {
        self.selected = Some(id.into());
        self
    }

    /// Height in rows when the layout does not stretch the tree (10 by default).
    pub fn rows_visible(mut self, rows: usize) -> Self {
        self.visible = rows.max(1);
        self
    }

    /// Width when the layout does not stretch the tree (240 px by default).
    pub fn width(mut self, px: f32) -> Self {
        self.width = px.max(1.0);
        self
    }

    /// Layout style of the tree node (`Style::leaf()` by default; add `grow` to fill a pane).
    pub fn style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    fn props(&self) -> u64 {
        let mut h = DefaultHasher::new();
        match &self.items {
            Source::Items(v) => v.hash(&mut h),
            Source::Cached { revision, .. } => revision.hash(&mut h),
        }
        (&self.label, &self.selected, self.visible, self.width.to_bits(), format!("{:?}", self.style)).hash(&mut h);
        h.finish()
    }

    /// Adds the tree under `parent`.
    pub fn add<Msg: 'static>(self, ui: &mut Ui<Msg>, parent: NodeId, on_event: Callback<Msg, TreeEvent>) -> NodeId {
        let rh = row_height(&ui.env);
        let (width, height) = (self.width, rh * self.visible as f32 + 2.0);
        let items = match self.items {
            Source::Items(v) => v,
            Source::Cached { make, .. } => make(),
        };
        let mut expanded = HashSet::new();
        for it in &items {
            it.walk(&mut |i| {
                if i.open {
                    expanded.insert(i.id.clone());
                }
            });
        }
        let mut w = TreeWidget {
            items,
            flat: Vec::new(),
            expanded,
            label: self.label,
            on_event,
            cursor: None,
            scroll: Cell::new(0.0),
            follow: Cell::new(true),
            row_h: Cell::new(rh),
            body: Cell::new(Rect::new(0.0, 0.0, width, height)),
            hover: None,
            last_press: None,
            fx: SelectFx::default(),
            rtl: Cell::new(ui.env.rtl()),
            chosen: self.selected.clone(),
        };
        w.reveal();
        w.reflow(self.selected);
        ui.add_widget(parent, self.style, w, move |_| Size::new(width, height))
    }

    /// The tree as a view: it is rebuilt when the items or options change, keeping the expanded
    /// items, the selection and the scroll position.
    pub fn view<Msg: 'static>(self, key: impl Into<Key>, on_event: Callback<Msg, TreeEvent>) -> View<Msg> {
        View::leaf(key, self.props(), move |ui, parent| self.add(ui, parent, on_event))
    }
}

/// A visible row.
struct Flat {
    depth: usize,
    id: String,
    label: String,
    /// `None`: no children; `Some(loaded)`.
    kids: Option<bool>,
    parent: Option<usize>,
}

struct TreeWidget<Msg> {
    items: Vec<TreeItem>,
    flat: Vec<Flat>,
    expanded: HashSet<String>,
    label: String,
    on_event: Callback<Msg, TreeEvent>,
    /// The selected row (the keyboard cursor too).
    cursor: Option<usize>,
    scroll: Cell<f32>,
    follow: Cell<bool>,
    row_h: Cell<f32>,
    /// Inside of the frame at the last paint.
    body: Cell<Rect>,
    hover: Option<usize>,
    last_press: Option<usize>,
    fx: SelectFx,
    rtl: Cell<bool>,
    /// The app's selection ([`TreeView::selected`]) at this build.
    chosen: Option<String>,
}

/// State carried across rebuilds.
struct Saved {
    expanded: HashSet<String>,
    known: HashSet<String>,
    cursor: Option<String>,
    scroll: f32,
    fx: FxState<String>,
    chosen: Option<String>,
}

/// Ids of the items above `id`, outermost first.
fn ancestors(items: &[TreeItem], id: &str) -> Option<Vec<String>> {
    for it in items {
        if it.id == id {
            return Some(Vec::new());
        }
        if let Children::Loaded(kids) = &it.children {
            if let Some(mut path) = ancestors(kids, id) {
                path.insert(0, it.id.clone());
                return Some(path);
            }
        }
    }
    None
}

fn flatten(items: &[TreeItem], depth: usize, parent: Option<usize>, expanded: &HashSet<String>, out: &mut Vec<Flat>) {
    for it in items {
        let kids = match &it.children {
            Children::None => None,
            Children::Loaded(_) => Some(true),
            Children::Lazy => Some(false),
        };
        out.push(Flat { depth, id: it.id.clone(), label: it.label.clone(), kids, parent });
        let me = out.len() - 1;
        if let Children::Loaded(k) = &it.children {
            if expanded.contains(&it.id) {
                flatten(k, depth + 1, Some(me), expanded, out);
            }
        }
    }
}

impl<Msg: 'static> TreeWidget<Msg> {
    fn index(&self, id: &str) -> Option<usize> {
        self.flat.iter().position(|f| f.id == id)
    }

    /// Rebuilds the visible rows, keeping the cursor on `keep` (an id).
    fn reflow(&mut self, keep: Option<String>) {
        let mut flat = Vec::new();
        flatten(&self.items, 0, None, &self.expanded, &mut flat);
        self.flat = flat;
        self.cursor = keep.and_then(|id| self.index(&id));
    }

    /// Expands the ancestors of the app's selection.
    fn reveal(&mut self) {
        if let Some(path) = self.chosen.as_deref().and_then(|id| ancestors(&self.items, id)) {
            self.expanded.extend(path);
        }
    }

    fn cursor_id(&self) -> Option<String> {
        self.cursor.and_then(|c| self.flat.get(c)).map(|f| f.id.clone())
    }

    fn inner_of(rect: Rect) -> Rect {
        Rect::new(rect.x + 1.0, rect.y + 1.0, (rect.w - 2.0).max(0.0), (rect.h - 2.0).max(0.0))
    }

    fn row_at(&self, inner: Rect, y: f32) -> Option<usize> {
        if y < inner.y || y >= inner.bottom() {
            return None;
        }
        let i = ((y - inner.y + self.scroll.get()) / self.row_h.get()).floor();
        (i >= 0.0 && (i as usize) < self.flat.len()).then_some(i as usize)
    }

    fn page(&self) -> usize {
        ((self.body.get().h / self.row_h.get()).floor() as usize).max(2) - 1
    }

    fn select(&mut self, r: usize, sink: &MsgSink<Msg>) {
        self.follow.set(true);
        if self.cursor != Some(r) {
            self.cursor = Some(r);
            self.on_event.emit(sink, TreeEvent::Select(self.flat[r].id.clone()));
        }
    }

    fn is_open(&self, r: usize) -> bool {
        self.flat[r].kids.is_some() && self.expanded.contains(&self.flat[r].id)
    }

    fn set_open(&mut self, r: usize, open: bool, sink: &MsgSink<Msg>) {
        if self.flat[r].kids.is_none() || self.is_open(r) == open {
            return;
        }
        let id = self.flat[r].id.clone();
        let keep = self.cursor_id();
        if open {
            self.expanded.insert(id.clone());
        } else {
            self.expanded.remove(&id);
        }
        self.reflow(keep);
        if open {
            self.on_event.emit(sink, TreeEvent::Expand(id));
        } else {
            self.on_event.emit(sink, TreeEvent::Collapse(id.clone()));
            // The cursor was inside the collapsed branch: it moves to the branch.
            if self.cursor.is_none() {
                if let Some(i) = self.index(&id) {
                    self.select(i, sink);
                }
            }
        }
        self.follow.set(true);
    }

    fn follow_scroll(&self, inner: Rect) {
        let rh = self.row_h.get();
        let max = (self.flat.len() as f32 * rh - inner.h).max(0.0);
        let mut sc = self.scroll.get();
        if self.follow.replace(false) {
            if let Some(c) = self.cursor {
                let (top, bottom) = (c as f32 * rh, (c + 1) as f32 * rh);
                if bottom - sc > inner.h {
                    sc = bottom - inner.h;
                }
                if top < sc {
                    sc = top;
                }
            }
        }
        self.scroll.set(sc.clamp(0.0, max));
    }

    /// Start of the arrow box of row `r`, measured from the start edge.
    fn arrow_x(&self, r: usize, ind: f32) -> f32 {
        ind / 4.0 + self.flat[r].depth as f32 * ind
    }

    /// Pointer x measured from the start edge (right edge in RTL).
    fn along(&self, inner: Rect, pos: Point) -> f32 {
        if self.rtl.get() {
            inner.x + inner.w - pos.x
        } else {
            pos.x - inner.x
        }
    }
}

impl<Msg: 'static> Widget<Msg> for TreeWidget<Msg> {
    fn paint(&self, env: &Env, rect: Rect, state: WidgetState, out: &mut DisplayList) {
        let t = &env.theme;
        let p = &t.palette;
        self.rtl.set(env.rtl());
        let rh = row_height(env);
        self.row_h.set(rh);
        let inner = Self::inner_of(rect);
        self.body.set(inner);
        self.follow_scroll(inner);
        out.push(DrawCmd::Rect {
            rect,
            fill: if state.disabled() { p.panel } else { p.document },
            border: Some(Border { width: 1.0, color: if state.focused() { p.focus } else { p.line } }),
            chamfer: t.chamfer_small(),
            shadow: None,
        });
        out.push(DrawCmd::ClipPush(inner));
        let sc = self.scroll.get();
        let row = |i: usize| Rect::new(inner.x, inner.y + i as f32 * rh - sc, inner.w, rh);
        let first = (sc / rh).floor() as usize;
        let last = (((sc + inner.h) / rh).ceil() as usize).min(self.flat.len());
        if let Some(h) = self.hover.filter(|&h| Some(h) != self.cursor && h >= first && h < last) {
            out.push(DrawCmd::fill(row(h), p.control_hover));
        }
        let mv = self.fx.observe(env, self.cursor);
        if let Some(cur) = self.cursor {
            let m = mark(env, mv.map_or(row(cur), |(f, _)| row(f)), row(cur), mv.map(|(_, t)| t));
            if let Some(r) = m.rect {
                out.push(DrawCmd::fill(r, p.selection));
            }
            if m.flash {
                out.push(DrawCmd::fill(row(cur), p.focus.with_alpha(p.focus.a / 3)));
            }
        }
        let ind = t.space(16.0);
        let x_of = |from_start: f32, w: f32| if env.rtl() { inner.x + inner.w - from_start - w } else { inner.x + from_start };
        let style = text_style(env, None, false);
        for i in first..last {
            let f = &self.flat[i];
            let r = row(i);
            let selected = self.cursor == Some(i);
            let color = if state.disabled() {
                p.text_disabled
            } else if selected {
                p.on_selection
            } else {
                p.text
            };
            let ax = self.arrow_x(i, ind);
            if f.kids.is_some() {
                // A chevron pointing to the end edge (collapsed) or down (expanded).
                let c = Point::new(x_of(ax + ind / 2.0, 0.0), r.y + rh / 2.0);
                let s = t.space(3.5);
                let dir = if env.rtl() { -1.0 } else { 1.0 };
                let pts = if self.is_open(i) {
                    [Point::new(c.x - s, c.y - s / 2.0), Point::new(c.x, c.y + s / 2.0), Point::new(c.x + s, c.y - s / 2.0)]
                } else {
                    [
                        Point::new(c.x - s / 2.0 * dir, c.y - s),
                        Point::new(c.x + s / 2.0 * dir, c.y),
                        Point::new(c.x - s / 2.0 * dir, c.y + s),
                    ]
                };
                let muted = if selected { p.on_selection } else { p.text_muted };
                out.push(DrawCmd::Line { a: pts[0], b: pts[1], width: 1.5, color: muted });
                out.push(DrawCmd::Line { a: pts[1], b: pts[2], width: 1.5, color: muted });
            }
            let loading = f.kids == Some(false) && self.expanded.contains(&f.id);
            let text = if loading { format!("{} …", f.label) } else { f.label.clone() };
            let l = layout(&env.fonts, &text, &style);
            let tx = x_of(ax + ind + t.space(2.0), l.width);
            for run in l.to_runs(Point::new(tx, r.y + (rh - l.height) / 2.0), color) {
                out.push(DrawCmd::Text(run));
            }
        }
        // Scroll thumb.
        let total = self.flat.len() as f32 * rh;
        if total > inner.h {
            let th = t.space(3.0);
            let bar = (inner.h * inner.h / total).max(t.space(16.0)).min(inner.h);
            let y = inner.y + (inner.h - bar) * sc / (total - inner.h);
            out.push(DrawCmd::fill(env.flip(Rect::new(inner.x + inner.w - th - 1.0, y, th, bar), inner), p.line));
        }
        out.push(DrawCmd::ClipPop);
    }

    fn transitioning(&self, env: &Env) -> bool {
        self.fx.transitioning(env, self.cursor)
    }

    fn focusable(&self) -> bool {
        true
    }

    fn pointer_move(&mut self, _env: &Env, rect: Rect, pos: Point) -> bool {
        let r = self.row_at(Self::inner_of(rect), pos.y);
        let changed = r != self.hover;
        self.hover = r;
        changed
    }

    fn press(&mut self, env: &Env, rect: Rect, pos: Point, clicks: u32, sink: &MsgSink<Msg>) {
        let inner = Self::inner_of(rect);
        let Some(r) = self.row_at(inner, pos.y) else { return };
        let ind = env.theme.space(16.0);
        let x = self.along(inner, pos);
        let ax = self.arrow_x(r, ind);
        if self.flat[r].kids.is_some() && x >= ax && x < ax + ind {
            let open = !self.is_open(r);
            self.set_open(r, open, sink);
            self.last_press = None;
            return;
        }
        self.select(r, sink);
        if clicks >= 2 && self.last_press == Some(r) {
            let id = self.flat[r].id.clone();
            self.on_event.emit(sink, TreeEvent::Activate(id));
            let open = !self.is_open(r);
            self.set_open(r, open, sink);
            self.last_press = None;
        } else {
            self.last_press = Some(r);
        }
    }

    fn wheel(&mut self, _env: &Env, rect: Rect, _dx: f32, dy: f32) -> bool {
        let inner = Self::inner_of(rect);
        let max = (self.flat.len() as f32 * self.row_h.get() - inner.h).max(0.0);
        let old = self.scroll.get();
        self.scroll.set((old - dy).clamp(0.0, max));
        self.scroll.get() != old
    }

    fn key(&mut self, code: &str, mods: Modifiers, sink: &MsgSink<Msg>) -> bool {
        // Alt combinations belong to menus and app shortcuts.
        if mods.alt || self.flat.is_empty() {
            return false;
        }
        let last = self.flat.len() - 1;
        let cur = self.cursor.map(|c| c.min(last));
        let target = match code {
            "ArrowDown" => Some(cur.map_or(0, |c| (c + 1).min(last))),
            "ArrowUp" => Some(cur.map_or(0, |c| c.saturating_sub(1))),
            "PageDown" => Some(cur.map_or(0, |c| (c + self.page()).min(last))),
            "PageUp" => Some(cur.map_or(0, |c| c.saturating_sub(self.page()))),
            "Home" => Some(0),
            "End" => Some(last),
            _ => None,
        };
        if let Some(t) = target {
            self.select(t, sink);
            return true;
        }
        match code {
            "ArrowLeft" | "ArrowRight" => {
                let Some(c) = cur else {
                    self.select(0, sink);
                    return true;
                };
                let expand = (code == "ArrowRight") != self.rtl.get();
                if expand {
                    if self.flat[c].kids.is_some() && !self.is_open(c) {
                        self.set_open(c, true, sink);
                    } else if self.flat.get(c + 1).is_some_and(|f| f.parent == Some(c)) {
                        self.select(c + 1, sink);
                    }
                } else if self.is_open(c) {
                    self.set_open(c, false, sink);
                } else if let Some(p) = self.flat[c].parent {
                    self.select(p, sink);
                }
                true
            }
            "Enter" => {
                if let Some(c) = cur {
                    self.on_event.emit(sink, TreeEvent::Activate(self.flat[c].id.clone()));
                }
                true
            }
            _ => false,
        }
    }

    fn text(&mut self, text: &str, sink: &MsgSink<Msg>) -> bool {
        let mut chars = text.chars();
        let (Some(ch), None) = (chars.next(), chars.next()) else { return false };
        if ch.is_whitespace() || self.flat.is_empty() {
            return false;
        }
        let ch = ch.to_lowercase().to_string();
        let n = self.flat.len();
        let start = self.cursor.map_or(0, |c| c + 1);
        match (0..n).map(|k| (start + k) % n).find(|&i| self.flat[i].label.to_lowercase().starts_with(&ch)) {
            Some(i) => {
                self.select(i, sink);
                true
            }
            None => false,
        }
    }

    fn context_menu(&mut self, _env: &Env, rect: Rect, pos: Point, sink: &MsgSink<Msg>) -> bool {
        if let Some(r) = self.row_at(Self::inner_of(rect), pos.y) {
            self.select(r, sink);
        }
        false
    }

    fn a11y(&self) -> Option<A11y> {
        let value = match self.cursor.and_then(|c| self.flat.get(c).map(|f| (c, f))) {
            Some((c, f)) => {
                let siblings: Vec<usize> = (0..self.flat.len()).filter(|&i| self.flat[i].parent == f.parent).collect();
                let pos = siblings.iter().position(|&i| i == c).map_or(0, |p| p + 1);
                let state = match f.kids {
                    None => String::new(),
                    Some(_) if self.is_open(c) => ", expanded".into(),
                    Some(_) => ", collapsed".into(),
                };
                format!("{}{state}; level {}; {pos} of {}", f.label, f.depth + 1, siblings.len())
            }
            None => format!("{} items", self.flat.len()),
        };
        Some(A11y::new(Role::Tree, self.label.clone()).value(value))
    }

    fn save_state(&self) -> Option<Box<dyn Any>> {
        let mut known = HashSet::new();
        for it in &self.items {
            it.walk(&mut |i| {
                known.insert(i.id.clone());
            });
        }
        Some(Box::new(Saved {
            expanded: self.expanded.clone(),
            known,
            cursor: self.cursor_id(),
            scroll: self.scroll.get(),
            fx: self.fx.save(|i| self.flat.get(i).map(|f| f.id.clone())),
            chosen: self.chosen.clone(),
        }))
    }

    fn load_state(&mut self, state: Box<dyn Any>) {
        let Ok(s) = state.downcast::<Saved>() else { return };
        // Items seen before keep the user's choice; new ones start as configured.
        let mut expanded = s.expanded;
        for it in &self.items {
            it.walk(&mut |i| {
                if i.open && !s.known.contains(&i.id) {
                    expanded.insert(i.id.clone());
                }
            });
        }
        self.expanded = expanded;
        let moved = self.chosen.is_some() && self.chosen != s.chosen;
        let keep = if moved {
            self.reveal();
            self.follow.set(true);
            self.chosen.clone()
        } else {
            s.cursor.or_else(|| self.cursor_id())
        };
        self.reflow(keep);
        self.scroll.set(s.scroll);
        let flat = &self.flat;
        self.fx.load(s.fx, |id| flat.iter().position(|f| f.id == id));
    }
}
