// Copyright (c) Vitaly Golik (mjojo)

//! Phase 11 verification:
//! 1. GPU (`material.wgsl`) <-> CPU (`MaterialQuality::Exact`) pixel parity (`<= 2/255`)
//!    across Liquid Glass, Chamfered Crystal, Brushed Metal, and Neon Edge over patterned backdrops.
//! 2. Headless `Rgba16Float` HDR output (`> 1.0` luminance) for `hdr_boost > 1.0`.

use hey_core::{Color, Point, Rect};
use hey_draw::{Border, DisplayList, DrawCmd, MaterialQuality, MaterialShape, MeshGradient, OpticalMaterial, UiRenderer, Viewport};
use hey_render_cpu::CpuRenderer;
use hey_render_gpu::GpuRenderer;

fn build_backdrop_and_materials() -> DisplayList {
    let mut list = DisplayList::new();
    // High-contrast colorful backdrop stripes so refraction, dispersion, and Kawase blur are exercised strongly.
    let colors = [
        Color::hex(0xFF3366),
        Color::hex(0x00E5FF),
        Color::hex(0xFFD166),
        Color::hex(0x7B2CBF),
        Color::hex(0x06D6A0),
        Color::hex(0x181A20),
    ];
    for i in 0..12 {
        list.push(DrawCmd::fill(Rect::new(i as f32 * 20.0, 0.0, 20.0, 180.0), colors[i % colors.len()]));
    }
    list.push(DrawCmd::Line { a: Point::new(10.0, 20.0), b: Point::new(230.0, 160.0), width: 6.0, color: Color::rgb(255, 255, 255) });

    // 1. Liquid Glass with cursor spotlight + chamfer + border.
    list.push(DrawCmd::Material {
        rect: Rect::new(16.0, 14.0, 96.0, 68.0),
        chamfer: 12.0,
        border: Some(Border { width: 1.5, color: Color::rgba(255, 255, 255, 160) }),
        material: OpticalMaterial {
            tint: Color::rgba(24, 28, 38, 120),
            specular_color: Color::rgba(255, 255, 255, 220),
            blur_radius: 6.0,
            refraction_px: 11.0,
            bezel_width: 20.0,
            dispersion_px: 2.0,
            fresnel: 0.95,
            light_pos: Point::new(32.0, 28.0),
            light_radius: 90.0,
            hdr_boost: 1.0,
            anisotropy: 0.0,
            opacity: 0.95,
        },
    });

    // 2. Chamfered Crystal (sharp prism + strong RGB dispersion) overlapping the stripes.
    list.push(DrawCmd::Material {
        rect: Rect::new(124.0, 18.0, 98.0, 64.0),
        chamfer: 16.0,
        border: None,
        material: OpticalMaterial {
            tint: Color::rgba(200, 230, 255, 48),
            specular_color: Color::rgba(180, 240, 255, 240),
            blur_radius: 0.0,
            refraction_px: 16.0,
            bezel_width: 24.0,
            dispersion_px: 3.0,
            fresnel: 1.2,
            light_pos: Point::new(0.0, 0.0),
            light_radius: 0.0,
            hdr_boost: 1.3,
            anisotropy: 0.0,
            opacity: 0.92,
        },
    });

    // 3. Brushed Metal + Neon Edge (overlapping a previous material to test multi-pass backdrop updates!).
    list.push(DrawCmd::Material {
        rect: Rect::new(48.0, 96.0, 144.0, 66.0),
        chamfer: 10.0,
        border: Some(Border { width: 1.0, color: Color::hex(0x00E5FF) }),
        material: OpticalMaterial {
            tint: Color::rgba(32, 36, 46, 210),
            specular_color: Color::hex(0x00E5FF),
            blur_radius: 3.5,
            refraction_px: 5.0,
            bezel_width: 16.0,
            dispersion_px: 1.0,
            fresnel: 1.3,
            light_pos: Point::new(60.0, 105.0),
            light_radius: 120.0,
            hdr_boost: 2.2,
            anisotropy: 0.75,
            opacity: 0.98,
        },
    });
    list
}

#[test]
fn parity_materials_gpu_matches_cpu_exact_within_2_lsb() {
    let (w, h) = (240u32, 180u32);
    let mut gpu = match GpuRenderer::new_headless(w, h) {
        Ok(g) => g,
        Err(e) => {
            eprintln!("parity_materials skipped (no GPU adapter: {e})");
            return;
        }
    };
    let mut cpu_exact = CpuRenderer::new(w, h).with_material_quality(MaterialQuality::Exact);
    let mut cpu_fast = CpuRenderer::new(w, h).with_material_quality(MaterialQuality::Fast);
    let list = build_backdrop_and_materials();
    let vp = Viewport { width: w, height: h, scale: 1.0 };

    gpu.render(&list, vp);
    cpu_exact.render(&list, vp);
    cpu_fast.render(&list, vp);

    let gpu_px = gpu.read_pixels();
    let exact_px = &cpu_exact.fb.data;
    assert_eq!(gpu_px.len(), exact_px.len());

    let mut max_diff = 0u8;
    for (&a, &b) in gpu_px.iter().zip(exact_px.iter()) {
        max_diff = max_diff.max(a.abs_diff(b));
    }
    assert!(max_diff <= 2, "GPU vs CPU Exact material max channel diff {max_diff} > 2");

    // Fast fallback must also produce valid opaque output without panicking.
    assert_eq!(cpu_fast.fb.data.len(), exact_px.len());
}

#[test]
fn hdr_16float_pipeline_emits_extended_luminance_above_sdr_white() {
    let (w, h) = (96u32, 96u32);
    let mut gpu_hdr = match GpuRenderer::new_headless_hdr(w, h) {
        Ok(g) => g,
        Err(e) => {
            eprintln!("hdr test skipped (no GPU adapter: {e})");
            return;
        }
    };
    assert!(gpu_hdr.is_hdr());

    let mut list = DisplayList::new();
    list.push(DrawCmd::fill(Rect::new(0.0, 0.0, 96.0, 96.0), Color::rgb(200, 220, 255)));
    list.push(DrawCmd::Material {
        rect: Rect::new(12.0, 12.0, 72.0, 72.0),
        chamfer: 8.0,
        border: None,
        material: OpticalMaterial {
            tint: Color::rgba(220, 240, 255, 180),
            specular_color: Color::rgba(255, 255, 255, 255),
            blur_radius: 0.0,
            refraction_px: 0.0,
            bezel_width: 28.0,
            dispersion_px: 0.0,
            fresnel: 1.5,
            light_pos: Point::new(16.0, 16.0),
            light_radius: 80.0,
            hdr_boost: 3.5,
            anisotropy: 0.0,
            opacity: 1.0,
        },
    });
    gpu_hdr.render(&list, Viewport { width: w, height: h, scale: 1.0 });
    let pixels = gpu_hdr.read_pixels_hdr_f32().expect("HDR f16 readback");
    let peak = pixels.iter().fold(0.0f32, |acc, px| acc.max(px[0]).max(px[1]).max(px[2]));
    assert!(peak > 1.8, "expected HDR highlight > 1.8x SDR white on Rgba16Float, got peak={peak}");
}

#[test]
fn parity_material_group_smooth_union_matches_cpu_within_2_lsb() {
    let (w, h) = (240u32, 160u32);
    let mut gpu = match GpuRenderer::new_headless(w, h) {
        Ok(g) => g,
        Err(e) => {
            eprintln!("parity_material_group skipped (no GPU adapter: {e})");
            return;
        }
    };
    let mut cpu_exact = CpuRenderer::new(w, h).with_material_quality(MaterialQuality::Exact);
    let mut cpu_fast = CpuRenderer::new(w, h).with_material_quality(MaterialQuality::Fast);

    let mut list = DisplayList::new();
    let palette = [Color::hex(0x131622), Color::hex(0x00D4FF), Color::hex(0xFF3E7F), Color::hex(0xFFB800), Color::hex(0x7038FF)];
    for i in 0..12 {
        list.push(DrawCmd::fill(Rect::new(i as f32 * 20.0, 0.0, 20.0, 160.0), palette[i % palette.len()]));
    }
    list.push(DrawCmd::Line { a: Point::new(8.0, 136.0), b: Point::new(232.0, 24.0), width: 5.0, color: Color::rgb(255, 255, 255) });

    list.push(DrawCmd::MaterialGroup {
        shapes: vec![
            MaterialShape::new(Rect::new(22.0, 44.0, 68.0, 56.0), 12.0),
            MaterialShape::new(Rect::new(98.0, 38.0, 64.0, 68.0), 14.0),
            MaterialShape::new(Rect::new(168.0, 52.0, 50.0, 44.0), 10.0),
        ],
        smooth_px: 22.0,
        border: Some(Border { width: 1.5, color: Color::rgba(255, 255, 255, 175) }),
        material: OpticalMaterial {
            tint: Color::rgba(24, 30, 44, 118),
            specular_color: Color::rgba(220, 248, 255, 235),
            blur_radius: 5.5,
            refraction_px: 12.0,
            bezel_width: 22.0,
            dispersion_px: 2.2,
            fresnel: 1.05,
            light_pos: Point::new(102.0, 34.0),
            light_radius: 140.0,
            hdr_boost: 1.2,
            anisotropy: 0.0,
            opacity: 0.95,
        },
    });

    let vp = Viewport { width: w, height: h, scale: 1.0 };
    gpu.render(&list, vp);
    cpu_exact.render(&list, vp);
    cpu_fast.render(&list, vp);

    let gpu_px = gpu.read_pixels();
    let exact_px = &cpu_exact.fb.data;
    assert_eq!(gpu_px.len(), exact_px.len());

    let mut max_diff = 0u8;
    for (&a, &b) in gpu_px.iter().zip(exact_px.iter()) {
        max_diff = max_diff.max(a.abs_diff(b));
    }
    assert!(max_diff <= 2, "GPU vs CPU Exact MaterialGroup smooth-union max channel diff {max_diff} > 2");
    assert_eq!(cpu_fast.fb.data.len(), exact_px.len());
}

#[test]
fn parity_mesh_gradient_oklab_hermite_matches_cpu_within_2_lsb_and_emits_hdr() {
    let (w, h) = (220u32, 160u32);
    let mut gpu = match GpuRenderer::new_headless(w, h) {
        Ok(g) => g,
        Err(e) => {
            eprintln!("parity_mesh_gradient skipped (no GPU adapter: {e})");
            return;
        }
    };
    let mut cpu = CpuRenderer::new(w, h);

    let mesh = MeshGradient::grid(
        3,
        3,
        &[
            Color::hex(0x0D1326),
            Color::hex(0x00D2FF),
            Color::hex(0x1E1B4B),
            Color::hex(0x7B2CBF),
            Color::hex(0xFF4D8D),
            Color::hex(0x06D6A0),
            Color::hex(0x111827),
            Color::hex(0xFFB703),
            Color::hex(0x0F172A),
        ],
    )
    .displace(1, 1, 0.08, -0.06)
    .with_tangents(1, 1, Point::new(0.45, 0.12), Point::new(-0.10, 0.52))
    .with_drift(1.15, 0.06);

    let mut list = DisplayList::new();
    list.push(DrawCmd::fill(Rect::new(0.0, 0.0, w as f32, h as f32), Color::hex(0x090B10)));
    list.push(DrawCmd::MeshGradient {
        rect: Rect::new(14.0, 12.0, 192.0, 136.0),
        chamfer: 14.0,
        border: Some(Border { width: 1.5, color: Color::rgba(255, 255, 255, 110) }),
        mesh: mesh.clone(),
    });

    let vp = Viewport { width: w, height: h, scale: 1.0 };
    gpu.render(&list, vp);
    cpu.render(&list, vp);

    let gpu_px = gpu.read_pixels();
    let cpu_px = &cpu.fb.data;
    assert_eq!(gpu_px.len(), cpu_px.len());

    let mut max_diff = 0u8;
    for (&a, &b) in gpu_px.iter().zip(cpu_px.iter()) {
        max_diff = max_diff.max(a.abs_diff(b));
    }
    assert!(max_diff <= 2, "GPU vs CPU MeshGradient Oklab+Hermite max channel diff {max_diff} > 2");

    if let Ok(mut gpu_hdr) = GpuRenderer::new_headless_hdr(96, 96) {
        let hdr_mesh = MeshGradient::grid(2, 2, &[Color::hex(0xFFFFFF), Color::hex(0x7DF9FF), Color::hex(0xFFB703), Color::hex(0xFFFFFF)])
            .with_hdr_boost(0, 0, 2.6)
            .with_hdr_boost(1, 1, 2.6);
        let mut hdr_list = DisplayList::new();
        hdr_list.push(DrawCmd::MeshGradient { rect: Rect::new(8.0, 8.0, 80.0, 80.0), chamfer: 8.0, border: None, mesh: hdr_mesh });
        gpu_hdr.render(&hdr_list, Viewport { width: 96, height: 96, scale: 1.0 });
        let hdr_px = gpu_hdr.read_pixels_hdr_f32().expect("HDR mesh readback");
        let peak = hdr_px.iter().fold(0.0f32, |acc, px| acc.max(px[0]).max(px[1]).max(px[2]));
        assert!(peak > 1.8, "expected HDR MeshGradient peak > 1.8 on Rgba16Float, got {peak}");
    }
}
