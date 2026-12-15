// Copyright (c) Vitaly Golik (mjojo)

use crate::Framebuffer;
use hey_core::{Color, Point, Rect};
use hey_draw::{BlendMode, Border, DrawCmd, GlyphRun, ImageStore, MaterialQuality, Shadow, Transform2D};
use hey_text::Fonts;

const SQRT2: f32 = std::f32::consts::SQRT_2;

pub fn draw(
    fb: &mut Framebuffer,
    fonts: Option<&Fonts>,
    images: Option<&ImageStore>,
    cmd: &DrawCmd,
    clip: Option<Rect>,
    mat_quality: MaterialQuality,
    xf: Transform2D,
) {
    if !xf.is_identity() {
        draw_transformed(fb, fonts, images, cmd, clip, mat_quality, xf);
        return;
    }
    match cmd {
        DrawCmd::Rect { rect, fill, border, chamfer, shadow } => {
            if rect.w <= 0.0 || rect.h <= 0.0 {
                return;
            }
            if let Some(s) = shadow {
                draw_shadow(fb, rect, s, clip);
            }
            let c = chamfer.max(0.0);
            let zone = interior(rect, c);
            paint_zone(fb, rect.inflate(1.0), clip, zone, Some(*fill), |x, y| (*fill, shape_cov(rect, c, x, y)));
            if let Some(b) = border {
                draw_border(fb, rect, c, b, clip);
            }
        }
        DrawCmd::Material { rect, chamfer, border, material } => {
            crate::material::draw_material(fb, rect, *chamfer, border, material, clip, mat_quality);
        }
        DrawCmd::MaterialGroup { shapes, smooth_px, border, material } => {
            crate::material::draw_material_group(fb, shapes, *smooth_px, border, material, clip, mat_quality);
        }
        DrawCmd::MeshGradient { rect, chamfer, border, mesh } => {
            crate::material::draw_mesh_gradient(fb, rect, *chamfer, border, mesh, clip);
        }
        DrawCmd::Line { a, b, width, color } => {
            if *width <= 0.0 {
                return;
            }
            let h = width / 2.0;
            let (x0, y0) = (a.x.min(b.x) - h - 1.0, a.y.min(b.y) - h - 1.0);
            let bb = Rect::new(x0, y0, a.x.max(b.x) + h + 1.0 - x0, a.y.max(b.y) + h + 1.0 - y0);
            paint(fb, bb, clip, |x, y| {
                let d = dist_to_segment(Point::new(x + 0.5, y + 0.5), *a, *b);
                (*color, (0.5 + h - d).clamp(0.0, 1.0))
            });
        }
        DrawCmd::Text(run) => {
            if let Some(fonts) = fonts {
                draw_text(fb, fonts, run, clip);
            }
        }
        DrawCmd::Image { rect, image } => {
            if let Some(img) = images.and_then(|s| s.get(*image)) {
                draw_image(fb, img, rect, clip);
            }
        }
        _ => {}
    }
}

fn exact_chamfer_sdf(r: &Rect, c: f32, p: Point) -> f32 {
    let hx = r.w * 0.5;
    let hy = r.h * 0.5;
    let qx = (p.x - (r.x + hx)).abs() - hx;
    let qy = (p.y - (r.y + hy)).abs() - hy;
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    let inside = qx.max(qy).min(0.0);
    let mut d_in = -(outside + inside);
    if c > 0.0 {
        let d_tl = ((p.x - r.x) + (p.y - r.y) - c) / SQRT2;
        let d_br = ((r.right() - p.x) + (r.bottom() - p.y) - c) / SQRT2;
        d_in = d_in.min(d_tl).min(d_br);
    }
    d_in
}

fn draw_transformed(
    fb: &mut Framebuffer,
    fonts: Option<&Fonts>,
    images: Option<&ImageStore>,
    cmd: &DrawCmd,
    clip: Option<Rect>,
    mat_quality: MaterialQuality,
    xf: Transform2D,
) {
    let Some(inv) = xf.invert() else { return };
    let px_scale = inv.pixel_scale();
    match cmd {
        DrawCmd::Rect { rect, fill, border, chamfer, shadow } => {
            if rect.w <= 0.0 || rect.h <= 0.0 {
                return;
            }
            if let Some(s) = shadow {
                let sr = xf.transform_rect_bounds(rect.translate(s.offset.x, s.offset.y));
                let scaled_s = Shadow { offset: Point::default(), blur: s.blur / px_scale, color: s.color };
                draw_shadow(fb, &sr, &scaled_s, clip);
            }
            let c = chamfer.max(0.0);
            let bounds = xf.transform_rect_bounds(rect.inflate(px_scale * 2.0)).inflate(1.0);
            paint(fb, bounds, clip, |x, y| {
                let p = inv.apply(Point::new(x + 0.5, y + 0.5));
                let cov = (0.5 + exact_chamfer_sdf(rect, c, p) / px_scale).clamp(0.0, 1.0);
                (*fill, cov)
            });
            if let Some(b) = border {
                let h = b.width / 2.0;
                let outer = (rect.inflate(h), c + h * (2.0 - SQRT2));
                let inner = (rect.inflate(-h), (c - h * (2.0 - SQRT2)).max(0.0));
                let b_bounds = xf.transform_rect_bounds(rect.inflate(h + px_scale * 2.0)).inflate(1.0);
                paint(fb, b_bounds, clip, |x, y| {
                    let p = inv.apply(Point::new(x + 0.5, y + 0.5));
                    let co = (0.5 + exact_chamfer_sdf(&outer.0, outer.1, p) / px_scale).clamp(0.0, 1.0);
                    let ci = (0.5 + exact_chamfer_sdf(&inner.0, inner.1, p) / px_scale).clamp(0.0, 1.0);
                    (b.color, (co - ci).max(0.0))
                });
            }
        }
        DrawCmd::Line { a, b, width, color } => {
            if *width <= 0.0 {
                return;
            }
            let ta = xf.apply(*a);
            let tb = xf.apply(*b);
            let tw = *width / px_scale;
            let h = tw / 2.0;
            let (x0, y0) = (ta.x.min(tb.x) - h - 1.0, ta.y.min(tb.y) - h - 1.0);
            let bb = Rect::new(x0, y0, ta.x.max(tb.x) + h + 1.0 - x0, ta.y.max(tb.y) + h + 1.0 - y0);
            paint(fb, bb, clip, |x, y| {
                let d = dist_to_segment(Point::new(x + 0.5, y + 0.5), ta, tb);
                (*color, (0.5 + h - d).clamp(0.0, 1.0))
            });
        }
        DrawCmd::Image { rect, image } => {
            let Some(img) = images.and_then(|s| s.get(*image)) else { return };
            if rect.w <= 0.0 || rect.h <= 0.0 || img.width == 0 || img.height == 0 {
                return;
            }
            let bounds = xf.transform_rect_bounds(*rect).inflate(1.0);
            paint(fb, bounds, clip, |x, y| {
                let p = inv.apply(Point::new(x + 0.5, y + 0.5));
                if !rect.contains(p) {
                    return (Color::TRANSPARENT, 0.0);
                }
                let sx = (((p.x - rect.x) / rect.w) * img.width as f32).floor().clamp(0.0, (img.width - 1) as f32) as usize;
                let sy = (((p.y - rect.y) / rect.h) * img.height as f32).floor().clamp(0.0, (img.height - 1) as f32) as usize;
                let i = (sy * img.width as usize + sx) * 4;
                (Color::rgba(img.rgba[i], img.rgba[i + 1], img.rgba[i + 2], img.rgba[i + 3]), 1.0)
            });
        }
        DrawCmd::Text(run) => {
            let Some(fonts) = fonts else { return };
            let scaled_run = GlyphRun {
                font: run.font,
                size_px: (run.size_px / px_scale).max(1.0),
                color: run.color,
                glyphs: run
                    .glyphs
                    .iter()
                    .map(|g| {
                        let tp = xf.apply(Point::new(g.x, g.y));
                        hey_draw::Glyph { id: g.id, x: tp.x, y: tp.y }
                    })
                    .collect(),
            };
            draw_text(fb, fonts, &scaled_run, clip);
        }
        DrawCmd::Material { rect, chamfer, border, material } => {
            let tr = xf.transform_rect_bounds(*rect);
            crate::material::draw_material(fb, &tr, *chamfer / px_scale, border, material, clip, mat_quality);
        }
        DrawCmd::MaterialGroup { shapes, smooth_px, border, material } => {
            let t_shapes: Vec<hey_draw::MaterialShape> =
                shapes.iter().map(|s| hey_draw::MaterialShape::new(xf.transform_rect_bounds(s.rect), s.chamfer / px_scale)).collect();
            let t_border = border.map(|b| Border { width: b.width / px_scale, color: b.color });
            crate::material::draw_material_group(fb, &t_shapes, *smooth_px / px_scale, &t_border, material, clip, mat_quality);
        }
        DrawCmd::MeshGradient { rect, chamfer, border, mesh } => {
            let tr = xf.transform_rect_bounds(*rect);
            let t_border = border.map(|b| Border { width: b.width / px_scale, color: b.color });
            crate::material::draw_mesh_gradient(fb, &tr, *chamfer / px_scale, &t_border, mesh, clip);
        }
        _ => {}
    }
}

/// Glyphs are placed on whole pixels (the pen is rounded); coverage comes from the font raster.
/// Colour glyphs (emoji) keep their own colours; the run colour only contributes its alpha.
fn draw_text(fb: &mut Framebuffer, fonts: &Fonts, run: &GlyphRun, clip: Option<Rect>) {
    let fade = run.color.a as f32 / 255.0;
    for g in &run.glyphs {
        if let Some(img) = fonts.color_glyph(run.font, g.id as u16, run.size_px) {
            let x0 = g.x.round() as i32 + img.xmin;
            let y0 = g.y.round() as i32 - img.ymin - img.h as i32;
            let area = Rect::new(x0 as f32, y0 as f32, img.w as f32, img.h as f32);
            paint(fb, area, clip, |x, y| {
                let i = ((y as i32 - y0) as usize * img.w as usize + (x as i32 - x0) as usize) * 4;
                (Color::rgba(img.data[i], img.data[i + 1], img.data[i + 2], img.data[i + 3]), fade)
            });
            continue;
        }
        let bmp = fonts.bitmap(run.font, g.id as u16, run.size_px);
        if bmp.w == 0 || bmp.h == 0 {
            continue;
        }
        let x0 = g.x.round() as i32 + bmp.xmin;
        let y0 = g.y.round() as i32 - bmp.ymin - bmp.h as i32;
        let area = Rect::new(x0 as f32, y0 as f32, bmp.w as f32, bmp.h as f32);
        paint(fb, area, clip, |x, y| {
            let (dx, dy) = (x as i32 - x0, y as i32 - y0);
            let cov = bmp.data[dy as usize * bmp.w as usize + dx as usize] as f32 / 255.0;
            (run.color, cov)
        });
    }
}

/// The rectangle is snapped to whole pixels and the bitmap is sampled nearest-neighbour
/// with integer math (`floor((x - x0) * src_w / dst_w)`), so the GPU can match it exactly.
fn draw_image(fb: &mut Framebuffer, img: &hey_draw::Image, rect: &Rect, clip: Option<Rect>) {
    let (x0, y0) = (rect.x.round() as i64, rect.y.round() as i64);
    let (w, h) = ((rect.right().round() as i64 - x0).max(0), (rect.bottom().round() as i64 - y0).max(0));
    if w == 0 || h == 0 {
        return;
    }
    let area = Rect::new(x0 as f32, y0 as f32, w as f32, h as f32);
    paint(fb, area, clip, |x, y| {
        let sx = ((x as i64 - x0) * img.width as i64 / w) as usize;
        let sy = ((y as i64 - y0) * img.height as i64 / h) as usize;
        let i = (sy * img.width as usize + sx) * 4;
        (Color::rgba(img.rgba[i], img.rgba[i + 1], img.rgba[i + 2], img.rgba[i + 3]), 1.0)
    });
}

trait RectExt {
    fn inflate(&self, d: f32) -> Rect;
}
impl RectExt for Rect {
    fn inflate(&self, d: f32) -> Rect {
        Rect::new(self.x - d, self.y - d, (self.w + 2.0 * d).max(0.0), (self.h + 2.0 * d).max(0.0))
    }
}

/// Overlap of pixel `[p, p+1]` with segment `[a, b]`.
fn overlap(p: f32, a: f32, b: f32) -> f32 {
    ((p + 1.0).min(b) - p.max(a)).clamp(0.0, 1.0)
}

/// Coverage of pixel `(px,py)` (top-left corner) by a "rectangle with TL/BR chamfer" shape.
pub(crate) fn shape_cov(r: &Rect, c: f32, px: f32, py: f32) -> f32 {
    let mut cov = overlap(px, r.x, r.right()) * overlap(py, r.y, r.bottom());
    if c > 0.0 {
        let (cx, cy) = (px + 0.5, py + 0.5);
        let tl = ((cx + cy) - (r.x + r.y + c)) / SQRT2;
        let br = ((r.right() + r.bottom() - c) - (cx + cy)) / SQRT2;
        cov *= (0.5 + tl).clamp(0.0, 1.0) * (0.5 + br).clamp(0.0, 1.0);
    }
    cov
}

fn dist_to_segment(p: Point, a: Point, b: Point) -> f32 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 { 0.0 } else { (((p.x - a.x) * dx + (p.y - a.y) * dy) / len2).clamp(0.0, 1.0) };
    let (qx, qy) = (a.x + t * dx, a.y + t * dy);
    ((p.x - qx).powi(2) + (p.y - qy).powi(2)).sqrt()
}

/// erf approximation (Abramowitz–Stegun 7.1.26).
fn erf(x: f32) -> f32 {
    let s = x.signum();
    let x = x.abs();
    let t = 1.0 / (1.0 + 0.327_591_1 * x);
    let y = 1.0 - (((((1.061_405_4 * t - 1.453_152_1) * t) + 1.421_413_8) * t - 0.284_496_72) * t + 0.254_829_6) * t * (-x * x).exp();
    s * y
}

fn draw_shadow(fb: &mut Framebuffer, rect: &Rect, s: &Shadow, clip: Option<Rect>) {
    let r = rect.translate(s.offset.x, s.offset.y);
    let sigma = (s.blur / 2.0).max(0.01);
    let reach = s.blur * 1.5 + 1.0;
    let k = sigma * SQRT2;
    let axis = |p: f32, a: f32, b: f32| 0.5 * (erf((b - p) / k) - erf((a - p) / k));
    paint(fb, r.inflate(reach), clip, |x, y| {
        let (cx, cy) = (x + 0.5, y + 0.5);
        (s.color, axis(cx, r.x, r.right()) * axis(cy, r.y, r.bottom()))
    });
}

/// Whole-pixel box `(x0, y0, x1, y1)` where `shape_cov(r, c, ..)` is exactly 1: pixels fully inside `r`,
/// at least `c + 1` away from its edges so the chamfer cannot touch them.
fn interior(r: &Rect, c: f32) -> Option<(i64, i64, i64, i64)> {
    let m = c.max(0.0) + 1.0;
    let (x0, y0) = ((r.x + m).ceil() as i64, (r.y + m).ceil() as i64);
    let (x1, y1) = ((r.right() - m).floor() as i64, (r.bottom() - m).floor() as i64);
    (x1 > x0 && y1 > y0).then_some((x0, y0, x1, y1))
}

/// Walks pixels of `area ∩ clip ∩ framebuffer`; `f(x, y)` -> (color, coverage).
pub(crate) fn paint_material_pixels(fb: &mut Framebuffer, area: Rect, clip: Option<Rect>, f: impl Fn(f32, f32) -> (Color, f32)) {
    paint(fb, area, clip, f);
}
fn paint(fb: &mut Framebuffer, area: Rect, clip: Option<Rect>, f: impl Fn(f32, f32) -> (Color, f32)) {
    paint_zone(fb, area, clip, None, None, f);
}

/// Like `paint`, but pixels inside `zone` have coverage exactly 1 when `solid` is set and exactly 0 when
/// it is not, so `f` is skipped there.
fn paint_zone(
    fb: &mut Framebuffer,
    area: Rect,
    clip: Option<Rect>,
    zone: Option<(i64, i64, i64, i64)>,
    solid: Option<Color>,
    f: impl Fn(f32, f32) -> (Color, f32),
) {
    if !area.x.is_finite() || !area.y.is_finite() || !area.w.is_finite() || !area.h.is_finite() {
        return;
    }
    let fb_w = fb.width as f32;
    let fb_h = fb.height as f32;
    let mut x0 = area.x.floor().clamp(0.0, fb_w) as i64;
    let mut y0 = area.y.floor().clamp(0.0, fb_h) as i64;
    let mut x1 = area.right().ceil().clamp(0.0, fb_w) as i64;
    let mut y1 = area.bottom().ceil().clamp(0.0, fb_h) as i64;
    if let Some(c) = clip {
        x0 = x0.max(c.x.round().clamp(0.0, fb_w) as i64);
        y0 = y0.max(c.y.round().clamp(0.0, fb_h) as i64);
        x1 = x1.min(c.right().round().clamp(0.0, fb_w) as i64);
        y1 = y1.min(c.bottom().round().clamp(0.0, fb_h) as i64);
    }
    // Nothing to paint: the area lies outside the clip or the framebuffer. (`clamp(x0, x1)` below
    // panics when `x0 > x1`.)
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    for y in y0..y1 {
        let span = zone.filter(|z| y >= z.1 && y < z.3).map(|z| (z.0.clamp(x0, x1), z.2.clamp(x0, x1)));
        let (zs, ze) = span.unwrap_or((x1, x1));
        for x in x0..zs {
            let (color, cov) = f(x as f32, y as f32);
            blend(fb, x as u32, y as u32, color, cov);
        }
        if let Some(color) = solid.filter(|_| ze > zs) {
            for x in zs..ze {
                if color.a == 255 {
                    let i = ((y as u32 * fb.width + x as u32) * 4) as usize;
                    fb.data[i..i + 4].copy_from_slice(&[color.r, color.g, color.b, 255]);
                } else {
                    blend(fb, x as u32, y as u32, color, 1.0);
                }
            }
        }
        for x in ze.max(zs)..x1 {
            let (color, cov) = f(x as f32, y as f32);
            blend(fb, x as u32, y as u32, color, cov);
        }
    }
}

fn blend(fb: &mut Framebuffer, x: u32, y: u32, c: Color, cov: f32) {
    let sa = (c.a as f32 / 255.0) * cov.clamp(0.0, 1.0);
    if sa <= 0.0 {
        return;
    }
    let i = ((y * fb.width + x) * 4) as usize;
    let da = fb.data[i + 3] as f32 / 255.0;
    let oa = sa + da * (1.0 - sa);
    let ch = |s: u8, d: u8| {
        let v = (s as f32 * sa + d as f32 * da * (1.0 - sa)) / oa;
        v.round().clamp(0.0, 255.0) as u8
    };
    fb.data[i] = ch(c.r, fb.data[i]);
    fb.data[i + 1] = ch(c.g, fb.data[i + 1]);
    fb.data[i + 2] = ch(c.b, fb.data[i + 2]);
    fb.data[i + 3] = (oa * 255.0).round().clamp(0.0, 255.0) as u8;
}

pub(crate) fn draw_border(fb: &mut Framebuffer, rect: &Rect, c: f32, border: &Border, clip: Option<Rect>) {
    let h = border.width / 2.0;
    let outer = (rect.inflate(h), c + h * (2.0 - SQRT2));
    let inner = (rect.inflate(-h), (c - h * (2.0 - SQRT2)).max(0.0));
    let zone = interior(&inner.0, outer.1);
    paint_zone(fb, rect.inflate(h), clip, zone, None, |x, y| {
        let a = shape_cov(&outer.0, outer.1, x, y) - shape_cov(&inner.0, inner.1, x, y);
        (border.color, a.max(0.0))
    });
}

pub(crate) fn composite_layer(dst: &mut Framebuffer, src: &Framebuffer, opacity: f32, mode: BlendMode, clip: Option<Rect>) {
    let op = opacity.clamp(0.0, 1.0);
    if op <= 0.0 || dst.width != src.width || dst.height != src.height {
        return;
    }
    let fb_w = dst.width as f32;
    let fb_h = dst.height as f32;
    let (mut x0, mut y0, mut x1, mut y1) = (0usize, 0usize, dst.width as usize, dst.height as usize);
    if let Some(c) = clip {
        x0 = x0.max(c.x.round().clamp(0.0, fb_w) as usize);
        y0 = y0.max(c.y.round().clamp(0.0, fb_h) as usize);
        x1 = x1.min(c.right().round().clamp(0.0, fb_w) as usize);
        y1 = y1.min(c.bottom().round().clamp(0.0, fb_h) as usize);
    }
    let w = dst.width as usize;
    for y in y0..y1 {
        for x in x0..x1 {
            let i = (y * w + x) * 4;
            let sa = (src.data[i + 3] as f32 / 255.0) * op;
            if sa <= 0.0 {
                continue;
            }
            let sr = src.data[i] as f32 / 255.0;
            let sg = src.data[i + 1] as f32 / 255.0;
            let sb = src.data[i + 2] as f32 / 255.0;
            let da = dst.data[i + 3] as f32 / 255.0;
            let dr = dst.data[i] as f32 / 255.0;
            let dg = dst.data[i + 1] as f32 / 255.0;
            let db = dst.data[i + 2] as f32 / 255.0;
            let blend_ch = |s: f32, d: f32| match mode {
                BlendMode::Normal => s,
                BlendMode::Multiply => s * d,
                BlendMode::Screen => s + d - s * d,
                BlendMode::Plus => (s + d).min(1.0),
                _ => s,
            };
            // Porter-Duff general compositing over partially-transparent or opaque backdrop:
            let mr = (1.0 - da) * sr + da * blend_ch(sr, dr);
            let mg = (1.0 - da) * sg + da * blend_ch(sg, dg);
            let mb = (1.0 - da) * sb + da * blend_ch(sb, db);
            let oa = sa + da * (1.0 - sa);
            if oa > 0.0 {
                let enc = |m: f32, d: f32| (((m * sa + d * da * (1.0 - sa)) / oa) * 255.0).round().clamp(0.0, 255.0) as u8;
                dst.data[i] = enc(mr, dr);
                dst.data[i + 1] = enc(mg, dg);
                dst.data[i + 2] = enc(mb, db);
                dst.data[i + 3] = (oa * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}
