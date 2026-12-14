// Copyright (c) Vitaly Golik (mjojo)

use crate::a11y::{A11y, Role};
use crate::ui::{Env, Ui, Widget};
use crate::widgets::text_style;
use hey_core::{Callback, Modifiers, MsgSink, NodeId, Point, Rect, Size};
use hey_draw::{Border, DisplayList, DrawCmd};
use hey_layout::Style;
use hey_style::{WaitStyle, WidgetState};
use hey_text::layout;
use std::cell::Cell;
use std::rc::Rc;

fn box_size(env: &Env) -> f32 {
    (env.font_px * 1.2).round()
}

/// Smallest pointer target, in logical px (WCAG 2.5.8): the row grows to it even when the text is smaller.
const MIN_TARGET: f32 = 24.0;

/// Label to the right of an icon; returns the size of the whole "icon + label" row.
fn measure_row(env: &Env, label: &str, icon_w: f32) -> Size {
    let l = layout(&env.fonts, label, &text_style(env, None, false));
    let gap = if label.is_empty() { 0.0 } else { env.theme.space(8.0) };
    Size::new((icon_w + gap + l.width.ceil()).max(MIN_TARGET), l.height.ceil().max(box_size(env)).max(MIN_TARGET))
}

fn paint_label(env: &Env, rect: Rect, label: &str, icon_w: f32, state: WidgetState, out: &mut DisplayList) {
    if label.is_empty() {
        return;
    }
    let color = if state.disabled() { env.theme.palette.text_disabled } else { env.theme.palette.text };
    let l = layout(&env.fonts, label, &text_style(env, None, false));
    let at = Rect::new(rect.x + icon_w + env.theme.space(8.0), rect.y + (rect.h - l.height) / 2.0, l.width, l.height);
    let at = env.flip(at, rect);
    let origin = Point::new(at.x, at.y);
    for run in l.to_runs(origin, color) {
        out.push(DrawCmd::Text(run));
    }
}

fn icon_rect(env: &Env, rect: Rect, w: f32) -> Rect {
    env.flip(Rect::new(rect.x, rect.y + (rect.h - box_size(env)) / 2.0, w, box_size(env)), rect)
}

fn frame(env: &Env, r: Rect, on: bool, state: WidgetState, out: &mut DisplayList) {
    let p = &env.theme.palette;
    let line = if state.focused() || state.hovered() { p.focus } else { p.line };
    out.push(DrawCmd::Rect {
        rect: r,
        fill: if state.disabled() {
            p.panel
        } else if on {
            p.focus
        } else {
            p.document
        },
        border: Some(Border { width: 1.0, color: line }),
        chamfer: env.theme.chamfer_small(),
        shadow: None,
    });
}

/// Checkbox: activation (click, Enter, Space) toggles it and sends the new value.
pub struct Checkbox<Msg> {
    label: String,
    checked: bool,
    on_change: Callback<Msg, bool>,
}

impl<Msg: 'static> Checkbox<Msg> {
    /// Adds a check box; `on_change` gets the new state.
    pub fn add(ui: &mut Ui<Msg>, parent: NodeId, label: &str, checked: bool, on_change: Callback<Msg, bool>) -> NodeId {
        let env = ui.env.clone();
        let t = label.to_string();
        let m = move |_| measure_row(&env, &t, box_size(&env));
        ui.add_widget(parent, Style::leaf(), Checkbox { label: label.into(), checked, on_change }, m)
    }
}

impl<Msg: 'static> Widget<Msg> for Checkbox<Msg> {
    fn a11y(&self) -> Option<A11y> {
        Some(A11y::new(Role::CheckBox, self.label.clone()).toggled(self.checked))
    }
    fn cursor(&self) -> hey_core::CursorIcon {
        hey_core::CursorIcon::Pointer
    }
    fn paint(&self, env: &Env, rect: Rect, state: WidgetState, out: &mut DisplayList) {
        let s = box_size(env);
        let r = icon_rect(env, rect, s);
        frame(env, r, self.checked, state, out);
        if self.checked {
            let c = env.theme.palette.document;
            let mx = |t: f32| if env.rtl() { r.x + s * (1.0 - t) } else { r.x + s * t };
            let (a, b, d) =
                (Point::new(mx(0.25), r.y + s * 0.52), Point::new(mx(0.43), r.y + s * 0.70), Point::new(mx(0.75), r.y + s * 0.30));
            out.push(DrawCmd::Line { a, b, width: 2.0, color: c });
            out.push(DrawCmd::Line { a: b, b: d, width: 2.0, color: c });
        }
        paint_label(env, rect, &self.label, s, state, out);
    }
    fn focusable(&self) -> bool {
        true
    }
    fn activate(&mut self, sink: &MsgSink<Msg>) {
        self.checked = !self.checked;
        self.on_change.emit(sink, self.checked);
    }
}

/// Switch (toggle): like a checkbox, but with a "thumb".
pub struct Toggle<Msg> {
    label: String,
    on: bool,
    on_change: Callback<Msg, bool>,
}

impl<Msg: 'static> Toggle<Msg> {
    fn track_w(env: &Env) -> f32 {
        box_size(env) * 2.0
    }

    /// Adds a switch; `on_change` gets the new state.
    pub fn add(ui: &mut Ui<Msg>, parent: NodeId, label: &str, on: bool, on_change: Callback<Msg, bool>) -> NodeId {
        let env = ui.env.clone();
        let t = label.to_string();
        let m = move |_| measure_row(&env, &t, Self::track_w(&env));
        ui.add_widget(parent, Style::leaf(), Toggle { label: label.into(), on, on_change }, m)
    }
}

impl<Msg: 'static> Widget<Msg> for Toggle<Msg> {
    fn a11y(&self) -> Option<A11y> {
        Some(A11y::new(Role::Switch, self.label.clone()).toggled(self.on))
    }
    fn cursor(&self) -> hey_core::CursorIcon {
        hey_core::CursorIcon::Pointer
    }
    fn paint(&self, env: &Env, rect: Rect, state: WidgetState, out: &mut DisplayList) {
        let w = box_size(env) * 2.0;
        let r = icon_rect(env, rect, w);
        frame(env, r, self.on, state, out);
        let pad = 3.0;
        let k = r.h - 2.0 * pad;
        let x = if self.on { r.x + r.w - pad - k } else { r.x + pad };
        let p = &env.theme.palette;
        let knob = if self.on { p.document } else { p.text };
        out.push(DrawCmd::Rect {
            rect: env.flip(Rect::new(x, r.y + pad, k, k), r),
            fill: if state.disabled() { p.text_disabled } else { knob },
            border: None,
            chamfer: env.theme.chamfer_small(),
            shadow: None,
        });
        paint_label(env, rect, &self.label, w, state, out);
    }
    fn focusable(&self) -> bool {
        true
    }
    fn activate(&mut self, sink: &MsgSink<Msg>) {
        self.on = !self.on;
        self.on_change.emit(sink, self.on);
    }
}

/// Shared value of a radio group: index of the selected one (or `None`).
pub type RadioGroup = Rc<Cell<Option<usize>>>;

/// Radio button: the choice is written to the shared `RadioGroup`, the index is sent.
pub struct Radio<Msg> {
    label: String,
    index: usize,
    group: RadioGroup,
    on_select: Callback<Msg, usize>,
}

impl<Msg: 'static> Radio<Msg> {
    /// Adds radio button `index` of `group`; `on_select` gets `index` when chosen.
    pub fn add(ui: &mut Ui<Msg>, parent: NodeId, label: &str, index: usize, group: RadioGroup, on_select: Callback<Msg, usize>) -> NodeId {
        let env = ui.env.clone();
        let t = label.to_string();
        let m = move |_| measure_row(&env, &t, box_size(&env));
        ui.add_widget(parent, Style::leaf(), Radio { label: label.into(), index, group, on_select }, m)
    }
}

impl<Msg: 'static> Widget<Msg> for Radio<Msg> {
    fn a11y(&self) -> Option<A11y> {
        Some(A11y::new(Role::RadioButton, self.label.clone()).toggled(self.group.get() == Some(self.index)))
    }
    fn cursor(&self) -> hey_core::CursorIcon {
        hey_core::CursorIcon::Pointer
    }
    fn paint(&self, env: &Env, rect: Rect, state: WidgetState, out: &mut DisplayList) {
        let s = box_size(env);
        let r = icon_rect(env, rect, s);
        let on = self.group.get() == Some(self.index);
        frame(env, r, false, state, out);
        if on {
            let d = s * 0.5;
            out.push(DrawCmd::Rect {
                rect: Rect::new(r.x + (s - d) / 2.0, r.y + (s - d) / 2.0, d, d),
                fill: env.theme.palette.focus,
                border: None,
                chamfer: env.theme.chamfer_small(),
                shadow: None,
            });
        }
        paint_label(env, rect, &self.label, s, state, out);
    }
    fn focusable(&self) -> bool {
        true
    }
    fn roving(&self) -> Option<crate::ui::Roving> {
        Some(crate::ui::Roving { group: Rc::as_ptr(&self.group) as usize, current: self.group.get() == Some(self.index) })
    }
    fn activate(&mut self, sink: &MsgSink<Msg>) {
        if self.group.get() != Some(self.index) {
            self.group.set(Some(self.index));
            self.on_select.emit(sink, self.index);
        }
    }
}

/// Slider over `min..=max`: mouse (press and drag) and keys
/// ←/→ (step of 5% of the range), Home/End.
pub struct Slider<Msg> {
    min: f32,
    max: f32,
    value: f32,
    on_change: Callback<Msg, f32>,
    /// Direction seen at the last paint: arrow keys follow the visual direction.
    rtl: Cell<bool>,
}

impl<Msg: 'static> Slider<Msg> {
    /// Adds a slider over `min..=max`, `width` px wide; `on_change` gets the new value.
    pub fn add(ui: &mut Ui<Msg>, parent: NodeId, min: f32, max: f32, value: f32, width: f32, on_change: Callback<Msg, f32>) -> NodeId {
        let env = ui.env.clone();
        let h = (env.font_px * 1.6).round();
        let width = env.theme.space(width);
        let w = Slider { min, max, value: value.clamp(min, max), on_change, rtl: Cell::new(false) };
        ui.add_widget(parent, Style::leaf(), w, move |_| Size::new(width, h))
    }

    fn thumb(env: &Env) -> f32 {
        box_size(env)
    }

    fn set(&mut self, v: f32, sink: &MsgSink<Msg>) {
        let v = v.clamp(self.min, self.max);
        if v != self.value {
            self.value = v;
            self.on_change.emit(sink, v);
        }
    }

    fn value_at_x(&self, env: &Env, rect: Rect, x: f32) -> f32 {
        let th = Self::thumb(env);
        let span = (rect.w - th).max(1.0);
        let x = if env.rtl() { rect.x + rect.x + rect.w - x } else { x };
        let t = ((x - rect.x - th / 2.0) / span).clamp(0.0, 1.0);
        self.min + t * (self.max - self.min)
    }
}

impl<Msg: 'static> Widget<Msg> for Slider<Msg> {
    fn a11y(&self) -> Option<A11y> {
        Some(A11y::new(Role::Slider, "").range(self.min as f64, self.max as f64, self.value as f64))
    }
    fn cursor(&self) -> hey_core::CursorIcon {
        hey_core::CursorIcon::Pointer
    }
    fn paint(&self, env: &Env, rect: Rect, state: WidgetState, out: &mut DisplayList) {
        let p = &env.theme.palette;
        let th = Self::thumb(env);
        let t = if self.max > self.min { (self.value - self.min) / (self.max - self.min) } else { 0.0 };
        let tx = rect.x + t * (rect.w - th);
        let (ty, tk) = (rect.y + rect.h / 2.0 - 2.0, 4.0);
        out.push(DrawCmd::fill(Rect::new(rect.x, ty, rect.w, tk), p.line));
        self.rtl.set(env.rtl());
        out.push(DrawCmd::fill(
            env.flip(Rect::new(rect.x, ty, tx - rect.x + th / 2.0, tk), rect),
            if state.disabled() { p.text_disabled } else { p.focus },
        ));
        out.push(DrawCmd::Rect {
            rect: env.flip(Rect::new(tx, rect.y + (rect.h - th) / 2.0, th, th), rect),
            fill: if state.pressed() { p.focus } else { p.text },
            border: Some(Border { width: 1.0, color: if state.focused() { p.focus } else { p.line } }),
            chamfer: env.theme.chamfer_small(),
            shadow: None,
        });
    }
    fn focusable(&self) -> bool {
        true
    }
    fn click(&mut self, _env: &Env, _rect: Rect, _pos: Point, _sink: &MsgSink<Msg>) {}
    fn press(&mut self, env: &Env, rect: Rect, pos: Point, _clicks: u32, sink: &MsgSink<Msg>) {
        let v = self.value_at_x(env, rect, pos.x);
        self.set(v, sink);
    }
    fn drag(&mut self, env: &Env, rect: Rect, pos: Point, sink: &MsgSink<Msg>) {
        let v = self.value_at_x(env, rect, pos.x);
        self.set(v, sink);
    }
    fn key(&mut self, code: &str, _mods: Modifiers, sink: &MsgSink<Msg>) -> bool {
        let step = (self.max - self.min) * 0.05;
        // In RTL the slider grows to the left, so the left arrow increases it.
        let (left, right) = if self.rtl.get() { (step, -step) } else { (-step, step) };
        let v = match code {
            "ArrowLeft" => self.value + left,
            "ArrowRight" => self.value + right,
            "ArrowDown" => self.value - step,
            "ArrowUp" => self.value + step,
            "Home" => self.min,
            "End" => self.max,
            _ => return false,
        };
        self.set(v, sink);
        true
    }
}

/// Progress indicator (display only): a fraction `0..=1` set via [`ProgressBar::set`], or an
/// indeterminate "busy" bar ([`ProgressBar::indeterminate`]) that loops in the theme's wait style
/// (`Theme::highlight.wait`) while the work has no known length.
pub struct ProgressBar {
    /// `None` while indeterminate.
    value: Option<f32>,
}
impl ProgressBar {
    /// Adds a progress bar `width` px wide; `value` is clamped to `0..=1`.
    pub fn add<Msg: 'static>(ui: &mut Ui<Msg>, parent: NodeId, value: f32, width: f32) -> NodeId {
        Self::add_with(ui, parent, Some(value.clamp(0.0, 1.0)), width)
    }
    /// An indeterminate bar: it animates until [`ProgressBar::set`] gives it a value. Under
    /// reduced motion (a zero wait cycle) it shows a still pattern instead.
    pub fn indeterminate<Msg: 'static>(ui: &mut Ui<Msg>, parent: NodeId, width: f32) -> NodeId {
        Self::add_with(ui, parent, None, width)
    }
    fn add_with<Msg: 'static>(ui: &mut Ui<Msg>, parent: NodeId, value: Option<f32>, width: f32) -> NodeId {
        let h = (ui.env.font_px * 0.5).round().max(4.0);
        let width = ui.env.theme.space(width);
        ui.add_widget(parent, Style::leaf(), ProgressBar { value }, move |_| Size::new(width, h))
    }
    /// Updates the progress of bar `id` (making an indeterminate bar determinate); `value` is
    /// clamped to `0..=1`.
    pub fn set<Msg: 'static>(ui: &mut Ui<Msg>, id: NodeId, value: f32) {
        ui.replace_widget(id, ProgressBar { value: Some(value.clamp(0.0, 1.0)) });
    }
    /// Switches the bar to indeterminate.
    pub fn set_indeterminate<Msg: 'static>(ui: &mut Ui<Msg>, id: NodeId) {
        ui.replace_widget(id, ProgressBar { value: None });
    }
}
impl<Msg: 'static> Widget<Msg> for ProgressBar {
    fn a11y(&self) -> Option<A11y> {
        let a = A11y::new(Role::ProgressBar, "");
        Some(match self.value {
            Some(v) => a.range(0.0, 1.0, v as f64),
            None => a,
        })
    }
    fn ticking(&self) -> bool {
        self.value.is_none()
    }
    fn paint(&self, env: &Env, rect: Rect, state: WidgetState, out: &mut DisplayList) {
        let p = &env.theme.palette;
        out.push(DrawCmd::fill(rect, p.line));
        let c = if state.disabled() { p.text_disabled } else { p.focus };
        match self.value {
            Some(v) if v > 0.0 => out.push(DrawCmd::fill(env.flip(Rect::new(rect.x, rect.y, rect.w * v, rect.h), rect), c)),
            Some(_) => {}
            None => paint_wait(env, rect, c, out),
        }
    }
}

/// The looping pattern of an indeterminate bar. Its phase comes from [`Env::clock_ms`], so a
/// frame depends only on the ticks so far; a zero wait cycle (reduced motion) draws a still frame.
fn paint_wait(env: &Env, rect: Rect, c: hey_core::Color, out: &mut DisplayList) {
    let hl = &env.theme.highlight;
    let period = hl.wait_period_ms as f64;
    let phase = (period > 0.0).then(|| (env.clock_ms().rem_euclid(period) / period) as f32);
    match hl.wait {
        WaitStyle::Segment => {
            // A segment 30% wide sweeps across in reading direction; still, it rests centred.
            let sw = rect.w * 0.3;
            let x0 = rect.x + (phase.unwrap_or(0.5) * 1.3 - 0.3) * rect.w;
            let (l, r) = (x0.max(rect.x), (x0 + sw).min(rect.right()));
            if r > l {
                out.push(DrawCmd::fill(env.flip(Rect::new(l, rect.y, r - l, rect.h), rect), c));
            }
        }
        WaitStyle::Trail => {
            // A lit cell steps along a row of cells, trailing three fading ones; still, the
            // last cells are lit.
            let (cw, gap) = ((rect.h * 2.0).max(6.0), 2.0);
            let n = (((rect.w + gap) / (cw + gap)).floor() as i32).max(1);
            let head = phase.map_or(n - 1, |ph| ((ph * n as f32) as i32).min(n - 1));
            for i in 0..n {
                let d = (head - i).rem_euclid(n);
                if d >= TRAIL_CELLS {
                    continue;
                }
                let a = (255.0 * (1.0 - d as f32 / TRAIL_CELLS as f32)).round() as u8;
                let cell = Rect::new(rect.x + i as f32 * (cw + gap), rect.y, cw, rect.h);
                out.push(DrawCmd::fill(env.flip(cell, rect), c.with_alpha(((c.a as u32 * a as u32) / 255) as u8)));
            }
        }
        WaitStyle::Stripes => {
            // 45-degree stripes drift in reading direction, clipped to the bar.
            let s = (rect.h * 2.0).max(8.0);
            let off = phase.unwrap_or(0.0) * s;
            let mirror = |x: f32| if env.rtl() { 2.0 * rect.x + rect.w - x } else { x };
            out.push(DrawCmd::ClipPush(rect));
            let mut x = rect.x - rect.h - s + off;
            while x < rect.right() {
                out.push(DrawCmd::Line {
                    a: Point::new(mirror(x), rect.bottom()),
                    b: Point::new(mirror(x + rect.h), rect.y),
                    width: s * 0.35,
                    color: c,
                });
                x += s;
            }
            out.push(DrawCmd::ClipPop);
        }
    }
}

/// Lit cells of the trail wait style: the head and the fading ones behind it.
const TRAIL_CELLS: i32 = 4;
