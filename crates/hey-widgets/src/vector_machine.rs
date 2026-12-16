// Copyright (c) Vitaly Golik (mjojo)

//! Parametric vector micro-machines: state-driven stroke icons with animated `trim_path`,
//! `WidgetState`- and value-bound node transforms, and spring *Magic Replace* morphing.

use std::any::Any;
use std::cell::RefCell;
use std::hash::{Hash, Hasher};

use hey_core::{Callback, Color, Key, MsgSink, NodeId, Point, Rect, Size};
use hey_draw::DisplayList;
use hey_icons::vector::{Outline, TrimPath, VectorIcon, ICON_VIEWBOX};
use hey_layout::Style;
use hey_motion::{Motion, Spring};
use hey_style::WidgetState;

use crate::sound::SoundCue;
use crate::{A11y, Env, Role, Ui, View, Widget};

/// Length of the visible arc of a spinner, as a fraction of the path.
const SPIN_ARC: f32 = 0.72;
/// Duration of one spinner revolution in ms.
const SPIN_PERIOD_MS: f64 = 1100.0;

/// What a [`VectorMachine`]'s `0.0..=1.0` value drives.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VectorBinding {
    /// Trim end of the stroke (progress rings, draw-on checkmarks).
    Trim,
    /// Rotation around the icon centre from `from_deg` (value 0) to `to_deg` (value 1), such as a
    /// disclosure chevron.
    Rotate {
        /// Angle at value `0.0` in degrees.
        from_deg: f32,
        /// Angle at value `1.0` in degrees.
        to_deg: f32,
    },
    /// Uniform scale around the icon centre from `from` to `to`.
    Scale {
        /// Scale at value `0.0`.
        from: f32,
        /// Scale at value `1.0`.
        to: f32,
    },
}

impl Hash for VectorBinding {
    fn hash<H: Hasher>(&self, h: &mut H) {
        match *self {
            VectorBinding::Trim => 0u8.hash(h),
            VectorBinding::Rotate { from_deg, to_deg } => (1u8, from_deg.to_bits(), to_deg.to_bits()).hash(h),
            VectorBinding::Scale { from, to } => (2u8, from.to_bits(), to.to_bits()).hash(h),
        }
    }
}

#[derive(Clone)]
struct VmRuntime {
    /// State index the morph currently heads to (`None` before the first paint).
    shown: Option<usize>,
    from: Outline,
    displayed: Outline,
    morph: Motion<f32>,
    trim: Motion<f32>,
    pose: Motion<f32>,
    scale: Motion<f32>,
    last_clock_ms: Option<f64>,
    last_state: WidgetState,
}

/// A stroke icon that switches between vector states with a spring morph, draws itself on with an
/// animated trim path, follows a bound `0.0..=1.0` value, and reacts to hover/press with spring
/// scale. Rendered with capsule [`hey_draw::DrawCmd::Line`]s only, so CPU and GPU output match.
///
/// Changing [`VectorMachine::state`] on a rebuilt widget (a new [`View`] with the same key) runs
/// *Magic Replace*: the shape currently on screen morphs into the new state, even mid-flight.
/// Under reduced motion every spring jumps to its target and spinners stand still.
pub struct VectorMachine<Msg> {
    states: Vec<Outline>,
    current: usize,
    value: Option<f32>,
    binding: VectorBinding,
    draw_on: bool,
    spin: bool,
    size: f32,
    stroke: f32,
    viewbox: f32,
    color: Option<Color>,
    hover_scale: f32,
    press_scale: f32,
    mirror_rtl: bool,
    label: String,
    spring: Spring,
    on_click: Option<Callback<Msg, ()>>,
    rt: RefCell<VmRuntime>,
}

impl<Msg: 'static> VectorMachine<Msg> {
    /// Machine over `states` (at least one; an empty list gets an empty outline), showing state 0.
    pub fn new<O: Into<Outline>>(states: impl IntoIterator<Item = O>) -> Self {
        let mut states: Vec<Outline> = states.into_iter().map(Into::into).collect();
        if states.is_empty() {
            states.push(Outline::default());
        }
        let spring = Spring::from_response(0.32, 0.72);
        let m = |v: f32| Motion::new(v).with_spring(spring).with_rest(0.002, 0.01);
        Self {
            states,
            current: 0,
            value: None,
            binding: VectorBinding::Trim,
            draw_on: false,
            spin: false,
            size: 20.0,
            stroke: 2.0,
            viewbox: ICON_VIEWBOX,
            color: None,
            hover_scale: 1.0,
            press_scale: 1.0,
            mirror_rtl: false,
            label: String::new(),
            spring,
            on_click: None,
            rt: RefCell::new(VmRuntime {
                shown: None,
                from: Outline::default(),
                displayed: Outline::default(),
                morph: m(1.0),
                trim: m(1.0),
                pose: m(0.0),
                scale: m(1.0),
                last_clock_ms: None,
                last_state: WidgetState::NORMAL,
            }),
        }
    }

    /// Two-state toggle between built-in icons (`Play <-> Pause`, `Menu <-> Close`, `Copy -> Check`);
    /// `on` selects `b`.
    pub fn toggle(a: VectorIcon, b: VectorIcon, on: bool) -> Self {
        Self::new([a, b]).state(on as usize)
    }

    /// Indeterminate spinner: a rotating arc on a ring (still under reduced motion).
    pub fn spinner() -> Self {
        let mut s = Self::new([VectorIcon::Ring]);
        s.spin = true;
        s
    }

    /// Determinate progress ring whose arc follows `value` with a spring.
    pub fn progress_ring(value: f32) -> Self {
        Self::new([VectorIcon::Ring]).value(value)
    }

    /// Check mark that draws itself on when it appears.
    pub fn checkmark() -> Self {
        Self::new([VectorIcon::Check]).draw_on(true)
    }

    /// Selects the state to show (clamped to the state list); a change morphs.
    pub fn state(mut self, index: usize) -> Self {
        self.current = index.min(self.states.len() - 1);
        self
    }

    /// Binds a `0.0..=1.0` value (non-finite values are ignored) to [`VectorMachine::bind`]'s channel.
    pub fn value(mut self, v: f32) -> Self {
        if v.is_finite() {
            self.value = Some(v.clamp(0.0, 1.0));
        }
        self
    }

    /// Chooses what the bound value drives ([`VectorBinding::Trim`] by default).
    pub fn bind(mut self, binding: VectorBinding) -> Self {
        self.binding = binding;
        self
    }

    /// Draws the stroke on from nothing when the widget first appears.
    pub fn draw_on(mut self, on: bool) -> Self {
        self.draw_on = on;
        if on {
            self.rt.get_mut().trim.jump(0.0);
        }
        self
    }

    /// Logical size of the square icon box (default 20).
    pub fn size(mut self, px: f32) -> Self {
        if px.is_finite() && px > 0.0 {
            self.size = px;
        }
        self
    }

    /// Stroke width in viewbox units (default 2 of 24).
    pub fn stroke(mut self, width: f32) -> Self {
        if width.is_finite() && width > 0.0 {
            self.stroke = width;
        }
        self
    }

    /// Side of the square viewbox the outlines are drawn in (default [`ICON_VIEWBOX`]).
    pub fn viewbox(mut self, side: f32) -> Self {
        if side.is_finite() && side > 0.0 {
            self.viewbox = side;
        }
        self
    }

    /// Stroke colour (theme text colour by default).
    pub fn color(mut self, c: Color) -> Self {
        self.color = Some(c);
        self
    }

    /// Spring scale while hovered (1.0 = none) and while pressed.
    pub fn state_scale(mut self, hover: f32, press: f32) -> Self {
        let ok = |v: f32| if v.is_finite() { v.clamp(0.25, 4.0) } else { 1.0 };
        self.hover_scale = ok(hover);
        self.press_scale = ok(press);
        self
    }

    /// Mirrors the icon horizontally in right-to-left UIs (for directional icons such as chevrons).
    pub fn mirror_rtl(mut self, on: bool) -> Self {
        self.mirror_rtl = on;
        self
    }

    /// Accessible name.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    /// Spring for the morph, trim, value and scale channels.
    pub fn spring(mut self, spring: Spring) -> Self {
        self.spring = spring;
        let rt = self.rt.get_mut();
        for m in [&mut rt.morph, &mut rt.trim, &mut rt.pose, &mut rt.scale] {
            m.spring = spring;
        }
        self
    }

    /// Makes the icon a focusable button sending `cb` on click, Enter or Space.
    pub fn on_click(mut self, cb: Callback<Msg, ()>) -> Self {
        self.on_click = Some(cb);
        self
    }

    /// Adds the machine to `ui` under `parent`.
    pub fn add(ui: &mut Ui<Msg>, parent: NodeId, vm: Self) -> NodeId {
        let side = ui.env.theme.space(vm.size);
        ui.add_widget(parent, Style::leaf(), vm, move |_| Size::new(side, side))
    }

    /// Keyed declarative [`View`]: a rebuild with another state, value or look keeps the springs
    /// and morphs from the shape currently on screen.
    pub fn view(self, key: impl Into<Key>) -> View<Msg> {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.current.hash(&mut h);
        self.value.map(f32::to_bits).hash(&mut h);
        self.binding.hash(&mut h);
        (self.draw_on, self.spin, self.mirror_rtl, self.on_click.is_some()).hash(&mut h);
        for v in [self.size, self.stroke, self.viewbox, self.hover_scale, self.press_scale] {
            v.to_bits().hash(&mut h);
        }
        self.color.map(|c| [c.r, c.g, c.b, c.a]).hash(&mut h);
        self.label.hash(&mut h);
        for s in &self.states {
            for c in &s.contours {
                c.closed.hash(&mut h);
                for p in &c.points {
                    (p.x.to_bits(), p.y.to_bits()).hash(&mut h);
                }
            }
            0xFFu8.hash(&mut h);
        }
        View::leaf(key, h.finish(), move |ui, parent| Self::add(ui, parent, self))
    }
}

impl<Msg> VectorMachine<Msg> {
    fn reduced(env: &Env) -> bool {
        env.theme.fast_ms <= 0.0 || env.theme.is_reduced_motion()
    }

    fn targets(&self, state: WidgetState) -> (f32, f32, f32) {
        let trim = match (self.binding, self.value) {
            (VectorBinding::Trim, Some(v)) => v,
            _ => 1.0,
        };
        let pose = self.value.unwrap_or(0.0);
        let clickable = self.on_click.is_some();
        let scale = if clickable && state.pressed() {
            self.press_scale
        } else if state.hovered() && !state.disabled() {
            self.hover_scale
        } else {
            1.0
        };
        (trim, pose, scale)
    }

    /// Advances the springs to the current clock and returns the outline to draw.
    fn step(&self, env: &Env, state: WidgetState) {
        let mut rt = self.rt.borrow_mut();
        let now = env.clock_ms();
        let dt = match rt.last_clock_ms {
            Some(prev) if now > prev => (now - prev) as f32,
            _ => 0.0,
        };
        rt.last_clock_ms = Some(now);
        rt.last_state = state;
        let reduced = Self::reduced(env);
        let cur = self.current.min(self.states.len() - 1);
        if rt.shown != Some(cur) {
            if rt.shown.is_some() && !reduced {
                // Bake the current mid-morph scale dip into the new start shape so an interrupted
                // morph continues from exactly what was on screen instead of popping back to full size.
                let mt = rt.morph.value().clamp(0.0, 1.0);
                let dip = 1.0 - 0.14 * 4.0 * mt * (1.0 - mt);
                let c = self.viewbox / 2.0;
                rt.from = rt.displayed.map(|p| Point::new(c + (p.x - c) * dip, c + (p.y - c) * dip));
                rt.morph.jump(0.0);
                rt.morph.set_target(1.0);
                env.cue(SoundCue::snap());
            } else {
                rt.morph.jump(1.0);
            }
            rt.shown = Some(cur);
        }
        let (trim, pose, scale) = self.targets(state);
        let VmRuntime { morph, trim: tm, pose: pm, scale: sm, .. } = &mut *rt;
        for (m, target) in [(morph, 1.0), (tm, trim), (pm, pose), (sm, scale)] {
            m.spring = self.spring;
            if reduced {
                m.jump(target);
            } else {
                m.set_target(target);
                if dt > 0.0 {
                    m.tick(dt);
                }
            }
        }
        // Snap settled springs exactly onto their targets so a finished machine paints its states
        // bit for bit (and no residual scale dip remains).
        let VmRuntime { morph, trim: tm, pose: pm, scale: sm, .. } = &mut *rt;
        for m in [morph, tm, pm, sm] {
            if m.is_settled() {
                let target = m.target();
                m.jump(target);
            }
        }
        let t = rt.morph.value();
        rt.displayed = if rt.morph.is_settled() && (t - 1.0).abs() < 1e-3 {
            self.states[cur].clone()
        } else {
            Outline::morph(&rt.from, &self.states[cur], t)
        };
    }

    /// Current morph progress (`1.0` = settled on the selected state), as of the last paint.
    pub fn morph_progress(&self) -> f32 {
        self.rt.borrow().morph.value()
    }

    /// Current trim end (`0.0..=1.0`), as of the last paint.
    pub fn trim_end(&self) -> f32 {
        self.rt.borrow().trim.value()
    }
}

impl<Msg> Widget<Msg> for VectorMachine<Msg> {
    fn own_state_transition(&self) -> bool {
        true
    }

    fn ticking(&self) -> bool {
        self.spin
    }

    fn transitioning(&self, env: &Env) -> bool {
        if Self::reduced(env) {
            return false;
        }
        let rt = self.rt.borrow();
        let (trim, pose, scale) = self.targets(rt.last_state);
        let off = |m: &Motion<f32>, target: f32| !m.is_settled() || (m.target() - target).abs() > 1e-4;
        rt.shown != Some(self.current.min(self.states.len() - 1))
            || off(&rt.morph, 1.0)
            || off(&rt.trim, trim)
            || off(&rt.pose, pose)
            || off(&rt.scale, scale)
    }

    fn focusable(&self) -> bool {
        self.on_click.is_some()
    }

    fn cursor(&self) -> hey_core::CursorIcon {
        if self.on_click.is_some() {
            hey_core::CursorIcon::Pointer
        } else {
            hey_core::CursorIcon::Default
        }
    }

    fn activate(&mut self, sink: &MsgSink<Msg>) {
        if let Some(cb) = &self.on_click {
            cb.emit(sink, ());
        }
    }

    fn pointer_move(&mut self, _env: &Env, _rect: Rect, _pos: Point) -> bool {
        self.hover_scale != 1.0
    }

    fn a11y(&self) -> Option<A11y> {
        if self.on_click.is_some() {
            return Some(A11y::new(Role::Button, self.label.clone()));
        }
        match (self.binding, self.value) {
            (VectorBinding::Trim, Some(v)) => Some(A11y::new(Role::ProgressBar, self.label.clone()).range(0.0, 1.0, v as f64)),
            _ if self.spin => Some(A11y::new(Role::ProgressBar, self.label.clone())),
            _ => Some(A11y::new(Role::Image, self.label.clone())),
        }
    }

    fn paint(&self, env: &Env, rect: Rect, state: WidgetState, out: &mut DisplayList) {
        self.step(env, state);
        let rt = self.rt.borrow();
        let vb = self.viewbox;
        let c = Point::new(vb / 2.0, vb / 2.0);

        // Magic Replace dips the scale a little mid-morph so the swap reads as one gesture.
        let mt = rt.morph.value().clamp(0.0, 1.0);
        let mut s = rt.scale.value() * (1.0 - 0.14 * 4.0 * mt * (1.0 - mt));
        let mut angle = 0.0f32;
        match self.binding {
            VectorBinding::Rotate { from_deg, to_deg } => angle = (from_deg + (to_deg - from_deg) * rt.pose.value()).to_radians(),
            VectorBinding::Scale { from, to } => s *= from + (to - from) * rt.pose.value(),
            VectorBinding::Trim => {}
        }
        let mirror = if self.mirror_rtl && env.rtl() { -1.0 } else { 1.0 };
        let (sin, cos) = angle.sin_cos();
        let pose = |p: Point| {
            let (x, y) = ((p.x - c.x) * s, (p.y - c.y) * s);
            Point::new(c.x + mirror * (x * cos - y * sin), c.y + x * sin + y * cos)
        };

        let trim = if self.spin {
            let period_on = env.theme.highlight.wait_period_ms > 0.0 && !Self::reduced(env);
            let phase = if period_on { (env.clock_ms().rem_euclid(SPIN_PERIOD_MS) / SPIN_PERIOD_MS) as f32 } else { 0.0 };
            TrimPath::new(0.0, SPIN_ARC).offset(phase)
        } else {
            TrimPath::new(0.0, rt.trim.value().clamp(0.0, 1.0))
        };
        let shape = rt.displayed.trim(trim).map(pose);
        let color = if state.disabled() { env.theme.palette.text_disabled } else { self.color.unwrap_or(env.theme.palette.text) };
        shape.stroke(rect, vb, self.stroke, color, out);
    }

    fn save_state(&self) -> Option<Box<dyn Any>> {
        Some(Box::new(self.rt.borrow().clone()))
    }

    fn load_state(&mut self, state: Box<dyn Any>) {
        if let Ok(prev) = state.downcast::<VmRuntime>() {
            let spring = self.spring;
            let rt = self.rt.get_mut();
            *rt = *prev;
            for m in [&mut rt.morph, &mut rt.trim, &mut rt.pose, &mut rt.scale] {
                m.spring = spring;
            }
            // The previous state index may name a different outline now; force a morph from the
            // shape on screen when the selection changed.
            if rt.shown.is_some_and(|s| s >= self.states.len()) {
                rt.shown = Some(usize::MAX);
            }
        }
    }
}
