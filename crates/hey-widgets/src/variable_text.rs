// Copyright (c) Vitaly Golik (mjojo)

//! Spring-driven variable-font typography (`VariableLabel`, `VariableAxis`).
//!
//! Binds OpenType variation axes (`wght`, `wdth`, `opsz`, `slnt`, or custom 4-byte tags) to
//! closed-form damped [`hey_motion::Spring`]s reacting to pointer hover, press, and enclosing
//! container scroll speed (`Env::scroll_speed`). Respects `prefers-reduced-motion`
//! (`Theme::fast_ms <= 0.0` snaps immediately without oscillation) and preserves spring velocity
//! across mid-flight interruptions and [`crate::View`] reconciliation.

use crate::a11y::{A11y, Role};
use crate::ui::{Env, Ui, Widget};
use crate::view::View;
use crate::widgets::text_style;
use hey_core::{Color, Key, NodeId, Point, Rect, Size};
use hey_draw::{DisplayList, DrawCmd};
use hey_layout::Style;
use hey_motion::{Motion, Spring};
use hey_style::WidgetState;
use hey_text::{layout, FontId, FontVariation};
use std::any::Any;
use std::cell::RefCell;
use std::hash::{Hash, Hasher};

/// One spring-driven OpenType variation axis binding for [`VariableLabel`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VariableAxis {
    /// Four-byte OpenType axis tag (e.g. `*b"wght"`, `*b"wdth"`, `*b"opsz"`, `*b"slnt"`).
    pub tag: [u8; 4],
    /// Resting axis value when neither hovered, pressed, nor scrolling.
    pub rest: f32,
    /// Target axis value while hovered (`None` keeps `rest`).
    pub hover: Option<f32>,
    /// Target axis value while pressed (`None` falls back to `hover`, then `rest`).
    pub press: Option<f32>,
    /// Axis delta added per `1000.0` logical px/s of [`Env::scroll_speed`].
    pub scroll_per_1000_px_s: f32,
    /// Optional `(from, to)` value range driven directly by an enclosing [`crate::ScrollTimeline`] or [`crate::ViewTimeline`].
    pub timeline_range: Option<(f32, f32)>,
    /// Optional clamp range `(min, max)` applied to scroll-modulated targets.
    pub clamp_range: Option<(f32, f32)>,
    /// Spring parameters driving transitions between targets.
    pub spring: Spring,
}

impl VariableAxis {
    /// Creates a spring binding on OpenType `tag` resting at `rest`.
    pub const fn new(tag: [u8; 4], rest: f32) -> Self {
        Self {
            tag,
            rest,
            hover: None,
            press: None,
            scroll_per_1000_px_s: 0.0,
            timeline_range: None,
            clamp_range: None,
            spring: Spring::DEFAULT,
        }
    }

    /// Binds the weight axis (`wght`, typically `100.0..=900.0`).
    pub const fn weight(rest: f32) -> Self {
        Self::new(*b"wght", rest)
    }

    /// Binds the width axis (`wdth`, typically `75.0..=125.0`).
    pub const fn width(rest: f32) -> Self {
        Self::new(*b"wdth", rest)
    }

    /// Binds the optical-size axis (`opsz`).
    pub const fn optical_size(rest: f32) -> Self {
        Self::new(*b"opsz", rest)
    }

    /// Binds the slant axis (`slnt`, degrees).
    pub const fn slant(rest: f32) -> Self {
        Self::new(*b"slnt", rest)
    }

    /// Target value when the pointer hovers over the label.
    pub const fn on_hover(mut self, value: f32) -> Self {
        self.hover = Some(value);
        self
    }

    /// Target value while the primary button is pressed on the label.
    pub const fn on_press(mut self, value: f32) -> Self {
        self.press = Some(value);
        self
    }

    /// Modulates the target by `delta_per_1000_px_s * (scroll_speed / 1000.0)`.
    pub const fn on_scroll(mut self, delta_per_1000_px_s: f32) -> Self {
        self.scroll_per_1000_px_s = delta_per_1000_px_s;
        self
    }

    /// Binds this axis directly to an enclosing [`crate::ScrollTimeline`] or [`crate::ViewTimeline`] across `from..=to`.
    pub const fn on_timeline(mut self, from: f32, to: f32) -> Self {
        self.timeline_range = Some((from, to));
        self
    }

    /// Clamps the computed target into `min..=max`.
    pub const fn clamp(mut self, min: f32, max: f32) -> Self {
        self.clamp_range = Some((min, max));
        self
    }

    /// Customizes the [`Spring`] driving this axis.
    pub const fn with_spring(mut self, spring: Spring) -> Self {
        self.spring = spring;
        self
    }

    fn target_for(&self, state: WidgetState, scroll_speed: f32, reduced_motion: bool) -> f32 {
        let base = if state.pressed() {
            self.press.or(self.hover).unwrap_or(self.rest)
        } else if state.hovered() {
            self.hover.unwrap_or(self.rest)
        } else {
            self.rest
        };
        let raw = if reduced_motion { base } else { base + self.scroll_per_1000_px_s * (scroll_speed / 1000.0) };
        match self.clamp_range {
            Some((lo, hi)) => raw.clamp(lo.min(hi), lo.max(hi)),
            None => raw,
        }
    }

    fn widest_candidate(&self) -> f32 {
        let mut best = self.rest;
        if let Some(h) = self.hover {
            best = best.max(h);
        }
        if let Some(p) = self.press {
            best = best.max(p);
        }
        if let Some((a, b)) = self.timeline_range {
            best = best.max(a).max(b);
        }
        if self.scroll_per_1000_px_s > 0.0 {
            let extra = best + self.scroll_per_1000_px_s * 1.5;
            best = match self.clamp_range {
                Some((lo, hi)) => extra.clamp(lo.min(hi), lo.max(hi)),
                None => extra,
            };
        }
        best
    }
}

impl Hash for VariableAxis {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.tag.hash(state);
        self.rest.to_bits().hash(state);
        self.hover.map(f32::to_bits).hash(state);
        self.press.map(f32::to_bits).hash(state);
        self.scroll_per_1000_px_s.to_bits().hash(state);
        self.timeline_range.map(|(a, b)| (a.to_bits(), b.to_bits())).hash(state);
        self.clamp_range.map(|(a, b)| (a.to_bits(), b.to_bits())).hash(state);
        self.spring.stiffness.to_bits().hash(state);
        self.spring.damping.to_bits().hash(state);
        self.spring.mass.to_bits().hash(state);
    }
}

#[derive(Clone)]
struct VarRuntime {
    motions: Vec<([u8; 4], Motion<f32>)>,
    timeline_driven: Vec<bool>,
    last_clock_ms: Option<f64>,
    last_state: WidgetState,
}

/// Interactive text label whose OpenType variable-font axes animate via damped springs in response
/// to hover, press, explicit target changes, and scroll speed.
pub struct VariableLabel {
    text: String,
    size_px: Option<f32>,
    color: Option<Color>,
    wrap: bool,
    axes: Vec<VariableAxis>,
    runtime: RefCell<VarRuntime>,
}

impl VariableLabel {
    /// Creates a [`VariableLabel`] specification with `axes`.
    pub fn new(text: impl Into<String>, axes: Vec<VariableAxis>) -> Self {
        let motions: Vec<_> = axes.iter().map(|ax| (ax.tag, Motion::new(ax.rest).with_spring(ax.spring).with_rest(0.25, 2.0))).collect();
        Self {
            text: text.into(),
            size_px: None,
            color: None,
            wrap: false,
            axes,
            runtime: RefCell::new(VarRuntime {
                timeline_driven: vec![false; motions.len()],
                motions,
                last_clock_ms: None,
                last_state: WidgetState::NORMAL,
            }),
        }
    }

    /// Overrides the font size in logical pixels (defaults to `Env::font_px`).
    pub fn font_size(mut self, size_px: f32) -> Self {
        if size_px.is_finite() && size_px > 0.0 {
            self.size_px = Some(size_px);
        }
        self
    }

    /// Overrides the text colour (defaults to `Theme::palette.text`).
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Enables or disables word wrapping (`false` by default so hover weight expansion stays single-line).
    pub fn wrap(mut self, wrap: bool) -> Self {
        self.wrap = wrap;
        self
    }

    /// Current interpolated value of `tag` as of the most recent paint/tick.
    pub fn axis_value(&self, tag: [u8; 4]) -> Option<f32> {
        self.runtime.borrow().motions.iter().find(|(t, _)| *t == tag).map(|(_, m)| m.value())
    }

    /// Current velocity (units/s) of `tag` as of the most recent paint/tick.
    pub fn axis_velocity(&self, tag: [u8; 4]) -> Option<f32> {
        self.runtime.borrow().motions.iter().find(|(t, _)| *t == tag).map(|(_, m)| m.velocity())
    }

    /// Adds a [`VariableLabel`] directly to `ui` under `parent`.
    pub fn add<Msg: 'static>(ui: &mut Ui<Msg>, parent: NodeId, label: Self) -> NodeId {
        let env = ui.env.clone();
        let text_copy = label.text.clone();
        let size_opt = label.size_px;
        let wrap = label.wrap;
        let max_vars: Vec<FontVariation> = label.axes.iter().map(|ax| FontVariation::new(ax.tag, ax.widest_candidate())).collect();
        let rest_vars: Vec<FontVariation> = label.axes.iter().map(|ax| FontVariation::new(ax.tag, ax.rest)).collect();
        let measure = move |w: Option<f32>| {
            let px = size_opt.unwrap_or(env.font_px);
            let mut st_max = text_style(&env, w, wrap);
            st_max.size_px = px;
            st_max.chain = varied_chain(&env, &max_vars);
            let l_max = layout(&env.fonts, &text_copy, &st_max);

            let mut st_rest = text_style(&env, w, wrap);
            st_rest.size_px = px;
            st_rest.chain = varied_chain(&env, &rest_vars);
            let l_rest = layout(&env.fonts, &text_copy, &st_rest);

            Size::new(l_max.width.max(l_rest.width).ceil(), l_max.height.max(l_rest.height).ceil())
        };
        ui.add_widget(parent, Style::leaf(), label, measure)
    }

    /// Builds a keyed declarative [`View`] preserving spring velocities across prop updates.
    pub fn view<Msg: 'static>(self, key: impl Into<Key>) -> View<Msg> {
        let props =
            (self.text.clone(), self.size_px.map(f32::to_bits), self.color.map(|c| [c.r, c.g, c.b, c.a]), self.wrap, self.axes.clone());
        View::leaf(key, props, move |ui, parent| Self::add(ui, parent, self))
    }

    fn step_and_collect(&self, env: &Env, state: WidgetState) -> Vec<FontVariation> {
        let mut rt = self.runtime.borrow_mut();
        let now = env.clock_ms();
        let dt_ms = match rt.last_clock_ms {
            Some(prev) if now > prev => (now - prev) as f32,
            _ => 0.0,
        };
        rt.last_clock_ms = Some(now);
        rt.last_state = state;
        let reduced = env.theme.fast_ms <= 0.0;
        let speed = env.scroll_speed();

        let tl_prog = env.timeline_progress();
        let mut out = Vec::with_capacity(self.axes.len() + 2);
        let VarRuntime { ref mut motions, ref mut timeline_driven, .. } = *rt;
        if timeline_driven.len() < self.axes.len() {
            timeline_driven.resize(self.axes.len(), false);
        }
        for (idx, ax) in self.axes.iter().enumerate() {
            let tl_val = env.timeline_axis(ax.tag).or_else(|| ax.timeline_range.zip(tl_prog).map(|((a, b), t)| a + (b - a) * t));
            if let Some((_, m)) = motions.get_mut(idx) {
                m.spring = ax.spring;
                if let Some(v) = tl_val {
                    timeline_driven[idx] = true;
                    m.jump(v);
                } else {
                    timeline_driven[idx] = false;
                    let target = ax.target_for(state, speed, reduced);
                    if reduced {
                        m.jump(target);
                    } else {
                        m.set_target(target);
                        if dt_ms > 0.0 {
                            m.tick(dt_ms);
                        }
                    }
                }
                out.push(FontVariation::new(ax.tag, m.value()));
            }
        }
        for (tag, val) in env.timeline_axes() {
            if !out.iter().any(|fv| fv.tag == tag) {
                out.push(FontVariation::new(tag, val));
            }
        }
        out
    }
}

fn varied_chain(env: &Env, vars: &[FontVariation]) -> Vec<FontId> {
    if vars.is_empty() {
        return env.chain.clone();
    }
    env.chain.iter().map(|&fid| env.fonts.varied(fid, vars)).collect()
}

impl<Msg> Widget<Msg> for VariableLabel {
    fn own_state_transition(&self) -> bool {
        true
    }

    fn a11y(&self) -> Option<A11y> {
        Some(A11y::new(Role::Label, self.text.clone()))
    }

    fn transitioning(&self, env: &Env) -> bool {
        if env.theme.fast_ms <= 0.0 {
            return false;
        }
        let rt = self.runtime.borrow();
        let speed = env.scroll_speed();
        self.axes.iter().enumerate().any(|(i, ax)| {
            if rt.timeline_driven.get(i).copied().unwrap_or(false) {
                return false;
            }
            let target = ax.target_for(rt.last_state, speed, false);
            rt.motions.get(i).is_some_and(|(_, m)| !m.is_settled() || (m.target() - target).abs() > 0.25)
        })
    }

    fn pointer_move(&mut self, _env: &Env, _rect: Rect, _pos: Point) -> bool {
        self.axes.iter().any(|ax| ax.hover.is_some())
    }

    fn paint(&self, env: &Env, rect: Rect, state: WidgetState, out: &mut DisplayList) {
        let vars = self.step_and_collect(env, state);
        let color = if state.disabled() { env.theme.palette.text_disabled } else { self.color.unwrap_or(env.theme.palette.text) };
        let mut st = text_style(env, Some(rect.w), self.wrap);
        st.size_px = self.size_px.unwrap_or(env.font_px);
        st.chain = varied_chain(env, &vars);
        let l = layout(&env.fonts, &self.text, &st);
        for run in l.to_runs(Point::new(rect.x, rect.y), color) {
            out.push(DrawCmd::Text(run));
        }
    }

    fn save_state(&self) -> Option<Box<dyn Any>> {
        Some(Box::new(self.runtime.borrow().clone()))
    }

    fn load_state(&mut self, state: Box<dyn Any>) {
        if let Ok(prev) = state.downcast::<VarRuntime>() {
            let mut rt = self.runtime.borrow_mut();
            rt.last_clock_ms = prev.last_clock_ms;
            rt.last_state = prev.last_state;
            for (tag, motion) in &mut rt.motions {
                if let Some((_, old_m)) = prev.motions.iter().find(|(t, _)| t == tag) {
                    let new_target = motion.target();
                    let new_spring = motion.spring;
                    *motion = *old_m;
                    motion.spring = new_spring;
                    motion.set_target(new_target);
                }
            }
        }
    }
}
