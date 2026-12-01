// Copyright (c) Vitaly Golik (mjojo)

//! Colour glyphs: `COLR` v0/v1 layers and gradients painted through `ttf-parser`, and embedded PNG or
//! BGRA bitmaps (`CBDT`, `sbix`) scaled to the requested size.
//!
//! `COLR` glyphs are painted twice: a first pass collects the pixel bounds of every outline, a second
//! pass paints premultiplied `f32` layers on a canvas of that size. Bitmap glyphs pick the nearest
//! strike and are resampled (area average when shrinking, bilinear when growing).

use ttf_parser::colr::{ClipBox, CompositeMode, GradientExtend, Paint, Painter};
use ttf_parser::{Face, GlyphId, OutlineBuilder, RasterImageFormat, RgbaColor, Transform};

use crate::outline::{self, Flatten, Lines};

/// Largest canvas side in pixels; bigger colour glyphs are not rendered.
const MAX_SIDE: i32 = 2048;
/// Curve flattening tolerance in pixels.
const TOL: f32 = 0.1;

/// A colour glyph raster: straight (not premultiplied) RGBA, rows from top to bottom.
#[derive(Debug)]
pub struct GlyphImage {
    /// Offset of the left edge from the pen, in pixels.
    pub xmin: i32,
    /// Offset of the bottom edge from the baseline upwards, in pixels.
    pub ymin: i32,
    /// Width in pixels.
    pub w: u32,
    /// Height in pixels.
    pub h: u32,
    /// `w*h*4` bytes of RGBA.
    pub data: Vec<u8>,
}

/// Renders `glyph` in colour at `size_px`, or `None` when the face has no colour data for it.
pub(crate) fn render(face: &Face, glyph: u16, size_px: f32) -> Option<GlyphImage> {
    if !(size_px > 0.0 && size_px.is_finite()) {
        return None;
    }
    let id = GlyphId(glyph);
    if face.is_color_glyph(id) {
        return colr(face, id, size_px);
    }
    bitmap(face, id, size_px)
}

// ---------------------------------------------------------------------------------------------
// Affine maps `[a, b, c, d, e, f]`: `x' = a x + c y + e`, `y' = b x + d y + f`.

type M = [f32; 6];

/// `m` applied after `n`.
fn mul(m: &M, n: &M) -> M {
    [
        m[0] * n[0] + m[2] * n[1],
        m[1] * n[0] + m[3] * n[1],
        m[0] * n[2] + m[2] * n[3],
        m[1] * n[2] + m[3] * n[3],
        m[0] * n[4] + m[2] * n[5] + m[4],
        m[1] * n[4] + m[3] * n[5] + m[5],
    ]
}

fn invert(m: &M) -> Option<M> {
    let det = m[0] * m[3] - m[1] * m[2];
    if det.abs() < 1e-12 {
        return None;
    }
    let r = det.recip();
    Some([m[3] * r, -m[1] * r, -m[2] * r, m[0] * r, (m[2] * m[5] - m[3] * m[4]) * r, (m[1] * m[4] - m[0] * m[5]) * r])
}

fn apply(m: &M, x: f32, y: f32) -> (f32, f32) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

fn from_ts(t: Transform) -> M {
    [t.a, t.b, t.c, t.d, t.e, t.f]
}

fn outline_lines(face: &Face, id: GlyphId, m: M) -> Lines {
    let mut f = Flatten::with_transform(m, TOL);
    face.outline_glyph(id, &mut f);
    f.finish()
}

fn box_lines(cb: &ClipBox, m: M) -> Lines {
    let mut f = Flatten::with_transform(m, TOL);
    f.move_to(cb.x_min, cb.y_min);
    f.line_to(cb.x_max, cb.y_min);
    f.line_to(cb.x_max, cb.y_max);
    f.line_to(cb.x_min, cb.y_max);
    f.finish()
}

type Bbox = (f32, f32, f32, f32);

fn union(a: Option<Bbox>, b: Option<Bbox>) -> Option<Bbox> {
    match (a, b) {
        (Some(a), Some(b)) => Some((a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))),
        (a, b) => a.or(b),
    }
}

// ---------------------------------------------------------------------------------------------
// COLR

fn colr(face: &Face, id: GlyphId, size_px: f32) -> Option<GlyphImage> {
    let s = size_px / face.units_per_em() as f32;
    let base: M = [s, 0.0, 0.0, s, 0.0, 0.0];
    let black = RgbaColor::new(0, 0, 0, 255);

    let mut bounds = Bounds { face, stack: vec![base], outlines: None, clip: None };
    face.paint_color_glyph(id, 0, black, &mut bounds)?;
    let b = match (bounds.outlines, bounds.clip) {
        (Some(o), Some(c)) => (o.0.max(c.0), o.1.max(c.1), o.2.min(c.2), o.3.min(c.3)),
        (o, c) => o.or(c)?,
    };
    let (x0, y0) = (b.0.floor() as i32 - 1, b.1.floor() as i32 - 1);
    let (x1, y1) = (b.2.ceil() as i32 + 1, b.3.ceil() as i32 + 1);
    let (w, h) = (x1 - x0, y1 - y0);
    if w <= 0 || h <= 0 || w > MAX_SIDE || h > MAX_SIDE {
        return None;
    }

    let (wu, hu) = (w as usize, h as usize);
    let mut r = Raster {
        face,
        stack: vec![base],
        x0,
        top: y1,
        w: wu,
        h: hu,
        pending: None,
        clips: Vec::new(),
        layers: vec![(vec![[0.0; 4]; wu * hu], CompositeMode::SourceOver)],
    };
    face.paint_color_glyph(id, 0, black, &mut r)?;
    let (canvas, _) = r.layers.swap_remove(0);
    Some(GlyphImage { xmin: x0, ymin: y0, w: w as u32, h: h as u32, data: to_straight(&canvas) })
}

/// First pass: pixel bounds of all outlines and of the clip boxes.
struct Bounds<'f, 'd> {
    face: &'f Face<'d>,
    stack: Vec<M>,
    outlines: Option<Bbox>,
    clip: Option<Bbox>,
}

impl Bounds<'_, '_> {
    fn top(&self) -> M {
        *self.stack.last().unwrap()
    }
}

impl<'a> Painter<'a> for Bounds<'_, '_> {
    fn outline_glyph(&mut self, id: GlyphId) {
        let b = outline_lines(self.face, id, self.top()).bounds();
        self.outlines = union(self.outlines, b);
    }
    fn paint(&mut self, _: Paint<'a>) {}
    fn push_clip(&mut self) {}
    fn push_clip_box(&mut self, cb: ClipBox) {
        let b = box_lines(&cb, self.top()).bounds();
        self.clip = union(self.clip, b);
    }
    fn pop_clip(&mut self) {}
    fn push_layer(&mut self, _: CompositeMode) {}
    fn pop_layer(&mut self) {}
    fn push_transform(&mut self, t: Transform) {
        let m = mul(&self.top(), &from_ts(t));
        self.stack.push(m);
    }
    fn pop_transform(&mut self) {
        if self.stack.len() > 1 {
            self.stack.pop();
        }
    }
}

/// Second pass: premultiplied RGBA layers on a `w x h` canvas whose top-left pixel starts at
/// `(x0, top)` in pixel space (y up).
struct Raster<'f, 'd> {
    face: &'f Face<'d>,
    stack: Vec<M>,
    x0: i32,
    top: i32,
    w: usize,
    h: usize,
    /// Coverage of the last outline, consumed by the next `paint` (COLR v0) or `push_clip` (v1).
    pending: Option<Vec<f32>>,
    clips: Vec<Vec<f32>>,
    layers: Vec<(Vec<[f32; 4]>, CompositeMode)>,
}

impl Raster<'_, '_> {
    fn m(&self) -> M {
        *self.stack.last().unwrap()
    }

    /// Coverage of `lines` on the canvas.
    fn mask(&self, lines: &Lines) -> Vec<f32> {
        let mut out = vec![0f32; self.w * self.h];
        let bm = outline::rasterize(lines);
        let row0 = self.top - bm.ymin - bm.h as i32;
        let col0 = bm.xmin - self.x0;
        for rr in 0..bm.h as i32 {
            let row = row0 + rr;
            if row < 0 || row >= self.h as i32 {
                continue;
            }
            for cc in 0..bm.w as i32 {
                let col = col0 + cc;
                if col < 0 || col >= self.w as i32 {
                    continue;
                }
                let v = bm.data[(rr * bm.w as i32 + cc) as usize];
                out[row as usize * self.w + col as usize] = v as f32 / 255.0;
            }
        }
        out
    }

    fn push_mask(&mut self, mut m: Vec<f32>) {
        if let Some(c) = self.clips.last() {
            m.iter_mut().zip(c).for_each(|(a, b)| *a *= b);
        }
        self.clips.push(m);
    }
}

impl<'a> Painter<'a> for Raster<'_, '_> {
    fn outline_glyph(&mut self, id: GlyphId) {
        let lines = outline_lines(self.face, id, self.m());
        self.pending = Some(self.mask(&lines));
    }

    fn paint(&mut self, paint: Paint<'a>) {
        let mut mask = self.pending.take();
        if let (Some(m), Some(c)) = (mask.as_mut(), self.clips.last()) {
            m.iter_mut().zip(c).for_each(|(a, b)| *a *= b);
        }
        let mask = mask.as_ref().or(self.clips.last());
        let Some(shade) = Shader::new(&paint, &self.m()) else { return };
        let (w, x0, top) = (self.w, self.x0 as f32, self.top as f32);
        let layer = &mut self.layers.last_mut().unwrap().0;
        for (i, px) in layer.iter_mut().enumerate() {
            let cov = mask.map_or(1.0, |m| m[i]);
            if cov <= 0.0 {
                continue;
            }
            let (col, row) = ((i % w) as f32, (i / w) as f32);
            let c = shade.at(x0 + col + 0.5, top - row - 0.5);
            let k = 1.0 - c[3] * cov;
            for j in 0..4 {
                px[j] = c[j] * cov + px[j] * k;
            }
        }
    }

    fn push_clip(&mut self) {
        let m = self.pending.take().unwrap_or_else(|| vec![1.0; self.w * self.h]);
        self.push_mask(m);
    }

    fn push_clip_box(&mut self, cb: ClipBox) {
        let m = self.mask(&box_lines(&cb, self.m()));
        self.push_mask(m);
    }

    fn pop_clip(&mut self) {
        self.clips.pop();
    }

    fn push_layer(&mut self, mode: CompositeMode) {
        self.layers.push((vec![[0.0; 4]; self.w * self.h], mode));
    }

    fn pop_layer(&mut self) {
        if self.layers.len() < 2 {
            return;
        }
        let (src, mode) = self.layers.pop().unwrap();
        let dst = &mut self.layers.last_mut().unwrap().0;
        for (d, s) in dst.iter_mut().zip(&src) {
            *d = composite(mode, *s, *d);
        }
    }

    fn push_transform(&mut self, t: Transform) {
        let m = mul(&self.m(), &from_ts(t));
        self.stack.push(m);
    }

    fn pop_transform(&mut self) {
        if self.stack.len() > 1 {
            self.stack.pop();
        }
    }
}

/// Composites premultiplied `s` onto `d`. Separable blend modes other than multiply and screen, and
/// the non-separable ones, fall back to source-over.
fn composite(mode: CompositeMode, s: [f32; 4], d: [f32; 4]) -> [f32; 4] {
    use CompositeMode as C;
    let (sa, da) = (s[3], d[3]);
    let pd = |fs: f32, fd: f32| std::array::from_fn(|i| s[i] * fs + d[i] * fd);
    match mode {
        C::Clear => [0.0; 4],
        C::Source => s,
        C::Destination => d,
        C::DestinationOver => pd(1.0 - da, 1.0),
        C::SourceIn => pd(da, 0.0),
        C::DestinationIn => pd(0.0, sa),
        C::SourceOut => pd(1.0 - da, 0.0),
        C::DestinationOut => pd(0.0, 1.0 - sa),
        C::SourceAtop => pd(da, 1.0 - sa),
        C::DestinationAtop => pd(1.0 - da, sa),
        C::Xor => pd(1.0 - da, 1.0 - sa),
        C::Plus => std::array::from_fn(|i| (s[i] + d[i]).min(1.0)),
        C::Screen => std::array::from_fn(|i| s[i] + d[i] - s[i] * d[i]),
        C::Multiply => {
            let mut o: [f32; 4] = std::array::from_fn(|i| s[i] * (1.0 - da) + d[i] * (1.0 - sa) + s[i] * d[i]);
            o[3] = sa + da - sa * da;
            o
        }
        _ => pd(1.0, 1.0 - sa),
    }
}

fn premul(c: RgbaColor) -> [f32; 4] {
    let a = c.alpha as f32 / 255.0;
    [c.red as f32 / 255.0 * a, c.green as f32 / 255.0 * a, c.blue as f32 / 255.0 * a, a]
}

fn to_straight(px: &[[f32; 4]]) -> Vec<u8> {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let mut out = Vec::with_capacity(px.len() * 4);
    for p in px {
        let a = p[3].clamp(0.0, 1.0);
        if a <= 0.0 {
            out.extend_from_slice(&[0; 4]);
        } else {
            out.extend_from_slice(&[q(p[0] / a), q(p[1] / a), q(p[2] / a), q(a)]);
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Paints

enum Kind {
    Solid([f32; 4]),
    /// `p0` and the direction `v = p3 - p0` scaled by `1 / |v|^2`.
    Linear {
        p0: (f32, f32),
        v: (f32, f32),
    },
    Radial {
        c0: (f32, f32),
        r0: f32,
        c1: (f32, f32),
        r1: f32,
    },
    /// Centre and the angle range in degrees.
    Sweep {
        c: (f32, f32),
        start: f32,
        end: f32,
    },
}

struct Shader {
    kind: Kind,
    /// Pixel space to paint space (font units of the current transform).
    inv: M,
    extend: GradientExtend,
    stops: Vec<(f32, [f32; 4])>,
}

impl Shader {
    fn new(paint: &Paint, m: &M) -> Option<Shader> {
        let collect = |it: &mut dyn Iterator<Item = ttf_parser::colr::ColorStop>| {
            let mut v: Vec<(f32, [f32; 4])> = it.map(|s| (s.stop_offset, premul(s.color))).collect();
            v.sort_by(|a, b| a.0.total_cmp(&b.0));
            v
        };
        let (kind, extend, stops) = match paint {
            Paint::Solid(c) => (Kind::Solid(premul(*c)), GradientExtend::Pad, Vec::new()),
            Paint::LinearGradient(g) => {
                let (p0, p1, p2) = ((g.x0, g.y0), (g.x1, g.y1), (g.x2, g.y2));
                // The gradient runs from p0 to p3, the projection of p1 onto the line through p0
                // perpendicular to p0->p2.
                let n = (p2.0 - p0.0, p2.1 - p0.1);
                let perp = (-n.1, n.0);
                let pp = perp.0 * perp.0 + perp.1 * perp.1;
                let p3 = if pp < 1e-9 {
                    p1
                } else {
                    let k = ((p1.0 - p0.0) * perp.0 + (p1.1 - p0.1) * perp.1) / pp;
                    (p0.0 + perp.0 * k, p0.1 + perp.1 * k)
                };
                let d = (p3.0 - p0.0, p3.1 - p0.1);
                let dd = d.0 * d.0 + d.1 * d.1;
                if dd < 1e-9 {
                    return None;
                }
                (Kind::Linear { p0, v: (d.0 / dd, d.1 / dd) }, g.extend, collect(&mut g.stops(0, &[])))
            }
            Paint::RadialGradient(g) => {
                (Kind::Radial { c0: (g.x0, g.y0), r0: g.r0, c1: (g.x1, g.y1), r1: g.r1 }, g.extend, collect(&mut g.stops(0, &[])))
            }
            Paint::SweepGradient(g) => {
                let deg = |a: f32| (a + 1.0) * 180.0;
                let kind = Kind::Sweep { c: (g.center_x, g.center_y), start: deg(g.start_angle), end: deg(g.end_angle) };
                (kind, g.extend, collect(&mut g.stops(0, &[])))
            }
        };
        if !matches!(kind, Kind::Solid(_)) && stops.is_empty() {
            return None;
        }
        let inv = if matches!(kind, Kind::Solid(_)) { [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] } else { invert(m)? };
        Some(Shader { kind, inv, extend, stops })
    }

    /// Premultiplied colour at pixel-space point `(px, py)`.
    fn at(&self, px: f32, py: f32) -> [f32; 4] {
        let t = match &self.kind {
            Kind::Solid(c) => return *c,
            Kind::Linear { p0, v } => {
                let (x, y) = apply(&self.inv, px, py);
                (x - p0.0) * v.0 + (y - p0.1) * v.1
            }
            Kind::Radial { c0, r0, c1, r1 } => {
                let (x, y) = apply(&self.inv, px, py);
                match radial_t(*c0, *r0, *c1, *r1, (x, y)) {
                    Some(t) => t,
                    None => return [0.0; 4],
                }
            }
            Kind::Sweep { c, start, end } => {
                let (x, y) = apply(&self.inv, px, py);
                let a = (y - c.1).atan2(x - c.0).to_degrees().rem_euclid(360.0);
                if (end - start).abs() < 1e-6 {
                    return if a < *start { self.stops[0].1 } else { self.stops[self.stops.len() - 1].1 };
                }
                (a - start) / (end - start)
            }
        };
        self.color(t)
    }

    fn color(&self, t: f32) -> [f32; 4] {
        let t = match self.extend {
            GradientExtend::Pad => t,
            GradientExtend::Repeat => t - t.floor(),
            GradientExtend::Reflect => {
                let r = t.rem_euclid(2.0);
                if r > 1.0 {
                    2.0 - r
                } else {
                    r
                }
            }
        };
        let s = &self.stops;
        if t <= s[0].0 {
            return s[0].1;
        }
        let last = s[s.len() - 1];
        if t >= last.0 {
            return last.1;
        }
        let i = s.partition_point(|p| p.0 <= t);
        let (a, b) = (s[i - 1], s[i]);
        let span = b.0 - a.0;
        let k = if span > 0.0 { (t - a.0) / span } else { 1.0 };
        std::array::from_fn(|j| a.1[j] + (b.1[j] - a.1[j]) * k)
    }
}

/// Two-point conical gradient: the largest `t` with `|q - c(t)| = r(t)` and `r(t) >= 0`.
fn radial_t(c0: (f32, f32), r0: f32, c1: (f32, f32), r1: f32, q: (f32, f32)) -> Option<f32> {
    let cd = (c1.0 - c0.0, c1.1 - c0.1);
    let pd = (q.0 - c0.0, q.1 - c0.1);
    let dr = r1 - r0;
    let a = cd.0 * cd.0 + cd.1 * cd.1 - dr * dr;
    let b = pd.0 * cd.0 + pd.1 * cd.1 + r0 * dr;
    let c = pd.0 * pd.0 + pd.1 * pd.1 - r0 * r0;
    let ok = |t: f32| r0 + t * dr >= 0.0;
    if a.abs() < 1e-6 {
        if b.abs() < 1e-9 {
            return None;
        }
        let t = c / (2.0 * b);
        return ok(t).then_some(t);
    }
    let disc = b * b - a * c;
    if disc < 0.0 {
        return None;
    }
    let sq = disc.sqrt();
    let (t1, t2) = ((b + sq) / a, (b - sq) / a);
    let (hi, lo) = if t1 > t2 { (t1, t2) } else { (t2, t1) };
    if ok(hi) {
        Some(hi)
    } else if ok(lo) {
        Some(lo)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------------------------
// Bitmaps (CBDT, sbix)

fn bitmap(face: &Face, id: GlyphId, size_px: f32) -> Option<GlyphImage> {
    let ppem = size_px.round().clamp(1.0, u16::MAX as f32) as u16;
    let img = face.glyph_raster_image(id, ppem)?;
    if img.pixels_per_em == 0 {
        return None;
    }
    let (sw, sh, px) = match img.format {
        RasterImageFormat::PNG => decode_png(img.data)?,
        RasterImageFormat::BitmapPremulBgra32 => {
            let (w, h) = (img.width as usize, img.height as usize);
            let data = img.data.get(..w * h * 4)?;
            let px = data.as_chunks::<4>().0.iter().map(|p| [p[2], p[1], p[0], p[3]].map(|v| v as f32 / 255.0)).collect();
            (w, h, px)
        }
        // Monochrome and greyscale strikes (CJK bitmap fonts) fall back to outlines.
        _ => return None,
    };
    if sw == 0 || sh == 0 {
        return None;
    }
    let s = size_px / img.pixels_per_em as f32;
    let dw = ((sw as f32 * s).round() as usize).max(1);
    let dh = ((sh as f32 * s).round() as usize).max(1);
    if dw > MAX_SIDE as usize || dh > MAX_SIDE as usize {
        return None;
    }
    let px = resample(&px, sw, sh, dw, dh);
    Some(GlyphImage {
        xmin: (img.x as f32 * s).round() as i32,
        ymin: (img.y as f32 * s).round() as i32,
        w: dw as u32,
        h: dh as u32,
        data: to_straight(&px),
    })
}

/// Decodes a PNG into premultiplied `f32` RGBA.
fn decode_png(data: &[u8]) -> Option<(usize, usize, Vec<[f32; 4]>)> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(data));
    dec.set_transformations(png::Transformations::normalize_to_color8());
    let mut r = dec.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()];
    let info = r.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width as usize, info.height as usize);
    let f = |v: u8| v as f32 / 255.0;
    let pm = |r: u8, g: u8, b: u8, a: u8| {
        let a = f(a);
        [f(r) * a, f(g) * a, f(b) * a, a]
    };
    let buf = &buf[..info.buffer_size()];
    let px: Vec<[f32; 4]> = match info.color_type {
        png::ColorType::Rgba => buf.as_chunks::<4>().0.iter().map(|p| pm(p[0], p[1], p[2], p[3])).collect(),
        png::ColorType::Rgb => buf.as_chunks::<3>().0.iter().map(|p| pm(p[0], p[1], p[2], 255)).collect(),
        png::ColorType::GrayscaleAlpha => buf.as_chunks::<2>().0.iter().map(|p| pm(p[0], p[0], p[0], p[1])).collect(),
        png::ColorType::Grayscale => buf.iter().map(|&v| pm(v, v, v, 255)).collect(),
        png::ColorType::Indexed => return None,
    };
    (px.len() == w * h).then_some((w, h, px))
}

/// Source taps and weights for each destination index along one axis.
fn taps(src: usize, dst: usize) -> Vec<Vec<(usize, f32)>> {
    let scale = dst as f32 / src as f32;
    (0..dst)
        .map(|i| {
            if scale >= 1.0 {
                // Bilinear.
                let c = ((i as f32 + 0.5) / scale - 0.5).clamp(0.0, (src - 1) as f32);
                let (l, k) = (c.floor() as usize, c - c.floor());
                let r = (l + 1).min(src - 1);
                vec![(l, 1.0 - k), (r, k)]
            } else {
                // Area average over [i / scale, (i + 1) / scale).
                let (a, b) = (i as f32 / scale, ((i + 1) as f32 / scale).min(src as f32));
                let mut v = Vec::new();
                let mut j = a.floor() as usize;
                while (j as f32) < b && j < src {
                    let o = (b.min(j as f32 + 1.0) - a.max(j as f32)).max(0.0);
                    if o > 0.0 {
                        v.push((j, o / (b - a)));
                    }
                    j += 1;
                }
                v
            }
        })
        .collect()
}

fn resample(px: &[[f32; 4]], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<[f32; 4]> {
    if (sw, sh) == (dw, dh) {
        return px.to_vec();
    }
    let (tx, ty) = (taps(sw, dw), taps(sh, dh));
    let mut rows = vec![[0f32; 4]; dw * sh];
    for y in 0..sh {
        for (x, t) in tx.iter().enumerate() {
            let o = &mut rows[y * dw + x];
            for &(j, k) in t {
                let p = px[y * sw + j];
                (0..4).for_each(|c| o[c] += p[c] * k);
            }
        }
    }
    let mut out = vec![[0f32; 4]; dw * dh];
    for (y, t) in ty.iter().enumerate() {
        for x in 0..dw {
            let o = &mut out[y * dw + x];
            for &(j, k) in t {
                let p = rows[j * dw + x];
                (0..4).for_each(|c| o[c] += p[c] * k);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mul_applies_right_first() {
        let scale: M = [2.0, 0.0, 0.0, 2.0, 0.0, 0.0];
        let shift: M = [1.0, 0.0, 0.0, 1.0, 10.0, 0.0];
        // Shift then scale: (1, 0) -> (11, 0) -> (22, 0).
        assert_eq!(apply(&mul(&scale, &shift), 1.0, 0.0), (22.0, 0.0));
        let inv = invert(&mul(&scale, &shift)).unwrap();
        assert_eq!(apply(&inv, 22.0, 0.0), (1.0, 0.0));
    }

    #[test]
    fn radial_concentric() {
        // Concentric circles r = 0..10: t equals distance / 10.
        let t = radial_t((0.0, 0.0), 0.0, (0.0, 0.0), 10.0, (6.0, 8.0)).unwrap();
        assert!((t - 1.0).abs() < 1e-5, "{t}");
        let t = radial_t((0.0, 0.0), 0.0, (0.0, 0.0), 10.0, (3.0, 0.0)).unwrap();
        assert!((t - 0.3).abs() < 1e-5, "{t}");
    }

    #[test]
    fn composite_porter_duff() {
        let s = [0.5, 0.0, 0.0, 0.5];
        let d = [0.0, 0.0, 1.0, 1.0];
        assert_eq!(composite(CompositeMode::SourceOver, s, d), [0.5, 0.0, 0.5, 1.0]);
        assert_eq!(composite(CompositeMode::SourceIn, s, d), s);
        assert_eq!(composite(CompositeMode::DestinationOut, s, d), [0.0, 0.0, 0.5, 0.5]);
        assert_eq!(composite(CompositeMode::Clear, s, d), [0.0; 4]);
    }

    #[test]
    fn resample_keeps_flat_colour_and_averages_down() {
        let px = vec![[0.25, 0.5, 0.75, 1.0]; 8 * 8];
        for (dw, dh) in [(3, 3), (13, 5), (8, 8)] {
            for p in resample(&px, 8, 8, dw, dh) {
                for (a, b) in p.iter().zip([0.25, 0.5, 0.75, 1.0]) {
                    assert!((a - b).abs() < 1e-5);
                }
            }
        }
        let checker: Vec<[f32; 4]> = (0..16).map(|i| if (i % 4 + i / 4) % 2 == 0 { [1.0; 4] } else { [0.0; 4] }).collect();
        for p in resample(&checker, 4, 4, 2, 2) {
            assert!((p[3] - 0.5).abs() < 1e-5);
        }
    }
}
