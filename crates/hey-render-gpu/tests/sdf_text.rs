// Copyright (c) Vitaly Golik (mjojo)

//! Large text through signed distance fields: not pixel-identical to the CPU bitmaps (fractional
//! placement, filtered field), so it is compared by total ink and by the share of pixels that differ
//! a lot. With SDF text switched off the same scene must match the CPU renderer exactly.
//! Tests skip (with a note) when the machine has no GPU adapter.

use std::sync::Arc;

use hey_core::{Color, Point};
use hey_draw::{DisplayList, DrawCmd, UiRenderer, Viewport};
use hey_render_cpu::CpuRenderer;
use hey_render_gpu::GpuRenderer;
use hey_text::{layout, FontVariation, Fonts, TextStyle, DEFAULT_FONT};

const W: u32 = 360;
const H: u32 = 200;

fn scene(fonts: &Fonts, font: u32) -> DisplayList {
    let mut list = DisplayList::new();
    for (text, size, y) in [("Hey, SDF!", 64.0, 10.0), ("Ægir 96", 96.0, 80.0)] {
        let mut st = TextStyle::new(vec![font], size);
        st.wrap = false;
        let l = layout(fonts, text, &st);
        for run in l.to_runs(Point::new(12.0, y), Color::hex(0xFFFFFF)) {
            list.push(DrawCmd::Text(run));
        }
    }
    list
}

/// Renders on both backends; `None` when there is no GPU adapter.
fn render(fonts: Arc<Fonts>, font: u32, sdf: Option<f32>) -> Option<(Vec<u8>, Vec<u8>)> {
    let mut gpu = match GpuRenderer::new_headless(W, H) {
        Ok(g) => g,
        Err(e) => {
            eprintln!("sdf_text: skipped ({e})");
            return None;
        }
    };
    let list = scene(&fonts, font);
    let vp = Viewport { width: W, height: H, scale: 1.0 };
    let mut cpu = CpuRenderer::new(W, H);
    cpu.clear_color = Color::hex(0x000000);
    cpu.fonts = Some(fonts.clone());
    cpu.render(&list, vp);
    gpu.clear_color = Color::hex(0x000000);
    gpu.fonts = Some(fonts);
    gpu.set_sdf_text(sdf);
    gpu.render(&list, vp);
    Some((cpu.fb.data.clone(), gpu.read_pixels()))
}

/// Red channel of every pixel (white text on black: the coverage).
fn red(px: &[u8]) -> Vec<u8> {
    px.as_chunks::<4>().0.iter().map(|p| p[0]).collect()
}

fn compare_loose(name: &str, fonts: Arc<Fonts>, font: u32) {
    let Some((cpu, gpu)) = render(fonts, font, Some(48.0)) else { return };
    let (c, g) = (red(&cpu), red(&gpu));
    let ink = |v: &[u8]| v.iter().map(|&x| x as f64).sum::<f64>();
    let (ic, ig) = (ink(&c), ink(&g));
    let far = c.iter().zip(&g).filter(|(a, b)| a.abs_diff(**b) > 96).count();
    let lit = c.iter().filter(|&&v| v > 0).count();
    eprintln!("{name}: ink cpu {ic:.0} gpu {ig:.0}, pixels off by >96: {far} of {lit} lit");
    assert!(ic > 0.0, "{name}: the CPU drew no text");
    assert!((ic - ig).abs() / ic < 0.03, "{name}: ink cpu {ic} vs gpu {ig}");
    // Only edge pixels may disagree strongly (sub-pixel placement); the bodies of strokes must agree.
    assert!((far as f64) < lit as f64 * 0.04, "{name}: {far} of {lit} lit pixels differ strongly");
}

fn fonts() -> (Fonts, u32) {
    let mut f = Fonts::new();
    let id = f.add_bytes(DEFAULT_FONT).unwrap();
    (f, id)
}

#[test]
fn sdf_text_matches_cpu_ink() {
    let (f, id) = fonts();
    compare_loose("sdf default", Arc::new(f), id);
}

#[test]
fn sdf_text_of_a_variable_instance() {
    let (mut f, id) = fonts();
    let bold = f.add_instance(id, &[FontVariation::new(*b"wght", 800.0)]).unwrap();
    compare_loose("sdf wght 800", Arc::new(f), bold);
}

#[test]
fn sdf_off_keeps_exact_parity() {
    let (f, id) = fonts();
    let Some((cpu, gpu)) = render(Arc::new(f), id, None) else { return };
    let max = cpu.iter().zip(&gpu).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
    assert!(max <= 3, "bitmap path must match the CPU renderer (max diff {max})");
}

#[test]
fn msdf_text_under_magnified_transform_stays_crisp() {
    let (f, id) = fonts();
    let fonts = Arc::new(f);
    let mut gpu = match GpuRenderer::new_headless(W, H) {
        Ok(g) => g,
        Err(e) => {
            eprintln!("sdf_text: skipped ({e})");
            return;
        }
    };
    let mut st = TextStyle::new(vec![id], 56.0);
    st.wrap = false;
    let l = layout(&fonts, "AVMW", &st);
    let mut list = DisplayList::new();
    list.push(DrawCmd::PushTransform(hey_draw::Transform2D::scale_around(1.35, 1.35, Point::new(20.0, 20.0))));
    for run in l.to_runs(Point::new(24.0, 28.0), Color::hex(0xFFFFFF)) {
        list.push(DrawCmd::Text(run));
    }
    list.push(DrawCmd::PopTransform);

    let vp = Viewport { width: W, height: H, scale: 1.0 };
    gpu.clear_color = Color::hex(0x000000);
    gpu.fonts = Some(fonts.clone());
    gpu.set_sdf_text(Some(48.0));
    gpu.render(&list, vp);
    let px = red(&gpu.read_pixels());
    let lit = px.iter().filter(|&&v| v > 128).count();
    assert!(lit > 800, "magnified MSDF text should render crisp strokes (lit={lit})");
}
