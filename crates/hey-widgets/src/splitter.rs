// Copyright (c) Vitaly Golik (mjojo)

//! Two panes with a draggable, keyboard-resizable divider.

use crate::a11y::{A11y, Role};
use crate::ui::{Env, Widget};
use crate::view::View;
use hey_core::{Callback, CursorIcon, Key, Modifiers, MsgSink, Point, Rect};
use hey_draw::{DisplayList, DrawCmd};
use hey_layout::{Axis, Style};
use hey_style::WidgetState;
use std::any::Any;
use std::cell::Cell;

/// Width of the gutter between the panes, in logical px.
const GUTTER: f32 = 6.0;
/// Ratio change per arrow key press.
const STEP: f32 = 0.05;

/// Two panes side by side ([`Axis::Row`]) or stacked ([`Axis::Column`]) with a divider between
/// them. Drag the divider, or focus it with Tab and use the arrow keys (5% per press, mirrored in
/// right-to-left layouts), Home and End.
///
/// The ratio (the first pane's share, `0..=1`) lives in the app model: `on_change` reports a
/// new one, the app stores it and builds the view with it. Saving the model keeps the layout
/// across restarts.
///
/// ```no_run
/// # use hey_widgets::{Splitter, View};
/// # use hey_layout::{Axis, Style};
/// # use hey_core::Callback;
/// # enum Msg { Split(f32) }
/// # let ratio = 0.3;
/// let view: View<Msg> = Splitter::new(Axis::Row, ratio)
///     .label("Sidebar")
///     .view("split", vec![], vec![], Callback::new(Msg::Split));
/// ```
#[derive(Clone, Debug)]
pub struct Splitter {
    axis: Axis,
    ratio: f32,
    min: f32,
    max: f32,
    label: String,
    style: Style,
}

impl Splitter {
    /// A splitter along `axis` whose first pane takes `ratio` of the space.
    pub fn new(axis: Axis, ratio: f32) -> Self {
        Splitter { axis, ratio, min: 0.1, max: 0.9, label: "Splitter".into(), style: Style::row().grow(1.0) }
    }

    /// Accessible name of the divider ("Splitter" by default).
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    /// Bounds of the ratio (`0.1..=0.9` by default).
    pub fn limits(mut self, min: f32, max: f32) -> Self {
        self.min = min.clamp(0.0, 1.0);
        self.max = max.clamp(self.min, 1.0);
        self
    }

    /// Outer style (size, margin, grow). The kind and the gap are set by the splitter.
    pub fn style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    /// The view: `first` and `second` fill the panes (each a column that clips its content).
    pub fn view<Msg: 'static>(
        self,
        key: impl Into<Key>,
        first: Vec<View<Msg>>,
        second: Vec<View<Msg>>,
        on_change: Callback<Msg, f32>,
    ) -> View<Msg> {
        let ratio = if self.ratio.is_finite() { self.ratio.clamp(self.min, self.max) } else { 0.5 };
        let mut outer = self.style;
        outer.kind = hey_layout::Kind::Flex(self.axis);
        outer.gap = GUTTER;
        let pane = |share: f32| {
            let s = Style::column().grow(share).clip();
            match self.axis {
                Axis::Row => s.width(0.0),
                Axis::Column => s.height(0.0),
            }
        };
        let (pa, pb) = (pane(ratio), pane(1.0 - ratio));
        let props = (self.axis == Axis::Row, ratio.to_bits(), self.min.to_bits(), self.max.to_bits(), self.label.clone());
        let (axis, min, max, label) = (self.axis, self.min, self.max, self.label);
        View::widget(
            key,
            outer,
            props,
            move |_| SplitterWidget { axis, ratio, min, max, label, on_change, grab: None, rtl: Cell::new(false) },
            vec![View::container("first", pa, first), View::container("second", pb, second)],
        )
    }
}

struct SplitterWidget<Msg> {
    axis: Axis,
    ratio: f32,
    min: f32,
    max: f32,
    label: String,
    on_change: Callback<Msg, f32>,
    /// Pointer offset inside the gutter while dragging.
    grab: Option<f32>,
    rtl: Cell<bool>,
}

impl<Msg> SplitterWidget<Msg> {
    /// Length of the main axis and the pointer position along it, from the start edge.
    fn along(&self, rect: Rect, pos: Point, rtl: bool) -> (f32, f32) {
        match self.axis {
            Axis::Row if rtl => (rect.w, rect.x + rect.w - pos.x),
            Axis::Row => (rect.w, pos.x - rect.x),
            Axis::Column => (rect.h, pos.y - rect.y),
        }
    }

    fn first_len(&self, main: f32) -> f32 {
        ((main - GUTTER).max(0.0) * self.ratio).round()
    }

    fn gutter(&self, rect: Rect, rtl: bool) -> Rect {
        match self.axis {
            Axis::Row => {
                let x = rect.x + self.first_len(rect.w);
                let r = Rect::new(x, rect.y, GUTTER, rect.h);
                if rtl {
                    Rect::new(rect.x + rect.x + rect.w - r.x - r.w, r.y, r.w, r.h)
                } else {
                    r
                }
            }
            Axis::Column => Rect::new(rect.x, rect.y + self.first_len(rect.h), rect.w, GUTTER),
        }
    }

    fn set(&mut self, ratio: f32, sink: &MsgSink<Msg>) {
        let r = ratio.clamp(self.min, self.max);
        if (r - self.ratio).abs() > f32::EPSILON {
            self.ratio = r;
            self.on_change.emit(sink, r);
        }
    }
}

impl<Msg: 'static> Widget<Msg> for SplitterWidget<Msg> {
    fn paint(&self, env: &Env, rect: Rect, state: WidgetState, out: &mut DisplayList) {
        self.rtl.set(env.rtl());
        let p = &env.theme.palette;
        let g = self.gutter(rect, env.rtl());
        let hot = state.hovered() || state.pressed() || state.focused() || self.grab.is_some();
        let color = if state.disabled() {
            p.text_disabled
        } else if hot {
            p.focus
        } else {
            p.line
        };
        let (line, dots) = match self.axis {
            Axis::Row => (Rect::new(g.x + g.w / 2.0 - 0.5, g.y, 1.0, g.h), (0.0, 1.0)),
            Axis::Column => (Rect::new(g.x, g.y + g.h / 2.0 - 0.5, g.w, 1.0), (1.0, 0.0)),
        };
        out.push(DrawCmd::fill(line, color));
        // Grip: three dots across the middle of the gutter.
        let c = Point::new(g.x + g.w / 2.0, g.y + g.h / 2.0);
        for i in -1..=1 {
            let d = i as f32 * 6.0;
            out.push(DrawCmd::fill(Rect::new(c.x + d * dots.0 - 1.5, c.y + d * dots.1 - 1.5, 3.0, 3.0), color));
        }
    }
    fn focusable(&self) -> bool {
        true
    }
    fn cursor(&self) -> CursorIcon {
        match self.axis {
            Axis::Row => CursorIcon::ResizeH,
            Axis::Column => CursorIcon::ResizeV,
        }
    }
    fn focus_rect(&self, rect: Rect) -> Rect {
        self.gutter(rect, self.rtl.get())
    }
    fn click(&mut self, _env: &Env, _rect: Rect, _pos: Point, _sink: &MsgSink<Msg>) {
        self.grab = None;
    }
    fn press(&mut self, env: &Env, rect: Rect, pos: Point, _clicks: u32, _sink: &MsgSink<Msg>) {
        let (main, at) = self.along(rect, pos, env.rtl());
        let first = self.first_len(main);
        // The gutter plus a couple of pixels on each side: easy to grab.
        self.grab = (at >= first - 2.0 && at <= first + GUTTER + 2.0).then_some(at - first);
    }
    fn drag(&mut self, env: &Env, rect: Rect, pos: Point, sink: &MsgSink<Msg>) {
        let Some(grab) = self.grab else { return };
        let (main, at) = self.along(rect, pos, env.rtl());
        let span = (main - GUTTER).max(1.0);
        self.set((at - grab) / span, sink);
    }
    fn key(&mut self, code: &str, mods: Modifiers, sink: &MsgSink<Msg>) -> bool {
        // Alt combinations belong to menus and app shortcuts.
        if mods.alt {
            return false;
        }
        let rtl = self.rtl.get();
        let delta = match (self.axis, code) {
            (Axis::Row, "ArrowLeft") => -STEP,
            (Axis::Row, "ArrowRight") => STEP,
            (Axis::Column, "ArrowUp") => -STEP,
            (Axis::Column, "ArrowDown") => STEP,
            (_, "Home") => {
                self.set(self.min, sink);
                return true;
            }
            (_, "End") => {
                self.set(self.max, sink);
                return true;
            }
            _ => return false,
        };
        // In RTL the first pane is on the right, so the left arrow makes it larger.
        let delta = if rtl && self.axis == Axis::Row { -delta } else { delta };
        self.set(self.ratio + delta, sink);
        true
    }
    fn a11y(&self) -> Option<A11y> {
        let pct = |v: f32| f64::from((v * 100.0).round());
        Some(A11y::new(Role::Splitter, self.label.clone()).range(pct(self.min), pct(self.max), pct(self.ratio)))
    }
    fn save_state(&self) -> Option<Box<dyn Any>> {
        Some(Box::new((self.grab, self.rtl.get())))
    }
    fn load_state(&mut self, state: Box<dyn Any>) {
        if let Ok(s) = state.downcast::<(Option<f32>, bool)>() {
            self.grab = s.0;
            self.rtl.set(s.1);
        }
    }
}
