// Copyright (c) Vitaly Golik (mjojo)

//! Declarative scroll-driven and viewport entry/exit timelines (`ScrollTimeline`, `ViewTimeline`).
//!
//! Binds [`Transform2D`] (scale, parallax, rotation), [`DrawCmd::PushLayer`] group opacity,
//! optical [`DrawCmd::Material`] blur & refraction, and OpenType [`crate::VariableAxis`] typography
//! directly to normalized scroll progress `0.0..=1.0` without `Msg` round-trips or timer jitter.

use hey_core::{Key, Point, Rect};
use hey_draw::Transform2D;
use hey_layout::Axis;
use hey_style::Easing;

/// Viewport intersection range tracked by a [`ViewTimeline`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ViewTimelinePhase {
    /// Full traversal: `0.0` when the leading edge touches the viewport's trailing edge, `0.5` when
    /// centered, and `1.0` when the trailing edge exits the viewport's leading edge.
    #[default]
    Cover,
    /// Entry phase: `0.0` at first contact with the trailing edge to `1.0` once fully inside.
    Enter,
    /// Containment phase: `0.0..=1.0` while completely contained inside the scrollport.
    Contain,
    /// Exit phase: `0.0` when starting to cross the leading edge to `1.0` when completely out.
    Exit,
}

/// Visual property channels driven by normalized timeline progress `t in 0.0..=1.0`.
#[derive(Clone, Debug, PartialEq)]
pub struct TimelineEffects {
    pub(crate) range_start: f32,
    pub(crate) range_end: f32,
    pub(crate) easing: Easing,
    pub(crate) scale_x: Option<(f32, f32)>,
    pub(crate) scale_y: Option<(f32, f32)>,
    pub(crate) parallax: Option<(Point, Point)>,
    pub(crate) rotate_rad: Option<(f32, f32)>,
    pub(crate) opacity: Option<(f32, f32)>,
    pub(crate) material_blur: Option<(f32, f32)>,
    pub(crate) material_refraction: Option<(f32, f32)>,
    pub(crate) variable_axes: Vec<([u8; 4], f32, f32)>,
}

impl Default for TimelineEffects {
    fn default() -> Self {
        Self {
            range_start: 0.0,
            range_end: 1.0,
            easing: Easing::Linear,
            scale_x: None,
            scale_y: None,
            parallax: None,
            rotate_rad: None,
            opacity: None,
            material_blur: None,
            material_refraction: None,
            variable_axes: Vec::new(),
        }
    }
}

impl TimelineEffects {
    pub(crate) fn map_progress(&self, raw_t: f32) -> f32 {
        let raw = if raw_t.is_finite() { raw_t.clamp(0.0, 1.0) } else { 0.0 };
        let span = self.range_end - self.range_start;
        let windowed = if span.abs() <= 1e-6 {
            if raw >= self.range_end {
                1.0
            } else {
                0.0
            }
        } else {
            ((raw - self.range_start) / span).clamp(0.0, 1.0)
        };
        self.easing.apply(windowed).clamp(0.0, 1.0)
    }

    pub(crate) fn eval_opacity(&self, t: f32) -> f32 {
        match self.opacity {
            Some((a, b)) => (a + (b - a) * t).clamp(0.0, 1.0),
            None => 1.0,
        }
    }

    pub(crate) fn eval_transform(&self, t: f32, rect: Rect, reduced_motion: bool) -> Option<Transform2D> {
        if reduced_motion {
            return None;
        }
        let lerp = |a: f32, b: f32| a + (b - a) * t;
        let sx = self.scale_x.map_or(1.0, |(a, b)| lerp(a, b).max(0.001));
        let sy = self.scale_y.map_or(1.0, |(a, b)| lerp(a, b).max(0.001));
        let (dx, dy) = self.parallax.map_or((0.0, 0.0), |(a, b)| (lerp(a.x, b.x), lerp(a.y, b.y)));
        let rot = self.rotate_rad.map_or(0.0, |(a, b)| lerp(a, b));

        let has_scale = (sx - 1.0).abs() > 1e-4 || (sy - 1.0).abs() > 1e-4;
        let has_trans = dx.abs() > 1e-3 || dy.abs() > 1e-3;
        let has_rot = rot.abs() > 1e-4;
        if !has_scale && !has_trans && !has_rot {
            return None;
        }

        let center = Point::new(rect.x + rect.w * 0.5, rect.y + rect.h * 0.5);
        let mut xf = Transform2D::IDENTITY;
        if has_trans {
            xf = xf.then(Transform2D::translate(dx, dy));
        }
        if has_rot {
            xf = xf.then(Transform2D::rotate_around(rot, center));
        }
        if has_scale {
            xf = xf.then(Transform2D::scale_around(sx, sy, center));
        }
        Some(xf)
    }

    pub(crate) fn eval_material(&self, t: f32) -> (Option<f32>, Option<f32>) {
        let lerp = |a: f32, b: f32| a + (b - a) * t;
        (self.material_blur.map(|(a, b)| lerp(a, b).max(0.0)), self.material_refraction.map(|(a, b)| lerp(a, b)))
    }

    pub(crate) fn eval_axes(&self, t: f32) -> Vec<([u8; 4], f32)> {
        self.variable_axes.iter().map(|&(tag, a, b)| (tag, a + (b - a) * t)).collect()
    }
}

/// Declarative scroll-progress timeline (`0.0..=1.0`) bound to an enclosing (or keyed) scroll container.
#[derive(Clone, Debug, PartialEq)]
pub struct ScrollTimeline {
    pub(crate) source_key: Option<Key>,
    pub(crate) axis: Axis,
    pub(crate) effects: TimelineEffects,
}

impl Default for ScrollTimeline {
    fn default() -> Self {
        Self::new()
    }
}

impl ScrollTimeline {
    /// Tracks vertical (`Axis::Column`) scroll progress `0.0..=1.0` of the nearest scrollable ancestor.
    pub fn new() -> Self {
        Self { source_key: None, axis: Axis::Column, effects: TimelineEffects::default() }
    }

    /// Tracks horizontal (`Axis::Row`) scroll progress `0.0..=1.0` of the nearest scrollable ancestor.
    pub fn horizontal() -> Self {
        Self::new().axis(Axis::Row)
    }

    /// Tracks scroll progress of a specific scroll container identified by `key`.
    pub fn for_key(key: impl Into<Key>) -> Self {
        Self { source_key: Some(key.into()), axis: Axis::Column, effects: TimelineEffects::default() }
    }

    /// Selects the scroll axis (`Axis::Column` or `Axis::Row`).
    pub fn axis(mut self, axis: Axis) -> Self {
        self.axis = axis;
        self
    }

    /// Restricts active interpolation to normalized scroll sub-range `start..=end` (`0.0..=1.0`).
    pub fn range(mut self, start: f32, end: f32) -> Self {
        self.effects.range_start = start.clamp(0.0, 1.0);
        self.effects.range_end = end.clamp(0.0, 1.0);
        self
    }

    /// Applies an [`Easing`] curve to the mapped `0.0..=1.0` progress.
    pub fn easing(mut self, easing: Easing) -> Self {
        self.effects.easing = easing;
        self
    }

    /// Uniformly scales the subtree around its center from `from` at `0.0` to `to` at `1.0`.
    pub fn scale(mut self, from: f32, to: f32) -> Self {
        self.effects.scale_x = Some((from, to));
        self.effects.scale_y = Some((from, to));
        self
    }

    /// Non-uniformly scales `(sx, sy)` around the subtree center across `0.0..=1.0`.
    pub fn scale_xy(mut self, from: (f32, f32), to: (f32, f32)) -> Self {
        self.effects.scale_x = Some((from.0, to.0));
        self.effects.scale_y = Some((from.1, to.1));
        self
    }

    /// Applies 2D parallax translation offset from `from` to `to` in logical pixels.
    pub fn parallax(mut self, from: Point, to: Point) -> Self {
        self.effects.parallax = Some((from, to));
        self
    }

    /// Applies vertical parallax translation from `from_y` to `to_y` in logical pixels.
    pub fn parallax_y(self, from_y: f32, to_y: f32) -> Self {
        self.parallax(Point::new(0.0, from_y), Point::new(0.0, to_y))
    }

    /// Rotates the subtree around its center from `from_rad` to `to_rad`.
    pub fn rotate(mut self, from_rad: f32, to_rad: f32) -> Self {
        self.effects.rotate_rad = Some((from_rad, to_rad));
        self
    }

    /// Modulates isolated [`hey_draw::DrawCmd::PushLayer`] group opacity from `from` to `to`.
    pub fn opacity(mut self, from: f32, to: f32) -> Self {
        self.effects.opacity = Some((from, to));
        self
    }

    /// Modulates optical `Material` / `MaterialGroup` backdrop blur radius from `from_px` to `to_px`.
    pub fn material_blur(mut self, from_px: f32, to_px: f32) -> Self {
        self.effects.material_blur = Some((from_px, to_px));
        self
    }

    /// Modulates optical `Material` / `MaterialGroup` lens refraction displacement from `from_px` to `to_px`.
    pub fn material_refraction(mut self, from_px: f32, to_px: f32) -> Self {
        self.effects.material_refraction = Some((from_px, to_px));
        self
    }

    /// Binds an OpenType variation axis `tag` (such as `*b"wght"` or `*b"wdth"`) for descendant
    /// [`crate::VariableLabel`]s across `from..=to`.
    pub fn variable_axis(mut self, tag: [u8; 4], from: f32, to: f32) -> Self {
        self.effects.variable_axes.push((tag, from, to));
        self
    }

    /// Shorthand binding OpenType font weight (`*b"wght"`) from `from` to `to`.
    pub fn font_weight(self, from: f32, to: f32) -> Self {
        self.variable_axis(*b"wght", from, to)
    }

    /// Shorthand binding OpenType font width (`*b"wdth"`) from `from` to `to`.
    pub fn font_width(self, from: f32, to: f32) -> Self {
        self.variable_axis(*b"wdth", from, to)
    }
}

/// Declarative viewport entry/exit timeline (`0.0..=1.0`) driven by a node's intersection with its scrollport.
#[derive(Clone, Debug, PartialEq)]
pub struct ViewTimeline {
    pub(crate) phase: ViewTimelinePhase,
    pub(crate) axis: Axis,
    pub(crate) effects: TimelineEffects,
}

impl Default for ViewTimeline {
    fn default() -> Self {
        Self::new()
    }
}

impl ViewTimeline {
    /// Creates a vertical [`ViewTimelinePhase::Cover`] timeline (`0.0` entering bottom -> `1.0` exiting top).
    pub fn new() -> Self {
        Self { phase: ViewTimelinePhase::Cover, axis: Axis::Column, effects: TimelineEffects::default() }
    }

    /// Creates a [`ViewTimeline`] tracking a specific [`ViewTimelinePhase`].
    pub fn phase(phase: ViewTimelinePhase) -> Self {
        Self { phase, axis: Axis::Column, effects: TimelineEffects::default() }
    }

    /// Selects the intersection axis (`Axis::Column` or `Axis::Row`).
    pub fn axis(mut self, axis: Axis) -> Self {
        self.axis = axis;
        self
    }

    /// Restricts active interpolation to normalized sub-range `start..=end` (`0.0..=1.0`).
    pub fn range(mut self, start: f32, end: f32) -> Self {
        self.effects.range_start = start.clamp(0.0, 1.0);
        self.effects.range_end = end.clamp(0.0, 1.0);
        self
    }

    /// Applies an [`Easing`] curve to the mapped `0.0..=1.0` progress.
    pub fn easing(mut self, easing: Easing) -> Self {
        self.effects.easing = easing;
        self
    }

    /// Uniformly scales the subtree around its center from `from` at `0.0` to `to` at `1.0`.
    pub fn scale(mut self, from: f32, to: f32) -> Self {
        self.effects.scale_x = Some((from, to));
        self.effects.scale_y = Some((from, to));
        self
    }

    /// Non-uniformly scales `(sx, sy)` around the subtree center across `0.0..=1.0`.
    pub fn scale_xy(mut self, from: (f32, f32), to: (f32, f32)) -> Self {
        self.effects.scale_x = Some((from.0, to.0));
        self.effects.scale_y = Some((from.1, to.1));
        self
    }

    /// Applies 2D parallax translation offset from `from` to `to` in logical pixels.
    pub fn parallax(mut self, from: Point, to: Point) -> Self {
        self.effects.parallax = Some((from, to));
        self
    }

    /// Applies vertical parallax translation from `from_y` to `to_y` in logical pixels.
    pub fn parallax_y(self, from_y: f32, to_y: f32) -> Self {
        self.parallax(Point::new(0.0, from_y), Point::new(0.0, to_y))
    }

    /// Rotates the subtree around its center from `from_rad` to `to_rad`.
    pub fn rotate(mut self, from_rad: f32, to_rad: f32) -> Self {
        self.effects.rotate_rad = Some((from_rad, to_rad));
        self
    }

    /// Modulates isolated [`hey_draw::DrawCmd::PushLayer`] group opacity from `from` to `to`.
    pub fn opacity(mut self, from: f32, to: f32) -> Self {
        self.effects.opacity = Some((from, to));
        self
    }

    /// Modulates optical `Material` / `MaterialGroup` backdrop blur radius from `from_px` to `to_px`.
    pub fn material_blur(mut self, from_px: f32, to_px: f32) -> Self {
        self.effects.material_blur = Some((from_px, to_px));
        self
    }

    /// Modulates optical `Material` / `MaterialGroup` lens refraction displacement from `from_px` to `to_px`.
    pub fn material_refraction(mut self, from_px: f32, to_px: f32) -> Self {
        self.effects.material_refraction = Some((from_px, to_px));
        self
    }

    /// Binds an OpenType variation axis `tag` for descendant [`crate::VariableLabel`]s across `from..=to`.
    pub fn variable_axis(mut self, tag: [u8; 4], from: f32, to: f32) -> Self {
        self.effects.variable_axes.push((tag, from, to));
        self
    }

    /// Shorthand binding OpenType font weight (`*b"wght"`) from `from` to `to`.
    pub fn font_weight(self, from: f32, to: f32) -> Self {
        self.variable_axis(*b"wght", from, to)
    }

    /// Shorthand binding OpenType font width (`*b"wdth"`) from `from` to `to`.
    pub fn font_width(self, from: f32, to: f32) -> Self {
        self.variable_axis(*b"wdth", from, to)
    }

    /// Pure intersection solver computing raw `0.0..=1.0` progress of `item` inside `scrollport`.
    pub fn compute_raw_progress(phase: ViewTimelinePhase, axis: Axis, item: Rect, scrollport: Rect) -> f32 {
        let (item_start, item_len, port_start, port_len) = match axis {
            Axis::Column => (item.y, item.h.max(0.0), scrollport.y, scrollport.h.max(0.0)),
            Axis::Row => (item.x, item.w.max(0.0), scrollport.x, scrollport.w.max(0.0)),
        };
        let port_end = port_start + port_len;
        let item_end = item_start + item_len;
        let raw = match phase {
            ViewTimelinePhase::Cover => {
                let span = (port_len + item_len).max(1.0);
                (port_end - item_start) / span
            }
            ViewTimelinePhase::Enter => {
                let span = item_len.min(port_len).max(1.0);
                (port_end - item_start) / span
            }
            ViewTimelinePhase::Contain => {
                let span = (port_len - item_len).abs().max(1.0);
                if item_len <= port_len {
                    (port_end - item_end) / span
                } else {
                    (port_start - item_start) / span
                }
            }
            ViewTimelinePhase::Exit => {
                let span = item_len.min(port_len).max(1.0);
                1.0 - (item_end - port_start) / span
            }
        };
        if raw.is_finite() {
            raw.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum TimelineBinding {
    Scroll(ScrollTimeline),
    View(ViewTimeline),
}
