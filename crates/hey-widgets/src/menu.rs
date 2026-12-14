// Copyright (c) Vitaly Golik (mjojo)

//! Menu bar, context menus and keyboard shortcuts.

use crate::a11y::{A11y, Role};
use crate::overlay::{panel, row_height, text_width};
use crate::ui::{Env, OverlayKind, Overlays, Ui, Widget};
use crate::view::View;
use crate::widgets::text_style;
use hey_core::{Callback, Key, Modifiers, MsgSink, NodeId, Point, Rect, Size};
use hey_draw::{DisplayList, DrawCmd};
use hey_layout::Style;
use hey_style::WidgetState;
use hey_text::layout;
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::hash_map::DefaultHasher;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

/// A key combination such as `Ctrl+Shift+P`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Shortcut {
    ctrl: bool,
    shift: bool,
    alt: bool,
    logo: bool,
    /// Key code as [`hey_core::UiEvent::KeyDown`] reports it (`"p"`, `"F1"`, `"Delete"`).
    key: String,
}

impl Shortcut {
    /// Parses `"Ctrl+Shift+P"`, `"Alt+F4"`, `"Ctrl+="`, `"Delete"`. Modifiers: `Ctrl`, `Shift`,
    /// `Alt`, `Super` (also `Control`, `Cmd`, `Win`, `Meta`); keys: a character, `F1`..`F24` or a
    /// key name (`Enter`, `Space`, `Delete`, `Up`, `PageDown`…). `None` if `s` has no key or
    /// an unknown modifier.
    pub fn parse(s: &str) -> Option<Shortcut> {
        let s = s.trim();
        let (mods, key) = match s.strip_suffix("++") {
            Some(rest) => (rest, "+"),
            None => match s.rsplit_once('+') {
                Some((m, k)) => (m, k),
                None => ("", s),
            },
        };
        let mut sc = Shortcut { ctrl: false, shift: false, alt: false, logo: false, key: String::new() };
        for m in mods.split('+').map(str::trim).filter(|m| !m.is_empty()) {
            match m.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => sc.ctrl = true,
                "shift" => sc.shift = true,
                "alt" | "option" => sc.alt = true,
                "super" | "cmd" | "win" | "meta" | "logo" => sc.logo = true,
                _ => return None,
            }
        }
        let key = key.trim();
        let mut chars = key.chars();
        sc.key = match (chars.next(), chars.next()) {
            (None, _) if key.is_empty() && s.ends_with(' ') => " ".into(),
            (None, _) => return None,
            (Some(c), None) => c.to_lowercase().collect(),
            _ => match key.to_ascii_lowercase().as_str() {
                "space" => " ".into(),
                "del" | "delete" => "Delete".into(),
                "esc" | "escape" => "Escape".into(),
                "ins" | "insert" => "Insert".into(),
                "enter" | "return" => "Enter".into(),
                "tab" => "Tab".into(),
                "backspace" => "Backspace".into(),
                "home" => "Home".into(),
                "end" => "End".into(),
                "pageup" | "pgup" => "PageUp".into(),
                "pagedown" | "pgdn" => "PageDown".into(),
                "up" | "arrowup" => "ArrowUp".into(),
                "down" | "arrowdown" => "ArrowDown".into(),
                "left" | "arrowleft" => "ArrowLeft".into(),
                "right" | "arrowright" => "ArrowRight".into(),
                f if f.starts_with('f') && f[1..].parse::<u8>().is_ok_and(|n| (1..=24).contains(&n)) => f.to_ascii_uppercase(),
                _ => return None,
            },
        };
        Some(sc)
    }

    /// Whether a key press is this combination. Letters match in either case.
    pub fn matches(&self, code: &str, mods: Modifiers) -> bool {
        let key = if code.chars().count() == 1 { code.to_lowercase() == self.key } else { code.eq_ignore_ascii_case(&self.key) };
        key && mods.ctrl == self.ctrl && mods.shift == self.shift && mods.alt == self.alt && mods.logo == self.logo
    }
}

impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (on, name) in [(self.ctrl, "Ctrl+"), (self.shift, "Shift+"), (self.alt, "Alt+"), (self.logo, "Super+")] {
            if on {
                f.write_str(name)?;
            }
        }
        match self.key.as_str() {
            " " => f.write_str("Space"),
            "ArrowUp" => f.write_str("Up"),
            "ArrowDown" => f.write_str("Down"),
            "ArrowLeft" => f.write_str("Left"),
            "ArrowRight" => f.write_str("Right"),
            k if k.chars().count() == 1 => f.write_str(&k.to_uppercase()),
            k => f.write_str(k),
        }
    }
}

/// A label with an optional `&` mnemonic: `"&Open"` is "Open", chosen with O; `"&&"` is a literal `&`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Label {
    pub(crate) text: String,
    /// Byte offset of the mnemonic in `text` and the character, lower-cased.
    mnemonic: Option<(usize, char)>,
}

impl Label {
    fn parse(s: &str) -> Label {
        let mut text = String::new();
        let mut mnemonic = None;
        let mut it = s.chars();
        while let Some(c) = it.next() {
            if c != '&' {
                text.push(c);
                continue;
            }
            match it.next() {
                Some('&') => text.push('&'),
                Some(n) => {
                    if mnemonic.is_none() {
                        mnemonic = Some((text.len(), n.to_lowercase().next().unwrap_or(n)));
                    }
                    text.push(n);
                }
                None => {}
            }
        }
        Label { text, mnemonic }
    }

    fn is(&self, code: &str) -> bool {
        let mut chars = code.chars();
        match (chars.next(), chars.next(), self.mnemonic) {
            (Some(c), None, Some((_, m))) => c.to_lowercase().next() == Some(m),
            _ => false,
        }
    }
}

/// A menu entry: an action with a label, maybe a shortcut and a check mark, or a separator.
pub struct MenuItem<Msg> {
    pub(crate) label: Label,
    pub(crate) action: Option<Callback<Msg, ()>>,
    pub(crate) shortcut: Option<Shortcut>,
    enabled: bool,
    checked: Option<bool>,
}

impl<Msg> Clone for MenuItem<Msg> {
    fn clone(&self) -> Self {
        MenuItem {
            label: self.label.clone(),
            action: self.action.clone(),
            shortcut: self.shortcut.clone(),
            enabled: self.enabled,
            checked: self.checked,
        }
    }
}

impl<Msg> fmt::Debug for MenuItem<Msg> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MenuItem").field("label", &self.label.text).field("shortcut", &self.shortcut).finish_non_exhaustive()
    }
}

impl<Msg: 'static> MenuItem<Msg> {
    /// An item that sends `msg`. A `&` in `label` marks the mnemonic letter (`"&Open"`).
    pub fn new(label: &str, msg: Msg) -> Self
    where
        Msg: Clone,
    {
        Self::callback(label, Callback::constant(msg))
    }

    /// An item that sends what `on` makes.
    pub fn callback(label: &str, on: Callback<Msg, ()>) -> Self {
        MenuItem { label: Label::parse(label), action: Some(on), shortcut: None, enabled: true, checked: None }
    }

    /// A separator line.
    pub fn separator() -> Self {
        MenuItem { label: Label::default(), action: None, shortcut: None, enabled: false, checked: None }
    }

    /// Shows `keys` (see [`Shortcut::parse`]) next to the label. In a [`MenuBar`] the shortcut
    /// also triggers the item from anywhere in the window. An unparsable string is ignored.
    pub fn shortcut(mut self, keys: &str) -> Self {
        self.shortcut = Shortcut::parse(keys);
        self
    }

    /// Greys the item out and ignores it (`true` by default).
    pub fn enabled(mut self, on: bool) -> Self {
        self.enabled = on && self.action.is_some();
        self
    }

    /// Shows a check mark when `on`, and room for it when not.
    pub fn checked(mut self, on: bool) -> Self {
        self.checked = Some(on);
        self
    }

    pub(crate) fn live(&self) -> bool {
        self.enabled && self.action.is_some()
    }

    pub(crate) fn props(&self, h: &mut DefaultHasher) {
        (&self.label, &self.shortcut, self.enabled, self.checked, self.action.is_some()).hash(h);
    }
}

/// Which menu is open; shared by a bar and its popups and carried across rebuilds.
#[derive(Default)]
struct OpenState {
    /// Menu index and the serial of the popup showing it.
    open: Cell<Option<(usize, u64)>>,
    serial: Cell<u64>,
    /// Opened from the keyboard: mnemonics are underlined in the bar.
    keyboard: Cell<bool>,
}

struct Menus<Msg> {
    /// Menus with their titles; a context menu has one untitled menu.
    menus: Vec<(Label, Vec<MenuItem<Msg>>)>,
    bar: bool,
    state: RefCell<Rc<OpenState>>,
    /// Title rects of a bar, at its last layout.
    titles: RefCell<Vec<Rect>>,
    bar_rect: Cell<Rect>,
    /// Panel sizes and the direction at the last call with an environment: keys switch menus without one.
    sizes: RefCell<Vec<Size>>,
    rtl: Cell<bool>,
    overlays: Overlays<Msg>,
}

fn pad(env: &Env) -> f32 {
    env.theme.space(10.0)
}

fn check_w(env: &Env) -> f32 {
    env.theme.space(18.0)
}

fn sep_h(env: &Env) -> f32 {
    env.theme.space(9.0)
}

impl<Msg: 'static> Menus<Msg> {
    fn state(&self) -> Rc<OpenState> {
        self.state.borrow().clone()
    }

    fn panel_size(&self, env: &Env, menu: usize) -> Size {
        let items = &self.menus[menu].1;
        let label = items.iter().map(|i| text_width(env, &i.label.text)).fold(0.0, f32::max);
        let keys = items.iter().filter_map(|i| i.shortcut.as_ref()).map(|s| text_width(env, &s.to_string())).fold(0.0, f32::max);
        let gap = if keys > 0.0 { env.theme.space(24.0) } else { 0.0 };
        let w = (2.0 * pad(env) + check_w(env) + label + gap + keys).max(env.theme.space(140.0));
        let h = items.iter().map(|i| if i.action.is_some() { row_height(env) } else { sep_h(env) }).sum::<f32>() + 2.0;
        Size::new(w, h)
    }

    /// Opens menu `menu`; `at` is the top start corner (top left, or top right in RTL).
    fn open(self: &Rc<Self>, env: &Env, menu: usize, at: Point, keyboard: bool) {
        self.measure(env);
        self.open_cached(menu, at, keyboard);
    }

    fn measure(&self, env: &Env) {
        *self.sizes.borrow_mut() = (0..self.menus.len()).map(|m| self.panel_size(env, m)).collect();
        self.rtl.set(env.rtl());
    }

    fn open_cached(self: &Rc<Self>, menu: usize, at: Point, keyboard: bool) {
        let Some(size) = self.sizes.borrow().get(menu).copied() else { return };
        let mut x = if self.rtl.get() { at.x - size.w } else { at.x };
        let mut y = at.y;
        let vp = self.overlays.viewport();
        if vp.w > 0.0 && vp.h > 0.0 {
            x = x.min(vp.w - size.w).max(0.0);
            if y + size.h > vp.h {
                // A context menu opens upwards; a bar menu sticks to the bottom edge.
                y = if self.bar { vp.h - size.h } else { at.y - size.h };
                y = y.max(0.0);
            }
        }
        let panel = Rect::new(x, y, size.w, size.h);
        let state = self.state();
        let serial = state.serial.get() + 1;
        state.serial.set(serial);
        state.open.set(Some((menu, serial)));
        state.keyboard.set(keyboard);
        let items = &self.menus[menu].1;
        let hot = if keyboard { items.iter().position(MenuItem::live) } else { None };
        // A bar menu's overlay also covers the bar: hovering another title switches menus.
        let area = if self.bar { union(self.bar_rect.get(), panel) } else { panel };
        let popup = MenuPopup { menus: self.clone(), state, menu, hot, serial, panel };
        self.overlays.open(area, popup, OverlayKind::Popup);
    }

    /// Opens menu `i` of the bar under its title.
    fn open_title(self: &Rc<Self>, env: &Env, i: usize, keyboard: bool) {
        self.measure(env);
        self.open_title_cached(i, keyboard);
    }

    fn open_title_cached(self: &Rc<Self>, i: usize, keyboard: bool) {
        let Some(t) = self.titles.borrow().get(i).copied() else { return };
        let at = if self.rtl.get() { Point::new(t.right(), t.bottom()) } else { Point::new(t.x, t.bottom()) };
        self.open_cached(i, at, keyboard);
    }

    fn layout_titles(&self, env: &Env, rect: Rect) {
        let mut x = 0.0;
        let mut out = Vec::with_capacity(self.menus.len());
        for (l, _) in &self.menus {
            let w = text_width(env, &l.text) + 2.0 * pad(env);
            out.push(env.flip(Rect::new(rect.x + x, rect.y, w, rect.h), rect));
            x += w;
        }
        *self.titles.borrow_mut() = out;
        self.bar_rect.set(rect);
    }

    fn title_at(&self, pos: Point) -> Option<usize> {
        self.titles.borrow().iter().position(|r| r.contains(pos))
    }
}

fn union(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Rect::new(x, y, a.right().max(b.right()) - x, a.bottom().max(b.bottom()) - y)
}

/// Draws `label` with its mnemonic underlined (when `underline`), starting at `row.x` (LTR) and
/// centred on `row` vertically, mirrored inside `within` in RTL.
fn draw_label(env: &Env, label: &Label, row: Rect, within: Rect, underline: bool, color: hey_core::Color, out: &mut DisplayList) {
    let l = layout(&env.fonts, &label.text, &text_style(env, None, false));
    let block = env.flip(Rect::new(row.x, row.y + (row.h - l.height) / 2.0, l.width, l.height), within);
    for run in l.to_runs(Point::new(block.x, block.y), color) {
        out.push(DrawCmd::Text(run));
    }
    if let (true, Some((at, _))) = (underline, label.mnemonic) {
        let before = text_width(env, &label.text[..at]);
        let len = label.text[at..].chars().next().map_or(0, char::len_utf8);
        let w = text_width(env, &label.text[at..at + len]);
        out.push(DrawCmd::fill(Rect::new(block.x + before, block.bottom() - 1.0, w, 1.0), color));
    }
}

struct MenuPopup<Msg> {
    menus: Rc<Menus<Msg>>,
    state: Rc<OpenState>,
    menu: usize,
    hot: Option<usize>,
    serial: u64,
    panel: Rect,
}

impl<Msg> Drop for MenuPopup<Msg> {
    fn drop(&mut self) {
        if self.state.open.get().map(|o| o.1) == Some(self.serial) {
            self.state.open.set(None);
            self.state.keyboard.set(false);
        }
    }
}

impl<Msg: 'static> MenuPopup<Msg> {
    fn items(&self) -> &[MenuItem<Msg>] {
        &self.menus.menus[self.menu].1
    }

    fn item_at(&self, env: &Env, pos: Point) -> Option<usize> {
        if !self.panel.contains(pos) {
            return None;
        }
        let mut y = self.panel.y + 1.0;
        for (i, it) in self.items().iter().enumerate() {
            let h = if it.action.is_some() { row_height(env) } else { sep_h(env) };
            if pos.y >= y && pos.y < y + h {
                return it.live().then_some(i);
            }
            y += h;
        }
        None
    }

    fn choose(&mut self, i: usize, sink: &MsgSink<Msg>) {
        if let Some(on) = self.items().get(i).filter(|it| it.live()).and_then(|it| it.action.clone()) {
            self.menus.overlays.close_top();
            on.emit(sink, ());
        }
    }

    /// Replaces this popup with menu `to` of the bar.
    fn switch(&self, to: usize, keyboard: bool) {
        if to != self.menu {
            self.menus.overlays.close_top();
            self.menus.open_title_cached(to, keyboard);
        }
    }

    fn step(&mut self, down: bool) {
        let n = self.items().len();
        if n == 0 {
            return;
        }
        let mut i = self.hot.unwrap_or(if down { n - 1 } else { 0 });
        for _ in 0..n {
            i = if down { (i + 1) % n } else { (i + n - 1) % n };
            if self.items()[i].live() {
                self.hot = Some(i);
                return;
            }
        }
    }
}

impl<Msg: 'static> Widget<Msg> for MenuPopup<Msg> {
    fn paint(&self, env: &Env, _rect: Rect, _state: WidgetState, out: &mut DisplayList) {
        let p = &env.theme.palette;
        let r = self.panel;
        panel(env, r, out);
        let rh = row_height(env);
        let mut y = r.y + 1.0;
        for (i, it) in self.items().iter().enumerate() {
            if it.action.is_none() {
                let h = sep_h(env);
                out.push(DrawCmd::fill(Rect::new(r.x + pad(env), y + (h / 2.0).floor(), r.w - 2.0 * pad(env), 1.0), p.line));
                y += h;
                continue;
            }
            let row = Rect::new(r.x + 1.0, y, r.w - 2.0, rh);
            let hot = self.hot == Some(i);
            if hot {
                out.push(DrawCmd::fill(row, p.selection));
            }
            let color = if !it.enabled {
                p.text_disabled
            } else if hot {
                p.on_selection
            } else {
                p.text
            };
            if it.checked == Some(true) {
                // A check mark in the start column, mirrored horizontally in RTL.
                let c = env.flip(Rect::new(r.x + pad(env), y, check_w(env) - 4.0, rh), r);
                let (cx, cy, k) = (c.x + c.w / 2.0, c.y + rh / 2.0, env.theme.space(3.5));
                let dir = if env.rtl() { -1.0 } else { 1.0 };
                out.push(DrawCmd::Line {
                    a: Point::new(cx - dir * k, cy),
                    b: Point::new(cx - dir * (k / 3.0), cy + k * 0.7),
                    width: 1.5,
                    color,
                });
                out.push(DrawCmd::Line {
                    a: Point::new(cx - dir * (k / 3.0), cy + k * 0.7),
                    b: Point::new(cx + dir * k, cy - k * 0.8),
                    width: 1.5,
                    color,
                });
            }
            draw_label(env, &it.label, Rect::new(r.x + pad(env) + check_w(env), row.y, 0.0, rh), r, true, color, out);
            if let Some(s) = &it.shortcut {
                let s = s.to_string();
                let w = text_width(env, &s);
                let l = Label { text: s, mnemonic: None };
                let muted = if hot { p.on_selection } else { p.text_muted };
                draw_label(env, &l, Rect::new(r.right() - pad(env) - w, row.y, 0.0, rh), r, false, muted, out);
            }
            y += rh;
        }
    }

    fn focusable(&self) -> bool {
        true
    }

    fn cursor(&self) -> hey_core::CursorIcon {
        hey_core::CursorIcon::Default
    }

    fn pointer_move(&mut self, env: &Env, _rect: Rect, pos: Point) -> bool {
        if self.menus.bar {
            if let Some(t) = self.menus.title_at(pos) {
                self.switch(t, false);
                return t != self.menu;
            }
        }
        let hot = self.item_at(env, pos);
        let changed = hot != self.hot && (hot.is_some() || self.panel.contains(pos));
        if changed {
            self.hot = hot;
        }
        changed
    }

    fn click(&mut self, env: &Env, _rect: Rect, pos: Point, sink: &MsgSink<Msg>) {
        if let Some(i) = self.item_at(env, pos) {
            return self.choose(i, sink);
        }
        if self.panel.contains(pos) {
            return; // a separator or a disabled item
        }
        match self.menus.title_at(pos) {
            Some(t) if t != self.menu => self.switch(t, false),
            _ => self.menus.overlays.close_top(),
        }
    }

    fn activate(&mut self, sink: &MsgSink<Msg>) {
        if let Some(i) = self.hot {
            self.choose(i, sink);
        }
    }

    fn key(&mut self, code: &str, mods: Modifiers, sink: &MsgSink<Msg>) -> bool {
        match code {
            "ArrowDown" => self.step(true),
            "ArrowUp" => self.step(false),
            "Home" => {
                self.hot = None;
                self.step(true);
            }
            "End" => {
                self.hot = None;
                self.step(false);
            }
            "ArrowLeft" | "ArrowRight" if self.menus.bar => {
                // The bar runs from the start edge: in RTL, Left goes to the next menu.
                let next = (code == "ArrowRight") != self.menus.rtl.get();
                let n = self.menus.menus.len();
                let to = if next { (self.menu + 1) % n } else { (self.menu + n - 1) % n };
                self.switch(to, true);
            }
            _ if !mods.ctrl && !mods.logo => {
                if let Some(i) = self.items().iter().position(|it| it.live() && it.label.is(code)) {
                    self.choose(i, sink);
                    return true;
                }
                if self.menus.bar && mods.alt {
                    if let Some(t) = self.menus.menus.iter().position(|(l, _)| l.is(code)) {
                        self.switch(t, true);
                        return true;
                    }
                }
                return false;
            }
            _ => return false,
        }
        true
    }

    fn a11y(&self) -> Option<A11y> {
        let it = self.hot.and_then(|h| self.items().get(h));
        let value = it.map_or(String::new(), |it| match (&it.shortcut, it.checked) {
            (Some(s), _) => format!("{}, {s}", it.label.text),
            (None, Some(true)) => format!("{}, checked", it.label.text),
            _ => it.label.text.clone(),
        });
        Some(A11y::new(Role::Menu, self.menus.menus[self.menu].0.text.clone()).value(value))
    }
}

/// A menu bar: titles that open menus.
///
/// Click a title, press Alt with its mnemonic letter (`"&File"`: Alt+F), or tap Alt or press
/// F10 to open the first menu. In an open menu, Up and Down pick an item, Left and Right go to
/// the neighbouring menus (mirrored in right-to-left layouts), a letter chooses the item with
/// that mnemonic, Enter chooses the picked one and Escape closes. Item shortcuts
/// ([`MenuItem::shortcut`]) work from anywhere in the window while nothing focused takes the key.
///
/// ```no_run
/// # use hey_widgets::{MenuBar, MenuItem, View};
/// # #[derive(Clone)] enum Msg { Open, Quit, Copy }
/// let bar: View<Msg> = MenuBar::new()
///     .menu("&File", vec![
///         MenuItem::new("&Open…", Msg::Open).shortcut("Ctrl+O"),
///         MenuItem::separator(),
///         MenuItem::new("E&xit", Msg::Quit),
///     ])
///     .menu("&Edit", vec![MenuItem::new("&Copy", Msg::Copy).shortcut("Ctrl+C")])
///     .view("menu");
/// ```
pub struct MenuBar<Msg> {
    menus: Vec<(Label, Vec<MenuItem<Msg>>)>,
    label: String,
    style: Style,
}

impl<Msg: 'static> Default for MenuBar<Msg> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Msg: 'static> MenuBar<Msg> {
    /// An empty bar.
    pub fn new() -> Self {
        MenuBar { menus: Vec::new(), label: "Menu bar".into(), style: Style::leaf() }
    }

    /// Adds a menu titled `title` (`&` marks the mnemonic).
    pub fn menu(mut self, title: &str, items: Vec<MenuItem<Msg>>) -> Self {
        self.menus.push((Label::parse(title), items));
        self
    }

    /// Accessible name ("Menu bar" by default).
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    /// Layout style (`Style::leaf()` by default; the bar is as wide as its titles unless stretched).
    pub fn style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    fn props(&self) -> u64 {
        let mut h = DefaultHasher::new();
        for (t, items) in &self.menus {
            t.hash(&mut h);
            for it in items {
                it.props(&mut h);
            }
        }
        (&self.label, format!("{:?}", self.style)).hash(&mut h);
        h.finish()
    }

    /// Adds the bar under `parent`.
    pub fn add(self, ui: &mut Ui<Msg>, parent: NodeId) -> NodeId {
        let env = &ui.env;
        let w: f32 = self.menus.iter().map(|(l, _)| text_width(env, &l.text) + 2.0 * pad(env)).sum();
        let h = row_height(env) + 2.0 * env.theme.space(2.0);
        let menus = Rc::new(Menus {
            menus: self.menus,
            bar: true,
            state: RefCell::new(Rc::default()),
            titles: RefCell::new(Vec::new()),
            bar_rect: Cell::new(Rect::new(0.0, 0.0, w, h)),
            sizes: RefCell::new(Vec::new()),
            rtl: Cell::new(false),
            overlays: ui.overlays(),
        });
        ui.add_widget(parent, self.style, MenuBarWidget { menus, label: self.label, hover: None }, move |_| Size::new(w, h))
    }

    /// The bar as a view, rebuilt when the menus change.
    pub fn view(self, key: impl Into<Key>) -> View<Msg> {
        View::leaf(key, self.props(), move |ui, parent| self.add(ui, parent))
    }
}

struct MenuBarWidget<Msg> {
    menus: Rc<Menus<Msg>>,
    label: String,
    hover: Option<usize>,
}

impl<Msg: 'static> Widget<Msg> for MenuBarWidget<Msg> {
    fn paint(&self, env: &Env, rect: Rect, state: WidgetState, out: &mut DisplayList) {
        let p = &env.theme.palette;
        self.menus.layout_titles(env, rect);
        let open = self.menus.state().open.get().map(|o| o.0);
        let underline = env.modifiers().alt || self.menus.state().keyboard.get();
        let titles = self.menus.titles.borrow();
        for (i, ((l, _), r)) in self.menus.menus.iter().zip(titles.iter()).enumerate() {
            let color = if state.disabled() {
                p.text_disabled
            } else if open == Some(i) {
                out.push(DrawCmd::fill(*r, p.selection));
                p.on_selection
            } else {
                if self.hover == Some(i) {
                    out.push(DrawCmd::fill(*r, p.control_hover));
                }
                p.text
            };
            // The title rects are already mirrored: lay each label out inside its own rect.
            draw_label(env, l, Rect::new(r.x + pad(env), r.y, 0.0, r.h), *r, underline, color, out);
        }
    }

    fn pointer_move(&mut self, _env: &Env, _rect: Rect, pos: Point) -> bool {
        let h = self.menus.title_at(pos);
        std::mem::replace(&mut self.hover, h) != h
    }

    fn press(&mut self, env: &Env, rect: Rect, pos: Point, _clicks: u32, _sink: &MsgSink<Msg>) {
        self.menus.layout_titles(env, rect);
        if let Some(i) = self.menus.title_at(pos) {
            self.menus.open_title(env, i, false);
        }
    }

    fn shortcut(&mut self, env: &Env, rect: Rect, code: &str, mods: Modifiers, sink: &MsgSink<Msg>) -> bool {
        for (_, items) in &self.menus.menus {
            for it in items {
                if it.live() && it.shortcut.as_ref().is_some_and(|s| s.matches(code, mods)) {
                    if let Some(on) = &it.action {
                        on.emit(sink, ());
                    }
                    return true;
                }
            }
        }
        let bare = mods == Modifiers::default();
        let menu = if mods.alt && !mods.ctrl && !mods.logo {
            self.menus.menus.iter().position(|(l, _)| l.is(code))
        } else if bare && (code == "Alt" || code == "F10") && !self.menus.menus.is_empty() {
            Some(0)
        } else {
            None
        };
        let Some(i) = menu else { return false };
        self.menus.layout_titles(env, rect);
        self.menus.open_title(env, i, true);
        true
    }

    fn a11y(&self) -> Option<A11y> {
        let titles: Vec<&str> = self.menus.menus.iter().map(|(l, _)| l.text.as_str()).collect();
        Some(A11y::new(Role::MenuBar, self.label.clone()).value(titles.join(", ")))
    }

    fn save_state(&self) -> Option<Box<dyn Any>> {
        Some(Box::new(self.menus.state()))
    }

    fn load_state(&mut self, state: Box<dyn Any>) {
        if let Ok(s) = state.downcast::<Rc<OpenState>>() {
            *self.menus.state.borrow_mut() = *s;
        }
    }
}

/// A region with a context menu: a right click, Shift+F10 or the Menu key anywhere in its
/// children opens `items` there. A child may react first (a [`crate::Table`] selects the row
/// under the pointer). Item shortcuts are shown but not triggered by the region; give them to
/// the [`MenuBar`] as well.
pub struct ContextMenu;

impl ContextMenu {
    /// The region as a view: a container with `style` and `children`.
    ///
    /// ```no_run
    /// # use hey_widgets::{ContextMenu, MenuItem, View};
    /// # use hey_layout::Style;
    /// # #[derive(Clone)] enum Msg { Rename, Delete }
    /// let view: View<Msg> = ContextMenu::view(
    ///     "files-menu",
    ///     Style::column().grow(1.0),
    ///     vec![MenuItem::new("&Rename", Msg::Rename), MenuItem::new("&Delete", Msg::Delete).shortcut("Delete")],
    ///     vec![],
    /// );
    /// ```
    pub fn view<Msg: 'static>(key: impl Into<Key>, style: Style, items: Vec<MenuItem<Msg>>, children: Vec<View<Msg>>) -> View<Msg> {
        let mut h = DefaultHasher::new();
        for it in &items {
            it.props(&mut h);
        }
        View::widget(
            key,
            style,
            h.finish(),
            move |ui| {
                let menus = Rc::new(Menus {
                    menus: vec![(Label::default(), items)],
                    bar: false,
                    state: RefCell::new(Rc::default()),
                    titles: RefCell::new(Vec::new()),
                    bar_rect: Cell::new(Rect::new(0.0, 0.0, 0.0, 0.0)),
                    sizes: RefCell::new(Vec::new()),
                    rtl: Cell::new(false),
                    overlays: ui.overlays(),
                });
                ContextMenuWidget { menus }
            },
            children,
        )
    }
}

struct ContextMenuWidget<Msg> {
    menus: Rc<Menus<Msg>>,
}

impl<Msg: 'static> Widget<Msg> for ContextMenuWidget<Msg> {
    fn paint(&self, _env: &Env, _rect: Rect, _state: WidgetState, _out: &mut DisplayList) {}

    fn context_menu(&mut self, env: &Env, _rect: Rect, pos: Point, _sink: &MsgSink<Msg>) -> bool {
        if self.menus.menus[0].1.is_empty() {
            return false;
        }
        self.menus.open(env, 0, pos, false);
        true
    }
}
