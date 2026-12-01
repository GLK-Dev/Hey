// Copyright (c) Vitaly Golik (mjojo)
//! hey-render-cpu: reference software renderer. Works without a window (headless).
#![warn(missing_docs)]
//!
//! Conventions: pixel center is `(i+0.5, j+0.5)`; the border is centered on the edge
//! of the rectangle; clipping is rounded to whole pixels; blending is straight-alpha "over".
//! Text is drawn from `hey_text::Fonts` rasters (whole pixels, no subpixel positioning).
//! Images come from `images` (nearest-neighbour, whole-pixel rect).

mod material;
mod raster;

use hey_text::Fonts;
use std::sync::Arc;

use hey_core::Color;
use hey_draw::{DisplayList, MaterialQuality, UiRenderer, Viewport};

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
    /// Creates a transparent framebuffer of the given size.
    pub fn new(width: u32, height: u32) -> Self {
        Self { width, height, data: vec![0; (width * height * 4) as usize] }
    }

    /// Fills the whole buffer with `c`.
    pub fn clear(&mut self, c: Color) {
        let (pixels, _) = self.data.as_chunks_mut::<4>();
        for px in pixels {
            *px = [c.r, c.g, c.b, c.a];
        }
    }

    /// Returns the pixel at (`x`, `y`).
    pub fn pixel(&self, x: u32, y: u32) -> Color {
        let i = ((y * self.width + x) * 4) as usize;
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
        }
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
    }

    fn render(&mut self, list: &DisplayList, _viewport: Viewport) {
        debug_assert!(list.validate().is_ok(), "invalid DisplayList");
        self.fb.clear(self.clear_color);
        for (cmd, clip) in list.iter_clipped() {
            raster::draw(&mut self.fb, self.fonts.as_deref(), self.images.as_deref(), cmd, clip, self.material_quality);
        }
    }
}

impl Framebuffer {
    /// Encodes the frame as PNG (RGBA8).
    pub fn encode_png(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let mut enc = png::Encoder::new(&mut out, self.width, self.height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().expect("png header");
        w.write_image_data(&self.data).expect("png data");
        w.finish().expect("png finish");
        out
    }

    /// Writes the framebuffer to `path` as a PNG file.
    pub fn save_png(&self, path: impl AsRef<std::path::Path>) -> std::io::Result<()> {
        std::fs::write(path, self.encode_png())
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
}
