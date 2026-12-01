// Copyright (c) Vitaly Golik (mjojo)

//! Glyph outlines as line segments, a coverage rasterizer and a signed distance field.
//!
//! Used for variable-font instances (fontdue cannot apply variation axes) and for SDF glyphs.
//! Everything here is plain `f32` arithmetic in a fixed order, so output is deterministic.

use crate::fonts::GlyphBitmap;

/// A flattened outline in pixels, y up from the baseline. Each segment is `[x0, y0, x1, y1]`.
#[derive(Default)]
pub(crate) struct Lines {
    pub segs: Vec<[f32; 4]>,
}

impl Lines {
    /// Bounding box `(min_x, min_y, max_x, max_y)`; `None` for an empty outline.
    pub(crate) fn bounds(&self) -> Option<(f32, f32, f32, f32)> {
        let first = self.segs.first()?;
        let mut b = (first[0], first[1], first[0], first[1]);
        for s in &self.segs {
            for (x, y) in [(s[0], s[1]), (s[2], s[3])] {
                b = (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y));
            }
        }
        Some(b)
    }
}

/// `ttf_parser::OutlineBuilder` that maps font units to pixels and flattens curves.
pub(crate) struct Flatten {
    /// Affine map `[a, b, c, d, e, f]`: `x' = a x + c y + e`, `y' = b x + d y + f`.
    m: [f32; 6],
    /// Maximum distance between a curve and its chords, in pixels.
    tol: f32,
    start: (f32, f32),
    cur: (f32, f32),
    pub lines: Lines,
}

impl Flatten {
    pub fn new(scale: f32, tol: f32) -> Self {
        Self::with_transform([scale, 0.0, 0.0, scale, 0.0, 0.0], tol)
    }

    /// Flattens through an arbitrary affine map from font units to pixels.
    pub fn with_transform(m: [f32; 6], tol: f32) -> Self {
        Flatten { m, tol, start: (0.0, 0.0), cur: (0.0, 0.0), lines: Lines::default() }
    }

    fn pt(&self, x: f32, y: f32) -> (f32, f32) {
        let m = &self.m;
        (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
    }

    fn push(&mut self, p: (f32, f32)) {
        if p != self.cur {
            self.lines.segs.push([self.cur.0, self.cur.1, p.0, p.1]);
        }
        self.cur = p;
    }

    /// Closes the last contour and returns the segments.
    pub fn finish(mut self) -> Lines {
        ttf_parser::OutlineBuilder::close(&mut self);
        self.lines
    }

    /// Number of chords for a curve whose second difference has length `dd` (pixels).
    fn steps(&self, dd: f32) -> u32 {
        // A uniform subdivision into n parts deviates by at most dd / (8 n^2) for a quadratic.
        ((dd / (8.0 * self.tol)).sqrt().ceil() as u32).clamp(1, 64)
    }
}

fn len(x: f32, y: f32) -> f32 {
    (x * x + y * y).sqrt()
}

impl ttf_parser::OutlineBuilder for Flatten {
    fn move_to(&mut self, x: f32, y: f32) {
        self.close();
        let p = self.pt(x, y);
        self.start = p;
        self.cur = p;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.pt(x, y);
        self.push(p);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (p0, p1, p2) = (self.cur, self.pt(x1, y1), self.pt(x, y));
        let dd = 2.0 * len(p0.0 - 2.0 * p1.0 + p2.0, p0.1 - 2.0 * p1.1 + p2.1);
        let n = self.steps(dd);
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            self.push((u * u * p0.0 + 2.0 * u * t * p1.0 + t * t * p2.0, u * u * p0.1 + 2.0 * u * t * p1.1 + t * t * p2.1));
        }
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (p0, p1, p2, p3) = (self.cur, self.pt(x1, y1), self.pt(x2, y2), self.pt(x, y));
        let d1 = len(p0.0 - 2.0 * p1.0 + p2.0, p0.1 - 2.0 * p1.1 + p2.1);
        let d2 = len(p1.0 - 2.0 * p2.0 + p3.0, p1.1 - 2.0 * p2.1 + p3.1);
        let n = self.steps(6.0 * d1.max(d2));
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            self.push((a * p0.0 + b * p1.0 + c * p2.0 + d * p3.0, a * p0.1 + b * p1.1 + c * p2.1 + d * p3.1));
        }
    }

    fn close(&mut self) {
        let s = self.start;
        self.push(s);
    }
}

/// Integer pixel box around `lines` grown by `pad`: `(xmin, ymin, w, h)` with `ymin` the bottom
/// edge, up from the baseline (fontdue's convention).
fn pixel_box(lines: &Lines, pad: i32) -> Option<(i32, i32, u32, u32)> {
    let (x0, y0, x1, y1) = lines.bounds()?;
    let (xmin, ymin) = (x0.floor() as i32 - pad, y0.floor() as i32 - pad);
    let (xmax, ymax) = (x1.ceil() as i32 + pad, y1.ceil() as i32 + pad);
    Some((xmin, ymin, (xmax - xmin).max(1) as u32, (ymax - ymin).max(1) as u32))
}

fn empty() -> GlyphBitmap {
    GlyphBitmap { xmin: 0, ymin: 0, w: 0, h: 0, data: Vec::new() }
}

/// Coverage raster of a flattened outline (signed-area accumulation, nonzero-like: the absolute
/// accumulated area is clamped to 1).
pub(crate) fn rasterize(lines: &Lines) -> GlyphBitmap {
    let Some((xmin, ymin, w, h)) = pixel_box(lines, 0) else { return empty() };
    let (wu, hu) = (w as usize, h as usize);
    // Two spare cells: a segment on the right edge writes one or two cells past its row.
    let mut acc = vec![0f32; wu * hu + 2];
    let top = (ymin + h as i32) as f32;
    for s in &lines.segs {
        let p0 = (s[0] - xmin as f32, top - s[1]);
        let p1 = (s[2] - xmin as f32, top - s[3]);
        accumulate_line(&mut acc, wu, hu, p0, p1);
    }
    let mut sum = 0f32;
    let data = acc[..wu * hu]
        .iter()
        .map(|a| {
            sum += a;
            (sum.abs().min(1.0) * 255.0 + 0.5) as u8
        })
        .collect();
    GlyphBitmap { xmin, ymin, w, h, data }
}

/// Adds the signed area a line covers to each cell of its rows (raster coordinates, y down).
fn accumulate_line(acc: &mut [f32], w: usize, h: usize, p0: (f32, f32), p1: (f32, f32)) {
    if p0.1 == p1.1 {
        return;
    }
    let (dir, p0, p1) = if p0.1 < p1.1 { (1.0, p0, p1) } else { (-1.0, p1, p0) };
    let dxdy = (p1.0 - p0.0) / (p1.1 - p0.1);
    let mut x = p0.0;
    if p0.1 < 0.0 {
        x -= p0.1 * dxdy;
    }
    let y_end = (p1.1.ceil().max(0.0) as usize).min(h);
    for y in (p0.1.max(0.0) as usize)..y_end {
        let row = y * w;
        let dy = ((y + 1) as f32).min(p1.1) - (y as f32).max(p0.1);
        let xnext = x + dxdy * dy;
        let d = dy * dir;
        let (x0, x1) = if x < xnext { (x, xnext) } else { (xnext, x) };
        let x0f = x0.floor();
        let x0i = (x0f as isize).max(0) as usize;
        let x1c = x1.ceil();
        let x1i = (x1c as isize).max(0) as usize;
        if x1i <= x0i + 1 {
            let xm = 0.5 * (x + xnext) - x0f;
            acc[row + x0i] += d - d * xm;
            acc[row + x0i + 1] += d * xm;
        } else {
            let s = (x1 - x0).recip();
            let fx0 = x0 - x0f;
            let a0 = 0.5 * s * (1.0 - fx0) * (1.0 - fx0);
            let fx1 = x1 - x1c + 1.0;
            let am = 0.5 * s * fx1 * fx1;
            acc[row + x0i] += d * a0;
            if x1i == x0i + 2 {
                acc[row + x0i + 1] += d * (1.0 - a0 - am);
            } else {
                let a1 = s * (1.5 - fx0);
                acc[row + x0i + 1] += d * (a1 - a0);
                for xi in x0i + 2..x1i - 1 {
                    acc[row + xi] += d * s;
                }
                let a2 = a1 + (x1i - x0i - 3) as f32 * s;
                acc[row + x1i - 1] += d * (1.0 - a2 - am);
            }
            acc[row + x1i] += d * am;
        }
        x = xnext;
    }
}

/// Single-channel signed distance field of a glyph.
///
/// `data` holds `w*h` bytes, top row first: 128 on the outline, larger inside, smaller outside;
/// one step of 127 equals [`spread`](Self::spread) texels. The field is sampled at
/// [`em_px`](Self::em_px) pixels per em, so drawing at size `s` scales texels by `s / em_px`.
#[derive(Debug)]
pub struct GlyphSdf {
    /// Offset of the left edge from the pen, in texels (pixels at `em_px`).
    pub xmin: i32,
    /// Offset of the bottom edge from the baseline upwards, in texels.
    pub ymin: i32,
    /// Width in texels, padding included.
    pub w: u32,
    /// Height in texels, padding included.
    pub h: u32,
    /// Font size the field was built at, in pixels.
    pub em_px: f32,
    /// Distance in texels that maps to the full 0..127 range on either side of 128.
    pub spread: f32,
    /// Distance values, `w*h` bytes.
    pub data: Vec<u8>,
}

impl GlyphSdf {
    /// Signed distance in texels for a stored byte (positive inside).
    pub fn distance(&self, v: u8) -> f32 {
        (v as f32 - 128.0) / 127.0 * self.spread
    }
}

/// Builds an exact distance field: for each texel centre the distance to the nearest segment,
/// signed by the nonzero winding rule.
pub(crate) fn sdf(lines: &Lines, em_px: f32, spread: f32) -> GlyphSdf {
    let pad = spread.ceil() as i32;
    let Some((xmin, ymin, w, h)) = pixel_box(lines, pad) else {
        return GlyphSdf { xmin: 0, ymin: 0, w: 0, h: 0, em_px, spread, data: Vec::new() };
    };
    let mut data = Vec::with_capacity((w * h) as usize);
    for row in 0..h as i32 {
        let py = (ymin + h as i32 - row) as f32 - 0.5;
        for col in 0..w as i32 {
            let px = (xmin + col) as f32 + 0.5;
            let mut best = f32::MAX;
            let mut winding = 0i32;
            for s in &lines.segs {
                best = best.min(seg_dist2(px, py, s));
                // Upward crossings of the ray to the right count +1, downward -1.
                let (ax, ay, bx, by) = (s[0], s[1], s[2], s[3]);
                if (ay <= py) != (by <= py) {
                    let t = (py - ay) / (by - ay);
                    if ax + t * (bx - ax) > px {
                        winding += if by > ay { 1 } else { -1 };
                    }
                }
            }
            let d = best.sqrt() * if winding != 0 { 1.0 } else { -1.0 };
            data.push((128.0 + d / spread * 127.0).round().clamp(0.0, 255.0) as u8);
        }
    }
    GlyphSdf { xmin, ymin, w, h, em_px, spread, data }
}

fn seg_dist2(px: f32, py: f32, s: &[f32; 4]) -> f32 {
    let (dx, dy) = (s[2] - s[0], s[3] - s[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 { (((px - s[0]) * dx + (py - s[1]) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
    let (qx, qy) = (s[0] + t * dx - px, s[1] + t * dy - py);
    qx * qx + qy * qy
}

#[cfg(test)]
mod tests {
    use super::*;
    use ttf_parser::OutlineBuilder;

    fn square(x0: f32, y0: f32, x1: f32, y1: f32) -> Lines {
        let mut f = Flatten::new(1.0, 0.1);
        f.move_to(x0, y0);
        f.line_to(x1, y0);
        f.line_to(x1, y1);
        f.line_to(x0, y1);
        f.close();
        f.lines
    }

    #[test]
    fn aligned_square_fills_exactly() {
        let b = rasterize(&square(1.0, 2.0, 5.0, 6.0));
        assert_eq!((b.xmin, b.ymin, b.w, b.h), (1, 2, 4, 4));
        assert!(b.data.iter().all(|&v| v == 255), "{:?}", b.data);
    }

    #[test]
    fn half_pixel_edges_give_half_coverage() {
        let b = rasterize(&square(0.5, 0.0, 2.5, 1.0));
        assert_eq!((b.w, b.h), (3, 1));
        assert_eq!(b.data, [128, 255, 128]);
    }

    #[test]
    fn winding_direction_does_not_matter() {
        let mut f = Flatten::new(1.0, 0.1);
        f.move_to(0.0, 0.0);
        f.line_to(0.0, 3.0);
        f.line_to(3.0, 3.0);
        f.line_to(3.0, 0.0);
        f.close();
        assert!(rasterize(&f.lines).data.iter().all(|&v| v == 255));
    }

    #[test]
    fn sdf_is_signed_and_centred_on_the_edge() {
        let s = sdf(&square(0.0, 0.0, 10.0, 10.0), 10.0, 4.0);
        assert_eq!((s.xmin, s.ymin, s.w, s.h), (-4, -4, 18, 18));
        let at = |c: u32, r: u32| s.data[(r * s.w + c) as usize];
        // Texel (9, 9) is the square's centre region: 4.5 inside the nearest edge, clamped.
        assert_eq!(at(9, 9), 255);
        assert_eq!(at(0, 0), 0);
        // Texel column 4 has its centre 0.5 inside the left edge.
        assert!((s.distance(at(4, 9)) - 0.5).abs() < 0.05);
        assert!((s.distance(at(3, 9)) + 0.5).abs() < 0.05);
    }

    #[test]
    fn curves_flatten_within_tolerance() {
        let mut f = Flatten::new(1.0, 0.05);
        f.move_to(0.0, 0.0);
        f.quad_to(50.0, 100.0, 100.0, 0.0);
        f.close();
        for s in &f.lines.segs[..f.lines.segs.len() - 1] {
            // Points of y = 2t(1-t)*100 with x = 100t: y = 2x - x^2/50.
            for (x, y) in [(s[0], s[1]), (s[2], s[3])] {
                assert!((y - (2.0 * x - x * x / 50.0)).abs() < 2e-3, "({x}, {y})");
            }
        }
        assert!(f.lines.segs.len() > 10);
    }
}
