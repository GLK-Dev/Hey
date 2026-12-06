// Copyright (c) Vitaly Golik (mjojo)

use crate::a11y::{A11y, Role};
use crate::clipboard::SharedClipboard;
use crate::ui::{Env, Ui, Widget};
use crate::widgets::text_style;
use hey_core::{Callback, Modifiers, MsgSink, NodeId, Point, Rect, Size};
use hey_draw::{Border, DisplayList, DrawCmd};
use hey_layout::Style;
use hey_style::WidgetState;
use hey_text::{layout, Layout, TextEditState};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// One paragraph (the text between line feeds) laid out on its own; glyph bytes are relative to the paragraph.
struct Para {
    /// Byte offset of the paragraph in the text.
    start: usize,
    len: usize,
    /// Index of its first line among all lines of the text.
    first_line: usize,
    l: Rc<Layout>,
}

impl Para {
    /// Start of a line in the paragraph (relative byte): its first glyph, or the paragraph start when empty.
    fn line_start(&self, i: usize) -> usize {
        self.l.lines[i].glyphs.first().map_or(0, |g| g.byte)
    }
}

/// Laid-out paragraphs kept between calls. After an edit only the paragraphs that changed are laid out
/// again: the unchanged ones before and after the edit are found by comparing text.
#[derive(Default)]
struct ParaCache {
    /// Wrap width and font size the layouts were made for.
    key: (u32, u32),
    paras: Vec<(String, Rc<Layout>)>,
}

/// The text laid out paragraph by paragraph. Lines are numbered across the whole text.
struct Geo {
    paras: Vec<Para>,
    n_lines: usize,
    lh: f32,
}

impl Geo {
    fn new(env: &Env, text: &str, inner_w: f32, cache: &RefCell<ParaCache>) -> Geo {
        let mut c = cache.borrow_mut();
        let key = (inner_w.to_bits(), env.font_px.to_bits());
        if c.key != key {
            c.paras.clear();
            c.key = key;
        }
        let slices: Vec<&str> = text.split('\n').collect();
        let pre = slices.iter().zip(&c.paras).take_while(|(a, (b, _))| *a == b).count();
        let suf = slices[pre..].iter().rev().zip(c.paras[pre..].iter().rev()).take_while(|(a, (b, _))| *a == b).count();
        let style = text_style(env, Some(inner_w), true);
        let middle: Vec<(String, Rc<Layout>)> =
            slices[pre..slices.len() - suf].iter().map(|s| (s.to_string(), Rc::new(layout(&env.fonts, s, &style)))).collect();
        let end = c.paras.len() - suf;
        c.paras.splice(pre..end, middle);

        let (mut start, mut first_line) = (0, 0);
        let paras: Vec<Para> = c
            .paras
            .iter()
            .map(|(s, l)| {
                let p = Para { start, len: s.len(), first_line, l: l.clone() };
                start += s.len() + 1;
                first_line += l.lines.len();
                p
            })
            .collect();
        let lh = paras.first().map_or(0.0, |p| p.l.height / p.l.lines.len().max(1) as f32);
        Geo { paras, n_lines: first_line, lh }
    }

    fn height(&self) -> f32 {
        self.n_lines as f32 * self.lh
    }

    /// The paragraph holding `line` and the line's index inside it.
    fn at_line(&self, line: usize) -> (&Para, usize) {
        let p = &self.paras[self.paras.partition_point(|p| p.first_line <= line).saturating_sub(1)];
        (p, (line - p.first_line).min(p.l.lines.len() - 1))
    }

    /// The paragraphs that have a line in `first..last`.
    fn visible(&self, first: usize, last: usize) -> impl Iterator<Item = &Para> {
        let i = self.paras.partition_point(|p| p.first_line + p.l.lines.len() <= first);
        self.paras[i..].iter().take_while(move |p| p.first_line < last)
    }

    fn line_of(&self, byte: usize) -> usize {
        let p = &self.paras[self.paras.partition_point(|p| p.start <= byte).saturating_sub(1)];
        let rel = byte.saturating_sub(p.start);
        p.first_line + p.l.lines.partition_point(|ln| ln.glyphs.first().map_or(0, |g| g.byte) <= rel).saturating_sub(1)
    }

    /// Start of the line in the text.
    fn line_start(&self, line: usize) -> usize {
        let (p, i) = self.at_line(line);
        p.start + p.line_start(i)
    }

    /// End of the line in the text (start of the next one or end of the text).
    fn line_end(&self, i: usize, len: usize) -> usize {
        if i + 1 < self.n_lines {
            self.line_start(i + 1)
        } else {
            len
        }
    }

    fn line_width(&self, line: usize) -> f32 {
        let (p, i) = self.at_line(line);
        p.l.lines[i].width
    }

    fn x_of(&self, line: usize, byte: usize) -> f32 {
        let (p, i) = self.at_line(line);
        p.l.caret_x(i, byte.saturating_sub(p.start)).unwrap_or(p.l.lines[i].width)
    }

    fn byte_at(&self, text: &str, line: usize, x: f32) -> usize {
        let (p, i) = self.at_line(line);
        p.start + p.l.byte_at_x(&text[p.start..p.start + p.len], i, x).unwrap_or_else(|| p.line_start(i))
    }

    fn line_at_y(&self, y: f32) -> usize {
        ((y / self.lh).floor().max(0.0) as usize).min(self.n_lines - 1)
    }
}

/// Multiline input field: wrapping by width, Enter, Up/Down/PageUp/PageDown,
/// vertical scrolling (wheel and auto-follow of the caret), mouse selection.
pub struct TextArea<Msg> {
    env: Rc<Env>,
    edit: TextEditState,
    clipboard: SharedClipboard,
    on_change: Callback<Msg, String>,
    scroll: Cell<f32>,
    follow: Cell<bool>,
    /// IME composition shown at the caret (not part of the text until committed).
    preedit: String,
    /// Caret rectangle at the last paint (for the IME candidate window).
    caret_rect: Cell<Option<Rect>>,
    /// Rectangle size at the last paint (for keys without `rect`).
    size: Cell<(f32, f32)>,
    /// Paragraph layouts reused between frames and keystrokes.
    cache: RefCell<ParaCache>,
}

impl<Msg: 'static> TextArea<Msg> {
    /// `rows` is the height in rows.
    pub fn add(ui: &mut Ui<Msg>, parent: NodeId, text: &str, width: f32, rows: usize, on_change: Callback<Msg, String>) -> NodeId {
        let env = ui.env.clone();
        let e2 = env.clone();
        let measure_fn = move |_w: Option<f32>| {
            let lh = layout(&e2.fonts, "Ag", &text_style(&e2, None, false)).height;
            Size::new(width, (lh * rows as f32).ceil() + 2.0 * Self::vpad(&e2))
        };
        let h = measure_fn(None).h;
        let w = TextArea {
            env,
            edit: TextEditState::new(text),
            clipboard: SharedClipboard,
            on_change,
            scroll: Cell::new(0.0),
            follow: Cell::new(true),
            preedit: String::new(),
            caret_rect: Cell::new(None),
            size: Cell::new((width, h)),
            cache: RefCell::default(),
        };
        ui.add_widget(parent, Style::leaf(), w, measure_fn)
    }

    fn pad(env: &Env) -> f32 {
        env.theme.space(10.0)
    }
    fn vpad(env: &Env) -> f32 {
        env.theme.space(7.0)
    }

    fn geo(&self) -> Geo {
        let (w, _) = self.size.get();
        Geo::new(&self.env, self.edit.text(), (w - 2.0 * Self::pad(&self.env)).max(1.0), &self.cache)
    }

    fn changed(&self, before: &str, sink: &MsgSink<Msg>) {
        self.follow.set(true);
        if self.edit.text() != before {
            self.on_change.emit(sink, self.edit.text().to_string());
        }
    }

    fn byte_at_point(&self, rect: Rect, pos: Point) -> usize {
        self.size.set((rect.w, rect.h));
        let g = self.geo();
        let line = g.line_at_y(pos.y - rect.y - Self::vpad(&self.env) + self.scroll.get());
        g.byte_at(self.edit.text(), line, pos.x - rect.x - Self::pad(&self.env))
    }

    fn move_lines(&mut self, n: isize, extend: bool) {
        let g = self.geo();
        let c = self.edit.caret();
        let line = g.line_of(c);
        let x = g.x_of(line, c);
        let target = line as isize + n;
        let last = g.n_lines as isize - 1;
        let to = if target < 0 {
            0
        } else if target > last {
            self.edit.text().len()
        } else {
            g.byte_at(self.edit.text(), target as usize, x)
        };
        self.edit.set_caret(to, extend);
    }
}

impl<Msg: 'static> Widget<Msg> for TextArea<Msg> {
    fn a11y(&self) -> Option<A11y> {
        Some(A11y::new(Role::MultilineTextInput, "").value(self.edit.text()))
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
        self.size.set((rect.w, rect.h));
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
        let (pad, vpad) = (Self::pad(env), Self::vpad(env));
        let (inner_w, inner_h) = ((rect.w - 2.0 * pad).max(1.0), (rect.h - 2.0 * vpad).max(1.0));
        let pre_at = self.edit.caret();
        let shown;
        let text = if self.preedit.is_empty() {
            self.edit.text()
        } else {
            let t = self.edit.text();
            shown = format!("{}{}{}", &t[..pre_at], self.preedit, &t[pre_at..]);
            &shown
        };
        let g = Geo::new(env, text, inner_w, &self.cache);
        let c = pre_at + self.preedit.len();
        let cl = g.line_of(c);
        let mut sc = self.scroll.get();
        if self.follow.replace(false) {
            let (top, bottom) = (cl as f32 * g.lh, (cl + 1) as f32 * g.lh);
            if bottom - sc > inner_h {
                sc = bottom - inner_h;
            } else if top < sc {
                sc = top;
            }
        }
        sc = sc.clamp(0.0, (g.height() - inner_h).max(0.0));
        self.scroll.set(sc);

        out.push(DrawCmd::ClipPush(Rect::new(rect.x + 1.0, rect.y + vpad - 1.0, rect.w - 2.0, inner_h + 2.0)));
        let origin = Point::new(rect.x + pad, rect.y + vpad - sc);
        if self.edit.has_selection() && state.focused() && self.preedit.is_empty() {
            let sel = self.edit.selection();
            // Only the lines on screen.
            let (first, last) = (((sc / g.lh).floor() as usize).min(g.n_lines), (((sc + inner_h) / g.lh).ceil() as usize).min(g.n_lines));
            for i in first..last {
                let (start, end) = (g.line_start(i), g.line_end(i, text.len()));
                if sel.start >= end.max(start + 1) || sel.end <= start {
                    continue;
                }
                let x0 = g.x_of(i, sel.start.max(start));
                let x1 = if sel.end >= end && i + 1 < g.n_lines { g.line_width(i) + env.font_px * 0.3 } else { g.x_of(i, sel.end) };
                if x1 > x0 {
                    out.push(DrawCmd::fill(Rect::new(origin.x + x0, origin.y + i as f32 * g.lh, x1 - x0, g.lh), p.selection));
                }
            }
        }
        let color = if state.disabled() { p.text_disabled } else { p.text };
        let (first, last) = (((sc / g.lh).floor() as usize).min(g.n_lines), (((sc + inner_h) / g.lh).ceil() as usize).min(g.n_lines));
        for p in g.visible(first, last) {
            for run in p.l.to_runs(Point::new(origin.x, origin.y + p.first_line as f32 * g.lh), color) {
                out.push(DrawCmd::Text(run));
            }
        }
        if !self.preedit.is_empty() && g.line_of(pre_at) == cl {
            let y = origin.y + (cl + 1) as f32 * g.lh - 1.5;
            out.push(DrawCmd::Line {
                a: Point::new(origin.x + g.x_of(cl, pre_at), y),
                b: Point::new(origin.x + g.x_of(cl, c), y),
                width: 1.0,
                color,
            });
        }
        if state.focused() {
            let x = (origin.x + g.x_of(cl, c)).floor() + 0.5;
            let y = origin.y + cl as f32 * g.lh;
            self.caret_rect.set(Some(Rect::new(x, y, 1.0, g.lh)));
            out.push(DrawCmd::Line { a: Point::new(x, y), b: Point::new(x, y + g.lh), width: 1.0, color: p.text });
        }
        out.push(DrawCmd::ClipPop);
    }
    fn focusable(&self) -> bool {
        true
    }
    fn click(&mut self, _env: &Env, _rect: Rect, _pos: Point, _sink: &MsgSink<Msg>) {}
    fn press(&mut self, _env: &Env, rect: Rect, pos: Point, clicks: u32, _sink: &MsgSink<Msg>) {
        let b = self.byte_at_point(rect, pos);
        match clicks {
            1 => self.edit.set_caret(b, false),
            2 => self.edit.select_word_at(b),
            _ => {
                let g = self.geo();
                let line = g.line_of(b);
                let end = g.line_end(line, self.edit.text().len());
                self.edit.set_caret(g.line_start(line), false);
                self.edit.set_caret(end, true);
            }
        }
        self.follow.set(true);
    }
    fn drag(&mut self, _env: &Env, rect: Rect, pos: Point, _sink: &MsgSink<Msg>) {
        let b = self.byte_at_point(rect, pos);
        self.edit.set_caret(b, true);
        self.follow.set(true);
    }
    fn wheel(&mut self, env: &Env, rect: Rect, _dx: f32, dy: f32) -> bool {
        self.size.set((rect.w, rect.h));
        let inner_h = rect.h - 2.0 * Self::vpad(env);
        let max = (self.geo().height() - inner_h).max(0.0);
        let old = self.scroll.get();
        self.scroll.set((old - dy).clamp(0.0, max));
        true
    }
    fn key(&mut self, code: &str, mods: Modifiers, sink: &MsgSink<Msg>) -> bool {
        let before = self.edit.text().to_string();
        let sh = mods.shift;
        // Edit shortcuts use the command key (Cmd on macOS); word-wise motion uses Ctrl (Option on macOS).
        let ctrl = if matches!(code, "a" | "c" | "x" | "v" | "z" | "y") { mods.command() } else { mods.word() };
        let page = ((self.size.get().1 - 2.0 * Self::vpad(&self.env)) / self.geo().lh).floor().max(2.0) as isize - 1;
        match (code, ctrl) {
            ("ArrowUp", _) => self.move_lines(-1, sh),
            ("ArrowDown", _) => self.move_lines(1, sh),
            ("PageUp", _) => self.move_lines(-page, sh),
            ("PageDown", _) => self.move_lines(page, sh),
            ("Home", false) | ("End", false) => {
                let g = self.geo();
                let line = g.line_of(self.edit.caret());
                let to = if code == "Home" { g.line_start(line) } else { g.byte_at(self.edit.text(), line, f32::MAX) };
                self.edit.set_caret(to, sh);
            }
            ("Home", true) => self.edit.home(sh),
            ("End", true) => self.edit.end(sh),
            ("ArrowLeft", false) => self.edit.move_left(sh),
            ("ArrowLeft", true) => self.edit.move_word_left(sh),
            ("ArrowRight", false) => self.edit.move_right(sh),
            ("ArrowRight", true) => self.edit.move_word_right(sh),
            ("Enter", _) => self.edit.insert("\n"),
            ("Backspace", false) => self.edit.backspace(),
            ("Backspace", true) => self.edit.delete_word_left(),
            ("Delete", false) => self.edit.delete(),
            ("Delete", true) => self.edit.delete_word_right(),
            ("Escape", _) if self.edit.has_selection() => self.edit.set_caret(self.edit.caret(), false),
            ("a", true) => self.edit.select_all(),
            ("c", true) => self.edit.copy(&mut self.clipboard),
            ("x", true) => self.edit.cut(&mut self.clipboard),
            ("v", true) => self.edit.paste(&mut self.clipboard),
            ("z", true) => {
                if sh {
                    self.edit.redo();
                } else {
                    self.edit.undo();
                }
            }
            ("y", true) => {
                self.edit.redo();
            }
            _ => return false,
        }
        self.changed(&before, sink);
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
    fn text(&mut self, text: &str, sink: &MsgSink<Msg>) -> bool {
        self.preedit.clear();
        let before = self.edit.text().to_string();
        self.edit.insert(text);
        self.changed(&before, sink);
        true
    }
}
