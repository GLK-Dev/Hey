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
    /// Start index in `segs` of each closed contour, followed by `segs.len()` when finished.
    pub contours: Vec<usize>,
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
        let end = self.lines.segs.len();
        if self.lines.contours.last().copied().unwrap_or(0) < end {
            self.lines.contours.push(end);
        }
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

/// Multi-channel (3-channel RGB) signed distance field of a glyph (Chlumský MSDF).
///
/// Sharp corners split adjacent edges across two-channel masks (`Yellow`, `Cyan`, `Magenta`)
/// so `median(r, g, b)` reconstructs crisp corners under arbitrary magnification without rounding.
/// `data` stores `w * h * 4` RGBA8 bytes (`A = 255`), with `128` on the outline and `127 == spread` texels.
#[derive(Clone, Debug)]
pub struct GlyphMsdf {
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
    /// Distance in texels mapped to `0..127` on either side of `128`.
    pub spread: f32,
    /// Tightly packed RGBA8 distance field (`w * h * 4` bytes).
    pub data: Vec<u8>,
}

impl GlyphMsdf {
    /// Median of three scalar values.
    #[inline]
    pub fn median(r: f32, g: f32, b: f32) -> f32 {
        r.min(g).max(r.max(g).min(b))
    }

    /// Bilinearly samples the signed distance (in field texels, positive inside) at field texel `(u, v)`.
    pub fn sample_distance(&self, u: f32, v: f32) -> f32 {
        if self.w == 0 || self.h == 0 {
            return -self.spread;
        }
        let fx = u - 0.5;
        let fy = v - 0.5;
        let ix = fx.floor() as i32;
        let iy = fy.floor() as i32;
        let tx = fx - ix as f32;
        let ty = fy - iy as f32;
        let load = |x: i32, y: i32| -> [f32; 3] {
            let cx = x.clamp(0, self.w as i32 - 1) as usize;
            let cy = y.clamp(0, self.h as i32 - 1) as usize;
            let i = (cy * self.w as usize + cx) * 4;
            [self.data[i] as f32, self.data[i + 1] as f32, self.data[i + 2] as f32]
        };
        let c00 = load(ix, iy);
        let c10 = load(ix + 1, iy);
        let c01 = load(ix, iy + 1);
        let c11 = load(ix + 1, iy + 1);
        let mut rgb = [0.0f32; 3];
        for k in 0..3 {
            let top = c00[k] + (c10[k] - c00[k]) * tx;
            let bot = c01[k] + (c11[k] - c01[k]) * tx;
            rgb[k] = top + (bot - top) * ty;
        }
        let med = Self::median(rgb[0], rgb[1], rgb[2]);
        (med - 128.0) / 127.0 * self.spread
    }

    /// Rasterizes this MSDF field to a single-channel coverage [`GlyphBitmap`] at `size_px`.
    pub fn rasterize_at(&self, size_px: f32) -> GlyphBitmap {
        if self.w == 0 || self.h == 0 || size_px <= 0.0 {
            return empty();
        }
        let scale = size_px / self.em_px;
        let x0 = (self.xmin as f32 * scale).floor();
        let y_top = -((self.ymin + self.h as i32) as f32) * scale;
        let dst_w = (self.w as f32 * scale).ceil().max(1.0) as u32;
        let dst_h = (self.h as f32 * scale).ceil().max(1.0) as u32;
        let k = 1.0 / scale;
        let mut out = Vec::with_capacity((dst_w * dst_h) as usize);
        let ox = self.xmin as f32 * scale;
        for row in 0..dst_h {
            let py = y_top.floor() + row as f32 + 0.5;
            let v = (py - y_top) * k;
            for col in 0..dst_w {
                let px = x0 + col as f32 + 0.5;
                let u = (px - ox) * k;
                let dist_out = self.sample_distance(u, v) * scale;
                out.push(((0.5 + dist_out).clamp(0.0, 1.0) * 255.0).round() as u8);
            }
        }
        let xmin = x0 as i32;
        let ymin = -(y_top.floor() as i32) - dst_h as i32;
        GlyphBitmap { xmin, ymin, w: dst_w, h: dst_h, data: out }
    }
}

struct ColoredChain {
    start: usize,
    end: usize,
    mask: u8,
    orient: f32,
    sharp_start: bool,
    sharp_end: bool,
}

/// Winding number of `lines` at `(px, py)` under the nonzero rule.
fn winding_at(lines: &Lines, px: f32, py: f32) -> i32 {
    let mut winding = 0i32;
    for s in &lines.segs {
        let (ax, ay, bx, by) = (s[0], s[1], s[2], s[3]);
        if (ay <= py) != (by <= py) {
            let t = (py - ay) / (by - ay);
            if ax + t * (bx - ax) > px {
                winding += if by > ay { 1 } else { -1 };
            }
        }
    }
    winding
}

/// Determines whether the filled glyph interior lies to the left (`+1.0`, `cross > 0`) or right
/// (`-1.0`, `cross < 0`) of contour `segs` by probing an infinitesimal normal offset from its
/// longest segment. Handles both CW TrueType and CCW PostScript contours plus inner counter holes.
fn contour_orientation(lines: &Lines, segs: &[[f32; 4]]) -> f32 {
    let Some(best) = segs.iter().max_by(|a, b| {
        let la = (a[2] - a[0]).powi(2) + (a[3] - a[1]).powi(2);
        let lb = (b[2] - b[0]).powi(2) + (b[3] - b[1]).powi(2);
        la.total_cmp(&lb)
    }) else {
        return 1.0;
    };
    let (dx, dy) = (best[2] - best[0], best[3] - best[1]);
    let l = len(dx, dy);
    if l <= 1e-6 {
        return 1.0;
    }
    let mx = 0.5 * (best[0] + best[2]);
    let my = 0.5 * (best[1] + best[3]);
    let eps = 1e-3;
    let lx = mx - eps * dy / l;
    let ly = my + eps * dx / l;
    if winding_at(lines, lx, ly) != 0 {
        1.0
    } else {
        -1.0
    }
}

fn color_contours(lines: &Lines) -> Vec<ColoredChain> {
    const WHITE: u8 = 0b111;
    const YELLOW: u8 = 0b011; // R | G
    const CYAN: u8 = 0b110; // G | B
    const MAGENTA: u8 = 0b101; // R | B

    let mut out = Vec::new();
    let mut c_start = 0usize;
    let ends: Vec<usize> =
        if lines.contours.is_empty() && !lines.segs.is_empty() { vec![lines.segs.len()] } else { lines.contours.clone() };

    for c_end in ends {
        if c_end <= c_start {
            continue;
        }
        let segs = &lines.segs[c_start..c_end];
        let orient = contour_orientation(lines, segs);
        let n = segs.len();
        let dir = |s: &[f32; 4]| {
            let (dx, dy) = (s[2] - s[0], s[3] - s[1]);
            let l = len(dx, dy).max(1e-6);
            (dx / l, dy / l)
        };
        let is_corner = |a: &[f32; 4], b: &[f32; 4]| {
            let da = dir(a);
            let db = dir(b);
            let cross = (da.0 * db.1 - da.1 * db.0).abs();
            let dot = da.0 * db.0 + da.1 * db.1;
            // ~14 degrees threshold distinguishes real glyph corners from flattened Bezier chords.
            dot <= 0.0 || cross >= 0.24
        };
        let mut corners = Vec::new();
        if n >= 2 {
            for i in 0..n {
                let prev = &segs[(i + n - 1) % n];
                let curr = &segs[i];
                if is_corner(prev, curr) {
                    corners.push(i);
                }
            }
        }
        if corners.is_empty() {
            out.push(ColoredChain { start: c_start, end: c_end, mask: WHITE, orient, sharp_start: false, sharp_end: false });
        } else if corners.len() == 1 {
            // Teardrop contour: split into 3 parts (MAGENTA -> WHITE -> CYAN) around the single corner.
            let c0 = corners[0];
            if n >= 3 {
                let mut ordered = Vec::with_capacity(n);
                for k in 0..n {
                    ordered.push(c_start + (c0 + k) % n);
                }
                let p1 = n / 3;
                let p2 = (2 * n) / 3;
                for (slice, mask, ss, se) in
                    [(&ordered[..p1], MAGENTA, true, false), (&ordered[p1..p2], WHITE, false, false), (&ordered[p2..], CYAN, false, true)]
                {
                    for &idx in slice {
                        out.push(ColoredChain {
                            start: idx,
                            end: idx + 1,
                            mask,
                            orient,
                            sharp_start: ss && idx == slice[0],
                            sharp_end: se && Some(&idx) == slice.last(),
                        });
                    }
                }
            } else {
                out.push(ColoredChain { start: c_start, end: c_end, mask: WHITE, orient, sharp_start: false, sharp_end: false });
            }
        } else {
            let m = corners.len();
            for ci in 0..m {
                let s_idx = corners[ci];
                let e_idx = corners[(ci + 1) % m];
                // 3-color closed cycle: index 0 is MAGENTA, remaining edges alternate YELLOW / CYAN.
                // Adjacent edges never share the same mask for any m >= 2.
                let mask = if ci == 0 {
                    MAGENTA
                } else if ci % 2 == 1 {
                    YELLOW
                } else {
                    CYAN
                };
                if s_idx < e_idx {
                    out.push(ColoredChain {
                        start: c_start + s_idx,
                        end: c_start + e_idx,
                        mask,
                        orient,
                        sharp_start: true,
                        sharp_end: true,
                    });
                } else {
                    // Wraps past contour end: split into two contiguous slices sharing the sharp endpoints.
                    out.push(ColoredChain { start: c_start + s_idx, end: c_end, mask, orient, sharp_start: true, sharp_end: false });
                    if e_idx > 0 {
                        out.push(ColoredChain { start: c_start, end: c_start + e_idx, mask, orient, sharp_start: false, sharp_end: true });
                    }
                }
            }
        }
        c_start = c_end;
    }
    out
}

/// Signed distance from `(px, py)` to a colored smooth edge chain, extending endpoint tangents at
/// sharp corners (Chlumský pseudo-distance) so channel zero-level lines cross cleanly at the corner.
fn chain_signed_pseudo_dist(lines: &Lines, chain: &ColoredChain, px: f32, py: f32) -> (f32, f32, f32) {
    let mut best_d2 = f32::MAX;
    let mut best_ortho = -1.0f32;
    let mut best_sign = 1.0f32;
    let mut best_idx = chain.start;

    for (rel, s) in lines.segs[chain.start..chain.end].iter().enumerate() {
        let idx = chain.start + rel;
        let (dx, dy) = (s[2] - s[0], s[3] - s[1]);
        let l2 = dx * dx + dy * dy;
        if l2 <= 1e-12 {
            continue;
        }
        let raw_t = ((px - s[0]) * dx + (py - s[1]) * dy) / l2;
        let t = raw_t.clamp(0.0, 1.0);
        let (qx, qy) = (px - (s[0] + t * dx), py - (s[1] + t * dy));
        let d2 = qx * qx + qy * qy;
        let l = l2.sqrt();
        let d = d2.sqrt();
        let cross = dx * (py - s[1]) - dy * (px - s[0]);
        let ortho = if d > 1e-6 { (cross.abs() / (l * d)).clamp(0.0, 1.0) } else { 1.0 };
        let closer = (d2 - best_d2).abs() > 1e-5 && d2 < best_d2;
        let tie_better = (d2 - best_d2).abs() <= 1e-5 && ortho > best_ortho;
        if closer || tie_better {
            best_d2 = d2;
            best_ortho = ortho;
            best_sign = (if cross >= 0.0 { 1.0 } else { -1.0 }) * chain.orient;
            best_idx = idx;
        }
    }

    let mut dist = best_d2.sqrt();
    // Extend tangent line into pseudo-distance if the closest point clamped at a sharp corner endpoint.
    if best_idx == chain.start && chain.sharp_start {
        let s = &lines.segs[chain.start];
        let (dx, dy) = (s[2] - s[0], s[3] - s[1]);
        let l = len(dx, dy);
        if l > 1e-6 && ((px - s[0]) * dx + (py - s[1]) * dy) < 0.0 {
            let pd = (dx * (py - s[0]) - dy * (px - s[0])).abs() / l;
            if pd < dist {
                dist = pd;
            }
        }
    }
    if best_idx + 1 == chain.end && chain.sharp_end {
        let s = &lines.segs[chain.end - 1];
        let (dx, dy) = (s[2] - s[0], s[3] - s[1]);
        let l = len(dx, dy);
        if l > 1e-6 && ((px - s[2]) * dx + (py - s[3]) * dy) > 0.0 {
            let pd = (dx * (py - s[2]) - dy * (px - s[2])).abs() / l;
            if pd < dist {
                dist = pd;
            }
        }
    }
    (best_d2, best_ortho, dist * best_sign)
}

/// Builds a 3-channel Chlumský MSDF (`RGBA8`) preserving sharp outline corners.
pub(crate) fn msdf(lines: &Lines, em_px: f32, spread: f32) -> GlyphMsdf {
    let pad = spread.ceil() as i32;
    let Some((xmin, ymin, w, h)) = pixel_box(lines, pad) else {
        return GlyphMsdf { xmin: 0, ymin: 0, w: 0, h: 0, em_px, spread, data: Vec::new() };
    };
    let chains = color_contours(lines);
    let mut data = Vec::with_capacity((w * h * 4) as usize);

    for row in 0..h as i32 {
        let py = (ymin + h as i32 - row) as f32 - 0.5;
        for col in 0..w as i32 {
            let px = (xmin + col) as f32 + 0.5;
            let mut winding = 0i32;
            let mut min_euclid2 = f32::MAX;
            for s in &lines.segs {
                min_euclid2 = min_euclid2.min(seg_dist2(px, py, s));
                let (ax, ay, bx, by) = (s[0], s[1], s[2], s[3]);
                if (ay <= py) != (by <= py) {
                    let t = (py - ay) / (by - ay);
                    if ax + t * (bx - ax) > px {
                        winding += if by > ay { 1 } else { -1 };
                    }
                }
            }
            let global_sign = if winding != 0 { 1.0f32 } else { -1.0f32 };
            let fallback_d = min_euclid2.sqrt() * global_sign;

            let mut ch_best: [(f32, f32, f32); 3] = [(f32::MAX, -1.0, fallback_d); 3];
            for ch in &chains {
                let cand = chain_signed_pseudo_dist(lines, ch, px, py);
                for (bit, slot) in ch_best.iter_mut().enumerate() {
                    if (ch.mask & (1 << bit)) != 0 {
                        let closer = (cand.0 - slot.0).abs() > 1e-5 && cand.0 < slot.0;
                        let tie = (cand.0 - slot.0).abs() <= 1e-5 && cand.1 > slot.1;
                        if closer || tie {
                            *slot = cand;
                        }
                    }
                }
            }

            // Chlumský MSDF error correction: if two false-edge pseudo-distances cross far from the
            // outline and disagree with the exact nonzero winding sign, snap channels to fallback_d.
            let med_raw = GlyphMsdf::median(ch_best[0].2, ch_best[1].2, ch_best[2].2);
            let clash = (med_raw >= 0.0) != (global_sign >= 0.0) && min_euclid2 > 1.0;
            for slot in &ch_best {
                let d = if clash { fallback_d } else { slot.2 };
                data.push((128.0 + d / spread * 127.0).round().clamp(0.0, 255.0) as u8);
            }
            data.push(255);
        }
    }
    GlyphMsdf { xmin, ymin, w, h, em_px, spread, data }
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

    #[test]
    fn msdf_preserves_sharp_corner_better_than_single_channel_sdf() {
        // Large 16x16 square with sharp 90-degree corners.
        let sq = square(4.0, 4.0, 20.0, 20.0);
        let single = sdf(&sq, 32.0, 4.0);
        let multi = msdf(&sq, 32.0, 4.0);
        // Sample 0.15 texels diagonally inside the sharp top-left corner `(4.15, 19.85)`:
        // in field texel coords: `u = px - xmin`, `v = (ymin + h) - py`.
        let u = 4.15 - multi.xmin as f32;
        let v = (multi.ymin + multi.h as i32) as f32 - 19.85;
        let d_msdf = multi.sample_distance(u, v);

        // Bilinear sample on single-channel SDF at the exact same sub-texel corner point:
        let fx = u - 0.5;
        let fy = v - 0.5;
        let (ix, iy) = (fx.floor() as i32, fy.floor() as i32);
        let (tx, ty) = (fx - ix as f32, fy - iy as f32);
        let s_at = |x: i32, y: i32| single.distance(single.data[y as usize * single.w as usize + x as usize]);
        let d00 = s_at(ix, iy);
        let d10 = s_at(ix + 1, iy);
        let d01 = s_at(ix, iy + 1);
        let d11 = s_at(ix + 1, iy + 1);
        let d_sdf = (d00 + (d10 - d00) * tx) * (1.0 - ty) + (d01 + (d11 - d01) * tx) * ty;

        assert!(d_msdf > 0.0, "MSDF keeps point inside sharp 90-deg corner (d_msdf={d_msdf}, d_sdf={d_sdf})");
        assert!(d_msdf > d_sdf + 0.08, "MSDF corner is sharper than single-channel SDF ({d_msdf} vs {d_sdf})");
    }
}
