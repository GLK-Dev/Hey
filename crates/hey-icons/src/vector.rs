// Copyright (c) Vitaly Golik (mjojo)

//! Parametric stroke geometry for state-driven vector icons (`VectorMachine` in `hey-widgets`).
//!
//! A [`VectorPath`] (move/line/quadratic/cubic/close commands in a square icon viewbox) flattens
//! deterministically into an [`Outline`] of polylines. Outlines support Lottie-style
//! [`TrimPath`] draw-on (`start..end` + wrapping `offset` for spinners), arc-length resampling,
//! *Magic Replace* morphing between any two outlines ([`Outline::morph`]), and stroking into
//! anti-aliased capsule [`DrawCmd::Line`]s, so CPU and GPU renderers draw identical pixels without
//! any rasterized assets.

use hey_core::{Color, Point, Rect};
use hey_draw::{BlendMode, DisplayList, DrawCmd};

/// Side of the square icon viewbox used by the built-in [`VectorIcon`] set (Lucide-compatible).
pub const ICON_VIEWBOX: f32 = 24.0;

/// Fixed subdivision count per curve segment, so flattening never depends on the output scale.
const CURVE_STEPS: usize = 16;

/// Number of samples per contour when two outlines are morphed.
pub const MORPH_SAMPLES: usize = 48;

fn lerp_pt(a: Point, b: Point, t: f32) -> Point {
    Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

fn dist(a: Point, b: Point) -> f32 {
    ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt()
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Seg {
    Move(Point),
    Line(Point),
    Cubic(Point, Point, Point),
    Close,
}

/// Resolution-independent vector path in icon viewbox units.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VectorPath {
    segs: Vec<Seg>,
    cursor: Point,
}

impl VectorPath {
    /// Creates an empty path.
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a new contour at `(x, y)`.
    pub fn move_to(mut self, x: f32, y: f32) -> Self {
        self.cursor = Point::new(x, y);
        self.segs.push(Seg::Move(self.cursor));
        self
    }

    /// Straight segment to `(x, y)`.
    pub fn line_to(mut self, x: f32, y: f32) -> Self {
        self.cursor = Point::new(x, y);
        self.segs.push(Seg::Line(self.cursor));
        self
    }

    /// Quadratic Bézier segment through control `(cx, cy)` to `(x, y)` (elevated to a cubic).
    pub fn quad_to(self, cx: f32, cy: f32, x: f32, y: f32) -> Self {
        let p0 = self.cursor;
        let c1 = Point::new(p0.x + 2.0 / 3.0 * (cx - p0.x), p0.y + 2.0 / 3.0 * (cy - p0.y));
        let c2 = Point::new(x + 2.0 / 3.0 * (cx - x), y + 2.0 / 3.0 * (cy - y));
        self.cubic_to(c1.x, c1.y, c2.x, c2.y, x, y)
    }

    /// Cubic Bézier segment with controls `(c1x, c1y)`, `(c2x, c2y)` to `(x, y)`.
    pub fn cubic_to(mut self, c1x: f32, c1y: f32, c2x: f32, c2y: f32, x: f32, y: f32) -> Self {
        self.cursor = Point::new(x, y);
        self.segs.push(Seg::Cubic(Point::new(c1x, c1y), Point::new(c2x, c2y), self.cursor));
        self
    }

    /// Closes the current contour back to its starting point.
    pub fn close(mut self) -> Self {
        self.segs.push(Seg::Close);
        self
    }

    /// Open polyline through `points` as one contour.
    pub fn polyline(mut self, points: &[(f32, f32)]) -> Self {
        for (i, &(x, y)) in points.iter().enumerate() {
            self = if i == 0 { self.move_to(x, y) } else { self.line_to(x, y) };
        }
        self
    }

    /// Closed circle contour starting at its top point and running clockwise (4 cubic arcs).
    pub fn circle(self, cx: f32, cy: f32, r: f32) -> Self {
        const K: f32 = 0.552_284_8;
        let k = r * K;
        self.move_to(cx, cy - r)
            .cubic_to(cx + k, cy - r, cx + r, cy - k, cx + r, cy)
            .cubic_to(cx + r, cy + k, cx + k, cy + r, cx, cy + r)
            .cubic_to(cx - k, cy + r, cx - r, cy + k, cx - r, cy)
            .cubic_to(cx - r, cy - k, cx - k, cy - r, cx, cy - r)
            .close()
    }

    /// Closed axis-aligned rectangle contour with optional corner radius `r`, clockwise from the top-left.
    pub fn rect(self, x: f32, y: f32, w: f32, h: f32, r: f32) -> Self {
        let r = r.clamp(0.0, w.min(h) / 2.0);
        if r <= 0.0 {
            return self.move_to(x, y).line_to(x + w, y).line_to(x + w, y + h).line_to(x, y + h).close();
        }
        let k = r * (1.0 - 0.552_284_8);
        self.move_to(x + r, y)
            .line_to(x + w - r, y)
            .cubic_to(x + w - k, y, x + w, y + k, x + w, y + r)
            .line_to(x + w, y + h - r)
            .cubic_to(x + w, y + h - k, x + w - k, y + h, x + w - r, y + h)
            .line_to(x + r, y + h)
            .cubic_to(x + k, y + h, x, y + h - k, x, y + h - r)
            .line_to(x, y + r)
            .cubic_to(x, y + k, x + k, y, x + r, y)
            .close()
    }

    /// Flattens the path into polylines with a fixed number of steps per curve (scale independent,
    /// bit-for-bit reproducible). Closed contours repeat their first point at the end.
    pub fn flatten(&self) -> Outline {
        let mut contours = Vec::new();
        let mut cur: Option<Contour> = None;
        let mut last = Point::default();
        for seg in &self.segs {
            match *seg {
                Seg::Move(p) => {
                    if let Some(c) = cur.take().filter(|c| c.points.len() > 1) {
                        contours.push(c);
                    }
                    cur = Some(Contour { points: vec![p], closed: false });
                    last = p;
                }
                Seg::Line(p) => {
                    cur.get_or_insert_with(|| Contour { points: vec![last], closed: false }).points.push(p);
                    last = p;
                }
                Seg::Cubic(c1, c2, p) => {
                    let c = cur.get_or_insert_with(|| Contour { points: vec![last], closed: false });
                    let p0 = last;
                    for i in 1..=CURVE_STEPS {
                        let t = i as f32 / CURVE_STEPS as f32;
                        let u = 1.0 - t;
                        let (a, b, cc, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                        c.points.push(Point::new(a * p0.x + b * c1.x + cc * c2.x + d * p.x, a * p0.y + b * c1.y + cc * c2.y + d * p.y));
                    }
                    last = p;
                }
                Seg::Close => {
                    if let Some(mut c) = cur.take() {
                        let first = c.points[0];
                        if c.points.last().is_some_and(|&l| dist(l, first) > 1e-4) {
                            c.points.push(first);
                        } else if let Some(l) = c.points.last_mut() {
                            *l = first;
                        }
                        c.closed = true;
                        last = first;
                        if c.points.len() > 1 {
                            contours.push(c);
                        }
                    }
                }
            }
        }
        if let Some(c) = cur.filter(|c| c.points.len() > 1) {
            contours.push(c);
        }
        Outline { contours }
    }
}

/// One flattened polyline. A closed contour ends with a copy of its first point.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contour {
    /// Polyline vertices in icon viewbox units.
    pub points: Vec<Point>,
    /// True when the source contour was closed (`Z`).
    pub closed: bool,
}

impl Contour {
    /// Arc length of the polyline.
    pub fn length(&self) -> f32 {
        self.points.windows(2).map(|w| dist(w[0], w[1])).sum()
    }

    /// Mean of the vertices (the closing duplicate is ignored), used as a collapse point.
    pub fn centroid(&self) -> Point {
        let pts = if self.closed && self.points.len() > 1 { &self.points[..self.points.len() - 1] } else { &self.points[..] };
        if pts.is_empty() {
            return Point::default();
        }
        let (sx, sy) = pts.iter().fold((0.0, 0.0), |(x, y), p| (x + p.x, y + p.y));
        Point::new(sx / pts.len() as f32, sy / pts.len() as f32)
    }

    /// Point at arc length `s` (clamped to the contour).
    pub fn point_at(&self, s: f32) -> Point {
        let mut acc = 0.0;
        for w in self.points.windows(2) {
            let l = dist(w[0], w[1]);
            if acc + l >= s {
                let t = if l > 0.0 { ((s - acc) / l).clamp(0.0, 1.0) } else { 0.0 };
                return lerp_pt(w[0], w[1], t);
            }
            acc += l;
        }
        self.points.last().copied().unwrap_or_default()
    }

    /// Sub-polyline between arc lengths `s0 <= s1` (both clamped to the contour).
    pub fn slice(&self, s0: f32, s1: f32) -> Contour {
        let total = self.length();
        let (s0, s1) = (s0.clamp(0.0, total), s1.clamp(0.0, total));
        let mut pts = vec![self.point_at(s0)];
        let mut acc = 0.0;
        for w in self.points.windows(2) {
            acc += dist(w[0], w[1]);
            if acc > s0 && acc < s1 {
                pts.push(w[1]);
            }
        }
        pts.push(self.point_at(s1));
        Contour { points: pts, closed: false }
    }

    /// `n >= 2` points evenly spaced by arc length (a degenerate contour repeats its point).
    pub fn resample(&self, n: usize) -> Contour {
        let n = n.max(2);
        let total = self.length();
        let points = (0..n).map(|i| self.point_at(total * i as f32 / (n - 1) as f32)).collect();
        Contour { points, closed: self.closed }
    }
}

/// Lottie-style trim window over normalized arc length.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrimPath {
    /// Normalized start `0.0..=1.0`.
    pub start: f32,
    /// Normalized end `0.0..=1.0` (`end <= start` draws nothing).
    pub end: f32,
    /// Rotation of the window in turns; the window wraps around the end of the path (spinners).
    pub offset: f32,
    /// Trim every contour on its own (`true`) or the whole outline as one sequential path (`false`).
    pub individually: bool,
}

impl Default for TrimPath {
    fn default() -> Self {
        Self { start: 0.0, end: 1.0, offset: 0.0, individually: false }
    }
}

impl TrimPath {
    /// Window `start..end` without offset, trimming the outline as one sequential path.
    pub fn new(start: f32, end: f32) -> Self {
        Self { start, end, ..Self::default() }
    }

    /// Rotates the window by `turns` (wrapping).
    pub fn offset(mut self, turns: f32) -> Self {
        self.offset = turns;
        self
    }

    /// Trims every contour on its own instead of the outline as one path.
    pub fn individually(mut self, on: bool) -> Self {
        self.individually = on;
        self
    }

    /// Normalized ranges in `0.0..=1.0` after applying the offset (at most two when wrapping).
    pub fn ranges(&self) -> Vec<(f32, f32)> {
        let fin = |v: f32, d: f32| if v.is_finite() { v } else { d };
        let (s, e) = (fin(self.start, 0.0).clamp(0.0, 1.0), fin(self.end, 1.0).clamp(0.0, 1.0));
        if e - s <= 1e-6 {
            return Vec::new();
        }
        if e - s >= 1.0 - 1e-6 {
            return vec![(0.0, 1.0)];
        }
        let o = fin(self.offset, 0.0).rem_euclid(1.0);
        let (a, b) = (s + o, e + o);
        if b <= 1.0 {
            vec![(a, b)]
        } else if a >= 1.0 {
            vec![(a - 1.0, b - 1.0)]
        } else {
            vec![(a, 1.0), (0.0, b - 1.0)]
        }
    }
}

/// A set of flattened contours in icon viewbox units.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outline {
    /// Polylines in drawing order.
    pub contours: Vec<Contour>,
}

impl From<VectorPath> for Outline {
    fn from(p: VectorPath) -> Self {
        p.flatten()
    }
}

impl Outline {
    /// Total arc length of all contours.
    pub fn length(&self) -> f32 {
        self.contours.iter().map(Contour::length).sum()
    }

    /// Applies a trim window ([`TrimPath`]) and returns the visible pieces.
    pub fn trim(&self, trim: TrimPath) -> Outline {
        let ranges = trim.ranges();
        if ranges == [(0.0, 1.0)] {
            return self.clone();
        }
        let mut out = Vec::new();
        if trim.individually {
            for c in &self.contours {
                let l = c.length();
                for &(a, b) in &ranges {
                    out.push(c.slice(a * l, b * l));
                }
            }
        } else {
            let total = self.length();
            let mut acc = 0.0;
            for c in &self.contours {
                let l = c.length();
                for &(a, b) in &ranges {
                    let (s0, s1) = ((a * total - acc).max(0.0), (b * total - acc).min(l));
                    if s1 > s0 {
                        out.push(c.slice(s0, s1));
                    }
                }
                acc += l;
            }
        }
        out.retain(|c| c.length() > 1e-4);
        Outline { contours: out }
    }

    /// Maps every vertex through `f`.
    pub fn map(&self, f: impl Fn(Point) -> Point) -> Outline {
        Outline {
            contours: self
                .contours
                .iter()
                .map(|c| Contour { points: c.points.iter().map(|&p| f(p)).collect(), closed: c.closed })
                .collect(),
        }
    }

    /// Axis-aligned bounds of all vertices (`None` when empty).
    pub fn bounds(&self) -> Option<Rect> {
        let mut it = self.contours.iter().flat_map(|c| c.points.iter());
        let first = *it.next()?;
        let (mut x0, mut y0, mut x1, mut y1) = (first.x, first.y, first.x, first.y);
        for p in it {
            x0 = x0.min(p.x);
            y0 = y0.min(p.y);
            x1 = x1.max(p.x);
            y1 = y1.max(p.y);
        }
        Some(Rect::new(x0, y0, x1 - x0, y1 - y0))
    }

    /// *Magic Replace* morph from `a` (`t = 0`) to `b` (`t = 1`). Contours pair up by index and are
    /// resampled to [`MORPH_SAMPLES`] points by arc length; a contour without a partner collapses
    /// into (or grows out of) its own centroid. Closed pairs are rotated to the best-matching start
    /// point so shapes do not twist. `t` outside `0..=1` extrapolates (spring overshoot).
    pub fn morph(a: &Outline, b: &Outline, t: f32) -> Outline {
        let t = if t.is_finite() { t } else { 1.0 };
        if t == 0.0 {
            return a.clone();
        }
        if (t - 1.0).abs() <= f32::EPSILON {
            return b.clone();
        }
        let n = a.contours.len().max(b.contours.len());
        let mut contours = Vec::with_capacity(n);
        for i in 0..n {
            let (ca, cb) = match (a.contours.get(i), b.contours.get(i)) {
                (Some(x), Some(y)) => (x.resample(MORPH_SAMPLES), align_start(x, &y.resample(MORPH_SAMPLES))),
                (Some(x), None) => {
                    let x = x.resample(MORPH_SAMPLES);
                    let c = x.centroid();
                    let dot = Contour { points: vec![c; MORPH_SAMPLES], closed: x.closed };
                    (x, dot)
                }
                (None, Some(y)) => {
                    let y = y.resample(MORPH_SAMPLES);
                    let c = y.centroid();
                    (Contour { points: vec![c; MORPH_SAMPLES], closed: y.closed }, y)
                }
                (None, None) => continue,
            };
            let points = ca.points.iter().zip(&cb.points).map(|(&p, &q)| lerp_pt(p, q, t)).collect();
            contours.push(Contour { points, closed: if t < 0.5 { ca.closed } else { cb.closed } });
        }
        contours.retain(|c| c.length() > 1e-4);
        Outline { contours }
    }

    /// Strokes the outline into `out` as round-capped capsule lines. The `viewbox`-sized icon square
    /// is fitted (centered, aspect preserved) into `rect`; `width` is in viewbox units. A translucent
    /// `color` is drawn opaque inside a group layer so overlapping joints do not darken.
    pub fn stroke(&self, rect: Rect, viewbox: f32, width: f32, color: Color, out: &mut DisplayList) {
        if viewbox <= 0.0 || color.a == 0 || width.is_nan() || width <= 0.0 {
            return;
        }
        let k = rect.w.min(rect.h) / viewbox;
        let (ox, oy) = (rect.x + (rect.w - viewbox * k) / 2.0, rect.y + (rect.h - viewbox * k) / 2.0);
        let map = |p: Point| Point::new(ox + p.x * k, oy + p.y * k);
        let layered = color.a < 255;
        if layered {
            out.push(DrawCmd::PushLayer { opacity: color.a as f32 / 255.0, blend: BlendMode::Normal });
        }
        let c = color.with_alpha(255);
        let w = width * k;
        for contour in &self.contours {
            for seg in contour.points.windows(2) {
                let (a, b) = (map(seg[0]), map(seg[1]));
                if a.x.is_finite() && a.y.is_finite() && b.x.is_finite() && b.y.is_finite() {
                    out.push(DrawCmd::Line { a, b, width: w, color: c });
                }
            }
        }
        if layered {
            out.push(DrawCmd::PopLayer);
        }
    }
}

/// Rotates closed `b` (already resampled) so its start lines up with `a`'s start, minimizing the
/// summed vertex distance; open contours may be reversed instead.
fn align_start(a: &Contour, b: &Contour) -> Contour {
    let ra = a.resample(MORPH_SAMPLES);
    let cost = |pts: &[Point]| -> f32 { ra.points.iter().zip(pts).map(|(&p, &q)| (p.x - q.x).powi(2) + (p.y - q.y).powi(2)).sum() };
    if b.closed && ra.closed {
        // The ring without its closing duplicate, rotated, then closed again.
        let ring = &b.points[..b.points.len() - 1];
        let m = ring.len();
        let mut best = (cost(&b.points), 0usize);
        let mut buf = Vec::with_capacity(m + 1);
        for r in 1..m {
            buf.clear();
            buf.extend(ring[r..].iter().chain(&ring[..r]).copied());
            buf.push(buf[0]);
            let c = cost(&buf);
            if c < best.0 {
                best = (c, r);
            }
        }
        if best.1 == 0 {
            return b.clone();
        }
        let mut pts: Vec<Point> = ring[best.1..].iter().chain(&ring[..best.1]).copied().collect();
        pts.push(pts[0]);
        // Rotating a ring sampled at `m` intervals keeps the spacing, so no resample is needed.
        return Contour { points: pts, closed: true };
    }
    if !b.closed && !ra.closed {
        let rev: Vec<Point> = b.points.iter().rev().copied().collect();
        if cost(&rev) < cost(&b.points) {
            return Contour { points: rev, closed: false };
        }
    }
    b.clone()
}

/// Built-in stroke icons in a [`ICON_VIEWBOX`] square, designed for 2-unit strokes and morphing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum VectorIcon {
    /// Right-pointing play triangle.
    Play,
    /// Two vertical pause bars.
    Pause,
    /// Three horizontal bars (hamburger).
    Menu,
    /// Diagonal cross.
    Close,
    /// Check mark.
    Check,
    /// Two overlapping rounded sheets.
    Copy,
    /// Plus sign.
    Plus,
    /// Minus sign.
    Minus,
    /// Chevron pointing to the end (right).
    ChevronRight,
    /// Chevron pointing down.
    ChevronDown,
    /// Arrow pointing to the end (right).
    ArrowRight,
    /// Full circle (progress rings and spinners via [`TrimPath`]).
    Ring,
}

impl VectorIcon {
    /// The icon's source path.
    pub fn path(self) -> VectorPath {
        let p = VectorPath::new();
        match self {
            VectorIcon::Play => p.polyline(&[(7.0, 4.0), (19.0, 12.0), (7.0, 20.0)]).close(),
            VectorIcon::Pause => p.polyline(&[(8.0, 5.0), (8.0, 19.0)]).polyline(&[(16.0, 5.0), (16.0, 19.0)]),
            VectorIcon::Menu => {
                p.polyline(&[(4.0, 6.0), (20.0, 6.0)]).polyline(&[(4.0, 12.0), (20.0, 12.0)]).polyline(&[(4.0, 18.0), (20.0, 18.0)])
            }
            VectorIcon::Close => p.polyline(&[(6.0, 6.0), (18.0, 18.0)]).polyline(&[(18.0, 6.0), (6.0, 18.0)]),
            VectorIcon::Check => p.polyline(&[(5.0, 12.5), (10.0, 17.5), (19.5, 7.0)]),
            VectorIcon::Copy => p.rect(9.0, 9.0, 12.0, 12.0, 2.0).polyline(&[(5.0, 15.0), (5.0, 5.0), (15.0, 5.0)]),
            VectorIcon::Plus => p.polyline(&[(12.0, 5.0), (12.0, 19.0)]).polyline(&[(5.0, 12.0), (19.0, 12.0)]),
            VectorIcon::Minus => p.polyline(&[(5.0, 12.0), (19.0, 12.0)]),
            VectorIcon::ChevronRight => p.polyline(&[(9.0, 6.0), (15.0, 12.0), (9.0, 18.0)]),
            VectorIcon::ChevronDown => p.polyline(&[(6.0, 9.0), (12.0, 15.0), (18.0, 9.0)]),
            VectorIcon::ArrowRight => p.polyline(&[(5.0, 12.0), (19.0, 12.0)]).polyline(&[(13.0, 6.0), (19.0, 12.0), (13.0, 18.0)]),
            VectorIcon::Ring => p.circle(12.0, 12.0, 9.0),
        }
    }

    /// The icon flattened into an [`Outline`].
    pub fn outline(self) -> Outline {
        self.path().flatten()
    }
}

impl From<VectorIcon> for Outline {
    fn from(i: VectorIcon) -> Self {
        i.outline()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f32, b: f32, eps: f32) -> bool {
        (a - b).abs() <= eps
    }

    #[test]
    fn flatten_is_deterministic_and_closes() {
        let a = VectorIcon::Ring.outline();
        assert_eq!(a, VectorIcon::Ring.outline());
        assert_eq!(a.contours.len(), 1);
        let c = &a.contours[0];
        assert!(c.closed);
        assert_eq!(c.points.first(), c.points.last());
        // Polygonal circumference of r = 9 is just below 2πr.
        assert!(near(c.length(), 2.0 * std::f32::consts::PI * 9.0, 0.2), "{}", c.length());
    }

    #[test]
    fn trim_window_lengths() {
        let menu = VectorIcon::Menu.outline();
        let total = menu.length();
        assert!(near(total, 48.0, 1e-3));
        let half = menu.trim(TrimPath::new(0.0, 0.5));
        assert!(near(half.length(), 24.0, 1e-3));
        // Sequential: the first bar is full, the second is half drawn, the third is hidden.
        assert_eq!(half.contours.len(), 2);
        let each = menu.trim(TrimPath::new(0.0, 0.5).individually(true));
        assert_eq!(each.contours.len(), 3);
        assert!(near(each.length(), 24.0, 1e-3));
        assert!(menu.trim(TrimPath::new(0.4, 0.4)).contours.is_empty());
        assert_eq!(menu.trim(TrimPath::default()), menu);
    }

    #[test]
    fn trim_offset_wraps_around_the_seam() {
        let ring = VectorIcon::Ring.outline();
        let t = TrimPath::new(0.0, 0.25).offset(0.9);
        let r = t.ranges();
        assert_eq!(r.len(), 2);
        assert!(near(r[0].0, 0.9, 1e-6) && r[0].1 == 1.0 && r[1].0 == 0.0 && near(r[1].1, 0.15, 1e-6), "{r:?}");
        let arc = ring.trim(t);
        assert_eq!(arc.contours.len(), 2);
        assert!(near(arc.length(), ring.length() * 0.25, 1e-2));
        assert!(TrimPath::new(f32::NAN, 0.5).ranges() == vec![(0.0, 0.5)]);
    }

    #[test]
    fn morph_endpoints_and_unpaired_contours() {
        let (menu, close) = (VectorIcon::Menu.outline(), VectorIcon::Close.outline());
        assert_eq!(Outline::morph(&menu, &close, 0.0), menu);
        assert_eq!(Outline::morph(&menu, &close, 1.0), close);
        let mid = Outline::morph(&menu, &close, 0.5);
        assert_eq!(mid.contours.len(), 3, "middle bar shrinks into its centroid");
        let almost = Outline::morph(&menu, &close, 0.999);
        assert!(almost.contours[2].length() < 0.05);
        // Play (1 closed contour) to Pause (2 open bars): the second bar grows from its centre.
        let pp = Outline::morph(&VectorIcon::Play.outline(), &VectorIcon::Pause.outline(), 0.25);
        assert_eq!(pp.contours.len(), 2);
        assert!(pp.contours[1].length() < VectorIcon::Pause.outline().contours[1].length());
    }

    #[test]
    fn closed_morph_aligns_start_points() {
        let ring = VectorIcon::Ring.outline();
        // The same circle started at a different point must morph without moving.
        let shifted =
            Outline { contours: vec![Contour { points: rotate_ring(&ring.contours[0].resample(MORPH_SAMPLES).points, 11), closed: true }] };
        let mid = Outline::morph(&ring, &shifted, 0.5);
        let r = mid.contours[0].points.iter().map(|p| dist(*p, Point::new(12.0, 12.0))).fold(f32::MAX, f32::min);
        assert!(r > 8.5, "a twisted morph would pull points toward the centre: {r}");
    }

    fn rotate_ring(pts: &[Point], r: usize) -> Vec<Point> {
        let ring = &pts[..pts.len() - 1];
        let mut v: Vec<Point> = ring[r..].iter().chain(&ring[..r]).copied().collect();
        v.push(v[0]);
        v
    }

    #[test]
    fn stroke_maps_viewbox_and_layers_translucency() {
        let mut out = DisplayList::new();
        VectorIcon::Minus.outline().stroke(Rect::new(10.0, 10.0, 48.0, 48.0), ICON_VIEWBOX, 2.0, Color::rgb(0, 0, 0), &mut out);
        assert_eq!(out.len(), 1);
        match &out.cmds()[0] {
            DrawCmd::Line { a, b, width, .. } => {
                assert_eq!((*a, *b, *width), (Point::new(20.0, 34.0), Point::new(48.0, 34.0), 4.0));
            }
            other => panic!("{other:?}"),
        }
        let mut out = DisplayList::new();
        VectorIcon::Check.outline().stroke(Rect::new(0.0, 0.0, 24.0, 24.0), ICON_VIEWBOX, 2.0, Color::rgba(0, 0, 0, 128), &mut out);
        assert!(matches!(out.cmds().first(), Some(DrawCmd::PushLayer { .. })));
        assert!(matches!(out.cmds().last(), Some(DrawCmd::PopLayer)));
        assert!(out.validate().is_ok());
    }
}
