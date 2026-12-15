// Copyright (c) Vitaly Golik (mjojo)

//! Software SDF optical material rasterizer supporting both [`MaterialQuality::Fast`] (interactive
//! fallback) and [`MaterialQuality::Exact`] (golden-parity reference matching `material.wgsl`).

use crate::raster::{draw_border, paint_material_pixels, shape_cov};
use crate::Framebuffer;
use hey_core::Oklab;
use hey_core::{Color, Rect};
use hey_draw::{Border, MaterialQuality, MaterialShape, MeshGradient, OpticalMaterial};

const SQRT2: f32 = std::f32::consts::SQRT_2;
const INV_SQRT2: f32 = std::f32::consts::FRAC_1_SQRT_2;

struct BackdropSnap {
    x0: i32,
    y0: i32,
    w: i32,
    h: i32,
    data: Vec<u8>,
}

impl BackdropSnap {
    fn capture(fb: &Framebuffer, area: Rect, margin: i32) -> Self {
        let fb_w = fb.width as i32;
        let fb_h = fb.height as i32;
        let x0 = ((area.x.floor() as i32) - margin).clamp(0, fb_w);
        let y0 = ((area.y.floor() as i32) - margin).clamp(0, fb_h);
        let x1 = ((area.right().ceil() as i32) + margin).clamp(0, fb_w);
        let y1 = ((area.bottom().ceil() as i32) + margin).clamp(0, fb_h);
        let w = (x1 - x0).max(0);
        let h = (y1 - y0).max(0);
        let mut data = vec![0u8; (w * h * 4) as usize];
        for row in 0..h {
            let src_y = (y0 + row) as usize;
            let src_start = (src_y * fb.width as usize + x0 as usize) * 4;
            let dst_start = (row as usize * w as usize) * 4;
            let bytes = (w as usize) * 4;
            data[dst_start..dst_start + bytes].copy_from_slice(&fb.data[src_start..src_start + bytes]);
        }
        Self { x0, y0, w, h, data }
    }

    #[inline]
    fn texel_rgb(&self, gx: i32, gy: i32) -> [f32; 3] {
        if self.w <= 0 || self.h <= 0 {
            return [0.0; 3];
        }
        let lx = (gx - self.x0).clamp(0, self.w - 1) as usize;
        let ly = (gy - self.y0).clamp(0, self.h - 1) as usize;
        let i = (ly * self.w as usize + lx) * 4;
        [self.data[i] as f32 / 255.0, self.data[i + 1] as f32 / 255.0, self.data[i + 2] as f32 / 255.0]
    }

    fn sample_bilinear(&self, ux: f32, uy: f32) -> [f32; 3] {
        let fx = ux - 0.5;
        let fy = uy - 0.5;
        let ix0 = fx.floor() as i32;
        let iy0 = fy.floor() as i32;
        let tx = fx - ix0 as f32;
        let ty = fy - iy0 as f32;
        let c00 = self.texel_rgb(ix0, iy0);
        let c10 = self.texel_rgb(ix0 + 1, iy0);
        let c01 = self.texel_rgb(ix0, iy0 + 1);
        let c11 = self.texel_rgb(ix0 + 1, iy0 + 1);
        let mut out = [0.0; 3];
        for k in 0..3 {
            let top = c00[k] + (c10[k] - c00[k]) * tx;
            let bot = c01[k] + (c11[k] - c01[k]) * tx;
            out[k] = top + (bot - top) * ty;
        }
        out
    }

    fn sample_kawase_ch(&self, ux: f32, uy: f32, r_blur: f32, ch: usize) -> f32 {
        if r_blur <= 0.05 {
            return self.sample_bilinear(ux, uy)[ch];
        }
        let d = r_blur * INV_SQRT2;
        0.40 * self.sample_bilinear(ux, uy)[ch]
            + 0.15 * self.sample_bilinear(ux - d, uy - d)[ch]
            + 0.15 * self.sample_bilinear(ux + d, uy - d)[ch]
            + 0.15 * self.sample_bilinear(ux - d, uy + d)[ch]
            + 0.15 * self.sample_bilinear(ux + d, uy + d)[ch]
    }
}

#[inline]
fn inward_raw(r: &Rect, c: f32, px: f32, py: f32) -> f32 {
    let d_edge = (px - r.x).min(r.right() - px).min(py - r.y).min(r.bottom() - py);
    if c > 0.0 {
        let d_tl = ((px + py) - (r.x + r.y + c)) / SQRT2;
        let d_br = ((r.right() + r.bottom() - c) - (px + py)) / SQRT2;
        d_edge.min(d_tl).min(d_br)
    } else {
        d_edge
    }
}

#[inline]
fn sdr_tonemap_ch(x: f32, hdr_boost: f32) -> f32 {
    let pos = x.max(0.0);
    if hdr_boost > 1.0001 {
        if pos <= 0.8 {
            pos
        } else {
            let ex = pos - 0.8;
            0.8 + 0.2 * (ex / (ex + 0.2))
        }
    } else {
        pos.min(1.0)
    }
}

pub fn draw_material(
    fb: &mut Framebuffer,
    rect: &Rect,
    chamfer: f32,
    border: &Option<Border>,
    mat: &OpticalMaterial,
    clip: Option<Rect>,
    quality: MaterialQuality,
) {
    let c = chamfer.max(0.0);
    let opacity = mat.opacity.clamp(0.0, 1.0);
    if opacity > 0.0 && rect.w > 0.0 && rect.h > 0.0 {
        let area = Rect::new(rect.x - 1.0, rect.y - 1.0, rect.w + 2.0, rect.h + 2.0);
        match quality {
            MaterialQuality::Exact => {
                let margin = (mat.refraction_px.abs() + mat.dispersion_px.abs() + mat.blur_radius.abs() + 4.0).ceil() as i32;
                let snap = BackdropSnap::capture(fb, area, margin);
                paint_material_pixels(fb, area, clip, |px, py| {
                    let cov = shape_cov(rect, c, px, py);
                    if cov <= 0.0 {
                        return (Color::TRANSPARENT, 0.0);
                    }
                    let (cx, cy) = (px + 0.5, py + 0.5);
                    let gx = inward_raw(rect, c, cx - 0.5, cy) - inward_raw(rect, c, cx + 0.5, cy);
                    let gy = inward_raw(rect, c, cx, cy - 0.5) - inward_raw(rect, c, cx, cy + 0.5);
                    let glen = (gx * gx + gy * gy).sqrt();
                    let (nx, ny) = if glen > 1e-4 { (gx / glen, gy / glen) } else { (0.0, -1.0) };

                    let inward = inward_raw(rect, c, cx, cy).max(0.0);
                    let bezel = mat.bezel_width.max(1.0);
                    let t = (1.0 - inward / bezel).clamp(0.0, 1.0);
                    let rim = t * t * (3.0 - 2.0 * t);
                    let r_blur = mat.blur_radius.max(0.0) * (1.0 - 0.35 * rim);

                    let base_x = cx - nx * (rim * mat.refraction_px);
                    let base_y = cy - ny * (rim * mat.refraction_px);
                    let dx = nx * (rim * mat.dispersion_px);
                    let dy = ny * (rim * mat.dispersion_px);

                    let bg_r = snap.sample_kawase_ch(base_x + dx, base_y + dy, r_blur, 0);
                    let bg_g = snap.sample_kawase_ch(base_x, base_y, r_blur, 1);
                    let bg_b = snap.sample_kawase_ch(base_x - dx, base_y - dy, r_blur, 2);

                    let ta = mat.tint.a as f32 / 255.0;
                    let mut r = bg_r * (1.0 - ta) + (mat.tint.r as f32 / 255.0) * ta;
                    let mut g = bg_g * (1.0 - ta) + (mat.tint.g as f32 / 255.0) * ta;
                    let mut b = bg_b * (1.0 - ta) + (mat.tint.b as f32 / 255.0) * ta;

                    if mat.anisotropy > 0.0 {
                        let grain = (cy * 1.7 + (cx * 0.13).sin() * 1.5).sin() * 0.04 * mat.anisotropy.clamp(0.0, 1.0);
                        r = (r + grain).clamp(0.0, 1.0);
                        g = (g + grain).clamp(0.0, 1.0);
                        b = (b + grain).clamp(0.0, 1.0);
                    }

                    let dir_dot = (nx * -INV_SQRT2 + ny * -INV_SQRT2).max(0.0);
                    let dir_hit = dir_dot * 0.65 + 0.35;
                    let light_gain = if mat.light_radius > 0.0 {
                        let lx = cx - mat.light_pos.x;
                        let ly = cy - mat.light_pos.y;
                        let dist = (lx * lx + ly * ly).sqrt();
                        let spot = (1.0 - dist / mat.light_radius).clamp(0.0, 1.0);
                        0.45 + 0.85 * spot * spot
                    } else {
                        1.0
                    };
                    let spec = rim * rim.sqrt() * mat.fresnel.max(0.0) * dir_hit * light_gain * (mat.specular_color.a as f32 / 255.0);
                    let boost = mat.hdr_boost.max(0.0);
                    r = sdr_tonemap_ch(r + (mat.specular_color.r as f32 / 255.0) * spec * boost, boost);
                    g = sdr_tonemap_ch(g + (mat.specular_color.g as f32 / 255.0) * spec * boost, boost);
                    b = sdr_tonemap_ch(b + (mat.specular_color.b as f32 / 255.0) * spec * boost, boost);

                    let col = Color::rgba(
                        (r * 255.0).round().clamp(0.0, 255.0) as u8,
                        (g * 255.0).round().clamp(0.0, 255.0) as u8,
                        (b * 255.0).round().clamp(0.0, 255.0) as u8,
                        (opacity * 255.0).round().clamp(0.0, 255.0) as u8,
                    );
                    (col, cov)
                });
            }
            MaterialQuality::Fast => {
                // Fast interactive fallback: single local neighbor average + tint + SDF bevel rim.
                let step = (mat.blur_radius.round() as i32).clamp(0, 8);
                let snap = BackdropSnap::capture(fb, area, step + 1);
                let bezel = mat.bezel_width.max(1.0);
                let ta = mat.tint.a as f32 / 255.0;
                let tr = (mat.tint.r as f32 / 255.0) * ta;
                let tg = (mat.tint.g as f32 / 255.0) * ta;
                let tb = (mat.tint.b as f32 / 255.0) * ta;
                let rim_scale = mat.fresnel.max(0.0) * (mat.specular_color.a as f32 / 255.0) * 0.7;

                paint_material_pixels(fb, area, clip, |px, py| {
                    let cov = shape_cov(rect, c, px, py);
                    if cov <= 0.0 {
                        return (Color::TRANSPARENT, 0.0);
                    }
                    let (ix, iy) = (px as i32, py as i32);
                    let bg = if step == 0 {
                        snap.texel_rgb(ix, iy)
                    } else {
                        let a = snap.texel_rgb(ix - step, iy);
                        let b = snap.texel_rgb(ix + step, iy);
                        let u = snap.texel_rgb(ix, iy - step);
                        let d = snap.texel_rgb(ix, iy + step);
                        [(a[0] + b[0] + u[0] + d[0]) * 0.25, (a[1] + b[1] + u[1] + d[1]) * 0.25, (a[2] + b[2] + u[2] + d[2]) * 0.25]
                    };
                    let inward = inward_raw(rect, c, px + 0.5, py + 0.5).max(0.0);
                    let rim_t = (1.0 - inward / bezel).clamp(0.0, 1.0);
                    let spec = rim_t * rim_t * rim_scale;
                    let r = (bg[0] * (1.0 - ta) + tr + (mat.specular_color.r as f32 / 255.0) * spec).clamp(0.0, 1.0);
                    let g = (bg[1] * (1.0 - ta) + tg + (mat.specular_color.g as f32 / 255.0) * spec).clamp(0.0, 1.0);
                    let b = (bg[2] * (1.0 - ta) + tb + (mat.specular_color.b as f32 / 255.0) * spec).clamp(0.0, 1.0);
                    let col = Color::rgba(
                        (r * 255.0).round() as u8,
                        (g * 255.0).round() as u8,
                        (b * 255.0).round() as u8,
                        (opacity * 255.0).round() as u8,
                    );
                    (col, cov)
                });
            }
        }
    }
    if let Some(b) = border {
        draw_border(fb, rect, c, b, clip);
    }
}

#[inline]
fn linear_to_srgb_ch(c: f32) -> f32 {
    if c <= 0.0 {
        0.0
    } else if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

pub fn draw_material_group(
    fb: &mut Framebuffer,
    shapes: &[MaterialShape],
    smooth_px: f32,
    border: &Option<Border>,
    mat: &OpticalMaterial,
    clip: Option<Rect>,
    quality: MaterialQuality,
) {
    let border_half = border.map_or(0.0, |b| b.width.max(0.0) * 0.5);
    let Some(area) = MaterialShape::group_bounds(shapes, smooth_px, border_half + 2.0) else {
        return;
    };
    let k = smooth_px.max(0.0);
    let opacity = mat.opacity.clamp(0.0, 1.0);
    if opacity > 0.0 {
        match quality {
            MaterialQuality::Exact => {
                let margin = (mat.refraction_px.abs() + mat.dispersion_px.abs() + mat.blur_radius.abs() + 4.0).ceil() as i32;
                let snap = BackdropSnap::capture(fb, area, margin);
                paint_material_pixels(fb, area, clip, |px, py| {
                    let (cx, cy) = (px + 0.5, py + 0.5);
                    let d_in = MaterialShape::group_inward(shapes, k, cx, cy);
                    let cov = (0.5 + d_in).clamp(0.0, 1.0);
                    if cov <= 0.0 {
                        return (Color::TRANSPARENT, 0.0);
                    }
                    let gx = MaterialShape::group_inward(shapes, k, cx - 0.5, cy) - MaterialShape::group_inward(shapes, k, cx + 0.5, cy);
                    let gy = MaterialShape::group_inward(shapes, k, cx, cy - 0.5) - MaterialShape::group_inward(shapes, k, cx, cy + 0.5);
                    let glen = (gx * gx + gy * gy).sqrt();
                    let (nx, ny) = if glen > 1e-4 { (gx / glen, gy / glen) } else { (0.0, -1.0) };

                    let inward = d_in.max(0.0);
                    let bezel = mat.bezel_width.max(1.0);
                    let t = (1.0 - inward / bezel).clamp(0.0, 1.0);
                    let rim = t * t * (3.0 - 2.0 * t);
                    let r_blur = mat.blur_radius.max(0.0) * (1.0 - 0.35 * rim);

                    let base_x = cx - nx * (rim * mat.refraction_px);
                    let base_y = cy - ny * (rim * mat.refraction_px);
                    let dx = nx * (rim * mat.dispersion_px);
                    let dy = ny * (rim * mat.dispersion_px);

                    let bg_r = snap.sample_kawase_ch(base_x + dx, base_y + dy, r_blur, 0);
                    let bg_g = snap.sample_kawase_ch(base_x, base_y, r_blur, 1);
                    let bg_b = snap.sample_kawase_ch(base_x - dx, base_y - dy, r_blur, 2);

                    let ta = mat.tint.a as f32 / 255.0;
                    let mut r = bg_r * (1.0 - ta) + (mat.tint.r as f32 / 255.0) * ta;
                    let mut g = bg_g * (1.0 - ta) + (mat.tint.g as f32 / 255.0) * ta;
                    let mut b = bg_b * (1.0 - ta) + (mat.tint.b as f32 / 255.0) * ta;

                    if mat.anisotropy > 0.0 {
                        let grain = (cy * 1.7 + (cx * 0.13).sin() * 1.5).sin() * 0.04 * mat.anisotropy.clamp(0.0, 1.0);
                        r = (r + grain).clamp(0.0, 1.0);
                        g = (g + grain).clamp(0.0, 1.0);
                        b = (b + grain).clamp(0.0, 1.0);
                    }

                    let dir_dot = (nx * -INV_SQRT2 + ny * -INV_SQRT2).max(0.0);
                    let dir_hit = dir_dot * 0.65 + 0.35;
                    let light_gain = if mat.light_radius > 0.0 {
                        let lx = cx - mat.light_pos.x;
                        let ly = cy - mat.light_pos.y;
                        let dist = (lx * lx + ly * ly).sqrt();
                        let spot = (1.0 - dist / mat.light_radius).clamp(0.0, 1.0);
                        0.45 + 0.85 * spot * spot
                    } else {
                        1.0
                    };
                    let spec = rim * rim.sqrt() * mat.fresnel.max(0.0) * dir_hit * light_gain * (mat.specular_color.a as f32 / 255.0);
                    let boost = mat.hdr_boost.max(0.0);
                    r = sdr_tonemap_ch(r + (mat.specular_color.r as f32 / 255.0) * spec * boost, boost);
                    g = sdr_tonemap_ch(g + (mat.specular_color.g as f32 / 255.0) * spec * boost, boost);
                    b = sdr_tonemap_ch(b + (mat.specular_color.b as f32 / 255.0) * spec * boost, boost);

                    let col = Color::rgba(
                        (r * 255.0).round().clamp(0.0, 255.0) as u8,
                        (g * 255.0).round().clamp(0.0, 255.0) as u8,
                        (b * 255.0).round().clamp(0.0, 255.0) as u8,
                        (opacity * 255.0).round().clamp(0.0, 255.0) as u8,
                    );
                    (col, cov)
                });
            }
            MaterialQuality::Fast => {
                let step = (mat.blur_radius.round() as i32).clamp(0, 8);
                let snap = BackdropSnap::capture(fb, area, step + 1);
                let bezel = mat.bezel_width.max(1.0);
                let ta = mat.tint.a as f32 / 255.0;
                let tr = (mat.tint.r as f32 / 255.0) * ta;
                let tg = (mat.tint.g as f32 / 255.0) * ta;
                let tb = (mat.tint.b as f32 / 255.0) * ta;
                let rim_scale = mat.fresnel.max(0.0) * (mat.specular_color.a as f32 / 255.0) * 0.7;

                paint_material_pixels(fb, area, clip, |px, py| {
                    let (cx, cy) = (px + 0.5, py + 0.5);
                    let d_in = MaterialShape::group_inward(shapes, k, cx, cy);
                    let cov = (0.5 + d_in).clamp(0.0, 1.0);
                    if cov <= 0.0 {
                        return (Color::TRANSPARENT, 0.0);
                    }
                    let (ix, iy) = (px as i32, py as i32);
                    let bg = if step == 0 {
                        snap.texel_rgb(ix, iy)
                    } else {
                        let a = snap.texel_rgb(ix - step, iy);
                        let b = snap.texel_rgb(ix + step, iy);
                        let u = snap.texel_rgb(ix, iy - step);
                        let d = snap.texel_rgb(ix, iy + step);
                        [(a[0] + b[0] + u[0] + d[0]) * 0.25, (a[1] + b[1] + u[1] + d[1]) * 0.25, (a[2] + b[2] + u[2] + d[2]) * 0.25]
                    };
                    let rim_t = (1.0 - d_in.max(0.0) / bezel).clamp(0.0, 1.0);
                    let spec = rim_t * rim_t * rim_scale;
                    let r = (bg[0] * (1.0 - ta) + tr + (mat.specular_color.r as f32 / 255.0) * spec).clamp(0.0, 1.0);
                    let g = (bg[1] * (1.0 - ta) + tg + (mat.specular_color.g as f32 / 255.0) * spec).clamp(0.0, 1.0);
                    let b = (bg[2] * (1.0 - ta) + tb + (mat.specular_color.b as f32 / 255.0) * spec).clamp(0.0, 1.0);
                    let col = Color::rgba(
                        (r * 255.0).round() as u8,
                        (g * 255.0).round() as u8,
                        (b * 255.0).round() as u8,
                        (opacity * 255.0).round() as u8,
                    );
                    (col, cov)
                });
            }
        }
    }
    if let Some(b) = border {
        if b.width > 0.0 && b.color.a > 0 {
            let h = b.width * 0.5;
            paint_material_pixels(fb, area, clip, |px, py| {
                let d_in = MaterialShape::group_inward(shapes, k, px + 0.5, py + 0.5);
                let co = (0.5 + d_in + h).clamp(0.0, 1.0);
                let ci = (0.5 + d_in - h).clamp(0.0, 1.0);
                let cov = (co - ci).max(0.0);
                if cov <= 0.0 {
                    (Color::TRANSPARENT, 0.0)
                } else {
                    (b.color, cov)
                }
            });
        }
    }
}

pub fn draw_mesh_gradient(
    fb: &mut Framebuffer,
    rect: &Rect,
    chamfer: f32,
    border: &Option<Border>,
    mesh: &MeshGradient,
    clip: Option<Rect>,
) {
    if rect.w <= 0.0 || rect.h <= 0.0 || !mesh.is_valid() {
        return;
    }
    let c = chamfer.max(0.0);
    let nodes: Vec<[f32; 5]> = mesh
        .points
        .iter()
        .map(|p| {
            let lab = p.color.to_oklab();
            [lab.l, lab.a, lab.b, lab.alpha, p.hdr_boost]
        })
        .collect();
    let area = Rect::new(rect.x - 1.0, rect.y - 1.0, rect.w + 2.0, rect.h + 2.0);
    paint_material_pixels(fb, area, clip, |px, py| {
        let cov = shape_cov(rect, c, px, py);
        if cov <= 0.0 {
            return (Color::TRANSPARENT, 0.0);
        }
        let u = ((px + 0.5 - rect.x) / rect.w).clamp(0.0, 1.0);
        let v = ((py + 0.5 - rect.y) / rect.h).clamp(0.0, 1.0);
        let [l, a, b_ch, alpha, boost] = mesh.sample_from_oklab_nodes(&nodes, u, v);
        if alpha <= 0.0 {
            return (Color::TRANSPARENT, 0.0);
        }
        let (lr, lg, lb) = (Oklab { l, a, b: b_ch, alpha }).to_linear_srgb_unclamped();
        let sr = sdr_tonemap_ch(linear_to_srgb_ch(lr.max(0.0)) * boost, boost);
        let sg = sdr_tonemap_ch(linear_to_srgb_ch(lg.max(0.0)) * boost, boost);
        let sb = sdr_tonemap_ch(linear_to_srgb_ch(lb.max(0.0)) * boost, boost);
        let col = Color::rgba(
            (sr * 255.0).round().clamp(0.0, 255.0) as u8,
            (sg * 255.0).round().clamp(0.0, 255.0) as u8,
            (sb * 255.0).round().clamp(0.0, 255.0) as u8,
            (alpha * 255.0).round().clamp(0.0, 255.0) as u8,
        );
        (col, cov)
    });
    if let Some(b) = border {
        draw_border(fb, rect, c, b, clip);
    }
}
