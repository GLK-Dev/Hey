// Copyright (c) Vitaly Golik (mjojo)

//! Draw commands and their parameters: rectangles, borders, shadows, materials, text and images.

use hey_core::{Color, Point, Rect};

/// Border; centered on the rectangle edge (ADR rule).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Border {
    /// Stroke width in physical pixels.
    pub width: f32,
    /// Stroke colour.
    pub color: Color,
}

/// Shadow: offset, blur radius, color.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    /// Shadow offset in physical pixels.
    pub offset: Point,
    /// Blur radius in physical pixels.
    pub blur: f32,
    /// Shadow colour.
    pub color: Color,
}

/// Identifier of an image stored in [`crate::ImageStore`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ImageId(pub u32);

/// A single glyph: font-local identifier and baseline position (physical pixels).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph {
    /// Font-specific glyph index.
    pub id: u32,
    /// Baseline X in physical pixels.
    pub x: f32,
    /// Baseline Y in physical pixels.
    pub y: f32,
}

/// Positioned glyph run emitted by `hey-text`.
#[derive(Clone, Debug, PartialEq)]
pub struct GlyphRun {
    /// Font identifier in `hey_text::Fonts`.
    pub font: u32,
    /// Font size in physical pixels.
    pub size_px: f32,
    /// Text colour.
    pub color: Color,
    /// Positioned glyphs.
    pub glyphs: Vec<Glyph>,
}

/// CPU quality tier for [`DrawCmd::Material`] (ADR-6 golden parity vs interactive fallback).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MaterialQuality {
    /// Fast interactive software fallback (downsampled backdrop tint + analytical SDF rim, <= 16 ms budget).
    #[default]
    Fast,
    /// Exact software reference matching the GPU `material.wgsl` SDF refraction, Kawase blur,
    /// and chromatic dispersion math within `<= 2/255`.
    Exact,
}

/// Physically-inspired SDF optical material (`Liquid Glass`, `Chamfered Crystal`, `Brushed Metal`, `Neon Edge`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OpticalMaterial {
    /// Surface tint (`a` controls tint blend weight over refracted backdrop).
    pub tint: Color,
    /// Rim / specular / neon highlight colour (`a` scales rim intensity).
    pub specular_color: Color,
    /// Backdrop blur radius in physical pixels (`0.0` = clear crystal).
    pub blur_radius: f32,
    /// Inward lens refraction displacement in physical pixels (`0.0..=48.0`).
    pub refraction_px: f32,
    /// Bezel width in physical pixels over which lens curvature and Fresnel decay (`>= 1.0`).
    pub bezel_width: f32,
    /// Chromatic dispersion RGB split in physical pixels along the SDF normal (`0.0..=8.0`).
    pub dispersion_px: f32,
    /// Fresnel / rim highlight strength (`0.0..=2.0`).
    pub fresnel: f32,
    /// Optional interactive cursor / point-light position in physical pixels.
    pub light_pos: Point,
    /// Falloff radius of `light_pos` in physical pixels (`0.0` = directional top-left sheen only).
    pub light_radius: f32,
    /// HDR emission / specular multiplier (`1.0` = SDR, `> 1.0` = HDR luminance above SDR white).
    pub hdr_boost: f32,
    /// Horizontal brushed metal grain (`0.0` = isotropic glass, `0.0..=1.0` = brushed metal).
    pub anisotropy: f32,
    /// Overall surface opacity (`0.0..=1.0`).
    pub opacity: f32,
}

impl Default for OpticalMaterial {
    fn default() -> Self {
        Self {
            tint: Color::rgba(220, 235, 255, 42),
            specular_color: Color::rgba(255, 255, 255, 210),
            blur_radius: 6.0,
            refraction_px: 10.0,
            bezel_width: 18.0,
            dispersion_px: 1.5,
            fresnel: 0.85,
            light_pos: Point::new(0.0, 0.0),
            light_radius: 0.0,
            hdr_boost: 1.0,
            anisotropy: 0.0,
            opacity: 1.0,
        }
    }
}

impl OpticalMaterial {
    /// Smoothly interpolates two optical materials (colours in perceptual OKLCH space).
    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let f = |a: f32, b: f32| a + (b - a) * t;
        Self {
            tint: self.tint.lerp_oklch(other.tint, t),
            specular_color: self.specular_color.lerp_oklch(other.specular_color, t),
            blur_radius: f(self.blur_radius, other.blur_radius),
            refraction_px: f(self.refraction_px, other.refraction_px),
            bezel_width: f(self.bezel_width, other.bezel_width),
            dispersion_px: f(self.dispersion_px, other.dispersion_px),
            fresnel: f(self.fresnel, other.fresnel),
            light_pos: Point::new(f(self.light_pos.x, other.light_pos.x), f(self.light_pos.y, other.light_pos.y)),
            light_radius: f(self.light_radius, other.light_radius),
            hdr_boost: f(self.hdr_boost, other.hdr_boost),
            anisotropy: f(self.anisotropy, other.anisotropy),
            opacity: f(self.opacity, other.opacity),
        }
    }
}

/// One chamfered SDF lobe inside a [`DrawCmd::MaterialGroup`] (`GlassCluster`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MaterialShape {
    /// Bounding rectangle in physical pixels.
    pub rect: Rect,
    /// 45° corner chamfer size on top-left and bottom-right corners in physical pixels.
    pub chamfer: f32,
}

impl MaterialShape {
    /// Creates an SDF material lobe from `rect` and `chamfer`.
    pub const fn new(rect: Rect, chamfer: f32) -> Self {
        Self { rect, chamfer }
    }

    /// Exact Euclidean outward signed distance at `(px, py)` (`< 0.0` inside, `0.0` on edge, `> 0.0` outside).
    pub fn signed_distance(&self, px: f32, py: f32) -> f32 {
        let r = self.rect;
        let hx = (r.w * 0.5).max(0.0);
        let hy = (r.h * 0.5).max(0.0);
        let cx = r.x + hx;
        let cy = r.y + hy;
        let qx = (px - cx).abs() - hx;
        let qy = (py - cy).abs() - hy;
        let ox = qx.max(0.0);
        let oy = qy.max(0.0);
        let d_box = (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0);
        let c = self.chamfer.max(0.0);
        if c > 0.0 {
            let inv_sqrt2 = std::f32::consts::FRAC_1_SQRT_2;
            let d_tl = ((r.x + r.y + c) - (px + py)) * inv_sqrt2;
            let d_br = ((px + py) - (r.right() + r.bottom() - c)) * inv_sqrt2;
            d_box.max(d_tl).max(d_br)
        } else {
            d_box
        }
    }

    /// Polynomial quadratic smooth-minimum (`smin`) blending two SDF values within radius `k`.
    #[inline]
    pub fn smooth_min(a: f32, b: f32, k: f32) -> f32 {
        if k <= 1e-4 {
            a.min(b)
        } else {
            let h = (k - (a - b).abs()).max(0.0) / k;
            a.min(b) - h * h * k * 0.25
        }
    }

    /// Combined inward signed distance (`> 0.0` inside, `< 0.0` outside) across `shapes` fused with `smooth_px`.
    pub fn group_inward(shapes: &[Self], smooth_px: f32, px: f32, py: f32) -> f32 {
        let Some((first, rest)) = shapes.split_first() else {
            return -1e6;
        };
        let k = smooth_px.max(0.0);
        let mut d = first.signed_distance(px, py);
        for s in rest {
            d = Self::smooth_min(d, s.signed_distance(px, py), k);
        }
        -d
    }

    /// Tight bounding rectangle enclosing all `shapes` plus the maximum smooth-union meniscus bulge and `extra` margin.
    pub fn group_bounds(shapes: &[Self], smooth_px: f32, extra: f32) -> Option<Rect> {
        let mut iter = shapes.iter().filter(|s| s.rect.w > 0.0 && s.rect.h > 0.0);
        let first = iter.next()?.rect;
        let (mut x0, mut y0, mut x1, mut y1) = (first.x, first.y, first.right(), first.bottom());
        for s in iter {
            x0 = x0.min(s.rect.x);
            y0 = y0.min(s.rect.y);
            x1 = x1.max(s.rect.right());
            y1 = y1.max(s.rect.bottom());
        }
        let pad = smooth_px.max(0.0) * 0.5 + extra.max(0.0);
        Some(Rect::new(x0 - pad, y0 - pad, (x1 - x0 + 2.0 * pad).max(0.0), (y1 - y0 + 2.0 * pad).max(0.0)))
    }
}

/// One vertex of a 2D [`MeshGradient`] lattice (`cols × rows`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshPoint {
    /// Normalized `[0.0..=1.0, 0.0..=1.0]` position of this colour node inside the mesh rectangle.
    pub uv: Point,
    /// Horizontal Hermite partial derivative `(du_x, du_y)` in normalized UV units.
    pub tangent_u: Point,
    /// Vertical Hermite partial derivative `(dv_x, dv_y)` in normalized UV units.
    pub tangent_v: Point,
    /// Node colour (interpolated in perceptual `Oklab` space).
    pub color: Color,
    /// Extended HDR luminance multiplier at this node (`1.0` = SDR, `> 1.0` = HDR peak glow).
    pub hdr_boost: f32,
}

impl MeshPoint {
    /// Regular grid vertex at `(u, v)` with default orthogonal Hermite tangents `(du, 0)` and `(0, dv)`.
    pub const fn regular(u: f32, v: f32, du: f32, dv: f32, color: Color) -> Self {
        Self { uv: Point::new(u, v), tangent_u: Point::new(du, 0.0), tangent_v: Point::new(0.0, dv), color, hdr_boost: 1.0 }
    }
}

/// Procedural 2D perceptual colour mesh (`cols × rows` control lattice, `cols >= 2`, `rows >= 2`).
///
/// Evaluates a `C1`-continuous Hermite domain warp combined with bicubic Catmull-Rom `Oklab`
/// colour interpolation so contrasting hues blend vibrantly without grey dead-zones or Mach bands.
#[derive(Clone, Debug, PartialEq)]
pub struct MeshGradient {
    /// Lattice column count (`>= 2`).
    pub cols: u32,
    /// Lattice row count (`>= 2`).
    pub rows: u32,
    /// Row-major `cols * rows` control vertices.
    pub points: Vec<MeshPoint>,
    /// Organic drift phase in radians (`0.0` = static).
    pub phase: f32,
    /// Organic interior UV drift amplitude in `[0.0..=0.25]` (`0.0` = static).
    pub drift: f32,
}

impl MeshGradient {
    /// Builds a regular `cols × rows` (`>= 2 × 2`) mesh from row-major `colors` (repeating the last
    /// colour or `Color::rgb(0, 0, 0)` if fewer than `cols * rows` colours are supplied).
    pub fn grid(cols: u32, rows: u32, colors: &[Color]) -> Self {
        let cols = cols.max(2);
        let rows = rows.max(2);
        let du = 1.0 / (cols - 1) as f32;
        let dv = 1.0 / (rows - 1) as f32;
        let fallback = colors.last().copied().unwrap_or(Color::rgb(0, 0, 0));
        let mut points = Vec::with_capacity((cols * rows) as usize);
        for r in 0..rows {
            let v = r as f32 * dv;
            for c in 0..cols {
                let u = c as f32 * du;
                let idx = (r * cols + c) as usize;
                let col = colors.get(idx).copied().unwrap_or(fallback);
                points.push(MeshPoint::regular(u, v, du, dv, col));
            }
        }
        Self { cols, rows, points, phase: 0.0, drift: 0.0 }
    }

    /// Sets organic animation `phase` (radians) and interior `drift` amplitude (`0.0..=0.25`).
    pub fn with_drift(mut self, phase: f32, drift: f32) -> Self {
        self.phase = if phase.is_finite() { phase } else { 0.0 };
        self.drift = if drift.is_finite() { drift.clamp(0.0, 0.25) } else { 0.0 };
        self
    }

    /// Displaces vertex `(col, row)` by `(du, dv)` in normalized UV coordinates.
    pub fn displace(mut self, col: u32, row: u32, du: f32, dv: f32) -> Self {
        if col < self.cols && row < self.rows {
            let idx = (row * self.cols + col) as usize;
            if let Some(p) = self.points.get_mut(idx) {
                p.uv = Point::new((p.uv.x + du).clamp(-0.5, 1.5), (p.uv.y + dv).clamp(-0.5, 1.5));
            }
        }
        self
    }

    /// Overrides the Hermite tangents of vertex `(col, row)`.
    pub fn with_tangents(mut self, col: u32, row: u32, tangent_u: Point, tangent_v: Point) -> Self {
        if col < self.cols && row < self.rows {
            let idx = (row * self.cols + col) as usize;
            if let Some(p) = self.points.get_mut(idx) {
                p.tangent_u = tangent_u;
                p.tangent_v = tangent_v;
            }
        }
        self
    }

    /// Sets the HDR boost multiplier on vertex `(col, row)`.
    pub fn with_hdr_boost(mut self, col: u32, row: u32, boost: f32) -> Self {
        if col < self.cols && row < self.rows && boost.is_finite() {
            let idx = (row * self.cols + col) as usize;
            if let Some(p) = self.points.get_mut(idx) {
                p.hdr_boost = boost.max(0.0);
            }
        }
        self
    }

    /// `true` when dimensions match `points.len()` and all coordinates/factors are finite.
    pub fn is_valid(&self) -> bool {
        if self.cols < 2 || self.rows < 2 || !self.phase.is_finite() || !self.drift.is_finite() {
            return false;
        }
        let Some(expected) = (self.cols as usize).checked_mul(self.rows as usize) else {
            return false;
        };
        self.points.len() == expected
            && self.points.iter().all(|p| {
                p.uv.x.is_finite()
                    && p.uv.y.is_finite()
                    && p.tangent_u.x.is_finite()
                    && p.tangent_u.y.is_finite()
                    && p.tangent_v.x.is_finite()
                    && p.tangent_v.y.is_finite()
                    && p.hdr_boost.is_finite()
            })
    }

    /// Smoothly interpolates two compatible meshes (`cols × rows`) in perceptual OKLCH space.
    pub fn lerp(&self, other: &Self, t: f32) -> Self {
        if self.cols != other.cols || self.rows != other.rows || self.points.len() != other.points.len() {
            return other.clone();
        }
        let t = t.clamp(0.0, 1.0);
        let f = |a: f32, b: f32| a + (b - a) * t;
        let pt = |a: Point, b: Point| Point::new(f(a.x, b.x), f(a.y, b.y));
        let points = self
            .points
            .iter()
            .zip(&other.points)
            .map(|(a, b)| MeshPoint {
                uv: pt(a.uv, b.uv),
                tangent_u: pt(a.tangent_u, b.tangent_u),
                tangent_v: pt(a.tangent_v, b.tangent_v),
                color: a.color.lerp_oklch(b.color, t),
                hdr_boost: f(a.hdr_boost, b.hdr_boost),
            })
            .collect();
        Self { cols: other.cols, rows: other.rows, points, phase: f(self.phase, other.phase), drift: f(self.drift, other.drift) }
    }

    /// Effective vertex UV after applying organic interior phase drift (edges stay pinned).
    #[inline]
    pub fn effective_uv(&self, col: u32, row: u32) -> Point {
        let p = self.points[(row * self.cols + col) as usize];
        let drift = self.drift.clamp(0.0, 0.25);
        if drift > 0.0 && col > 0 && col + 1 < self.cols && row > 0 && row + 1 < self.rows {
            let seed = col as f32 * 1.73 + row as f32 * 2.41;
            let ox = (self.phase + seed).sin() * drift;
            let oy = (self.phase * 0.83 + seed * 1.37).cos() * drift;
            Point::new(p.uv.x + ox, p.uv.y + oy)
        } else {
            p.uv
        }
    }

    /// Evaluates the Hermite-warped perceptual `Oklab` + `(alpha, hdr_boost)` at normalized `(u, v) in [0, 1]^2`
    /// using precomputed `[L, a, b, alpha, hdr_boost]` per vertex (shared verbatim with `mesh.wgsl`).
    pub fn sample_from_oklab_nodes(&self, nodes: &[[f32; 5]], u: f32, v: f32) -> [f32; 5] {
        let u = u.clamp(0.0, 1.0);
        let v = v.clamp(0.0, 1.0);
        let (cols, rows) = (self.cols, self.rows);
        let du_reg = 1.0 / (cols - 1) as f32;
        let dv_reg = 1.0 / (rows - 1) as f32;

        let gx = u * (cols - 1) as f32;
        let gy = v * (rows - 1) as f32;
        let ci = (gx.floor() as u32).min(cols - 2);
        let ri = (gy.floor() as u32).min(rows - 2);
        let s = (gx - ci as f32).clamp(0.0, 1.0);
        let t = (gy - ri as f32).clamp(0.0, 1.0);

        let delta = |c: u32, r: u32| -> (Point, Point, Point) {
            let p = self.points[(r * cols + c) as usize];
            let eff = self.effective_uv(c, r);
            let reg = Point::new(c as f32 * du_reg, r as f32 * dv_reg);
            (
                Point::new(reg.x - eff.x, reg.y - eff.y),
                Point::new(du_reg - p.tangent_u.x, -p.tangent_u.y),
                Point::new(-p.tangent_v.x, dv_reg - p.tangent_v.y),
            )
        };
        let (d00, tu00, tv00) = delta(ci, ri);
        let (d10, tu10, tv10) = delta(ci + 1, ri);
        let (d01, tu01, tv01) = delta(ci, ri + 1);
        let (d11, tu11, tv11) = delta(ci + 1, ri + 1);

        let s2 = s * s;
        let s3 = s2 * s;
        let h0s = 1.0 - 3.0 * s2 + 2.0 * s3;
        let h1s = 3.0 * s2 - 2.0 * s3;
        let t0s = s - 2.0 * s2 + s3;
        let t1s = s3 - s2;

        let top_x = h0s * d00.x + h1s * d10.x + t0s * tu00.x + t1s * tu10.x;
        let top_y = h0s * d00.y + h1s * d10.y + t0s * tu00.y + t1s * tu10.y;
        let bot_x = h0s * d01.x + h1s * d11.x + t0s * tu01.x + t1s * tu11.x;
        let bot_y = h0s * d01.y + h1s * d11.y + t0s * tu01.y + t1s * tu11.y;

        let tv_top_x = tv00.x + (tv10.x - tv00.x) * s;
        let tv_top_y = tv00.y + (tv10.y - tv00.y) * s;
        let tv_bot_x = tv01.x + (tv11.x - tv01.x) * s;
        let tv_bot_y = tv01.y + (tv11.y - tv01.y) * s;

        let t2 = t * t;
        let t3 = t2 * t;
        let h0t = 1.0 - 3.0 * t2 + 2.0 * t3;
        let h1t = 3.0 * t2 - 2.0 * t3;
        let t0t = t - 2.0 * t2 + t3;
        let t1t = t3 - t2;

        let uw = (u + h0t * top_x + h1t * bot_x + t0t * tv_top_x + t1t * tv_bot_x).clamp(0.0, 1.0);
        let vw = (v + h0t * top_y + h1t * bot_y + t0t * tv_top_y + t1t * tv_bot_y).clamp(0.0, 1.0);

        let wx = uw * (cols - 1) as f32;
        let wy = vw * (rows - 1) as f32;
        let cx_i = (wx.floor() as i32).clamp(0, cols as i32 - 2);
        let ry_i = (wy.floor() as i32).clamp(0, rows as i32 - 2);
        let fx = (wx - cx_i as f32).clamp(0.0, 1.0);
        let fy = (wy - ry_i as f32).clamp(0.0, 1.0);

        let cr_weights = |f: f32| -> [f32; 4] {
            let f2 = f * f;
            let f3 = f2 * f;
            [0.5 * (-f + 2.0 * f2 - f3), 0.5 * (2.0 - 5.0 * f2 + 3.0 * f3), 0.5 * (f + 4.0 * f2 - 3.0 * f3), 0.5 * (-f2 + f3)]
        };
        let wx4 = cr_weights(fx);
        let wy4 = cr_weights(fy);

        let mut acc = [0.0f32; 5];
        for (jj, &wy_w) in wy4.iter().enumerate() {
            let rr = (ry_i + jj as i32 - 1).clamp(0, rows as i32 - 1) as usize;
            let mut row_acc = [0.0f32; 5];
            for (ii, &wx_w) in wx4.iter().enumerate() {
                let cc = (cx_i + ii as i32 - 1).clamp(0, cols as i32 - 1) as usize;
                let n = &nodes[rr * cols as usize + cc];
                for k in 0..5 {
                    row_acc[k] += wx_w * n[k];
                }
            }
            for k in 0..5 {
                acc[k] += wy_w * row_acc[k];
            }
        }
        acc[0] = acc[0].clamp(0.0, 1.0);
        acc[3] = acc[3].clamp(0.0, 1.0);
        acc[4] = acc[4].max(0.0);
        acc
    }
}
/// Compositing mode applied when [`DrawCmd::PopLayer`] merges an offscreen layer into its backdrop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BlendMode {
    /// Standard Porter-Duff source-over (`src + dst * (1 - src_a)`).
    #[default]
    Normal,
    /// Darkening multiply (`src * dst`).
    Multiply,
    /// Brightening screen (`src + dst - src * dst`).
    Screen,
    /// Linear additive glow (`min(src + dst, 1)` on SDR, unclamped on HDR).
    Plus,
}

/// 2D affine matrix `[[a, c, tx], [b, d, ty]]` mapping `(x, y)` to `(a*x + c*y + tx, b*x + d*y + ty)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform2D {
    /// X scale / cosine term.
    pub a: f32,
    /// Y skew / sine term.
    pub b: f32,
    /// X skew / negative-sine term.
    pub c: f32,
    /// Y scale / cosine term.
    pub d: f32,
    /// X translation in physical pixels.
    pub tx: f32,
    /// Y translation in physical pixels.
    pub ty: f32,
}

impl Default for Transform2D {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Transform2D {
    /// Identity transform (`x' = x, y' = y`).
    pub const IDENTITY: Self = Self { a: 1.0, b: 0.0, c: 0.0, d: 1.0, tx: 0.0, ty: 0.0 };

    /// Pure translation by `(tx, ty)`.
    pub const fn translate(tx: f32, ty: f32) -> Self {
        Self { a: 1.0, b: 0.0, c: 0.0, d: 1.0, tx, ty }
    }

    /// Scale around the origin `(0, 0)`.
    pub const fn scale(sx: f32, sy: f32) -> Self {
        Self { a: sx, b: 0.0, c: 0.0, d: sy, tx: 0.0, ty: 0.0 }
    }

    /// Scale by `(sx, sy)` around `origin`.
    pub fn scale_around(sx: f32, sy: f32, origin: Point) -> Self {
        Self::translate(origin.x, origin.y).then(Self::scale(sx, sy)).then(Self::translate(-origin.x, -origin.y))
    }

    /// Clockwise screen-space rotation (Y-down) by `radians` around `(0, 0)`.
    pub fn rotate(radians: f32) -> Self {
        let (s, c) = radians.sin_cos();
        Self { a: c, b: s, c: -s, d: c, tx: 0.0, ty: 0.0 }
    }

    /// Clockwise screen-space rotation by `radians` around `origin`.
    pub fn rotate_around(radians: f32, origin: Point) -> Self {
        Self::translate(origin.x, origin.y).then(Self::rotate(radians)).then(Self::translate(-origin.x, -origin.y))
    }

    /// Matrix multiplication `self * inner` (applies `inner` first, then `self`).
    pub fn then(self, inner: Self) -> Self {
        Self {
            a: self.a * inner.a + self.c * inner.b,
            b: self.b * inner.a + self.d * inner.b,
            c: self.a * inner.c + self.c * inner.d,
            d: self.b * inner.c + self.d * inner.d,
            tx: self.a * inner.tx + self.c * inner.ty + self.tx,
            ty: self.b * inner.tx + self.d * inner.ty + self.ty,
        }
    }

    /// Maps `p` through this affine transform.
    pub fn apply(self, p: Point) -> Point {
        Point::new(self.a * p.x + self.c * p.y + self.tx, self.b * p.x + self.d * p.y + self.ty)
    }

    /// Axis-aligned bounding box of `r`'s four corners after applying `self`.
    pub fn transform_rect_bounds(self, r: Rect) -> Rect {
        let corners = [
            self.apply(Point::new(r.x, r.y)),
            self.apply(Point::new(r.right(), r.y)),
            self.apply(Point::new(r.x, r.bottom())),
            self.apply(Point::new(r.right(), r.bottom())),
        ];
        let mut x0 = corners[0].x;
        let mut y0 = corners[0].y;
        let mut x1 = corners[0].x;
        let mut y1 = corners[0].y;
        for c in &corners[1..] {
            x0 = x0.min(c.x);
            y0 = y0.min(c.y);
            x1 = x1.max(c.x);
            y1 = y1.max(c.y);
        }
        Rect::new(x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0))
    }

    /// Analytic inverse, or `None` if singular / non-finite.
    pub fn invert(self) -> Option<Self> {
        if !self.is_finite() {
            return None;
        }
        let det = self.a * self.d - self.b * self.c;
        if !det.is_finite() || det.abs() < 1e-6 {
            return None;
        }
        let inv = 1.0 / det;
        let a = self.d * inv;
        let b = -self.b * inv;
        let c = -self.c * inv;
        let d = self.a * inv;
        let tx = -(a * self.tx + c * self.ty);
        let ty = -(b * self.tx + d * self.ty);
        let out = Self { a, b, c, d, tx, ty };
        out.is_finite().then_some(out)
    }

    /// Average local length of one unit step (used on an inverse matrix to convert local SDF to screen pixels).
    pub fn pixel_scale(self) -> f32 {
        let sx = (self.a * self.a + self.b * self.b).sqrt();
        let sy = (self.c * self.c + self.d * self.d).sqrt();
        ((sx + sy) * 0.5).max(1e-4)
    }

    /// `true` when within `1e-5` of [`Self::IDENTITY`].
    pub fn is_identity(self) -> bool {
        (self.a - 1.0).abs() < 1e-5
            && self.b.abs() < 1e-5
            && self.c.abs() < 1e-5
            && (self.d - 1.0).abs() < 1e-5
            && self.tx.abs() < 1e-4
            && self.ty.abs() < 1e-4
    }

    /// `true` when all six matrix components are finite numbers.
    pub fn is_finite(self) -> bool {
        self.a.is_finite() && self.b.is_finite() && self.c.is_finite() && self.d.is_finite() && self.tx.is_finite() && self.ty.is_finite()
    }
}
/// Backend-neutral drawing primitive in physical pixel coordinates.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum DrawCmd {
    /// `chamfer` is a 45° cut (px) on the top-left and bottom-right corners only (design from design/).
    Rect {
        /// Bounding rectangle.
        rect: Rect,
        /// Solid fill colour.
        fill: Color,
        /// Optional centered border.
        border: Option<Border>,
        /// 45° corner chamfer size in physical pixels.
        chamfer: f32,
        /// Optional drop shadow.
        shadow: Option<Shadow>,
    },
    /// Optical SDF material surface (refraction, backdrop blur, dispersion, Fresnel/HDR specular).
    Material {
        /// Bounding rectangle.
        rect: Rect,
        /// 45° corner chamfer size in physical pixels.
        chamfer: f32,
        /// Optional crisp centered border over the optical surface.
        border: Option<Border>,
        /// Optical shader parameters.
        material: OpticalMaterial,
    },
    /// Grouped optical SDF surfaces fused via polynomial smooth-minimum union (`smin`),
    /// stretching and bridging refraction normals, Fresnel rims, and borders like liquid droplets.
    MaterialGroup {
        /// Member SDF shapes fused into one continuous optical field.
        shapes: Vec<MaterialShape>,
        /// Smooth-union blend radius `k` in physical pixels (`0.0` = hard union).
        smooth_px: f32,
        /// Optional crisp border along the fused `0`-isosurface meniscus contour.
        border: Option<Border>,
        /// Shared optical shader parameters across the fused surface.
        material: OpticalMaterial,
    },
    /// Perceptual 2D `Oklab` Hermite/bicubic mesh gradient clipped to a chamfered rectangle.
    MeshGradient {
        /// Bounding rectangle in physical pixels.
        rect: Rect,
        /// 45° corner chamfer size in physical pixels.
        chamfer: f32,
        /// Optional crisp centered border over the mesh surface.
        border: Option<Border>,
        /// Control lattice and organic drift parameters.
        mesh: MeshGradient,
    },
    /// Anti-aliased capsule line segment.
    Line {
        /// Start point.
        a: Point,
        /// End point.
        b: Point,
        /// Stroke width in physical pixels.
        width: f32,
        /// Line colour.
        color: Color,
    },
    /// Positioned glyph run.
    Text(GlyphRun),
    /// Raster image stretched nearest-neighbour to `rect`.
    Image {
        /// Destination rectangle.
        rect: Rect,
        /// Image handle.
        image: ImageId,
    },
    /// Pushes a scissor/clip rectangle intersected with the active clip stack.
    ClipPush(Rect),
    /// Pops the top clip rectangle from the stack.
    ClipPop,
    /// Redirects subsequent commands into a transparent offscreen compositing layer.
    PushLayer {
        /// Group opacity in `0.0..=1.0` applied on [`Self::PopLayer`] without internal alpha bleeding.
        opacity: f32,
        /// Compositing blend mode against the parent backdrop.
        blend: BlendMode,
    },
    /// Composites the active offscreen layer back into its parent target.
    PopLayer,
    /// Pushes a 2D affine transform multiplied onto the current transform stack.
    PushTransform(Transform2D),
    /// Pops the top 2D affine transform from the stack.
    PopTransform,
}

impl DrawCmd {
    /// A plain filled rectangle without border, chamfer or shadow.
    pub fn fill(rect: Rect, color: Color) -> Self {
        DrawCmd::Rect { rect, fill: color, border: None, chamfer: 0.0, shadow: None }
    }
    /// Returns `true` when all numeric parameters of this command are finite (not `NaN` or `±Infinity`).
    pub fn is_finite(&self) -> bool {
        let fin_pt = |p: Point| p.x.is_finite() && p.y.is_finite();
        let fin_rect = |r: Rect| r.x.is_finite() && r.y.is_finite() && r.w.is_finite() && r.h.is_finite();
        match self {
            DrawCmd::Rect { rect, border, chamfer, shadow, .. } => {
                fin_rect(*rect)
                    && chamfer.is_finite()
                    && border.is_none_or(|b| b.width.is_finite())
                    && shadow.is_none_or(|s| fin_pt(s.offset) && s.blur.is_finite())
            }
            DrawCmd::Material { rect, chamfer, border, material } => {
                fin_rect(*rect)
                    && chamfer.is_finite()
                    && border.is_none_or(|b| b.width.is_finite())
                    && material.blur_radius.is_finite()
                    && material.refraction_px.is_finite()
                    && material.bezel_width.is_finite()
                    && material.dispersion_px.is_finite()
                    && material.fresnel.is_finite()
                    && fin_pt(material.light_pos)
                    && material.light_radius.is_finite()
                    && material.hdr_boost.is_finite()
                    && material.anisotropy.is_finite()
                    && material.opacity.is_finite()
            }
            DrawCmd::MaterialGroup { shapes, smooth_px, border, material } => {
                shapes.iter().all(|s| fin_rect(s.rect) && s.chamfer.is_finite())
                    && smooth_px.is_finite()
                    && border.is_none_or(|b| b.width.is_finite())
                    && material.blur_radius.is_finite()
                    && material.refraction_px.is_finite()
                    && material.bezel_width.is_finite()
                    && material.dispersion_px.is_finite()
                    && material.fresnel.is_finite()
                    && fin_pt(material.light_pos)
                    && material.light_radius.is_finite()
                    && material.hdr_boost.is_finite()
                    && material.anisotropy.is_finite()
                    && material.opacity.is_finite()
            }
            DrawCmd::MeshGradient { rect, chamfer, border, mesh } => {
                fin_rect(*rect) && chamfer.is_finite() && border.is_none_or(|b| b.width.is_finite()) && mesh.is_valid()
            }
            DrawCmd::Line { a, b, width, .. } => fin_pt(*a) && fin_pt(*b) && width.is_finite(),
            DrawCmd::Text(run) => run.size_px.is_finite() && run.glyphs.iter().all(|g| g.x.is_finite() && g.y.is_finite()),
            DrawCmd::Image { rect, .. } | DrawCmd::ClipPush(rect) => fin_rect(*rect),
            DrawCmd::PushLayer { opacity, .. } => opacity.is_finite(),
            DrawCmd::PushTransform(xf) => xf.is_finite(),
            DrawCmd::ClipPop | DrawCmd::PopLayer | DrawCmd::PopTransform => true,
        }
    }
}
