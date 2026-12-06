// Copyright (c) Vitaly Golik (mjojo)

//! A number field with steppers that reads and writes numbers in the user's locale.

use crate::a11y::{A11y, Role};
use crate::ui::{Env, Ui, Widget};
use crate::view::View;
use crate::widgets::{text_style, TextInput};
use hey_core::{Callback, Color, CursorIcon, Key, Modifiers, MsgSink, NodeId, Point, Rect, Size};
use hey_draw::{Border, DisplayList, DrawCmd};
use hey_i18n::{format_number, parse_number};
use hey_layout::Style;
use hey_style::WidgetState;
use hey_text::layout;
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

/// Width of the stepper buttons, in logical px.
const STEPPER: f32 = 22.0;

/// A field for a number, with up and down steppers. The number is shown and read in the
/// locale of the [`Ui`] ([`Ui::set_locale`]): `1 234,5` in Russian, `1,234.5` in English.
///
/// Typing changes only the text; the number is read when Enter is pressed or the field loses
/// focus, then clamped to the range, rounded to the decimals and reported with `on_change`.
/// Text that is not a number is put back. Escape undoes typing. Up and Down step (Shift: ten
/// steps), and so do Page Up and Page Down by ten steps. The steppers sit at the end of the
/// field, on the left in right-to-left layouts.
///
/// ```no_run
/// # use hey_widgets::{NumberInput, View};
/// # use hey_core::Callback;
/// # enum Msg { Volume(f64) }
/// let v: View<Msg> = NumberInput::new(42.0).range(0.0, 100.0).step(5.0).label("Volume").view("volume", Callback::new(Msg::Volume));
/// ```
pub struct NumberInput {
    value: f64,
    min: f64,
    max: f64,
    step: f64,
    decimals: usize,
    label: String,
    width: f32,
    style: Style,
}

impl NumberInput {
    /// A field showing `value`: no range, steps of 1, no decimals.
    pub fn new(value: f64) -> Self {
        NumberInput {
            value,
            min: f64::NEG_INFINITY,
            max: f64::INFINITY,
            step: 1.0,
            decimals: 0,
            label: String::new(),
            width: 120.0,
            style: Style::leaf(),
        }
    }

    /// Keeps the number within `min..=max`.
    pub fn range(mut self, min: f64, max: f64) -> Self {
        (self.min, self.max) = if min <= max { (min, max) } else { (max, min) };
        self
    }

    /// How much the steppers and arrow keys change the number.
    pub fn step(mut self, step: f64) -> Self {
        if step.is_finite() && step > 0.0 {
            self.step = step;
        }
        self
    }

    /// Digits after the decimal separator; numbers are rounded to them.
    pub fn decimals(mut self, decimals: usize) -> Self {
        self.decimals = decimals.min(12);
        self
    }

    /// Name for screen readers.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    /// Width in logical px (120 by default).
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// Layout style of the field.
    pub fn style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    fn props(&self) -> u64 {
        let mut h = DefaultHasher::new();
        (self.value.to_bits(), self.min.to_bits(), self.max.to_bits(), self.step.to_bits(), self.decimals).hash(&mut h);
        (&self.label, self.width.to_bits(), format!("{:?}", self.style)).hash(&mut h);
        h.finish()
    }

    /// Adds the field under `parent`; `on_change` gets each new number.
    pub fn add<Msg: 'static>(self, ui: &mut Ui<Msg>, parent: NodeId, on_change: Callback<Msg, f64>) -> NodeId {
        let env = &ui.env;
        let h = layout(&env.fonts, "Ag", &text_style(env, None, false)).height.ceil() + 2.0 * env.theme.space(7.0);
        let size = Size::new(env.theme.space(self.width), h);
        let locale = env.locale.clone();
        let mut w = NumberWidget {
            field: RefCell::new(TextInput::bare("", Callback::new(|_| ()))),
            edits: MsgSink::new(),
            value: self.value,
            min: self.min,
            max: self.max,
            step: self.step,
            decimals: self.decimals,
            label: self.label,
            on_change,
            dirty: false,
            locale: RefCell::new(locale),
            hover: None,
            in_field: false,
            rtl: Cell::new(env.rtl()),
        };
        w.value = w.fit(w.value);
        w.show();
        ui.add_widget(parent, self.style, w, move |_| size)
    }

    /// The field as a view: it is rebuilt when the number or the options change, keeping
    /// unfinished typing while the number stays the same.
    pub fn view<Msg: 'static>(self, key: impl Into<Key>, on_change: Callback<Msg, f64>) -> View<Msg> {
        View::leaf(key, self.props(), move |ui, parent| self.add(ui, parent, on_change))
    }
}

struct NumberWidget<Msg> {
    /// The text editor; in a cell so that paint can re-format it when the locale changes.
    field: RefCell<TextInput<()>>,
    /// The editor reports each change of its text here.
    edits: MsgSink<()>,
    value: f64,
    min: f64,
    max: f64,
    step: f64,
    decimals: usize,
    label: String,
    on_change: Callback<Msg, f64>,
    /// The text was typed and not read yet.
    dirty: bool,
    /// Locale of the shown text.
    locale: RefCell<String>,
    /// Stepper under the pointer: `Some(true)` for up.
    hover: Option<bool>,
    /// The last press was in the text, so drags select.
    in_field: bool,
    rtl: Cell<bool>,
}

/// What survives a rebuild.
struct Saved {
    value: f64,
    text: Option<String>,
    field: Option<Box<dyn Any>>,
}

impl<Msg: 'static> NumberWidget<Msg> {
    /// Clamps to the range and rounds to the decimals.
    fn fit(&self, v: f64) -> f64 {
        if !v.is_finite() {
            return self.value.clamp(self.min, self.max);
        }
        let p = 10f64.powi(self.decimals as i32);
        let r = (v * p).round() / p;
        let r = if r.is_finite() { r } else { v };
        r.clamp(self.min, self.max)
    }

    fn formatted(&self) -> String {
        format_number(&self.locale.borrow(), self.value, self.decimals)
    }

    /// Shows the number, dropping any typing.
    fn show(&mut self) {
        let text = self.formatted();
        *self.field.get_mut() = TextInput::bare(&text, Callback::new(|_| ()));
        self.edits.drain();
        self.dirty = false;
    }

    fn set(&mut self, v: f64, sink: &MsgSink<Msg>) {
        let v = self.fit(v);
        let changed = v != self.value;
        self.value = v;
        self.show();
        if changed {
            self.on_change.emit(sink, v);
        }
    }

    /// Reads typed text; text that is not a number is put back.
    fn commit(&mut self, sink: &MsgSink<Msg>) -> bool {
        if !self.dirty {
            return false;
        }
        let parsed = parse_number(&self.locale.borrow(), self.field.get_mut().value());
        match parsed {
            Some(v) => self.set(v, sink),
            None => self.show(),
        }
        true
    }

    fn step_by(&mut self, steps: f64, sink: &MsgSink<Msg>) {
        self.commit(sink);
        let base = if self.value.is_finite() { self.value } else { 0.0 };
        self.set(base + steps * self.step, sink);
    }

    fn after_edit(&mut self) {
        if !self.edits.drain().is_empty() {
            self.dirty = true;
        }
    }

    /// The text part and the stepper part of `rect`.
    fn parts(env: &Env, rect: Rect) -> (Rect, Rect) {
        let s = env.theme.space(STEPPER).min(rect.w / 2.0);
        let text = Rect::new(rect.x, rect.y, rect.w - s, rect.h);
        let steps = Rect::new(rect.right() - s, rect.y, s, rect.h);
        (env.flip(text, rect), env.flip(steps, rect))
    }

    /// The stepper at `pos`: `Some(true)` for up.
    fn stepper_at(env: &Env, rect: Rect, pos: Point) -> Option<bool> {
        let (_, steps) = Self::parts(env, rect);
        steps.contains(pos).then(|| pos.y < steps.y + steps.h / 2.0)
    }

    fn chevron(out: &mut DisplayList, c: Point, up: bool, size: f32, color: Color) {
        let dy = if up { size / 2.0 } else { -size / 2.0 };
        let tip = Point::new(c.x, c.y - dy);
        for side in [-1.0, 1.0] {
            out.push(DrawCmd::Line { a: Point::new(c.x + side * size, c.y + dy), b: tip, width: 1.5, color });
        }
    }
}

impl<Msg: 'static> Widget<Msg> for NumberWidget<Msg> {
    fn paint(&self, env: &Env, rect: Rect, state: WidgetState, out: &mut DisplayList) {
        self.rtl.set(env.rtl());
        if !self.dirty && *self.locale.borrow() != env.locale {
            *self.locale.borrow_mut() = env.locale.clone();
            *self.field.borrow_mut() = TextInput::bare(&self.formatted(), Callback::new(|_| ()));
        }
        let (text, steps) = Self::parts(env, rect);
        self.field.borrow().paint(env, text, state, out);
        let p = &env.theme.palette;
        out.push(DrawCmd::Rect {
            rect: steps,
            fill: if state.disabled() { p.panel } else { p.control },
            border: Some(Border { width: 1.0, color: if state.focused() { p.focus } else { p.line } }),
            chamfer: env.theme.chamfer_small(),
            shadow: None,
        });
        let half = steps.h / 2.0;
        if let Some(up) = self.hover.filter(|_| !state.disabled()) {
            let r = Rect::new(steps.x + 1.0, if up { steps.y + 1.0 } else { steps.y + half }, steps.w - 2.0, half - 1.0);
            out.push(DrawCmd::fill(r, p.control_hover));
        }
        let size = env.theme.space(3.5);
        for up in [true, false] {
            let at_end = if up { self.value >= self.max } else { self.value <= self.min };
            let color = if state.disabled() || at_end { p.text_disabled } else { p.text };
            let cy = steps.y + if up { half * 0.55 } else { half * 1.45 };
            Self::chevron(out, Point::new(steps.x + steps.w / 2.0, cy), up, size, color);
        }
    }

    fn focusable(&self) -> bool {
        true
    }

    fn cursor(&self) -> CursorIcon {
        if self.hover.is_some() {
            CursorIcon::Default
        } else {
            CursorIcon::Text
        }
    }

    fn a11y(&self) -> Option<A11y> {
        let a = A11y::new(Role::SpinButton, self.label.clone()).value(self.field.borrow().value());
        Some(if self.min.is_finite() && self.max.is_finite() { a.range(self.min, self.max, self.value) } else { a })
    }

    fn ime_area(&self) -> Option<Rect> {
        self.field.borrow().ime_area()
    }

    fn preedit(&mut self, text: &str) -> bool {
        self.field.get_mut().preedit(text)
    }

    fn pointer_move(&mut self, env: &Env, rect: Rect, pos: Point) -> bool {
        let h = Self::stepper_at(env, rect, pos);
        std::mem::replace(&mut self.hover, h) != h
    }

    fn click(&mut self, _env: &Env, _rect: Rect, _pos: Point, _sink: &MsgSink<Msg>) {}

    fn press(&mut self, env: &Env, rect: Rect, pos: Point, clicks: u32, sink: &MsgSink<Msg>) {
        match Self::stepper_at(env, rect, pos) {
            Some(up) => {
                self.in_field = false;
                self.step_by(if up { 1.0 } else { -1.0 }, sink);
            }
            None => {
                self.in_field = true;
                let (text, _) = Self::parts(env, rect);
                self.field.get_mut().press(env, text, pos, clicks, &self.edits);
            }
        }
    }

    fn drag(&mut self, env: &Env, rect: Rect, pos: Point, _sink: &MsgSink<Msg>) {
        if self.in_field {
            let (text, _) = Self::parts(env, rect);
            self.field.get_mut().drag(env, text, pos, &self.edits);
        }
    }

    fn key(&mut self, code: &str, mods: Modifiers, sink: &MsgSink<Msg>) -> bool {
        let big = if mods.shift { 10.0 } else { 1.0 };
        match code {
            "ArrowUp" => self.step_by(big, sink),
            "ArrowDown" => self.step_by(-big, sink),
            "PageUp" => self.step_by(10.0, sink),
            "PageDown" => self.step_by(-10.0, sink),
            "Enter" | "NumpadEnter" => return self.commit(sink),
            "Escape" if self.dirty => self.show(),
            _ => {
                let handled = self.field.get_mut().key(code, mods, &self.edits);
                self.after_edit();
                return handled;
            }
        }
        true
    }

    fn text(&mut self, text: &str, _sink: &MsgSink<Msg>) -> bool {
        let numeric: String = text.chars().filter(|c| c.is_ascii_digit() || "-+., \u{a0}\u{202f}\u{2212}".contains(*c)).collect();
        if !numeric.is_empty() {
            self.field.get_mut().text(&numeric, &self.edits);
            self.after_edit();
        }
        true
    }

    fn focus_changed(&mut self, focused: bool, sink: &MsgSink<Msg>) {
        if !focused {
            self.commit(sink);
        }
    }

    fn save_state(&self) -> Option<Box<dyn Any>> {
        let text = self.dirty.then(|| self.field.borrow().value().to_string());
        Some(Box::new(Saved { value: self.value, text, field: self.field.borrow().save_state() }))
    }

    fn load_state(&mut self, state: Box<dyn Any>) {
        let Ok(s) = state.downcast::<Saved>() else { return };
        // A new number from the app wins over unfinished typing.
        if s.value != self.value {
            return;
        }
        if let Some(text) = s.text {
            *self.field.get_mut() = TextInput::bare(&text, Callback::new(|_| ()));
            self.dirty = true;
        }
        if let Some(f) = s.field {
            self.field.get_mut().load_state(f);
        }
    }
}
