// Copyright (c) Vitaly Golik (mjojo)

//! Colour glyphs keep their own colours in `DrawCmd::Text`; the run colour only fades them.
//! Uses the `COLR` v0 fixture from `hey-text/tests/fonts`: a red square with a half-transparent
//! blue left half, 80 px square at 100 px.

use hey_core::Color;
use hey_draw::{DisplayList, DrawCmd, Glyph, GlyphRun, UiRenderer, Viewport};
use hey_render_cpu::CpuRenderer;
use hey_text::Fonts;
use std::sync::Arc;

fn render(color: Color) -> CpuRenderer {
    let mut fonts = Fonts::new();
    let font = fonts.add_file(concat!(env!("CARGO_MANIFEST_DIR"), "/../hey-text/tests/fonts/color-v0.ttf")).unwrap();
    let id = fonts.glyph_index(font, 'A').unwrap() as u32;
    let mut r = CpuRenderer::new(120, 100);
    r.fonts = Some(Arc::new(fonts));
    r.clear_color = Color::rgba(255, 255, 255, 255);
    let mut l = DisplayList::new();
    l.push(DrawCmd::Text(GlyphRun { font, size_px: 100.0, color, glyphs: vec![Glyph { id, x: 10.0, y: 90.0 }] }));
    r.render(&l, Viewport { width: 120, height: 100, scale: 1.0 });
    r
}

fn near(c: Color, rgb: [u8; 3], tol: u8) -> bool {
    [c.r, c.g, c.b].iter().zip(rgb).all(|(&x, y)| x.abs_diff(y) <= tol)
}

#[test]
fn colour_glyph_ignores_the_run_rgb() {
    // A green run colour must not tint the emoji.
    let r = render(Color::rgba(0, 255, 0, 255));
    // The square spans x 20..100, y 10..90 on screen.
    assert!(near(r.fb.pixel(80, 50), [255, 0, 0], 1), "{:?}", r.fb.pixel(80, 50));
    assert!(near(r.fb.pixel(40, 50), [128, 0, 128], 2), "{:?}", r.fb.pixel(40, 50));
    assert!(near(r.fb.pixel(105, 50), [255, 255, 255], 0), "outside stays clear");
    assert!(near(r.fb.pixel(60, 5), [255, 255, 255], 0), "above the square stays clear");
}

#[test]
fn run_alpha_fades_a_colour_glyph() {
    let r = render(Color::rgba(0, 0, 0, 128));
    // Half of red over white.
    assert!(near(r.fb.pixel(80, 50), [255, 127, 127], 2), "{:?}", r.fb.pixel(80, 50));
}
