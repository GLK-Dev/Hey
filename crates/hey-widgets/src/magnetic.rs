// Copyright (c) Vitaly Golik (mjojo)

//! Magnetic morphing pointer reticle for compact interactive icons (toolbar and icon buttons).

use hey_core::{Point, Rect};
use hey_draw::{DisplayList, DrawCmd};
use hey_motion::{Motion, Spring};

/// Opt-in magnetic pull for a node (see [`crate::View::magnetic`] and [`crate::Ui::set_magnetic`]).
///
/// While the pointer is within `reach` logical px of the node, its painted subtree is pulled
/// toward the pointer by at most `max_pull` px on a spring, and a soft aura wraps the node,
/// leaning further toward the pointer. Only painting moves: layout rects and hit-testing are
/// untouched, so the clickable area never shifts under the cursor. Bypassed under reduced motion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MagneticReticle {
    pub(crate) max_pull: f32,
    pub(crate) reach: f32,
    pub(crate) aura: bool,
    pub(crate) aura_pad: f32,
    pub(crate) spring: Spring,
}

impl Default for MagneticReticle {
    fn default() -> Self {
        Self { max_pull: 2.5, reach: 10.0, aura: true, aura_pad: 4.0, spring: Spring::from_response(0.22, 0.78) }
    }
}

impl MagneticReticle {
    /// Default reticle: 2.5 px pull, 10 px reach, aura on.
    pub fn new() -> Self {
        Self::default()
    }

    /// Maximum content displacement in logical px (clamped to `0..=8`; the design range is 2–3).
    pub fn max_pull(mut self, px: f32) -> Self {
        self.max_pull = if px.is_finite() { px.clamp(0.0, 8.0) } else { 2.5 };
        self
    }

    /// Distance in logical px around the node where the pull starts (clamped to `0..=64`).
    pub fn reach(mut self, px: f32) -> Self {
        self.reach = if px.is_finite() { px.clamp(0.0, 64.0) } else { 10.0 };
        self
    }

    /// Shows or hides the aura behind the node.
    pub fn aura(mut self, on: bool) -> Self {
        self.aura = on;
        self
    }

    /// Padding of the aura around the node in logical px.
    pub fn aura_pad(mut self, px: f32) -> Self {
        self.aura_pad = if px.is_finite() { px.clamp(0.0, 32.0) } else { 4.0 };
        self
    }

    /// Spring that carries the pull and the aura.
    pub fn spring(mut self, spring: Spring) -> Self {
        self.spring = spring;
        self
    }

    /// Target pull for a pointer at `p` over a node at `rect` (`None` = outside reach).
    pub(crate) fn pull_for(&self, rect: Rect, p: Point) -> Option<Point> {
        let (hw, hh) = (rect.w / 2.0 + self.reach, rect.h / 2.0 + self.reach);
        let (cx, cy) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        let (nx, ny) = ((p.x - cx) / hw.max(1e-3), (p.y - cy) / hh.max(1e-3));
        if nx.abs() > 1.0 || ny.abs() > 1.0 {
            return None;
        }
        let len = (nx * nx + ny * ny).sqrt();
        let k = if len > 1.0 { 1.0 / len } else { 1.0 };
        Some(Point::new(nx * k * self.max_pull, ny * k * self.max_pull))
    }
}

/// Spring state of one magnetic node.
#[derive(Clone, Debug)]
pub(crate) struct MagnetState {
    pub(crate) spec: MagneticReticle,
    pub(crate) dx: Motion<f32>,
    pub(crate) dy: Motion<f32>,
    pub(crate) aura: Motion<f32>,
}

impl MagnetState {
    pub(crate) fn new(spec: MagneticReticle) -> Self {
        let m = |v: f32| Motion::new(v).with_spring(spec.spring).with_rest(0.01, 0.05);
        Self { spec, dx: m(0.0), dy: m(0.0), aura: m(0.0) }
    }

    pub(crate) fn set_spec(&mut self, spec: MagneticReticle) {
        self.spec = spec;
        for m in [&mut self.dx, &mut self.dy, &mut self.aura] {
            m.spring = spec.spring;
        }
    }

    /// Retargets from the pointer; `true` when a target changed.
    pub(crate) fn aim(&mut self, rect: Rect, pointer: Option<Point>, reduced: bool) -> bool {
        let pull = if reduced { None } else { pointer.and_then(|p| self.spec.pull_for(rect, p)) };
        let (tx, ty, ta) = match pull {
            Some(d) => (d.x, d.y, 1.0),
            None => (0.0, 0.0, 0.0),
        };
        let changed = self.dx.target() != tx || self.dy.target() != ty || self.aura.target() != ta;
        if reduced {
            self.dx.jump(0.0);
            self.dy.jump(0.0);
            self.aura.jump(0.0);
        } else {
            self.dx.set_target(tx);
            self.dy.set_target(ty);
            self.aura.set_target(ta);
        }
        changed
    }

    pub(crate) fn tick(&mut self, dt_ms: f32) {
        self.dx.tick(dt_ms);
        self.dy.tick(dt_ms);
        self.aura.tick(dt_ms);
    }

    pub(crate) fn settled(&self) -> bool {
        self.dx.is_settled() && self.dy.is_settled() && self.aura.is_settled()
    }

    pub(crate) fn offset(&self) -> Point {
        Point::new(self.dx.value(), self.dy.value())
    }

    /// Paints the aura (if visible) for a node at `rect` and returns the content offset.
    pub(crate) fn paint_aura(&self, rect: Rect, color: hey_core::Color, chamfer: f32, out: &mut DisplayList) -> Point {
        let off = self.offset();
        let a = self.aura.value().clamp(0.0, 1.0);
        if self.spec.aura && a > 0.01 {
            // The aura leans further than the content so it reads as wrapping around the cursor side.
            let pad = self.spec.aura_pad * (0.6 + 0.4 * a);
            let r = Rect::new(rect.x - pad + off.x * 1.6, rect.y - pad + off.y * 1.6, rect.w + 2.0 * pad, rect.h + 2.0 * pad);
            let alpha = (color.a as f32 * 0.16 * a).round() as u8;
            out.push(DrawCmd::Rect { rect: r, fill: color.with_alpha(alpha), border: None, chamfer, shadow: None });
        }
        off
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pull_is_bounded_and_points_at_the_cursor() {
        let m = MagneticReticle::new().max_pull(3.0).reach(10.0);
        let r = Rect::new(0.0, 0.0, 20.0, 20.0);
        assert_eq!(m.pull_for(r, Point::new(10.0, 10.0)), Some(Point::new(0.0, 0.0)));
        let p = m.pull_for(r, Point::new(25.0, 10.0)).unwrap();
        assert!(p.x > 0.0 && p.y == 0.0 && p.x <= 3.0);
        let corner = m.pull_for(r, Point::new(29.0, 29.0)).unwrap();
        assert!((corner.x * corner.x + corner.y * corner.y).sqrt() <= 3.0 + 1e-4);
        assert_eq!(m.pull_for(r, Point::new(31.0, 10.0)), None);
    }

    #[test]
    fn reduced_motion_jumps_to_rest() {
        let mut s = MagnetState::new(MagneticReticle::new());
        let r = Rect::new(0.0, 0.0, 20.0, 20.0);
        assert!(s.aim(r, Some(Point::new(24.0, 10.0)), false));
        s.tick(500.0);
        assert!(s.offset().x > 0.0);
        s.aim(r, Some(Point::new(24.0, 10.0)), true);
        assert_eq!(s.offset(), Point::new(0.0, 0.0));
        assert!(s.settled());
    }
}
