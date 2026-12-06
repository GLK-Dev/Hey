// Copyright (c) Vitaly Golik (mjojo)

//! Command palette: fuzzy search over the app's commands.

use crate::a11y::{A11y, Role};
use crate::menu::{MenuItem, Shortcut};
use crate::overlay::{panel, push_text, row_height, text_width};
use crate::ui::{Env, OverlayKind, Overlays, Ui, Widget};
use crate::view::View;
use hey_core::{Callback, Key, Modifiers, MsgSink, NodeId, Point, Rect, Size};
use hey_draw::{Border, DisplayList, DrawCmd};
use hey_layout::Style;
use hey_style::WidgetState;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

/// Most results shown at once.
const MAX_RESULTS: usize = 10;

/// How well `query` matches `text`: `None` unless the characters of `query` (spaces ignored)
/// appear in `text` in order, ignoring case. Higher is better: matches at word starts and runs
/// of consecutive characters score more, and so do earlier and shorter matches.
pub fn fuzzy_score(query: &str, text: &str) -> Option<i32> {
    let q: Vec<char> = query.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase).collect();
    let t: Vec<char> = text.chars().collect();
    let Some(&q0) = q.first() else {
        return Some(-(t.len() as i32 / 4));
    };
    let lower = |c: char| c.to_lowercase().next();
    // Greedy from every place the first character matches; the best run wins, so "theme"
    // finds the whole word in "Toggle theme" rather than its scattered letters.
    (0..t.len()).filter(|&i| lower(t[i]) == Some(q0)).filter_map(|start| greedy(&q, &t, start)).max().map(|s| s - t.len() as i32 / 4)
}

/// Scores matching `q` in `t` greedily from `start`, where `q[0]` matches.
fn greedy(q: &[char], t: &[char], start: usize) -> Option<i32> {
    let mut qi = 0;
    let mut score = 0i32;
    let mut prev: Option<usize> = None;
    for (i, &c) in t.iter().enumerate().skip(start) {
        if qi == q.len() {
            break;
        }
        if c.to_lowercase().next() != Some(q[qi]) {
            continue;
        }
        let mut s = 1;
        if prev.is_some_and(|p| p + 1 == i) {
            s += 10;
        }
        let word_start = i == 0 || !t[i - 1].is_alphanumeric() || (t[i - 1].is_lowercase() && c.is_uppercase());
        if word_start {
            s += 8;
        }
        score += s;
        prev = Some(i);
        qi += 1;
    }
    (qi == q.len()).then(|| score * 16 - start as i32)
}

/// A searchable list of commands in a popup at the top of the window, opened with Ctrl+Shift+P
/// or F1 from anywhere. Type to filter (fuzzy: "opfi" finds "Open file"), Up and Down to pick,
/// Enter to run, Escape to close.
///
/// The commands are [`MenuItem`]s, so the menu bar's items can be reused; separators and
/// disabled items are left out. The palette takes no room in the layout.
///
/// ```no_run
/// # use hey_widgets::{CommandPalette, MenuItem, View};
/// # #[derive(Clone)] enum Msg { Open, Theme }
/// let palette: View<Msg> = CommandPalette::new(vec![
///     MenuItem::new("Open file…", Msg::Open).shortcut("Ctrl+O"),
///     MenuItem::new("Toggle theme", Msg::Theme),
/// ])
/// .view("palette");
/// ```
pub struct CommandPalette<Msg> {
    items: Vec<MenuItem<Msg>>,
    keys: Vec<Shortcut>,
    placeholder: String,
}

impl<Msg: 'static> CommandPalette<Msg> {
    /// A palette over `items`.
    pub fn new(items: Vec<MenuItem<Msg>>) -> Self {
        let keys = ["Ctrl+Shift+P", "F1"].iter().filter_map(|k| Shortcut::parse(k)).collect();
        CommandPalette { items, keys, placeholder: "Type a command".into() }
    }

    /// Replaces the keys that open the palette (Ctrl+Shift+P and F1 by default). An unparsable
    /// string leaves the palette without keys.
    pub fn shortcut(mut self, keys: &str) -> Self {
        self.keys = Shortcut::parse(keys).into_iter().collect();
        self
    }

    /// Hint shown in the empty search field ("Type a command" by default).
    pub fn placeholder(mut self, text: impl Into<String>) -> Self {
        self.placeholder = text.into();
        self
    }

    fn props(&self) -> u64 {
        let mut h = DefaultHasher::new();
        for it in &self.items {
            it.props(&mut h);
        }
        (&self.keys, &self.placeholder).hash(&mut h);
        h.finish()
    }

    /// Adds the palette under `parent`.
    pub fn add(self, ui: &mut Ui<Msg>, parent: NodeId) -> NodeId {
        let cmds = self
            .items
            .into_iter()
            .filter(MenuItem::live)
            .filter_map(|it| Some(Cmd { label: it.label.text, keys: it.shortcut.map(|s| s.to_string()), action: it.action? }))
            .collect();
        let w = PaletteWidget { cmds: Rc::new(cmds), keys: self.keys, placeholder: Rc::from(self.placeholder), overlays: ui.overlays() };
        ui.add_widget(parent, Style::leaf(), w, |_| Size::new(0.0, 0.0))
    }

    /// The palette as a view.
    pub fn view(self, key: impl Into<Key>) -> View<Msg> {
        View::leaf(key, self.props(), move |ui, parent| self.add(ui, parent))
    }
}

struct Cmd<Msg> {
    label: String,
    keys: Option<String>,
    action: Callback<Msg, ()>,
}

struct PaletteWidget<Msg> {
    cmds: Rc<Vec<Cmd<Msg>>>,
    keys: Vec<Shortcut>,
    placeholder: Rc<str>,
    overlays: Overlays<Msg>,
}

impl<Msg: 'static> Widget<Msg> for PaletteWidget<Msg> {
    fn paint(&self, _env: &Env, _rect: Rect, _state: WidgetState, _out: &mut DisplayList) {}

    fn shortcut(&mut self, env: &Env, _rect: Rect, code: &str, mods: Modifiers, _sink: &MsgSink<Msg>) -> bool {
        if !self.keys.iter().any(|k| k.matches(code, mods)) {
            return false;
        }
        let vp = self.overlays.viewport();
        let margin = env.theme.space(16.0);
        let w = env.theme.space(560.0).min(vp.w - 2.0 * margin).max(env.theme.space(200.0));
        let rows = self.cmds.len().clamp(1, MAX_RESULTS) as f32;
        let h = field_h(env) + 2.0 * env.theme.space(8.0) + rows * row_height(env) + 2.0;
        let rect = Rect::new(((vp.w - w) / 2.0).max(0.0), env.theme.space(48.0).min((vp.h - h).max(0.0)), w, h);
        let mut p = Popup {
            cmds: self.cmds.clone(),
            placeholder: self.placeholder.clone(),
            query: String::new(),
            results: Vec::new(),
            hot: 0,
            overlays: self.overlays.clone(),
        };
        p.filter();
        self.overlays.open(rect, p, OverlayKind::Popup);
        true
    }
}

fn field_h(env: &Env) -> f32 {
    row_height(env) + 2.0 * env.theme.space(4.0)
}

struct Popup<Msg> {
    cmds: Rc<Vec<Cmd<Msg>>>,
    placeholder: Rc<str>,
    query: String,
    /// Indices into `cmds`, best first.
    results: Vec<usize>,
    hot: usize,
    overlays: Overlays<Msg>,
}

impl<Msg: 'static> Popup<Msg> {
    fn filter(&mut self) {
        let mut scored: Vec<(i32, usize)> =
            self.cmds.iter().enumerate().filter_map(|(i, c)| fuzzy_score(&self.query, &c.label).map(|s| (s, i))).collect();
        if !self.query.trim().is_empty() {
            scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        }
        self.results = scored.into_iter().take(MAX_RESULTS).map(|(_, i)| i).collect();
        self.hot = 0;
    }

    fn list_top(env: &Env, rect: Rect) -> f32 {
        rect.y + 1.0 + env.theme.space(8.0) * 2.0 + field_h(env)
    }

    fn row_at(&self, env: &Env, rect: Rect, pos: Point) -> Option<usize> {
        let i = ((pos.y - Self::list_top(env, rect)) / row_height(env)).floor();
        (i >= 0.0 && (i as usize) < self.results.len()).then_some(i as usize)
    }

    fn run(&mut self, sink: &MsgSink<Msg>) {
        if let Some(c) = self.results.get(self.hot).and_then(|&i| self.cmds.get(i)) {
            self.overlays.close_top();
            c.action.emit(sink, ());
        }
    }
}

impl<Msg: 'static> Widget<Msg> for Popup<Msg> {
    fn paint(&self, env: &Env, rect: Rect, _state: WidgetState, out: &mut DisplayList) {
        let t = &env.theme;
        let p = &t.palette;
        panel(env, rect, out);
        let pad = t.space(8.0);
        let field = Rect::new(rect.x + pad, rect.y + pad, rect.w - 2.0 * pad, field_h(env));
        out.push(DrawCmd::Rect {
            rect: field,
            fill: p.document,
            border: Some(Border { width: 1.0, color: p.focus }),
            chamfer: t.chamfer_small(),
            shadow: None,
        });
        let rh = row_height(env);
        let text_y = |row: Rect| row.y + (row.h - rh) / 2.0 + t.space(4.0);
        let inset = t.space(10.0);
        let (shown, color) = if self.query.is_empty() { (&*self.placeholder, p.text_muted) } else { (self.query.as_str(), p.text) };
        let tw = text_width(env, shown);
        let start = env.flip(Rect::new(field.x + inset, field.y, tw, field.h), field);
        push_text(env, shown, Point::new(start.x, text_y(field)), color, out);
        // Caret after the query.
        let caret_x = if self.query.is_empty() { 0.0 } else { tw };
        let caret = env.flip(Rect::new(field.x + inset + caret_x, field.y + t.space(6.0), 1.5, field.h - 2.0 * t.space(6.0)), field);
        out.push(DrawCmd::fill(caret, p.text));

        let top = Self::list_top(env, rect);
        let inner = Rect::new(rect.x + 1.0, top, rect.w - 2.0, rect.bottom() - 1.0 - top);
        if self.results.is_empty() {
            let s = "No matching commands";
            let r = env.flip(Rect::new(inner.x + inset, top, text_width(env, s), rh), inner);
            push_text(env, s, Point::new(r.x, top + t.space(4.0)), p.text_muted, out);
        }
        for (row, &i) in self.results.iter().enumerate() {
            let c = &self.cmds[i];
            let r = Rect::new(inner.x, top + row as f32 * rh, inner.w, rh);
            let hot = row == self.hot;
            if hot {
                out.push(DrawCmd::fill(r, p.selection));
            }
            let fg = if hot { p.on_selection } else { p.text };
            let lr = env.flip(Rect::new(r.x + inset, r.y, text_width(env, &c.label), rh), inner);
            push_text(env, &c.label, Point::new(lr.x, r.y + t.space(4.0)), fg, out);
            if let Some(k) = &c.keys {
                let w = text_width(env, k);
                let kr = env.flip(Rect::new(r.right() - inset - w, r.y, w, rh), inner);
                push_text(env, k, Point::new(kr.x, r.y + t.space(4.0)), if hot { p.on_selection } else { p.text_muted }, out);
            }
        }
    }

    fn focusable(&self) -> bool {
        true
    }

    fn pointer_move(&mut self, env: &Env, rect: Rect, pos: Point) -> bool {
        match self.row_at(env, rect, pos) {
            Some(i) if i != self.hot => {
                self.hot = i;
                true
            }
            _ => false,
        }
    }

    fn click(&mut self, env: &Env, rect: Rect, pos: Point, sink: &MsgSink<Msg>) {
        if let Some(i) = self.row_at(env, rect, pos) {
            self.hot = i;
            self.run(sink);
        }
    }

    fn key(&mut self, code: &str, mods: Modifiers, sink: &MsgSink<Msg>) -> bool {
        let n = self.results.len().max(1);
        match code {
            "ArrowDown" => self.hot = (self.hot + 1) % n,
            "ArrowUp" => self.hot = (self.hot + n - 1) % n,
            "Enter" => self.run(sink),
            "Backspace" if mods.ctrl => {
                self.query.clear();
                self.filter();
            }
            "Backspace" => {
                self.query.pop();
                self.filter();
            }
            // Typed as text; Space must not run the picked command.
            " " => {}
            _ => return false,
        }
        true
    }

    fn text(&mut self, text: &str, _sink: &MsgSink<Msg>) -> bool {
        let clean: String = text.chars().filter(|c| !c.is_control()).collect();
        if clean.is_empty() {
            return false;
        }
        self.query.push_str(&clean);
        self.filter();
        true
    }

    fn a11y(&self) -> Option<A11y> {
        let picked = self.results.get(self.hot).map_or("No matching commands", |&i| self.cmds[i].label.as_str());
        Some(A11y::new(Role::Dialog, "Command palette").value(format!("{}: {picked}", self.query)))
    }
}
