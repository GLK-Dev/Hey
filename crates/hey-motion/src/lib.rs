// Copyright (c) Vitaly Golik (mjojo)

#![forbid(unsafe_code)]

//! Physics-based motion: damped springs, inertial decay and rubber banding.
//!
//! Everything here is solved in closed form, not integrated step by step, so the result after
//! `t` milliseconds does not depend on how the time was split into ticks (one 64 ms tick and four
//! 16 ms ticks land on the same value up to float rounding). Settled motions snap exactly to
//! their target, so a settled frame is byte-identical on every platform.
//!
//! - [`Spring`]: a damped harmonic oscillator with presets and a `response`/`damping ratio` builder.
//! - [`Motion`]: a value that springs toward a target. Retargeting keeps the current velocity,
//!   so interrupted animations stay continuous.
//! - [`Decay`] and [`rubber_band`]: the pieces of inertial scrolling.
//! - [`Scroller`]: one scroll axis with smooth `scroll_by`, fling, drag with rubber banding past
//!   the bounds, and a spring back into range.

#![warn(missing_docs)]

use hey_core::{Point, Rect, Size};

/// A damped harmonic spring. Units: stiffness in N/m, damping in N·s/m, mass in kg; positions are
/// whatever the animated value uses (logical pixels for layout) and time is in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    /// Spring constant `k`. Higher is faster.
    pub stiffness: f32,
    /// Damping coefficient `c`. `c = 2 * sqrt(k * m)` is critical damping (no overshoot).
    pub damping: f32,
    /// Mass `m`.
    pub mass: f32,
}

impl Default for Spring {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl Spring {
    /// Fast with no visible overshoot (damping ratio ~1). The default for UI motion.
    pub const DEFAULT: Spring = Spring { stiffness: 170.0, damping: 26.0, mass: 1.0 };
    /// Slower, with a small overshoot.
    pub const GENTLE: Spring = Spring { stiffness: 120.0, damping: 14.0, mass: 1.0 };
    /// Bouncy: several visible oscillations.
    pub const WOBBLY: Spring = Spring { stiffness: 180.0, damping: 12.0, mass: 1.0 };
    /// Quick and firm, with a slight overshoot.
    pub const STIFF: Spring = Spring { stiffness: 210.0, damping: 20.0, mass: 1.0 };

    /// A spring with unit mass.
    pub const fn new(stiffness: f32, damping: f32) -> Self {
        Self { stiffness, damping, mass: 1.0 }
    }

    /// A unit-mass spring from its period `response_s` (seconds per undamped oscillation) and its
    /// `damping_ratio` (1 is critical, below 1 bounces, above 1 creeps), as in SwiftUI.
    pub fn from_response(response_s: f32, damping_ratio: f32) -> Self {
        let w0 = std::f32::consts::TAU / response_s.max(1e-3);
        Self { stiffness: w0 * w0, damping: 2.0 * damping_ratio.max(0.0) * w0, mass: 1.0 }
    }

    /// `c / (2 * sqrt(k * m))`: 1 is critical damping.
    pub fn damping_ratio(&self) -> f32 {
        self.damping / (2.0 * (self.stiffness * self.mass).sqrt())
    }

    /// Advance the spring by `t` seconds. `x0` is the offset from the target and `v0` the
    /// velocity; returns the new `(offset, velocity)`. Exact for any `t`.
    pub fn step(&self, x0: f32, v0: f32, t: f32) -> (f32, f32) {
        let (x0, v0, t) = (f64::from(x0), f64::from(v0), f64::from(t.max(0.0)));
        let m = f64::from(self.mass).max(1e-6);
        let k = f64::from(self.stiffness).max(1e-6);
        let c = f64::from(self.damping).max(0.0);
        let w0 = (k / m).sqrt();
        let zeta = c / (2.0 * (k * m).sqrt());
        let (x, v) = if (zeta - 1.0).abs() < 1e-6 {
            let e = (-w0 * t).exp();
            let b = v0 + w0 * x0;
            ((x0 + b * t) * e, (v0 - w0 * b * t) * e)
        } else if zeta < 1.0 {
            let wd = w0 * (1.0 - zeta * zeta).sqrt();
            let e = (-zeta * w0 * t).exp();
            let (s, co) = (wd * t).sin_cos();
            let x = e * (x0 * co + (v0 + zeta * w0 * x0) / wd * s);
            let v = e * (v0 * co - (w0 * w0 * x0 + zeta * w0 * v0) / wd * s);
            (x, v)
        } else {
            let root = (zeta * zeta - 1.0).sqrt();
            let (r1, r2) = (-w0 * (zeta - root), -w0 * (zeta + root));
            let c2 = (v0 - r1 * x0) / (r2 - r1);
            let c1 = x0 - c2;
            let (e1, e2) = ((r1 * t).exp(), (r2 * t).exp());
            (c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2)
        };
        (x as f32, v as f32)
    }
}

/// A value that can be animated component-wise.
pub trait Animatable: Copy + PartialEq {
    /// Number of `f32` components.
    const DIM: usize;
    /// Component `i` (`i < DIM`).
    fn get(&self, i: usize) -> f32;
    /// Set component `i` (`i < DIM`).
    fn set(&mut self, i: usize, v: f32);
    /// The value with every component zero (used for velocities).
    fn zero() -> Self;
}

impl Animatable for f32 {
    const DIM: usize = 1;
    fn get(&self, _: usize) -> f32 {
        *self
    }
    fn set(&mut self, _: usize, v: f32) {
        *self = v;
    }
    fn zero() -> Self {
        0.0
    }
}

impl Animatable for Point {
    const DIM: usize = 2;
    fn get(&self, i: usize) -> f32 {
        if i == 0 {
            self.x
        } else {
            self.y
        }
    }
    fn set(&mut self, i: usize, v: f32) {
        if i == 0 {
            self.x = v
        } else {
            self.y = v
        }
    }
    fn zero() -> Self {
        Point::default()
    }
}

impl Animatable for Size {
    const DIM: usize = 2;
    fn get(&self, i: usize) -> f32 {
        if i == 0 {
            self.w
        } else {
            self.h
        }
    }
    fn set(&mut self, i: usize, v: f32) {
        if i == 0 {
            self.w = v
        } else {
            self.h = v
        }
    }
    fn zero() -> Self {
        Size::default()
    }
}

impl Animatable for Rect {
    const DIM: usize = 4;
    fn get(&self, i: usize) -> f32 {
        [self.x, self.y, self.w, self.h][i]
    }
    fn set(&mut self, i: usize, v: f32) {
        match i {
            0 => self.x = v,
            1 => self.y = v,
            2 => self.w = v,
            _ => self.h = v,
        }
    }
    fn zero() -> Self {
        Rect::default()
    }
}

impl Animatable for hey_core::Oklab {
    const DIM: usize = 4;
    fn get(&self, i: usize) -> f32 {
        [self.l, self.a, self.b, self.alpha][i]
    }
    fn set(&mut self, i: usize, v: f32) {
        match i {
            0 => self.l = v,
            1 => self.a = v,
            2 => self.b = v,
            _ => self.alpha = v,
        }
    }
    fn zero() -> Self {
        hey_core::Oklab::default()
    }
}

/// A value that springs toward a target.
///
/// ```
/// use hey_motion::{Motion, Spring};
/// let mut m = Motion::new(0.0f32).with_spring(Spring::DEFAULT);
/// m.set_target(100.0);
/// while m.tick(16.0) {}
/// assert_eq!(m.value(), 100.0);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion<T: Animatable> {
    value: T,
    velocity: T,
    target: T,
    /// The spring that drives the value.
    pub spring: Spring,
    /// Settled when every component is closer than this to the target...
    pub rest_delta: f32,
    /// ...and slower than this (units per second).
    pub rest_speed: f32,
}

impl<T: Animatable> Motion<T> {
    /// A settled motion at `value`. The rest thresholds suit logical pixels (0.1 px, 2 px/s);
    /// use [`Motion::with_rest`] for values on another scale, such as opacity.
    pub fn new(value: T) -> Self {
        Self { value, velocity: T::zero(), target: value, spring: Spring::DEFAULT, rest_delta: 0.1, rest_speed: 2.0 }
    }

    /// Use `spring`.
    pub fn with_spring(mut self, spring: Spring) -> Self {
        self.spring = spring;
        self
    }

    /// Set the rest thresholds: distance to the target and speed (per second).
    pub fn with_rest(mut self, delta: f32, speed: f32) -> Self {
        self.rest_delta = delta;
        self.rest_speed = speed;
        self
    }

    /// The current value.
    pub fn value(&self) -> T {
        self.value
    }

    /// The current velocity (units per second).
    pub fn velocity(&self) -> T {
        self.velocity
    }

    /// The target.
    pub fn target(&self) -> T {
        self.target
    }

    /// Animate toward `target` from the current value, keeping the current velocity.
    pub fn set_target(&mut self, target: T) {
        self.target = target;
    }

    /// Set the velocity, e.g. from a fling gesture.
    pub fn set_velocity(&mut self, velocity: T) {
        self.velocity = velocity;
    }

    /// Jump to `value` and stop (no animation).
    pub fn jump(&mut self, value: T) {
        self.value = value;
        self.target = value;
        self.velocity = T::zero();
    }

    /// True when the value sits exactly on the target with no velocity.
    pub fn is_settled(&self) -> bool {
        self.value == self.target && self.velocity == T::zero()
    }

    /// Advance by `dt_ms` milliseconds. Returns true while the motion is still running; on the
    /// tick that settles it the value snaps exactly to the target.
    pub fn tick(&mut self, dt_ms: f32) -> bool {
        if self.is_settled() {
            return false;
        }
        let t = dt_ms.max(0.0) / 1000.0;
        let mut rest = true;
        for i in 0..T::DIM {
            let goal = self.target.get(i);
            let (x, v) = self.spring.step(self.value.get(i) - goal, self.velocity.get(i), t);
            self.value.set(i, goal + x);
            self.velocity.set(i, v);
            rest &= x.abs() < self.rest_delta && v.abs() < self.rest_speed;
        }
        if rest {
            self.jump(self.target);
            return false;
        }
        true
    }
}

/// Exponential velocity decay, the inertia of a flung scroll view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Decay {
    /// Decay rate per second: velocity is multiplied by `exp(-rate * t)`.
    pub rate: f32,
}

impl Default for Decay {
    fn default() -> Self {
        Self::NORMAL
    }
}

impl Decay {
    /// Long glide (about 0.998 per millisecond, the iOS default).
    pub const NORMAL: Decay = Decay { rate: 2.0 };
    /// Short glide (about 0.99 per millisecond).
    pub const FAST: Decay = Decay { rate: 10.0 };

    /// Advance by `t` seconds from position `x0` and velocity `v0`; returns `(x, v)`.
    pub fn step(&self, x0: f32, v0: f32, t: f32) -> (f32, f32) {
        let k = f64::from(self.rate).max(1e-6);
        let e = (-k * f64::from(t.max(0.0))).exp();
        let v0 = f64::from(v0);
        ((f64::from(x0) + v0 / k * (1.0 - e)) as f32, (v0 * e) as f32)
    }

    /// Where a fling from `x0` with velocity `v0` comes to rest.
    pub fn rest(&self, x0: f32, v0: f32) -> f32 {
        x0 + v0 / self.rate.max(1e-6)
    }
}

/// How far past a bound to draw content that was dragged `overshoot` past it, for a viewport of
/// size `dimension`. Grows ever more slowly and never reaches `dimension` (the iOS curve,
/// `(1 - 1 / (o * 0.55 / d + 1)) * d`). Keeps the sign of `overshoot`.
pub fn rubber_band(overshoot: f32, dimension: f32) -> f32 {
    if dimension <= 0.0 {
        return 0.0;
    }
    let o = overshoot.abs();
    let b = (1.0 - 1.0 / (o * RUBBER_BAND / dimension + 1.0)) * dimension;
    b.copysign(overshoot)
}

/// The rubber band coefficient used by [`rubber_band`].
pub const RUBBER_BAND: f32 = 0.55;

/// Inverse of [`rubber_band`]: the drag distance that displays as `banded`.
fn rubber_band_inverse(banded: f32, dimension: f32) -> f32 {
    if dimension <= 0.0 {
        return 0.0;
    }
    let r = (banded.abs() / dimension).min(0.999);
    ((1.0 / (1.0 - r) - 1.0) * dimension / RUBBER_BAND).copysign(banded)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    Idle,
    Target(f32),
    Decay,
    Drag(f32),
}

/// One scroll axis with physics: smooth wheel steps, flings with inertia, drags that rubber-band
/// past the bounds, and a spring back into range.
///
/// ```
/// use hey_motion::Scroller;
/// let mut s = Scroller::new(0.0);
/// s.set_bounds(0.0, 500.0);
/// assert!(s.scroll_by(120.0));
/// while s.tick(16.0) {}
/// assert_eq!(s.pos(), 120.0);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scroller {
    pos: f32,
    vel: f32,
    min: f32,
    max: f32,
    viewport: f32,
    mode: Mode,
    /// Drives `scroll_to` / `scroll_by` and the spring back from past a bound.
    pub spring: Spring,
    /// Friction for flings.
    pub decay: Decay,
    /// A fling or spring stops below this speed (units per second) when within this distance
    /// (units) of its target.
    pub rest: (f32, f32),
}

impl Scroller {
    /// An idle scroller at `pos` with bounds `0..=0`. Call [`Scroller::set_bounds`].
    pub fn new(pos: f32) -> Self {
        Self {
            pos,
            vel: 0.0,
            min: 0.0,
            max: 0.0,
            viewport: 0.0,
            mode: Mode::Idle,
            spring: Spring::DEFAULT,
            decay: Decay::NORMAL,
            rest: (0.1, 2.0),
        }
    }

    /// Set the scroll range. An idle scroller outside the new range springs back into it.
    pub fn set_bounds(&mut self, min: f32, max: f32) {
        self.min = min;
        self.max = max.max(min);
        if self.mode == Mode::Idle && self.clamp(self.pos) != self.pos {
            self.mode = Mode::Target(self.clamp(self.pos));
        }
        if let Mode::Target(t) = self.mode {
            self.mode = Mode::Target(self.clamp(t));
        }
    }

    /// The viewport size along this axis; scales the rubber band. Zero (the default) disables
    /// dragging past the bounds.
    pub fn set_viewport(&mut self, size: f32) {
        self.viewport = size.max(0.0);
    }

    /// The current position.
    pub fn pos(&self) -> f32 {
        self.pos
    }

    /// The current velocity (units per second).
    pub fn velocity(&self) -> f32 {
        self.vel
    }

    /// Where the scroller is heading: the spring target, the projected rest point of a fling, or
    /// the current position.
    pub fn target(&self) -> f32 {
        match self.mode {
            Mode::Target(t) => t,
            Mode::Decay => self.clamp(self.decay.rest(self.pos, self.vel)),
            Mode::Idle | Mode::Drag(_) => self.pos,
        }
    }

    /// True while a spring or fling is running (not idle, not dragging).
    pub fn is_animating(&self) -> bool {
        matches!(self.mode, Mode::Target(_) | Mode::Decay)
    }

    /// True while a drag is in progress.
    pub fn is_dragging(&self) -> bool {
        matches!(self.mode, Mode::Drag(_))
    }

    fn clamp(&self, v: f32) -> f32 {
        v.clamp(self.min, self.max)
    }

    /// Jump to `pos` (clamped) and stop.
    pub fn jump(&mut self, pos: f32) {
        self.pos = self.clamp(pos);
        self.vel = 0.0;
        self.mode = Mode::Idle;
    }

    /// Spring to `target` (clamped), keeping the current velocity.
    pub fn scroll_to(&mut self, target: f32) {
        self.mode = Mode::Target(self.clamp(target));
    }

    /// Move the destination by `delta` (a wheel step): successive steps accumulate on the
    /// current target, not on the in-flight position. Returns false when the destination is
    /// already at the bound in that direction, so the caller can pass the scroll on.
    pub fn scroll_by(&mut self, delta: f32) -> bool {
        let from = match self.mode {
            Mode::Target(t) => t,
            _ => self.clamp(self.pos),
        };
        let to = self.clamp(from + delta);
        if to == from {
            return false;
        }
        self.mode = Mode::Target(to);
        true
    }

    /// Glide with velocity `v` (units per second) under friction; past a bound it springs back.
    pub fn fling(&mut self, v: f32) {
        self.vel = v;
        self.mode = Mode::Decay;
    }

    /// Start a drag at the current position (it may be mid-rubber-band).
    pub fn begin_drag(&mut self) {
        let raw = if self.pos < self.min {
            self.min + rubber_band_inverse(self.pos - self.min, self.viewport)
        } else if self.pos > self.max {
            self.max + rubber_band_inverse(self.pos - self.max, self.viewport)
        } else {
            self.pos
        };
        self.vel = 0.0;
        self.mode = Mode::Drag(raw);
    }

    /// Move a drag by `delta`. Past a bound the content follows with rubber-band resistance.
    pub fn drag_by(&mut self, delta: f32) {
        let Mode::Drag(raw) = self.mode else {
            self.begin_drag();
            return self.drag_by(delta);
        };
        let raw = raw + delta;
        self.mode = Mode::Drag(raw);
        self.pos = if raw < self.min {
            self.min + rubber_band(raw - self.min, self.viewport)
        } else if raw > self.max {
            self.max + rubber_band(raw - self.max, self.viewport)
        } else {
            raw
        };
    }

    /// End a drag with release velocity `v`: fling, spring back if past a bound, or stop.
    pub fn end_drag(&mut self, v: f32) {
        self.vel = v;
        self.mode = if self.clamp(self.pos) != self.pos {
            Mode::Target(self.clamp(self.pos))
        } else if v.abs() > self.rest.1 {
            Mode::Decay
        } else {
            self.vel = 0.0;
            Mode::Idle
        };
    }

    /// Advance by `dt_ms` milliseconds. Returns true while still animating.
    pub fn tick(&mut self, dt_ms: f32) -> bool {
        let t = dt_ms.max(0.0) / 1000.0;
        match self.mode {
            Mode::Idle | Mode::Drag(_) => return false,
            Mode::Target(goal) => {
                let (x, v) = self.spring.step(self.pos - goal, self.vel, t);
                self.pos = goal + x;
                self.vel = v;
                if x.abs() < self.rest.0 && v.abs() < self.rest.1 {
                    self.pos = goal;
                    self.vel = 0.0;
                    self.mode = Mode::Idle;
                }
            }
            Mode::Decay => {
                let (x, v) = self.decay.step(self.pos, self.vel, t);
                self.pos = x;
                self.vel = v;
                if self.clamp(x) != x {
                    // Past a bound: keep the momentum and spring back.
                    self.mode = Mode::Target(self.clamp(x));
                } else if v.abs() < self.rest.1 {
                    self.vel = 0.0;
                    self.mode = Mode::Idle;
                }
            }
        }
        self.is_animating()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run<T: Animatable>(m: &mut Motion<T>) -> usize {
        let mut n = 0;
        while m.tick(16.0) {
            n += 1;
            assert!(n < 1000, "motion did not settle");
        }
        n
    }

    #[test]
    fn spring_settles_exactly_on_target() {
        for s in [Spring::DEFAULT, Spring::GENTLE, Spring::WOBBLY, Spring::STIFF, Spring::from_response(0.3, 1.5)] {
            let mut m = Motion::new(0.0f32).with_spring(s);
            m.set_target(300.0);
            let n = run(&mut m);
            assert!(n > 5, "{s:?} settled suspiciously fast");
            assert_eq!(m.value(), 300.0);
            assert!(m.is_settled());
        }
    }

    #[test]
    fn step_is_independent_of_tick_size() {
        for s in [Spring::DEFAULT, Spring::WOBBLY, Spring::from_response(0.4, 2.0), Spring::from_response(0.4, 1.0)] {
            let (x1, v1) = s.step(100.0, -50.0, 0.064);
            let (mut x, mut v) = (100.0, -50.0);
            for _ in 0..4 {
                (x, v) = s.step(x, v, 0.016);
            }
            assert!((x - x1).abs() < 1e-3 && (v - v1).abs() < 1e-2, "{s:?}: {x} vs {x1}, {v} vs {v1}");
        }
    }

    #[test]
    fn critical_and_overdamped_do_not_overshoot() {
        for s in [Spring::from_response(0.3, 1.0), Spring::from_response(0.3, 2.0)] {
            let mut m = Motion::new(0.0f32).with_spring(s);
            m.set_target(100.0);
            while m.tick(8.0) {
                assert!(m.value() <= 100.0 + 1e-3, "{s:?} overshot to {}", m.value());
            }
        }
        let mut m = Motion::new(0.0f32).with_spring(Spring::WOBBLY);
        m.set_target(100.0);
        let mut peak = 0.0f32;
        while m.tick(8.0) {
            peak = peak.max(m.value());
        }
        assert!(peak > 105.0, "wobbly should overshoot, peak {peak}");
    }

    #[test]
    fn retarget_keeps_velocity() {
        let mut m = Motion::new(Point::new(0.0, 0.0));
        m.set_target(Point::new(200.0, 0.0));
        for _ in 0..5 {
            m.tick(16.0);
        }
        let v = m.velocity();
        assert!(v.x > 100.0);
        m.set_target(Point::new(0.0, 50.0));
        assert_eq!(m.velocity(), v, "retargeting must not reset velocity");
        let before = m.value().x;
        m.tick(16.0);
        assert!(m.value().x > before, "momentum carries the value on before it turns back");
        run(&mut m);
        assert_eq!(m.value(), Point::new(0.0, 50.0));
    }

    #[test]
    fn rect_and_size_animate_every_component() {
        let mut m = Motion::new(Rect::new(0.0, 0.0, 10.0, 10.0));
        m.set_target(Rect::new(5.0, 6.0, 70.0, 80.0));
        run(&mut m);
        assert_eq!(m.value(), Rect::new(5.0, 6.0, 70.0, 80.0));
        let mut s = Motion::new(Size::new(1.0, 2.0)).with_rest(0.001, 0.01);
        s.set_target(Size::new(3.0, 4.0));
        run(&mut s);
        assert_eq!(s.value(), Size::new(3.0, 4.0));
    }

    #[test]
    fn jump_stops_without_animation() {
        let mut m = Motion::new(0.0f32);
        m.set_target(10.0);
        m.tick(16.0);
        m.jump(42.0);
        assert!(m.is_settled());
        assert!(!m.tick(16.0));
        assert_eq!(m.value(), 42.0);
    }

    #[test]
    fn rubber_band_is_bounded_and_monotonic() {
        let mut last = 0.0;
        for o in [1.0, 10.0, 100.0, 1000.0, 1e6] {
            let b = rubber_band(o, 300.0);
            assert!(b > last && b < 300.0 && b <= o);
            last = b;
        }
        assert_eq!(rubber_band(-50.0, 300.0), -rubber_band(50.0, 300.0));
        assert_eq!(rubber_band(50.0, 0.0), 0.0);
        let b = rubber_band(80.0, 300.0);
        assert!((rubber_band_inverse(b, 300.0) - 80.0).abs() < 1e-2);
    }

    #[test]
    fn decay_matches_projected_rest() {
        let d = Decay::NORMAL;
        let (x, v) = d.step(0.0, 1000.0, 10.0);
        assert!((x - d.rest(0.0, 1000.0)).abs() < 0.1);
        assert!(v.abs() < 0.01);
    }

    fn settle(s: &mut Scroller) {
        let mut n = 0;
        while s.tick(16.0) {
            n += 1;
            assert!(n < 2000, "scroller did not settle");
        }
    }

    #[test]
    fn wheel_steps_accumulate_on_the_target() {
        let mut s = Scroller::new(0.0);
        s.set_bounds(0.0, 1000.0);
        assert!(s.scroll_by(100.0));
        s.tick(16.0);
        assert!(s.scroll_by(100.0));
        assert_eq!(s.target(), 200.0);
        settle(&mut s);
        assert_eq!(s.pos(), 200.0);
        assert!(!s.scroll_by(-500.0) || s.target() == 0.0);
        settle(&mut s);
        assert_eq!(s.pos(), 0.0);
        assert!(!s.scroll_by(-10.0), "at the top a further step up is refused");
    }

    #[test]
    fn fling_glides_and_stops_in_bounds() {
        let mut s = Scroller::new(100.0);
        s.set_bounds(0.0, 5000.0);
        s.fling(800.0);
        let expected = s.target();
        settle(&mut s);
        assert!((s.pos() - expected).abs() < 2.0, "{} vs {expected}", s.pos());
        assert_eq!(s.velocity(), 0.0);
    }

    #[test]
    fn fling_past_the_end_springs_back_to_the_bound() {
        let mut s = Scroller::new(900.0);
        s.set_bounds(0.0, 1000.0);
        s.fling(2000.0);
        let mut over = false;
        while s.tick(16.0) {
            over |= s.pos() > 1000.0;
        }
        assert!(over, "momentum should carry past the bound");
        assert_eq!(s.pos(), 1000.0);
    }

    #[test]
    fn drag_rubber_bands_and_springs_back() {
        let mut s = Scroller::new(0.0);
        s.set_bounds(0.0, 1000.0);
        s.set_viewport(400.0);
        s.begin_drag();
        s.drag_by(-200.0);
        assert!(s.pos() < 0.0 && s.pos() > -200.0, "resisted past the top: {}", s.pos());
        assert!(!s.tick(16.0), "a drag does not animate");
        // Re-grabbing mid-band continues from the same displayed position.
        let shown = s.pos();
        s.end_drag(0.0);
        s.begin_drag();
        s.drag_by(0.0);
        assert!((s.pos() - shown).abs() < 0.05);
        s.end_drag(0.0);
        settle(&mut s);
        assert_eq!(s.pos(), 0.0);
        // Inside the bounds a drag is 1:1.
        s.begin_drag();
        s.drag_by(300.0);
        assert_eq!(s.pos(), 300.0);
        s.end_drag(0.0);
        assert!(!s.is_animating());
    }

    #[test]
    fn shrinking_bounds_springs_an_idle_scroller_back() {
        let mut s = Scroller::new(800.0);
        s.set_bounds(0.0, 1000.0);
        s.set_bounds(0.0, 500.0);
        assert!(s.is_animating());
        settle(&mut s);
        assert_eq!(s.pos(), 500.0);
    }
}
