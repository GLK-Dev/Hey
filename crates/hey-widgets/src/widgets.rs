// Copyright (c) Vitaly Golik (mjojo)

use crate::a11y::{A11y, Role};
use crate::clipboard::SharedClipboard;
use crate::select_fx::{mark, FxState, SelectFx};
use crate::ui::{Env, Ui, Widget};
use hey_core::{Callback, Modifiers, MsgSink, NodeId, Point, Rect, Size};
use hey_draw::{Border, DisplayList, DrawCmd};
use hey_layout::Style;
use hey_style::{Variant, WidgetState};
use hey_text::{layout, measure, TextEditState, TextStyle};
use std::cell::Cell;

pub(crate) fn text_style(env: &Env, width: Option<f32>, wrap: bool) -> TextStyle {
    let mut st = TextStyle::new(env.chain.clone(), env.font_px);
    st.max_width = width;
    st.wrap = wrap;
    if env.rtl() {
        st.align = hey_text::Align::Right;
    }
    st
}

/// Static text.
pub struct Label {
    text: String,
}

impl Label {
    /// Adds a text label under `parent`.
    pub fn add<Msg: 'static>(ui: &mut Ui<Msg>, parent: NodeId, text: &str) -> NodeId {
        let env = ui.env.clone();
        let t = text.to_string();
        let measure = move |w: Option<f32>| {
            let l = layout(&env.fonts, &t, &text_style(&env, w, true));
            Size::new(l.width.ceil(), l.height.ceil())
        };
        ui.add_widget(parent, Style::leaf(), Label { text: text.into() }, measure)
    }
}

impl<Msg> Widget<Msg> for Label {
    fn a11y(&self) -> Option<A11y> {
        Some(A11y::new(Role::Label, self.text.clone()))
    }
    fn paint(&self, env: &Env, rect: Rect, state: WidgetState, out: &mut DisplayList) {
        let color = if state.disabled() { env.theme.palette.text_disabled } else { env.theme.palette.text };
        let l = layout(&env.fonts, &self.text, &text_style(env, Some(rect.w), true));
        for run in l.to_runs(Point::new(rect.x, rect.y), color) {
            out.push(DrawCmd::Text(run));
        }
    }
}

/// SVG icon from `Env::icons`, drawn at the widget's physical size and tinted with the text color.
/// The size is in physical pixels (ADR-3), so the icon is re-rasterized automatically on a scale change.
pub struct Icon {
    name: String,
    directional: bool,
}

impl Icon {
    /// Adds the named icon `size` px square (scaled by the theme density).
    pub fn add<Msg: 'static>(ui: &mut Ui<Msg>, parent: NodeId, name: &str, size: f32) -> NodeId {
        Self::add_with_directionality(ui, parent, name, size, false)
    }

    /// Adds a directional icon (such as a forward/back arrow or chevron) that mirrors horizontally
    /// when rendered inside a right-to-left UI or RTL subtree override.
    pub fn add_directional<Msg: 'static>(ui: &mut Ui<Msg>, parent: NodeId, name: &str, size: f32) -> NodeId {
        Self::add_with_directionality(ui, parent, name, size, true)
    }

    fn add_with_directionality<Msg: 'static>(ui: &mut Ui<Msg>, parent: NodeId, name: &str, size: f32, directional: bool) -> NodeId {
        let size = ui.env.theme.space(size);
        let mut style = Style::leaf();
        style.width = hey_layout::Dim::Px(size);
        style.height = hey_layout::Dim::Px(size);
        ui.add_widget(parent, style, Icon { name: name.into(), directional }, move |_| Size::new(size, size))
    }
}

impl<Msg> Widget<Msg> for Icon {
    fn a11y(&self) -> Option<A11y> {
        Some(A11y::new(Role::Image, self.name.clone()))
    }
    fn paint(&self, env: &Env, rect: Rect, state: WidgetState, out: &mut DisplayList) {
        let color = if state.disabled() { env.theme.palette.text_disabled } else { env.theme.palette.text };
        let px = rect.w.min(rect.h).round().max(1.0) as u32;
        let id = env.icons.borrow_mut().get(&self.name, px, Some(color));
        if let Some(image) = id {
            let (x, y) = (rect.x + (rect.w - px as f32) / 2.0, rect.y + (rect.h - px as f32) / 2.0);
            let flip = self.directional && env.rtl();
            if flip {
                let center = Point::new(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
                out.push(DrawCmd::PushTransform(hey_draw::Transform2D::scale_around(-1.0, 1.0, center)));
            }
            out.push(DrawCmd::Image { rect: Rect::new(x, y, px as f32, px as f32), image });
            if flip {
                out.push(DrawCmd::PopTransform);
            }
        }
    }
}

/// Button with a label; sends a message on activation (click, Enter, Space).
pub struct Button<Msg> {
    label: String,
    variant: Variant,
    on_click: Callback<Msg, ()>,
}

impl<Msg: 'static> Button<Msg> {
    /// Adds a button; `on_click` fires on press and release or Enter/Space while focused.
    pub fn add(ui: &mut Ui<Msg>, parent: NodeId, label: &str, variant: Variant, on_click: Callback<Msg, ()>) -> NodeId {
        let env = ui.env.clone();
        let t = label.to_string();
        let measure = move |_w: Option<f32>| {
            let l = layout(&env.fonts, &t, &text_style(&env, None, false));
            Size::new(l.width.ceil() + 2.0 * env.theme.space(14.0), l.height.ceil() + 2.0 * env.theme.space(7.0))
        };
        ui.add_widget(parent, Style::leaf(), Button { label: label.into(), variant, on_click }, measure)
    }
}

impl<Msg> Widget<Msg> for Button<Msg> {
    fn a11y(&self) -> Option<A11y> {
        Some(A11y::new(Role::Button, self.label.clone()))
    }
    fn cursor(&self) -> hey_core::CursorIcon {
        hey_core::CursorIcon::Pointer
    }
    fn paint(&self, env: &Env, rect: Rect, state: WidgetState, out: &mut DisplayList) {
        let t = &env.theme;
        out.push(DrawCmd::Rect {
            rect,
            fill: t.button_bg(self.variant, state),
            border: (self.variant == Variant::Secondary).then_some(Border { width: 1.0, color: t.palette.line }),
            chamfer: t.chamfer_small(),
            shadow: None,
        });
        let l = layout(&env.fonts, &self.label, &text_style(env, None, false));
        let origin = Point::new(rect.x + (rect.w - l.width) / 2.0, rect.y + (rect.h - l.height) / 2.0);
        for run in l.to_runs(origin, t.button_fg(self.variant, state)) {
            out.push(DrawCmd::Text(run));
        }
    }
    fn focusable(&self) -> bool {
        true
    }
    fn activate(&mut self, sink: &MsgSink<Msg>) {
        self.on_click.emit(sink, ());
    }
}

/// Look of a [`Panel`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelKind {
    /// Regular panel.
    Panel,
    /// Document field (lighter/deeper than the panel).
    Document,
    /// Window frame: a large bevel.
    Window,
}

/// Panel/window frame: background + border. The border width is added to the padding,
/// so the content does not overlap the border.
pub struct Panel {
    kind: PanelKind,
    /// No top border: the panel joins the `Tabs` strip, whose baseline replaces the border.
    open_top: bool,
}

impl Panel {
    /// Border width in px.
    pub const BORDER: f32 = 1.0;

    /// Adds a panel of `kind` with `style` (its padding grows by the border).
    pub fn add<Msg: 'static>(ui: &mut Ui<Msg>, parent: NodeId, mut style: Style, kind: PanelKind) -> NodeId {
        let b = Self::BORDER;
        let p = &mut style.padding;
        p.left += b;
        p.top += b;
        p.right += b;
        p.bottom += b;
        ui.add_container_widget(parent, style, Panel { kind, open_top: false })
    }

    /// Panel under the `Tabs` strip (no top border).
    pub fn add_attached<Msg: 'static>(ui: &mut Ui<Msg>, parent: NodeId, style: Style, kind: PanelKind) -> NodeId {
        let id = Self::add(ui, parent, style, kind);
        ui.replace_widget(id, Panel { kind, open_top: true });
        id
    }
}

impl<Msg> Widget<Msg> for Panel {
    fn paint(&self, env: &Env, rect: Rect, _state: WidgetState, out: &mut DisplayList) {
        let t = &env.theme;
        let (fill, chamfer) = match self.kind {
            PanelKind::Panel => (t.palette.panel, t.chamfer_medium()),
            PanelKind::Document => (t.palette.document, 0.0),
            PanelKind::Window => (t.palette.panel, t.chamfer_large()),
        };
        let line = t.palette.line;
        if !self.open_top {
            out.push(DrawCmd::Rect { rect, fill, border: Some(Border { width: Self::BORDER, color: line }), chamfer, shadow: None });
            return;
        }
        out.push(DrawCmd::fill(rect, fill));
        let h = Self::BORDER / 2.0;
        let (l, r, b) = (rect.x + h, rect.right() - h, rect.bottom() - h);
        for (a, c) in
            [(Point::new(l, rect.y), Point::new(l, b)), (Point::new(l, b), Point::new(r, b)), (Point::new(r, b), Point::new(r, rect.y))]
        {
            out.push(DrawCmd::Line { a, b: c, width: Self::BORDER, color: line });
        }
    }
}

/// Tab strip. The active tab merges with the panel below it (`Panel::add_attached`):
/// the strip baseline breaks under the active tab. ←/→/Home/End switch tabs. When the active tab
/// changes, its highlight moves in the theme's select style (`Theme::highlight.select`). In RTL the
/// tabs run right to left and the arrow keys follow them.
pub struct Tabs<Msg> {
    labels: Vec<String>,
    active: usize,
    on_change: Callback<Msg, usize>,
    fx: SelectFx,
    /// Direction at the last paint, so the arrow keys follow the visual order.
    rtl: Cell<bool>,
}

fn tab_widths(env: &Env, labels: &[String]) -> Vec<f32> {
    labels.iter().map(|s| layout(&env.fonts, s, &text_style(env, None, false)).width.ceil() + 2.0 * env.theme.space(14.0)).collect()
}

impl<Msg: 'static> Tabs<Msg> {
    /// Adds a tab strip with `labels`; `on_change` gets the newly active index.
    pub fn add(ui: &mut Ui<Msg>, parent: NodeId, labels: &[&str], active: usize, on_change: Callback<Msg, usize>) -> NodeId {
        let env = ui.env.clone();
        let labels: Vec<String> = labels.iter().map(|s| s.to_string()).collect();
        let l2 = labels.clone();
        let measure = move |_w: Option<f32>| {
            let h = layout(&env.fonts, "Ag", &text_style(&env, None, false)).height.ceil() + 2.0 * env.theme.space(7.0);
            Size::new(tab_widths(&env, &l2).iter().sum(), h)
        };
        let active = active.min(labels.len().saturating_sub(1));
        let tabs = Tabs { labels, active, on_change, fx: SelectFx::default(), rtl: Cell::new(false) };
        ui.add_widget(parent, Style::leaf(), tabs, measure)
    }

    fn select(&mut self, i: usize, sink: &MsgSink<Msg>) {
        if i != self.active && i < self.labels.len() {
            self.active = i;
            self.on_change.emit(sink, i);
        }
    }

    /// The tab rects in `rect`, in label order, mirrored in RTL.
    fn tab_rects(&self, env: &Env, rect: Rect) -> Vec<Rect> {
        let mut x = rect.x;
        tab_widths(env, &self.labels)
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
}

impl<Msg: 'static> Widget<Msg> for Tabs<Msg> {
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
        // Fills first, so a moving highlight can cross the neighbouring tabs.
        for (i, tab) in tabs.iter().enumerate() {
            let lit = mv.is_none() && current == Some(i);
            out.push(DrawCmd::fill(*tab, if lit { p.panel } else { p.tab_inactive }));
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
            let color = if current == Some(i) { p.text } else { p.text_muted };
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
                fill: hey_core::Color::TRANSPARENT,
                border: Some(Border { width: env.theme.focus_width, color: p.focus }),
                chamfer: 0.0,
                shadow: None,
            });
        }
        // Baseline: on both sides of the highlighted tab (whole while a blink hides it).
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
    fn click(&mut self, env: &Env, rect: Rect, pos: Point, sink: &MsgSink<Msg>) {
        if let Some(i) = self.tab_rects(env, rect).iter().position(|t| pos.x >= t.x && pos.x < t.right()) {
            self.select(i, sink);
        }
    }
    fn key(&mut self, code: &str, _mods: Modifiers, sink: &MsgSink<Msg>) -> bool {
        let n = self.labels.len();
        if n == 0 {
            return false;
        }
        let (back, forward) = (self.active.saturating_sub(1), (self.active + 1).min(n - 1));
        let rtl = self.rtl.get();
        let i = match code {
            "ArrowLeft" if rtl => forward,
            "ArrowRight" if rtl => back,
            "ArrowLeft" => back,
            "ArrowRight" => forward,
            "Home" => 0,
            "End" => n - 1,
            _ => return false,
        };
        self.select(i, sink);
        true
    }
}

/// Single-line input field on `TextEditState`: caret, selection (Shift+arrows),
/// Ctrl+A/C/X/V/Z/Y, words (Ctrl+←/→), Backspace/Delete. The clipboard is internal for now.
/// Mouse: click, drag (selection), double click selects a word, triple click selects all.
/// Esc clears the selection. Horizontal scrolling auto-follows the caret.
pub struct TextInput<Msg> {
    edit: TextEditState,
    clipboard: SharedClipboard,
    on_change: Callback<Msg, String>,
    on_submit: Option<Callback<Msg, String>>,
    scroll: Cell<f32>,
    follow: Cell<bool>,
    /// IME composition shown at the caret (not part of the text until committed).
    preedit: String,
    /// Caret rectangle at the last paint (for the IME candidate window).
    caret_rect: Cell<Option<Rect>>,
}

impl<Msg: 'static> TextInput<Msg> {
    /// Adds a single-line text field `width` px wide; `on_change` gets the new text.
    pub fn add(ui: &mut Ui<Msg>, parent: NodeId, text: &str, width: f32, on_change: Callback<Msg, String>) -> NodeId {
        Self::build(ui, parent, text, width, on_change, None)
    }

    /// Like [`TextInput::add`], and pressing Enter emits `on_submit` with the current text.
    pub fn add_submit(
        ui: &mut Ui<Msg>,
        parent: NodeId,
        text: &str,
        width: f32,
        on_change: Callback<Msg, String>,
        on_submit: Callback<Msg, String>,
    ) -> NodeId {
        Self::build(ui, parent, text, width, on_change, Some(on_submit))
    }

    fn build(
        ui: &mut Ui<Msg>,
        parent: NodeId,
        text: &str,
        width: f32,
        on_change: Callback<Msg, String>,
        on_submit: Option<Callback<Msg, String>>,
    ) -> NodeId {
        let env = ui.env.clone();
        let measure_fn = move |_w: Option<f32>| {
            let h = layout(&env.fonts, "Ag", &text_style(&env, None, false)).height.ceil();
            Size::new(env.theme.space(width), h + 2.0 * env.theme.space(7.0))
        };
        let w = TextInput { on_submit, ..Self::bare(text, on_change) };
        ui.add_widget(parent, Style::leaf(), w, measure_fn)
    }

    /// A bare editor for composite widgets: they read its text instead of its messages.
    pub(crate) fn bare(text: &str, on_change: Callback<Msg, String>) -> Self {
        TextInput {
            edit: TextEditState::new(text),
            clipboard: SharedClipboard,
            on_change,
            on_submit: None,
            scroll: Cell::new(0.0),
            follow: Cell::new(true),
            preedit: String::new(),
            caret_rect: Cell::new(None),
        }
    }

    fn pad(env: &Env) -> f32 {
        env.theme.space(10.0)
    }

    /// The text being edited.
    pub(crate) fn value(&self) -> &str {
        self.edit.text()
    }

    fn x_of(&self, env: &Env, byte: usize) -> f32 {
        measure(&env.fonts, &self.edit.text()[..byte], &env.chain, env.font_px)
    }

    fn changed(&self, before: &str, sink: &MsgSink<Msg>) {
        self.follow.set(true);
        if self.edit.text() != before {
            self.on_change.emit(sink, self.edit.text().to_string());
        }
    }

    /// Byte position of the character boundary nearest to point `pos` (accounting for scroll).
    fn byte_at(&self, env: &Env, rect: Rect, pos: Point) -> usize {
        let rel = pos.x - rect.x - Self::pad(env) + self.scroll.get();
        let text = self.edit.text();
        let mut best = (0usize, f32::MAX);
        for i in text.char_indices().map(|(i, _)| i).chain(std::iter::once(text.len())) {
            let d = (self.x_of(env, i) - rel).abs();
            if d < best.1 {
                best = (i, d);
            }
        }
        best.0
    }
}

impl<Msg: 'static> Widget<Msg> for TextInput<Msg> {
    fn a11y(&self) -> Option<A11y> {
        Some(A11y::new(Role::TextInput, "").value(self.edit.text()))
    }
    fn cursor(&self) -> hey_core::CursorIcon {
        hey_core::CursorIcon::Text
    }
    fn save_state(&self) -> Option<Box<dyn std::any::Any>> {
        Some(Box::new((self.scroll.get(), self.edit.anchor(), self.edit.caret())))
    }
    fn load_state(&mut self, state: Box<dyn std::any::Any>) {
        if let Ok(s) = state.downcast::<(f32, usize, usize)>() {
            let (scroll, anchor, caret) = *s;
            let t = self.edit.text();
            if anchor <= t.len() && caret <= t.len() && t.is_char_boundary(anchor) && t.is_char_boundary(caret) {
                self.edit.set_caret(anchor, false);
                self.edit.set_caret(caret, true);
            }
            self.scroll.set(scroll);
            self.follow.set(false);
        }
    }
    fn paint(&self, env: &Env, rect: Rect, state: WidgetState, out: &mut DisplayList) {
        let t = &env.theme;
        let p = &t.palette;
        let border = if state.focused() { p.focus } else { p.line };
        out.push(DrawCmd::Rect {
            rect,
            fill: if state.disabled() { p.panel } else { p.document },
            border: Some(Border { width: 1.0, color: border }),
            chamfer: t.chamfer_small(),
            shadow: None,
        });
        let pre_at = self.edit.caret();
        let shown = if self.preedit.is_empty() {
            self.edit.text().to_string()
        } else {
            let t = self.edit.text();
            format!("{}{}{}", &t[..pre_at], self.preedit, &t[pre_at..])
        };
        let l = layout(&env.fonts, &shown, &text_style(env, None, false));
        let inner = (rect.w - 2.0 * Self::pad(env)).max(1.0);
        let caret_x = measure(&env.fonts, &shown[..pre_at + self.preedit.len()], &env.chain, env.font_px);
        let mut sc = self.scroll.get();
        if self.follow.replace(false) {
            if caret_x - sc > inner {
                sc = caret_x - inner;
            } else if caret_x < sc {
                sc = caret_x;
            }
        }
        sc = sc.clamp(0.0, (l.width + 1.0 - inner).max(0.0));
        self.scroll.set(sc);
        out.push(DrawCmd::ClipPush(Rect::new(rect.x + Self::pad(env) - 1.0, rect.y, inner + 2.0, rect.h)));
        let origin = Point::new(rect.x + Self::pad(env) - sc, rect.y + (rect.h - l.height) / 2.0);
        if self.edit.has_selection() && state.focused() && self.preedit.is_empty() {
            let r = self.edit.selection();
            let (a, b) = (self.x_of(env, r.start), self.x_of(env, r.end));
            out.push(DrawCmd::fill(Rect::new(origin.x + a, origin.y, b - a, l.height), p.selection));
        }
        let color = if state.disabled() { p.text_disabled } else { p.text };
        for run in l.to_runs(origin, color) {
            out.push(DrawCmd::Text(run));
        }
        if !self.preedit.is_empty() {
            let x0 = measure(&env.fonts, &shown[..pre_at], &env.chain, env.font_px);
            let y = (origin.y + l.height).floor() - 0.5;
            out.push(DrawCmd::Line { a: Point::new(origin.x + x0, y), b: Point::new(origin.x + caret_x, y), width: 1.0, color });
        }
        if state.focused() {
            let x = (origin.x + caret_x).floor() + 0.5;
            self.caret_rect.set(Some(Rect::new(x, origin.y, 1.0, l.height)));
            out.push(DrawCmd::Line { a: Point::new(x, origin.y), b: Point::new(x, origin.y + l.height), width: 1.0, color: p.text });
        }
        out.push(DrawCmd::ClipPop);
    }
    fn focusable(&self) -> bool {
        true
    }
    fn ime_area(&self) -> Option<Rect> {
        self.caret_rect.get()
    }
    fn preedit(&mut self, text: &str) -> bool {
        self.preedit = text.to_string();
        self.follow.set(true);
        true
    }
    fn click(&mut self, _env: &Env, _rect: Rect, _pos: Point, _sink: &MsgSink<Msg>) {}
    fn press(&mut self, env: &Env, rect: Rect, pos: Point, clicks: u32, _sink: &MsgSink<Msg>) {
        let b = self.byte_at(env, rect, pos);
        match clicks {
            1 => self.edit.set_caret(b, false),
            2 => self.edit.select_word_at(b),
            _ => self.edit.select_all(),
        }
        self.follow.set(true);
    }
    fn drag(&mut self, env: &Env, rect: Rect, pos: Point, _sink: &MsgSink<Msg>) {
        let b = self.byte_at(env, rect, pos);
        self.edit.set_caret(b, true);
        self.follow.set(true);
    }
    fn key(&mut self, code: &str, mods: Modifiers, sink: &MsgSink<Msg>) -> bool {
        if matches!(code, "Enter" | "NumpadEnter") {
            return match &self.on_submit {
                Some(cb) => {
                    cb.emit(sink, self.edit.text().to_string());
                    true
                }
                None => false,
            };
        }
        let before = self.edit.text().to_string();
        let sh = mods.shift;
        // Edit shortcuts use the command key (Cmd on macOS); word-wise motion uses Ctrl (Option on macOS).
        let ctrl = if matches!(code, "a" | "c" | "x" | "v" | "z" | "y") { mods.command() } else { mods.word() };
        let e = &mut self.edit;
        match (code, ctrl) {
            ("ArrowLeft", false) => e.move_left(sh),
            ("ArrowLeft", true) => e.move_word_left(sh),
            ("ArrowRight", false) => e.move_right(sh),
            ("ArrowRight", true) => e.move_word_right(sh),
            ("Home", _) => e.home(sh),
            ("End", _) => e.end(sh),
            ("Backspace", false) => e.backspace(),
            ("Backspace", true) => e.delete_word_left(),
            ("Delete", false) => e.delete(),
            ("Delete", true) => e.delete_word_right(),
            ("Escape", _) if e.has_selection() => e.set_caret(e.caret(), false),
            ("a", true) => e.select_all(),
            ("c", true) => e.copy(&mut self.clipboard),
            ("x", true) => e.cut(&mut self.clipboard),
            ("v", true) => e.paste(&mut self.clipboard),
            ("z", true) => {
                if sh {
                    e.redo();
                } else {
                    e.undo();
                }
            }
            ("y", true) => {
                e.redo();
            }
            _ => return false,
        }
        self.changed(&before, sink);
        true
    }
    fn text(&mut self, text: &str, sink: &MsgSink<Msg>) -> bool {
        self.preedit.clear();
        let before = self.edit.text().to_string();
        self.edit.insert(text);
        self.changed(&before, sink);
        true
    }
}
