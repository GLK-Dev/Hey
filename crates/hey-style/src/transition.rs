// Copyright (c) Vitaly Golik (mjojo)

use hey_core::{Color, Oklch};

/// Timing curve of a transition.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Easing {
    /// Constant speed.
    Linear,
    /// Fast start, slow end.
    EaseOut,
    /// Slow start and end.
    EaseInOut,
    /// CSS-compatible cubic Bezier curve `cubic-bezier(x1,y1,x2,y2)`.
    Bezier(f32, f32, f32, f32),
    /// CSS `steps(n, end)`: `n` equal jumps, the last one at the end.
    Steps(u32),
}

impl Easing {
    /// The theme uses `cubic-bezier(.2,.8,.2,1)`.
    pub const THEME: Easing = Easing::Bezier(0.2, 0.8, 0.2, 1.0);

    /// Parses a CSS timing function: `linear`, `ease-out`, `ease-in-out`, `cubic-bezier(x1,y1,x2,y2)`
    /// or `steps(n)` / `steps(n, end)`.
    pub fn parse(s: &str) -> Option<Easing> {
        let s = s.trim();
        match s {
            "linear" => return Some(Easing::Linear),
            "ease-out" => return Some(Easing::EaseOut),
            "ease-in-out" => return Some(Easing::EaseInOut),
            _ => {}
        }
        if let Some(inner) = s.strip_prefix("steps(").and_then(|r| r.strip_suffix(')')) {
            let mut parts = inner.split(',').map(str::trim);
            let n: u32 = parts.next()?.parse().ok()?;
            let ok = match parts.next() {
                None | Some("end") | Some("jump-end") => parts.next().is_none(),
                _ => false,
            };
            return (ok && n > 0).then_some(Easing::Steps(n));
        }
        let inner = s.strip_prefix("cubic-bezier(")?.strip_suffix(')')?;
        let v: Vec<f32> = inner.split(',').map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
        (v.len() == 4).then(|| Easing::Bezier(v[0], v[1], v[2], v[3]))
    }

    /// Progress `t` (0..=1) → curve value.
    pub fn apply(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Easing::Linear => t,
            Easing::EaseOut => 1.0 - (1.0 - t) * (1.0 - t),
            Easing::EaseInOut => t * t * (3.0 - 2.0 * t),
            Easing::Steps(n) => {
                let n = n.max(1) as f32;
                (t * n).floor() / n
            }
            Easing::Bezier(x1, y1, x2, y2) => {
                let b = |a: f32, c: f32, s: f32| {
                    let u = 1.0 - s;
                    3.0 * u * u * s * a + 3.0 * u * s * s * c + s * s * s
                };
                // Binary search for parameter s by x(s) = t.
                let (mut lo, mut hi) = (0.0f32, 1.0f32);
                for _ in 0..24 {
                    let mid = (lo + hi) / 2.0;
                    if b(x1, x2, mid) < t {
                        lo = mid
                    } else {
                        hi = mid
                    }
                }
                b(y1, y2, (lo + hi) / 2.0)
            }
        }
    }
}

/// Values that can be interpolated between.
pub trait Lerp: Copy {
    /// Value between `self` (at `t = 0`) and `to` (at `t = 1`).
    fn lerp(self, to: Self, t: f32) -> Self;
}
impl Lerp for f32 {
    fn lerp(self, to: f32, t: f32) -> f32 {
        self + (to - self) * t
    }
}
impl Lerp for Color {
    fn lerp(self, to: Color, t: f32) -> Color {
        Color::lerp(self, to, t)
    }
}

/// Animated value: `set` starts a transition from the current value to the new one,
/// `tick(dt)` advances time (frame-independent; the caller supplies the time).
#[derive(Clone, Copy, Debug)]
pub struct Transition<T: Lerp> {
    from: T,
    to: T,
    elapsed_ms: f32,
    duration_ms: f32,
    easing: Easing,
}

impl<T: Lerp> Transition<T> {
    /// Settled at `v`; later changes take `duration_ms` along `easing`.
    pub fn new(v: T, duration_ms: f32, easing: Easing) -> Self {
        Self { from: v, to: v, elapsed_ms: duration_ms, duration_ms, easing }
    }
    /// Current (eased) value.
    pub fn value(&self) -> T {
        if self.duration_ms <= 0.0 || self.elapsed_ms >= self.duration_ms {
            return self.to;
        }
        self.from.lerp(self.to, self.easing.apply(self.elapsed_ms / self.duration_ms))
    }
    /// Value the transition is heading to.
    pub fn target(&self) -> T {
        self.to
    }
    /// New target; starts from the current value (no jump when interrupted).
    pub fn set(&mut self, to: T) {
        self.from = self.value();
        self.to = to;
        self.elapsed_ms = 0.0;
    }
    /// Instantly, without animation.
    pub fn jump(&mut self, v: T) {
        self.from = v;
        self.to = v;
        self.elapsed_ms = self.duration_ms;
    }
    /// Advances time by `dt_ms` milliseconds.
    pub fn tick(&mut self, dt_ms: f32) {
        self.elapsed_ms = (self.elapsed_ms + dt_ms).min(self.duration_ms);
    }
    /// `true` until the target is reached.
    pub fn is_running(&self) -> bool {
        self.elapsed_ms < self.duration_ms
    }
}

impl Lerp for Oklch {
    fn lerp(self, to: Oklch, t: f32) -> Oklch {
        Oklch::lerp(self, to, t)
    }
}

/// Multi-stop gradient evaluated in perceptual [`Oklch`] space (no muddy grey midpoints).
#[derive(Clone, Debug, PartialEq)]
pub struct OklchGradient {
    stops: Vec<(f32, Oklch)>,
}

impl OklchGradient {
    /// Creates a two-stop OKLCH gradient between `start` (`0.0`) and `end` (`1.0`).
    pub fn two_stop(start: Color, end: Color) -> Self {
        Self { stops: vec![(0.0, start.to_oklch()), (1.0, end.to_oklch())] }
    }

    /// Creates a gradient from `(position_0_to_1, Oklch)` stops (sorted and clamped automatically).
    pub fn from_stops(mut stops: Vec<(f32, Oklch)>) -> Self {
        for (pos, _) in &mut stops {
            *pos = pos.clamp(0.0, 1.0);
        }
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        Self { stops }
    }

    /// Samples the gradient at `t` in `0.0..=1.0` as [`Oklch`].
    pub fn sample_oklch(&self, t: f32) -> Oklch {
        let Some(&(_, first)) = self.stops.first() else {
            return Oklch::default();
        };
        let t = t.clamp(0.0, 1.0);
        for window in self.stops.windows(2) {
            let (t0, c0) = window[0];
            let (t1, c1) = window[1];
            if t <= t1 {
                let span = t1 - t0;
                let local = if span <= 1e-6 { 0.0 } else { (t - t0) / span };
                return c0.lerp(c1, local);
            }
        }
        self.stops.last().map_or(first, |&(_, last)| last)
    }

    /// Samples the gradient at `t` in `0.0..=1.0` as gamut-mapped 8-bit sRGB [`Color`].
    pub fn sample_color(&self, t: f32) -> Color {
        self.sample_oklch(t).to_color()
    }
}
