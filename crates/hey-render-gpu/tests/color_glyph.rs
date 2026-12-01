// Copyright (c) Vitaly Golik (mjojo)

//! Colour glyphs (emoji) on the GPU match the CPU renderer pixel for pixel, at small sizes and at
//! sizes that would otherwise take the SDF path, in runs mixed with monochrome glyphs and in faded
//! runs. Uses the `COLR` v0 fixture from `hey-text/tests/fonts`. Tests skip (with a note) when the
//! machine has no GPU adapter.

use std::sync::Arc;

use hey_core::Color;
use hey_draw::{DisplayList, DrawCmd, Glyph, GlyphRun, UiRenderer, Viewport};
use hey_render_cpu::CpuRenderer;
use hey_render_gpu::GpuRenderer;
use hey_text::Fonts;

const W: u32 = 240;
const H: u32 = 140;

fn fonts() -> (Arc<Fonts>, u32, u32, u32) {
    let mut fonts = Fonts::new();
    let font = fonts.add_file(concat!(env!("CARGO_MANIFEST_DIR"), "/../hey-text/tests/fonts/color-v0.ttf")).unwrap();
    let a = fonts.glyph_index(font, 'A').unwrap() as u32;
    let b = fonts.glyph_index(font, 'B').unwrap() as u32;
    (Arc::new(fonts), font, a, b)
}

fn scene(font: u32, a: u32, b: u32) -> DisplayList {
    let mut list = DisplayList::new();
    // Large: colour `A` between two monochrome `B`s, so the run splits into batches.
    let big = vec![Glyph { id: b, x: 4.0, y: 90.0 }, Glyph { id: a, x: 70.0, y: 90.0 }, Glyph { id: b, x: 136.0, y: 90.0 }];
    list.push(DrawCmd::Text(GlyphRun { font, size_px: 64.0, color: Color::hex(0x40C0FF), glyphs: big }));
    // Small and faded.
    let small = vec![Glyph { id: a, x: 10.5, y: 130.25 }, Glyph { id: b, x: 40.0, y: 130.0 }, Glyph { id: a, x: 70.0, y: 130.0 }];
    list.push(DrawCmd::Text(GlyphRun { font, size_px: 24.0, color: Color::rgba(255, 255, 255, 140), glyphs: small }));
    list
}

/// Largest per-channel difference between the backends; `None` when there is no GPU adapter.
fn max_diff(sdf: Option<f32>) -> Option<u8> {
    let mut gpu = match GpuRenderer::new_headless(W, H) {
        Ok(g) => g,
        Err(e) => {
            eprintln!("color_glyph: skipped ({e})");
            return None;
        }
    };
    let (fonts, font, a, b) = fonts();
    let list = scene(font, a, b);
    let vp = Viewport { width: W, height: H, scale: 1.0 };
    let mut cpu = CpuRenderer::new(W, H);
    cpu.clear_color = Color::hex(0x0B0C10);
    cpu.fonts = Some(fonts.clone());
    cpu.render(&list, vp);
    gpu.clear_color = Color::hex(0x0B0C10);
    gpu.fonts = Some(fonts);
    gpu.set_sdf_text(sdf);
    gpu.render(&list, vp);
    let g = gpu.read_pixels();
    // The emoji must actually be there: red at the right half of the large square.
    let i = ((60 * W + 125) * 4) as usize;
    assert!(g[i] > 240 && g[i + 1] < 10 && g[i + 2] < 10, "large emoji missing: {:?}", &g[i..i + 4]);
    if sdf.is_some() {
        // SDF monochrome glyphs differ slightly from the CPU bitmaps; compare the emoji only.
        let mut worst = 0;
        for y in 30..95 {
            for x in 70..140 {
                let i = ((y * W + x) * 4) as usize;
                for c in 0..3 {
                    worst = worst.max(cpu.fb.data[i + c].abs_diff(g[i + c]));
                }
            }
        }
        return Some(worst);
    }
    Some(cpu.fb.data.iter().zip(&g).enumerate().filter(|(i, _)| i % 4 != 3).map(|(_, (c, g))| c.abs_diff(*g)).max().unwrap_or(0))
}

#[test]
fn colour_glyphs_match_the_cpu() {
    if let Some(d) = max_diff(None) {
        assert!(d <= 2, "max channel difference {d}");
    }
}

#[test]
fn colour_glyphs_bypass_sdf_text() {
    if let Some(d) = max_diff(Some(48.0)) {
        assert!(d <= 2, "max channel difference {d}");
    }
}
