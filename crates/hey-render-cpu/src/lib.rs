#![forbid(unsafe_code)]
// Copyright (c) Vitaly Golik (mjojo)
//! hey-render-cpu: reference software renderer. Works without a window (headless).
#![warn(missing_docs)]
//!
//! Conventions: pixel center is `(i+0.5, j+0.5)`; the border is centered on the edge
//! of the rectangle; clipping is rounded to whole pixels; blending is straight-alpha "over".
//! Text is drawn from `hey_text::Fonts` rasters (whole pixels, no subpixel positioning).
//! Images come from `images` (nearest-neighbour, whole-pixel rect).

mod damage;
mod material;
mod raster;

pub use damage::TileStats;

use hey_text::Fonts;
use std::sync::Arc;

use hey_core::{Color, Rect};
use hey_draw::{BlendMode, DisplayList, DrawCmd, MaterialQuality, Transform2D, UiRenderer, Viewport};

/// RGBA pixel buffer the CPU renderer draws into.
pub struct Framebuffer {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// RGBA8, row by row, top to bottom.
    pub data: Vec<u8>,
}

impl Framebuffer {
    /// Maximum width or height accepted by [`Framebuffer::new`] (`16384` px) to prevent allocation overflow.
    pub const MAX_DIM: u32 = 16_384;

    /// Creates a transparent framebuffer of the given size (clamped to [`Self::MAX_DIM`]; `0×0` is valid and empty).
    pub fn new(width: u32, height: u32) -> Self {
        let w = width.min(Self::MAX_DIM);
        let h = height.min(Self::MAX_DIM);
        let bytes = (w as usize).saturating_mul(h as usize).saturating_mul(4);
        Self { width: w, height: h, data: vec![0; bytes] }
    }

    /// Fills the whole buffer with `c`.
    pub fn clear(&mut self, c: Color) {
        let (pixels, _) = self.data.as_chunks_mut::<4>();
        for px in pixels {
            *px = [c.r, c.g, c.b, c.a];
        }
    }

    /// Fills the `w`×`h` rectangle at (`x`, `y`) with `c`.
    fn fill_rect(&mut self, x: u32, y: u32, w: u32, h: u32, c: Color) {
        if x >= self.width || y >= self.height || w == 0 || h == 0 {
            return;
        }
        for row in y..y.saturating_add(h).min(self.height) {
            let start = ((row as usize * self.width as usize) + x as usize) * 4;
            let end = start + (w.min(self.width - x) as usize) * 4;
            for px in self.data[start..end].as_chunks_mut::<4>().0 {
                *px = [c.r, c.g, c.b, c.a];
            }
        }
    }

    /// Returns the pixel at (`x`, `y`), or [`Color::TRANSPARENT`] if out of bounds.
    pub fn pixel(&self, x: u32, y: u32) -> Color {
        if x >= self.width || y >= self.height {
            return Color::TRANSPARENT;
        }
        let i = (y as usize * self.width as usize + x as usize) * 4;
        Color::rgba(self.data[i], self.data[i + 1], self.data[i + 2], self.data[i + 3])
    }
}

/// Reference software renderer; its output is the golden baseline.
pub struct CpuRenderer {
    /// Target framebuffer.
    pub fb: Framebuffer,
    /// Colour the framebuffer is cleared to before each frame.
    pub clear_color: Color,
    /// Font registry; without it `DrawCmd::Text` is skipped.
    pub fonts: Option<Arc<Fonts>>,
    /// Image registry; without it `DrawCmd::Image` is skipped.
    pub images: Option<Arc<hey_draw::ImageStore>>,
    /// Quality tier used for `DrawCmd::Material` (`Fast` interactive fallback vs `Exact` parity reference).
    pub material_quality: MaterialQuality,
    /// Redraw only the tiles whose drawing commands changed since the last frame (on by default). The
    /// pixels are identical to a full redraw; turn it off to measure or to rule it out.
    pub tile_damage: bool,
    cache: Option<damage::Cache>,
    stats: TileStats,
}

impl CpuRenderer {
    /// Creates a renderer with a framebuffer of the given size (`MaterialQuality::Fast` by default).
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            fb: Framebuffer::new(width, height),
            clear_color: Color::rgb(0, 0, 0),
            fonts: None,
            images: None,
            material_quality: MaterialQuality::Fast,
            tile_damage: true,
            cache: None,
            stats: TileStats::default(),
        }
    }

    /// How many tiles the last [`render`](UiRenderer::render) drew again.
    pub fn tile_stats(&self) -> TileStats {
        self.stats
    }

    /// Forgets the last frame: the next one is drawn in full. Call it after changing the framebuffer from outside.
    pub fn invalidate(&mut self) {
        self.cache = None;
    }

    /// Sets the [`MaterialQuality`] tier (`Exact` matches GPU `material.wgsl` for golden parity).
    pub fn with_material_quality(mut self, quality: MaterialQuality) -> Self {
        self.material_quality = quality;
        self
    }
}

impl UiRenderer for CpuRenderer {
    fn resize(&mut self, width: u32, height: u32) {
        self.fb = Framebuffer::new(width, height);
        self.cache = None;
    }

    fn render(&mut self, list: &DisplayList, _viewport: Viewport) {
        if self.fb.width == 0 || self.fb.height == 0 {
            self.cache = None;
            self.stats = TileStats::default();
            return;
        }
        let plan = if self.tile_damage {
            let ctx = damage::Context {
                width: self.fb.width,
                height: self.fb.height,
                clear: self.clear_color,
                quality: self.material_quality,
                fonts: self.fonts.as_ref().map_or(0, |f| Arc::as_ptr(f) as usize),
                images: self.images.as_ref().map_or((0, 0), |s| (Arc::as_ptr(s) as usize, s.len())),
            };
            let (plan, stats) = damage::Cache::plan(&mut self.cache, ctx, damage::items(list));
            self.stats = stats;
            plan
        } else {
            self.cache = None;
            self.stats = TileStats::default();
            damage::Plan::Full
        };
        match plan {
            damage::Plan::Keep => {}
            damage::Plan::Full => {
                self.fb.clear(self.clear_color);
                let (w, h) = (self.fb.width, self.fb.height);
                let mut layers: Vec<(Framebuffer, f32, BlendMode, Option<Rect>)> = Vec::new();
                let mut xforms: Vec<Transform2D> = Vec::new();
                let mut cur_xf = Transform2D::IDENTITY;
                for (cmd, clip) in list.iter_clipped() {
                    match cmd {
                        DrawCmd::PushLayer { opacity, blend } => {
                            if layers.len() < 16 {
                                layers.push((Framebuffer::new(w, h), opacity.clamp(0.0, 1.0), *blend, clip));
                            }
                        }
                        DrawCmd::PopLayer => {
                            if let Some((layer_fb, opacity, blend, layer_clip)) = layers.pop() {
                                let dst = match layers.last_mut() {
                                    Some((parent, ..)) => parent,
                                    None => &mut self.fb,
                                };
                                raster::composite_layer(dst, &layer_fb, opacity, blend, layer_clip);
                            }
                        }
                        DrawCmd::PushTransform(xf) => {
                            if xforms.len() < 32 {
                                xforms.push(cur_xf);
                                cur_xf = cur_xf.then(*xf);
                            }
                        }
                        DrawCmd::PopTransform => {
                            cur_xf = xforms.pop().unwrap_or(Transform2D::IDENTITY);
                        }
                        other => {
                            let dst = match layers.last_mut() {
                                Some((top, ..)) => top,
                                None => &mut self.fb,
                            };
                            raster::draw(dst, self.fonts.as_deref(), self.images.as_deref(), other, clip, self.material_quality, cur_xf);
                        }
                    }
                }
                while let Some((layer_fb, opacity, blend, layer_clip)) = layers.pop() {
                    let dst = match layers.last_mut() {
                        Some((parent, ..)) => parent,
                        None => &mut self.fb,
                    };
                    raster::composite_layer(dst, &layer_fb, opacity, blend, layer_clip);
                }
            }
            damage::Plan::Tiles(tiles) => {
                let Some(cache) = self.cache.as_ref() else { return };
                for ((x, y, w, h), cmds) in tiles {
                    self.fb.fill_rect(x, y, w, h, self.clear_color);
                    let tile = Rect::new(x as f32, y as f32, w as f32, h as f32);
                    for i in cmds {
                        let (cmd, clip) = cache.command(i);
                        let clip = match clip {
                            None => tile,
                            Some(c) => match c.intersect(&tile) {
                                Some(r) => r,
                                None => continue,
                            },
                        };
                        raster::draw(
                            &mut self.fb,
                            self.fonts.as_deref(),
                            self.images.as_deref(),
                            cmd,
                            Some(clip),
                            self.material_quality,
                            Transform2D::IDENTITY,
                        );
                    }
                }
            }
        }
    }
}

impl Framebuffer {
    /// Fallibly encodes the frame as PNG (RGBA8). A `0×0` framebuffer encodes as a `1×1` transparent PNG.
    pub fn try_encode_png(&self) -> Result<Vec<u8>, png::EncodingError> {
        let mut out = Vec::new();
        let (w, h, bytes): (u32, u32, &[u8]) =
            if self.width == 0 || self.height == 0 { (1, 1, &[0, 0, 0, 0]) } else { (self.width, self.height, &self.data) };
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header()?;
        writer.write_image_data(bytes)?;
        writer.finish()?;
        Ok(out)
    }

    /// Encodes the frame as PNG (RGBA8), returning an empty buffer only if encoding fails.
    pub fn encode_png(&self) -> Vec<u8> {
        self.try_encode_png().unwrap_or_default()
    }

    /// Writes the framebuffer to `path` as a PNG file.
    pub fn save_png(&self, path: impl AsRef<std::path::Path>) -> std::io::Result<()> {
        let png = self.try_encode_png().map_err(std::io::Error::other)?;
        std::fs::write(path, png)
    }

    /// Decodes PNG (RGBA8) into a frame.
    pub fn decode_png(bytes: &[u8]) -> Result<Self, png::DecodingError> {
        let mut r = png::Decoder::new(bytes).read_info()?;
        let mut buf = vec![0; r.output_buffer_size()];
        let info = r.next_frame(&mut buf)?;
        buf.truncate(info.buffer_size());
        Ok(Self { width: info.width, height: info.height, data: buf })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hey_core::{Point, Rect};
    use hey_draw::{Border, DrawCmd};

    fn render(cmds: Vec<DrawCmd>, w: u32, h: u32) -> Framebuffer {
        let mut r = CpuRenderer::new(w, h);
        let mut l = DisplayList::new();
        cmds.into_iter().for_each(|c| l.push(c));
        r.render(&l, Viewport { width: w, height: h, scale: 1.0 });
        r.fb
    }

    const RED: Color = Color::rgb(255, 0, 0);

    #[test]
    fn solid_rect_is_pixel_exact() {
        let fb = render(vec![DrawCmd::fill(Rect::new(2.0, 2.0, 4.0, 4.0), RED)], 8, 8);
        assert_eq!(fb.pixel(2, 2), RED);
        assert_eq!(fb.pixel(5, 5), RED);
        assert_eq!(fb.pixel(6, 6), Color::rgb(0, 0, 0));
        assert_eq!(fb.pixel(1, 3), Color::rgb(0, 0, 0));
    }

    #[test]
    fn chamfer_cuts_top_left_and_bottom_right_only() {
        let cmd = DrawCmd::Rect { rect: Rect::new(0.0, 0.0, 16.0, 16.0), fill: RED, border: None, chamfer: 8.0, shadow: None };
        let fb = render(vec![cmd], 16, 16);
        let bg = Color::rgb(0, 0, 0);
        assert_eq!(fb.pixel(0, 0), bg, "TL chamfered");
        assert_eq!(fb.pixel(15, 15), bg, "BR chamfered");
        assert_eq!(fb.pixel(15, 0), RED, "TR intact");
        assert_eq!(fb.pixel(0, 15), RED, "BL intact");
        assert_eq!(fb.pixel(8, 8), RED);
    }

    #[test]
    fn clip_limits_drawing() {
        let fb = render(
            vec![DrawCmd::ClipPush(Rect::new(0.0, 0.0, 4.0, 8.0)), DrawCmd::fill(Rect::new(0.0, 0.0, 8.0, 8.0), RED), DrawCmd::ClipPop],
            8,
            8,
        );
        assert_eq!(fb.pixel(3, 4), RED);
        assert_eq!(fb.pixel(4, 4), Color::rgb(0, 0, 0));
    }

    #[test]
    fn border_is_centered_on_edge() {
        let cmd = DrawCmd::Rect {
            rect: Rect::new(4.0, 4.0, 8.0, 8.0),
            fill: Color::rgb(0, 0, 255),
            border: Some(Border { width: 2.0, color: RED }),
            chamfer: 0.0,
            shadow: None,
        };
        let fb = render(vec![cmd], 16, 16);
        assert_eq!(fb.pixel(3, 8), RED, "outer half of the border");
        assert_eq!(fb.pixel(4, 8), RED, "inner half of the border");
        assert_eq!(fb.pixel(5, 8), Color::rgb(0, 0, 255));
        assert_eq!(fb.pixel(2, 8), Color::rgb(0, 0, 0));
    }

    #[test]
    fn line_covers_its_pixels() {
        let fb = render(vec![DrawCmd::Line { a: Point::new(0.0, 4.0), b: Point::new(8.0, 4.0), width: 2.0, color: RED }], 8, 8);
        assert_eq!(fb.pixel(4, 3), RED);
        assert_eq!(fb.pixel(4, 4), RED);
        assert_eq!(fb.pixel(4, 6), Color::rgb(0, 0, 0));
    }

    /// A scene of rects, borders, shadows, lines, text and clips, shifted by `step` so frames differ in places.
    fn scene(step: u32) -> DisplayList {
        let mut l = DisplayList::new();
        l.push(DrawCmd::fill(Rect::new(0.0, 0.0, 300.0, 200.0), Color::rgb(20, 20, 30)));
        for i in 0..6u32 {
            let x = 10.0 + i as f32 * 45.0 + if i == 2 { step as f32 * 3.0 } else { 0.0 };
            l.push(DrawCmd::Rect {
                rect: Rect::new(x, 20.0 + i as f32 * 20.0, 40.0, 30.0),
                fill: Color::rgb(40 * i as u8, 90, 200),
                border: Some(Border { width: 2.0, color: RED }),
                chamfer: 6.0,
                shadow: (i % 2 == 0).then_some(hey_draw::Shadow {
                    offset: Point::new(3.0, 4.0),
                    blur: 12.0,
                    color: Color::rgba(0, 0, 0, 160),
                }),
            });
        }
        l.push(DrawCmd::ClipPush(Rect::new(50.0, 100.0, 120.5, 60.5)));
        l.push(DrawCmd::Line { a: Point::new(40.0, 90.0 + step as f32), b: Point::new(200.0, 170.0), width: 5.0, color: RED });
        l.push(DrawCmd::fill(Rect::new(60.0, 110.0, 200.0, 20.0), Color::rgba(255, 255, 255, 128)));
        l.push(DrawCmd::ClipPop);
        l
    }

    fn assert_same(a: &Framebuffer, b: &Framebuffer, what: &str) {
        assert_eq!((a.width, a.height), (b.width, b.height));
        if a.data != b.data {
            let i = a.data.iter().zip(&b.data).position(|(x, y)| x != y).unwrap() / 4;
            panic!("{what}: first difference at ({}, {})", i as u32 % a.width, i as u32 / a.width);
        }
    }

    #[test]
    fn tiles_match_a_full_redraw() {
        let vp = Viewport { width: 300, height: 200, scale: 1.0 };
        let mut inc = CpuRenderer::new(300, 200);
        for step in [0, 0, 1, 5, 5, 2, 0] {
            let list = scene(step);
            inc.render(&list, vp);
            let mut full = CpuRenderer::new(300, 200);
            full.tile_damage = false;
            full.render(&list, vp);
            assert_same(&inc.fb, &full.fb, &format!("step {step}"));
        }
    }

    #[test]
    fn only_changed_tiles_are_drawn() {
        let vp = Viewport { width: 300, height: 200, scale: 1.0 };
        let mut r = CpuRenderer::new(300, 200);
        r.render(&scene(0), vp);
        assert_eq!(r.tile_stats().dirty, r.tile_stats().total, "the first frame is drawn in full");
        r.render(&scene(0), vp);
        assert_eq!(r.tile_stats().dirty, 0, "an identical frame draws nothing");
        r.render(&scene(1), vp);
        let s = r.tile_stats();
        assert!(s.dirty > 0 && s.dirty * 2 < s.total, "a small change redraws a few tiles: {s:?}");
    }

    #[test]
    fn a_material_frame_is_drawn_in_full() {
        let vp = Viewport { width: 64, height: 64, scale: 1.0 };
        let mut r = CpuRenderer::new(64, 64);
        let mut l = scene(0);
        l.push(DrawCmd::Material {
            rect: Rect::new(4.0, 4.0, 40.0, 40.0),
            chamfer: 4.0,
            border: None,
            material: hey_draw::OpticalMaterial::default(),
        });
        r.render(&l, vp);
        r.render(&l, vp);
        assert_eq!(r.tile_stats().dirty, r.tile_stats().total);
    }

    #[test]
    fn a_rect_wholly_outside_its_clip_draws_nothing() {
        // A filled rect has a solid interior zone; with the clip left of it the visible span is empty.
        let mut r = CpuRenderer::new(64, 64);
        r.tile_damage = false;
        let mut l = DisplayList::new();
        l.push(DrawCmd::ClipPush(Rect::new(0.0, 0.0, 10.0, 64.0)));
        l.push(DrawCmd::fill(Rect::new(30.0, 4.0, 30.0, 30.0), RED));
        l.push(DrawCmd::ClipPop);
        r.render(&l, Viewport { width: 64, height: 64, scale: 1.0 });
        assert_eq!(r.fb.pixel(40, 10), Color::rgb(0, 0, 0));
    }

    #[test]
    fn mesh_gradient_participates_in_tile_damage_identically_to_full_redraw() {
        let vp = Viewport { width: 192, height: 128, scale: 1.0 };
        let mesh = hey_draw::MeshGradient::grid(
            3,
            2,
            &[
                Color::hex(0x0D47A1),
                Color::hex(0x00ACC1),
                Color::hex(0x7C4DFF),
                Color::hex(0x1B5E20),
                Color::hex(0xFFB300),
                Color::hex(0xE91E63),
            ],
        )
        .displace(1, 0, 0.08, 0.06);

        let build = |knob_x: f32| {
            let mut l = DisplayList::new();
            l.push(DrawCmd::MeshGradient { rect: Rect::new(8.0, 8.0, 176.0, 112.0), chamfer: 10.0, border: None, mesh: mesh.clone() });
            l.push(DrawCmd::fill(Rect::new(knob_x, 20.0, 16.0, 16.0), Color::hex(0xFFFFFF)));
            l
        };

        let mut tiled = CpuRenderer::new(192, 128);
        tiled.render(&build(16.0), vp);
        tiled.render(&build(16.0), vp);
        assert_eq!(tiled.tile_stats().dirty, 0, "static MeshGradient triggers 0 dirty tiles");

        tiled.render(&build(140.0), vp);
        assert!(tiled.tile_stats().dirty < tiled.tile_stats().total, "moving foreground redraws only touched tiles");

        let mut full = CpuRenderer::new(192, 128);
        full.tile_damage = false;
        full.render(&build(140.0), vp);
        assert_eq!(tiled.fb.data, full.fb.data, "tile-damaged MeshGradient matches full redraw byte-for-byte");
    }

    #[test]
    fn material_group_fuses_droplets_across_gap() {
        let vp = Viewport { width: 120, height: 80, scale: 1.0 };
        let mut r = CpuRenderer::new(120, 80);
        r.material_quality = hey_draw::MaterialQuality::Exact;
        let shapes = vec![
            hey_draw::MaterialShape::new(Rect::new(16.0, 20.0, 36.0, 40.0), 6.0),
            hey_draw::MaterialShape::new(Rect::new(60.0, 20.0, 36.0, 40.0), 6.0),
        ];
        let mat = hey_draw::OpticalMaterial { tint: Color::rgba(60, 180, 255, 190), ..hey_draw::OpticalMaterial::default() };

        let mut separate = DisplayList::new();
        separate.push(DrawCmd::MaterialGroup { shapes: shapes.clone(), smooth_px: 0.0, border: None, material: mat });
        r.render(&separate, vp);
        // Gap centre (56, 40) is untouched black when smooth_px == 0.
        assert_eq!(r.fb.pixel(56, 40), Color::rgb(0, 0, 0));

        let mut fused = DisplayList::new();
        fused.push(DrawCmd::MaterialGroup { shapes, smooth_px: 22.0, border: None, material: mat });
        r.render(&fused, vp);
        let bridge = r.fb.pixel(56, 40);
        assert!(bridge.b > 100, "smooth_px=22 bridges the gap with optical glass colour: {bridge:?}");
    }
}
