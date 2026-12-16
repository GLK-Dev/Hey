// Copyright (c) Vitaly Golik (mjojo)

//! `OmniBar`: a parameterized command bar. Commands declare typed argument slots that are filled
//! in place (as chips in the field) with a live preview line, Raycast/Linear style.

use crate::a11y::{A11y, Role};
use crate::menu::Shortcut;
use crate::overlay::{panel, push_text, row_height, text_width};
use crate::palette::fuzzy_score;
use crate::ui::{Env, OverlayKind, Overlays, Ui, Widget};
use crate::view::View;
use hey_core::{Key, Modifiers, MsgSink, NodeId, Point, Rect, Size};
use hey_draw::{Border, DisplayList, DrawCmd};
use hey_layout::Style;
use hey_style::WidgetState;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

/// Most list rows (commands or choices) shown at once.
const MAX_ROWS: usize = 8;

/// What an [`OmniArg`] slot accepts.
#[derive(Clone, Debug, PartialEq, Hash)]
pub enum OmniArgKind {
    /// Any non-empty text.
    Text,
    /// A number (parsed as `f64`; digits, sign, decimal point).
    Number,
    /// One of the options, picked from a fuzzy-filtered list.
    Choice(Vec<String>),
}

/// One named argument slot of an [`OmniCommand`].
#[derive(Clone, Debug, PartialEq, Hash)]
pub struct OmniArg {
    /// Name, shown on the chip and used with [`OmniArgs::get`].
    pub name: String,
    /// Accepted values.
    pub kind: OmniArgKind,
    /// Hint shown in the empty slot (the name by default).
    pub placeholder: String,
    /// Whether the slot may be left empty.
    pub optional: bool,
}

impl OmniArg {
    fn new(name: impl Into<String>, kind: OmniArgKind) -> Self {
        let name = name.into();
        OmniArg { placeholder: name.clone(), name, kind, optional: false }
    }

    /// A free-text slot.
    pub fn text(name: impl Into<String>) -> Self {
        Self::new(name, OmniArgKind::Text)
    }

    /// A numeric slot.
    pub fn number(name: impl Into<String>) -> Self {
        Self::new(name, OmniArgKind::Number)
    }

    /// A slot taking one of `options`.
    pub fn choice(name: impl Into<String>, options: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self::new(name, OmniArgKind::Choice(options.into_iter().map(Into::into).collect()))
    }

    /// Replaces the hint shown while the slot is empty.
    pub fn placeholder(mut self, text: impl Into<String>) -> Self {
        self.placeholder = text.into();
        self
    }

    /// Lets the slot be committed empty ([`OmniArgs::get`] then returns `None`).
    pub fn optional(mut self) -> Self {
        self.optional = true;
        self
    }

    /// Whether `value` is a complete, valid value for this slot.
    fn accepts(&self, value: &str) -> bool {
        if self.optional && value.trim().is_empty() {
            return true;
        }
        match &self.kind {
            OmniArgKind::Text => !value.trim().is_empty(),
            OmniArgKind::Number => value.trim().parse::<f64>().is_ok_and(f64::is_finite),
            OmniArgKind::Choice(opts) => opts.iter().any(|o| o == value),
        }
    }
}

/// Argument values of an [`OmniCommand`], by slot name. While the bar is open (for previews) the
/// slot being typed holds its partial text; slots not reached yet are absent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OmniArgs {
    values: Vec<(String, String)>,
}

impl OmniArgs {
    /// The value of slot `name`, if it has a non-empty one.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.values.iter().find(|(n, v)| n == name && !v.is_empty()).map(|(_, v)| v.as_str())
    }

    /// Slot `name` parsed as a number.
    pub fn number(&self, name: &str) -> Option<f64> {
        self.get(name)?.trim().parse().ok()
    }

    /// `(name, value)` pairs in slot order.
    pub fn values(&self) -> &[(String, String)] {
        &self.values
    }
}

type RunFn<Msg> = Rc<dyn Fn(&OmniArgs) -> Msg>;
type PreviewFn = Rc<dyn Fn(&OmniArgs) -> String>;

/// A command of an [`OmniBar`]: label, argument slots, the message it sends and a live preview.
pub struct OmniCommand<Msg> {
    label: String,
    args: Vec<OmniArg>,
    run: RunFn<Msg>,
    preview: Option<PreviewFn>,
}

impl<Msg> Clone for OmniCommand<Msg> {
    fn clone(&self) -> Self {
        OmniCommand { label: self.label.clone(), args: self.args.clone(), run: self.run.clone(), preview: self.preview.clone() }
    }
}

impl<Msg: 'static> OmniCommand<Msg> {
    /// A command sending `run(args)` once every slot holds a valid value.
    pub fn new(label: impl Into<String>, run: impl Fn(&OmniArgs) -> Msg + 'static) -> Self {
        OmniCommand { label: label.into(), args: Vec::new(), run: Rc::new(run), preview: None }
    }

    /// Adds an argument slot (filled in declaration order).
    pub fn arg(mut self, arg: OmniArg) -> Self {
        self.args.push(arg);
        self
    }

    /// Live preview line, recomputed on every keystroke from the values typed so far.
    pub fn preview(mut self, f: impl Fn(&OmniArgs) -> String + 'static) -> Self {
        self.preview = Some(Rc::new(f));
        self
    }

    /// The label.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// The argument slots.
    pub fn args(&self) -> &[OmniArg] {
        &self.args
    }
}

/// A parameterized command bar in a popup at the top of the window (Ctrl+P by default).
///
/// Type to fuzzy-filter commands. Enter runs a command without arguments; on a command with
/// argument slots, Enter or Tab turns it into a chip and the field fills its slots one by one
/// (numbers are validated, choices are picked from a filtered list). A preview line under the
/// field follows every keystroke. Enter on the last valid slot sends the message; Backspace in an
/// empty slot steps back; Escape closes.
///
/// ```no_run
/// # use hey_widgets::{OmniArg, OmniBar, OmniCommand, View};
/// # enum Msg { GoTo(usize), Theme(String) }
/// let bar: View<Msg> = OmniBar::new(vec![
///     OmniCommand::new("Go to line", |a| Msg::GoTo(a.number("line").unwrap_or(1.0) as usize))
///         .arg(OmniArg::number("line"))
///         .preview(|a| format!("Jump to line {}", a.get("line").unwrap_or("…"))),
///     OmniCommand::new("Set theme", |a| Msg::Theme(a.get("theme").unwrap_or_default().into()))
///         .arg(OmniArg::choice("theme", ["Dark", "Light"])),
/// ])
/// .view("omnibar");
/// ```
pub struct OmniBar<Msg> {
    cmds: Vec<OmniCommand<Msg>>,
    keys: Vec<Shortcut>,
    placeholder: String,
}

impl<Msg: 'static> OmniBar<Msg> {
    /// A bar over `commands`.
    pub fn new(commands: Vec<OmniCommand<Msg>>) -> Self {
        OmniBar { cmds: commands, keys: Shortcut::parse("Ctrl+P").into_iter().collect(), placeholder: "Search commands".into() }
    }

    /// Replaces the key that opens the bar (Ctrl+P by default).
    pub fn shortcut(mut self, keys: &str) -> Self {
        self.keys = Shortcut::parse(keys).into_iter().collect();
        self
    }

    /// Hint shown in the empty search field.
    pub fn placeholder(mut self, text: impl Into<String>) -> Self {
        self.placeholder = text.into();
        self
    }

    fn props(&self) -> u64 {
        let mut h = DefaultHasher::new();
        for c in &self.cmds {
            (&c.label, &c.args, c.preview.is_some()).hash(&mut h);
        }
        (&self.keys, &self.placeholder).hash(&mut h);
        h.finish()
    }

    /// Adds the bar under `parent` (it takes no room in the layout).
    pub fn add(self, ui: &mut Ui<Msg>, parent: NodeId) -> NodeId {
        let w = Opener { cmds: Rc::new(self.cmds), keys: self.keys, placeholder: Rc::from(self.placeholder), overlays: ui.overlays() };
        ui.add_widget(parent, Style::leaf(), w, |_| Size::new(0.0, 0.0))
    }

    /// The bar as a view. Callbacks are taken from the first build; it is rebuilt when labels,
    /// slots or keys change.
    pub fn view(self, key: impl Into<Key>) -> View<Msg> {
        View::leaf(key, self.props(), move |ui, parent| self.add(ui, parent))
    }
}

struct Opener<Msg> {
    cmds: Rc<Vec<OmniCommand<Msg>>>,
    keys: Vec<Shortcut>,
    placeholder: Rc<str>,
    overlays: Overlays<Msg>,
}

impl<Msg: 'static> Widget<Msg> for Opener<Msg> {
    fn paint(&self, _env: &Env, _rect: Rect, _state: WidgetState, _out: &mut DisplayList) {}

    fn shortcut(&mut self, env: &Env, _rect: Rect, code: &str, mods: Modifiers, _sink: &MsgSink<Msg>) -> bool {
        if !self.keys.iter().any(|k| k.matches(code, mods)) {
            return false;
        }
        let t = &env.theme;
        let vp = self.overlays.viewport();
        let margin = t.space(16.0);
        let w = t.space(600.0).min(vp.w - 2.0 * margin).max(t.space(220.0));
        let h = field_h(env) + 2.0 * t.space(8.0) + (MAX_ROWS + 1) as f32 * row_height(env) + 2.0;
        let rect = Rect::new(((vp.w - w) / 2.0).max(0.0), t.space(48.0).min((vp.h - h).max(0.0)), w, h);
        let mut bar = Bar {
            cmds: self.cmds.clone(),
            placeholder: self.placeholder.clone(),
            stage: Stage::Search,
            search: String::new(),
            query: String::new(),
            results: Vec::new(),
            hot: 0,
            overlays: self.overlays.clone(),
        };
        bar.filter();
        self.overlays.open(rect, bar, OverlayKind::Popup);
        true
    }
}

fn field_h(env: &Env) -> f32 {
    row_height(env) + 2.0 * env.theme.space(4.0)
}

enum Stage {
    /// Filtering commands by `query`.
    Search,
    /// Filling slot `slot` of command `cmd`; `values` holds the committed earlier slots.
    Args { cmd: usize, slot: usize, values: Vec<String> },
}

struct Bar<Msg> {
    cmds: Rc<Vec<OmniCommand<Msg>>>,
    placeholder: Rc<str>,
    stage: Stage,
    /// The search query, kept while slots are filled so Backspace can return to it.
    search: String,
    /// Text in the field: the search query or the current slot's input.
    query: String,
    /// Search: indices into `cmds`; choice slot: indices into its options. Best first.
    results: Vec<usize>,
    hot: usize,
    overlays: Overlays<Msg>,
}

impl<Msg: 'static> Bar<Msg> {
    fn current_arg(&self) -> Option<&OmniArg> {
        match &self.stage {
            Stage::Search => None,
            Stage::Args { cmd, slot, .. } => self.cmds[*cmd].args.get(*slot),
        }
    }

    fn filter(&mut self) {
        let candidates: Vec<&str> = match (&self.stage, self.current_arg().map(|a| &a.kind)) {
            (Stage::Search, _) => self.cmds.iter().map(|c| c.label.as_str()).collect(),
            (_, Some(OmniArgKind::Choice(opts))) => opts.iter().map(String::as_str).collect(),
            _ => Vec::new(),
        };
        let mut scored: Vec<(i32, usize)> =
            candidates.iter().enumerate().filter_map(|(i, c)| fuzzy_score(&self.query, c).map(|s| (s, i))).collect();
        if !self.query.trim().is_empty() {
            scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        }
        self.results = scored.into_iter().take(MAX_ROWS).map(|(_, i)| i).collect();
        self.hot = 0;
    }

    /// Committed values plus the partial input of the current slot (what previews see).
    fn args(&self, cmd: usize, values: &[String], partial: Option<&str>) -> OmniArgs {
        let slots = &self.cmds[cmd].args;
        let mut out: Vec<(String, String)> = values.iter().zip(slots).map(|(v, a)| (a.name.clone(), v.clone())).collect();
        if let (Some(p), Some(a)) = (partial, slots.get(values.len())) {
            out.push((a.name.clone(), p.to_string()));
        }
        OmniArgs { values: out }
    }

    /// The command whose preview is shown: the one being filled, or the highlighted search result.
    fn preview(&self) -> Option<String> {
        match &self.stage {
            Stage::Search => {
                let &i = self.results.get(self.hot)?;
                self.cmds[i].preview.as_ref().map(|f| f(&OmniArgs::default()))
            }
            Stage::Args { cmd, values, .. } => {
                let partial = self.slot_value().unwrap_or_else(|| self.query.clone());
                self.cmds[*cmd].preview.as_ref().map(|f| f(&self.args(*cmd, values, Some(&partial))))
            }
        }
    }

    /// The value the current slot would commit: the highlighted option of a choice, else the input.
    fn slot_value(&self) -> Option<String> {
        match &self.current_arg()?.kind {
            OmniArgKind::Choice(opts) => match self.results.get(self.hot) {
                Some(&i) => Some(opts[i].clone()),
                None => self.current_arg()?.optional.then(String::new),
            },
            _ => Some(self.query.trim().to_string()),
        }
    }

    fn enter_args(&mut self, cmd: usize) {
        self.search = std::mem::take(&mut self.query);
        self.stage = Stage::Args { cmd, slot: 0, values: Vec::new() };
        self.filter();
    }

    /// Commits the current slot; `run` sends the message when it was the last one.
    /// `false` if the value is not valid.
    fn commit(&mut self, run: bool, sink: &MsgSink<Msg>) -> bool {
        let Some(value) = self.slot_value() else { return false };
        let Some(arg) = self.current_arg() else { return false };
        if !arg.accepts(&value) {
            return false;
        }
        let Stage::Args { cmd, slot, values } = &mut self.stage else { return false };
        let cmd = *cmd;
        values.truncate(*slot);
        values.push(value);
        *slot += 1;
        if *slot < self.cmds[cmd].args.len() {
            self.query.clear();
            self.filter();
            return true;
        }
        if !run {
            // Tab on the last slot keeps it editable.
            *slot -= 1;
            values.pop();
            return true;
        }
        let values = values.clone();
        let args = self.args(cmd, &values, None);
        let msg = (self.cmds[cmd].run)(&args);
        self.overlays.close_top();
        sink.send(msg);
        true
    }

    /// Backspace in an empty slot: reopen the previous slot, or go back to the search.
    fn step_back(&mut self) {
        let Stage::Args { slot, values, .. } = &mut self.stage else { return };
        if *slot == 0 {
            self.query = std::mem::take(&mut self.search);
            self.stage = Stage::Search;
        } else {
            *slot -= 1;
            self.query = values.pop().unwrap_or_default();
        }
        self.filter();
    }

    fn activate(&mut self, run: bool, sink: &MsgSink<Msg>) {
        match self.stage {
            Stage::Search => {
                let Some(&i) = self.results.get(self.hot) else { return };
                if self.cmds[i].args.is_empty() {
                    if run {
                        let msg = (self.cmds[i].run)(&OmniArgs::default());
                        self.overlays.close_top();
                        sink.send(msg);
                    }
                } else {
                    self.enter_args(i);
                }
            }
            Stage::Args { .. } => {
                self.commit(run, sink);
            }
        }
    }

    fn list_top(env: &Env, rect: Rect) -> f32 {
        rect.y + 1.0 + env.theme.space(8.0) * 2.0 + field_h(env) + row_height(env)
    }

    fn row_at(&self, env: &Env, rect: Rect, pos: Point) -> Option<usize> {
        let i = ((pos.y - Self::list_top(env, rect)) / row_height(env)).floor();
        (i >= 0.0 && (i as usize) < self.results.len()).then_some(i as usize)
    }

    /// List rows: `(label, right-aligned hint)`.
    fn rows(&self) -> Vec<(String, String)> {
        match (&self.stage, self.current_arg().map(|a| &a.kind)) {
            (Stage::Search, _) => self
                .results
                .iter()
                .map(|&i| {
                    let c = &self.cmds[i];
                    (c.label.clone(), c.args.iter().map(|a| format!("‹{}›", a.name)).collect::<Vec<_>>().join(" "))
                })
                .collect(),
            (_, Some(OmniArgKind::Choice(opts))) => self.results.iter().map(|&i| (opts[i].clone(), String::new())).collect(),
            _ => Vec::new(),
        }
    }

    /// Chips before the input: the command label, then `name: value` per committed slot.
    fn chips(&self) -> Vec<String> {
        let Stage::Args { cmd, values, .. } = &self.stage else { return Vec::new() };
        let c = &self.cmds[*cmd];
        std::iter::once(c.label.clone()).chain(values.iter().zip(&c.args).map(|(v, a)| format!("{}: {v}", a.name))).collect()
    }

    fn status(&self) -> String {
        match self.current_arg() {
            None if self.results.is_empty() => "No matching commands".into(),
            None => String::new(),
            Some(a) => {
                let valid = self.slot_value().is_some_and(|v| a.accepts(&v));
                let last = matches!(&self.stage, Stage::Args { cmd, slot, .. } if slot + 1 == self.cmds[*cmd].args.len());
                match (&a.kind, valid) {
                    (OmniArgKind::Choice(_), _) if self.results.is_empty() => "No matching options".into(),
                    (OmniArgKind::Number, false) if !self.query.is_empty() => "Enter a number".into(),
                    (_, true) if last => "Enter to run".into(),
                    (_, true) => "Tab for next argument".into(),
                    _ => String::new(),
                }
            }
        }
    }
}

impl<Msg: 'static> Widget<Msg> for Bar<Msg> {
    fn paint(&self, env: &Env, rect: Rect, _state: WidgetState, out: &mut DisplayList) {
        let t = &env.theme;
        let p = &t.palette;
        panel(env, rect, out);
        let pad = t.space(8.0);
        let rh = row_height(env);
        let inset = t.space(10.0);
        let field = Rect::new(rect.x + pad, rect.y + pad, rect.w - 2.0 * pad, field_h(env));
        out.push(DrawCmd::Rect {
            rect: field,
            fill: p.document,
            border: Some(Border { width: 1.0, color: p.focus }),
            chamfer: t.chamfer_small(),
            shadow: None,
        });
        let text_y = field.y + (field.h - rh) / 2.0 + t.space(4.0);
        // Chips, then the input (or the slot / search placeholder), then the caret.
        let mut x = field.x + inset;
        for chip in self.chips() {
            let w = text_width(env, &chip) + 2.0 * t.space(6.0);
            let r = env.flip(Rect::new(x, field.y + t.space(4.0), w, field.h - 2.0 * t.space(4.0)), field);
            out.push(DrawCmd::Rect { rect: r, fill: p.selection, border: None, chamfer: t.chamfer_small(), shadow: None });
            push_text(env, &chip, Point::new(r.x + t.space(6.0), text_y), p.on_selection, out);
            x += w + t.space(4.0);
        }
        let hint = self.current_arg().map_or(&*self.placeholder, |a| a.placeholder.as_str());
        let (shown, color) = if self.query.is_empty() { (hint, p.text_muted) } else { (self.query.as_str(), p.text) };
        let tw = text_width(env, shown);
        let start = env.flip(Rect::new(x, field.y, tw, field.h), field);
        push_text(env, shown, Point::new(start.x, text_y), color, out);
        let caret_x = if self.query.is_empty() { 0.0 } else { tw };
        let caret = env.flip(Rect::new(x + caret_x, field.y + t.space(6.0), 1.5, field.h - 2.0 * t.space(6.0)), field);
        out.push(DrawCmd::fill(caret, p.text));

        // Preview line (or status hint) under the field.
        let line_y = field.bottom() + pad;
        let inner = Rect::new(rect.x + 1.0, line_y, rect.w - 2.0, rect.bottom() - 1.0 - line_y);
        let (line, line_color) = match self.preview() {
            Some(s) if !s.is_empty() => (s, p.accent),
            _ => (self.status(), p.text_muted),
        };
        if !line.is_empty() {
            let r = env.flip(Rect::new(inner.x + inset, line_y, text_width(env, &line), rh), inner);
            push_text(env, &line, Point::new(r.x, line_y + t.space(4.0)), line_color, out);
        }

        let top = Self::list_top(env, rect);
        let rows = self.rows();
        // The preview took the line under the field: the slot hint goes where the list would be.
        let status = self.status();
        if rows.is_empty() && line_color == p.accent && !status.is_empty() {
            let r = env.flip(Rect::new(inner.x + inset, top, text_width(env, &status), rh), inner);
            push_text(env, &status, Point::new(r.x, top + t.space(4.0)), p.text_muted, out);
        }
        for (row, (label, hint)) in rows.iter().enumerate() {
            let r = Rect::new(inner.x, top + row as f32 * rh, inner.w, rh);
            let hot = row == self.hot;
            if hot {
                out.push(DrawCmd::fill(r, p.selection));
            }
            let fg = if hot { p.on_selection } else { p.text };
            let lr = env.flip(Rect::new(r.x + inset, r.y, text_width(env, label), rh), inner);
            push_text(env, label, Point::new(lr.x, r.y + t.space(4.0)), fg, out);
            if !hint.is_empty() {
                let w = text_width(env, hint);
                let kr = env.flip(Rect::new(r.right() - inset - w, r.y, w, rh), inner);
                push_text(env, hint, Point::new(kr.x, r.y + t.space(4.0)), if hot { p.on_selection } else { p.text_muted }, out);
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
            self.activate(true, sink);
        }
    }

    fn key(&mut self, code: &str, mods: Modifiers, sink: &MsgSink<Msg>) -> bool {
        let n = self.results.len().max(1);
        match code {
            "ArrowDown" => self.hot = (self.hot + 1) % n,
            "ArrowUp" => self.hot = (self.hot + n - 1) % n,
            "Enter" => self.activate(true, sink),
            "Tab" if mods.shift => {
                if matches!(self.stage, Stage::Args { .. }) {
                    self.query.clear();
                    self.step_back();
                }
            }
            "Tab" => self.activate(false, sink),
            "Backspace" if self.query.is_empty() => self.step_back(),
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
        let mut clean: String = text.chars().filter(|c| !c.is_control()).collect();
        if matches!(self.current_arg().map(|a| &a.kind), Some(OmniArgKind::Number)) {
            clean.retain(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E'));
        }
        if clean.is_empty() {
            return false;
        }
        self.query.push_str(&clean);
        self.filter();
        true
    }

    fn a11y(&self) -> Option<A11y> {
        let value = match &self.stage {
            Stage::Search => {
                let picked = self.results.get(self.hot).map_or("No matching commands", |&i| self.cmds[i].label.as_str());
                format!("{}: {picked}", self.query)
            }
            Stage::Args { .. } => {
                let arg = self.current_arg().map_or("", |a| a.name.as_str());
                let mut v = format!("{}, {arg}: {}", self.chips().join(", "), self.slot_value().unwrap_or_default());
                if let Some(p) = self.preview().filter(|p| !p.is_empty()) {
                    v.push_str(&format!(", {p}"));
                }
                v
            }
        };
        Some(A11y::new(Role::Dialog, "Omnibar").value(value))
    }
}
