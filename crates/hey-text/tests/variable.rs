// Copyright (c) Vitaly Golik (mjojo)

//! Variable-font instances and signed distance fields on the bundled Onest variable font.

use hey_text::{FontVariation, Fonts, GlyphBitmap, DEFAULT_FONT, SDF_EM_PX};

const WGHT: [u8; 4] = *b"wght";

fn fonts() -> (Fonts, u32) {
    let mut f = Fonts::new();
    let id = f.add_bytes(DEFAULT_FONT).unwrap();
    (f, id)
}

fn ink(b: &GlyphBitmap) -> u64 {
    b.data.iter().map(|&v| v as u64).sum()
}

fn shaped_width(f: &Fonts, font: u32, s: &str) -> f32 {
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    f.shape(font, &chars, false, 32.0).unwrap().iter().map(|g| g.advance).sum()
}

#[test]
fn onest_declares_a_weight_axis() {
    let (f, id) = fonts();
    let axes = f.axes(id);
    let w = axes.iter().find(|a| a.tag == WGHT).expect("wght axis");
    assert!(w.min < w.max && (w.min..=w.max).contains(&w.default), "{w:?}");
}

#[test]
fn heavier_instances_have_more_ink_and_wider_text() {
    let (mut f, id) = fonts();
    let thin = f.add_instance(id, &[FontVariation::new(WGHT, 100.0)]).unwrap();
    let black = f.add_instance(id, &[FontVariation::new(WGHT, 900.0)]).unwrap();
    let g = f.glyph_index(id, 'H').unwrap();
    let (a, b) = (f.bitmap(thin, g, 32.0), f.bitmap(black, g, 32.0));
    assert!(ink(&b) as f64 > ink(&a) as f64 * 1.5, "thin {} black {}", ink(&a), ink(&b));
    assert!(f.advance(black, g, 32.0) >= f.advance(thin, g, 32.0));
    assert!(shaped_width(&f, black, "Hamburg") > shaped_width(&f, thin, "Hamburg"));
}

#[test]
fn default_instance_matches_fontdue() {
    let (mut f, id) = fonts();
    let def = f.axes(id).iter().find(|a| a.tag == WGHT).unwrap().default;
    let inst = f.add_instance(id, &[FontVariation::new(WGHT, def)]).unwrap();
    for ch in ['H', 'a', 'g', 'O'] {
        let g = f.glyph_index(id, ch).unwrap();
        let (a, b) = (f.bitmap(id, g, 32.0), f.bitmap(inst, g, 32.0));
        assert!(
            (a.w as i32 - b.w as i32).abs() <= 1 && (a.h as i32 - b.h as i32).abs() <= 1,
            "{ch}: box {}x{} vs {}x{}",
            a.w,
            a.h,
            b.w,
            b.h
        );
        assert!((a.xmin - b.xmin).abs() <= 1 && (a.ymin - b.ymin).abs() <= 1, "{ch}: origin");
        let (ia, ib) = (ink(&a) as f64, ink(&b) as f64);
        assert!((ia - ib).abs() / ia < 0.03, "{ch}: ink {ia} vs {ib}");
        assert!((f.advance(id, g, 32.0) - f.advance(inst, g, 32.0)).abs() < 0.05, "{ch}: advance");
    }
}

#[test]
fn instance_rasters_are_deterministic() {
    let (mut f, id) = fonts();
    let a = f.add_instance(id, &[FontVariation::new(WGHT, 650.0)]).unwrap();
    let b = f.add_instance(id, &[FontVariation::new(WGHT, 650.0)]).unwrap();
    let g = f.glyph_index(id, 'g').unwrap();
    assert_eq!(f.bitmap(a, g, 27.5).data, f.bitmap(b, g, 27.5).data);
}

#[test]
fn sdf_is_inside_on_the_stem_and_outside_at_the_corner() {
    let (mut f, id) = fonts();
    let g = f.glyph_index(id, 'H').unwrap();
    let s = f.sdf(id, g);
    assert_eq!(s.em_px, SDF_EM_PX);
    assert!(std::sync::Arc::ptr_eq(&s, &f.sdf(id, g)), "cached");
    assert!(s.w > 0 && s.h as f32 > SDF_EM_PX * 0.6, "{}x{}", s.w, s.h);
    assert!(s.data[0] < 16, "corner of the padded box is far outside");
    let inside = |s: &hey_text::GlyphSdf| s.data.iter().filter(|&&v| v >= 128).count();
    assert!(inside(&s) > 0);
    // A heavier instance fills more of the field.
    let black = f.add_instance(id, &[FontVariation::new(WGHT, 900.0)]).unwrap();
    assert!(inside(&f.sdf(black, g)) > inside(&s));
}

#[test]
fn varied_resolves_cached_dynamic_instances_via_shared_ref() {
    let (f, id) = fonts();
    assert_eq!(f.varied(id, &[]), id);
    assert_eq!(f.varied(id, &[FontVariation::new(WGHT, 400.0)]), id, "default axis returns base id");

    let w550 = f.varied(id, &[FontVariation::new(WGHT, 550.0)]);
    let w550_again = f.varied(id, &[FontVariation::new(WGHT, 550.1)]);
    assert_ne!(w550, id);
    assert_eq!(w550, w550_again, "0.5-unit quantization hits cached FontId");

    let w750 = f.varied(id, &[FontVariation::new(WGHT, 750.0)]);
    let g = f.glyph_index(id, 'H').unwrap();
    let ink400 = ink(&f.bitmap(id, g, 32.0));
    let ink550 = ink(&f.bitmap(w550, g, 32.0));
    let ink750 = ink(&f.bitmap(w750, g, 32.0));
    assert!(ink400 < ink550 && ink550 < ink750, "{ink400} < {ink550} < {ink750}");
}

#[test]
fn msdf_splits_channels_at_sharp_glyph_corners() {
    let (f, id) = fonts();
    let g = f.glyph_index(id, 'A').unwrap();
    let m = f.msdf(id, g);
    assert_eq!(m.em_px, SDF_EM_PX);
    assert_eq!(m.data.len(), (m.w * m.h * 4) as usize);
    assert!(std::sync::Arc::ptr_eq(&m, &f.msdf(id, g)), "MSDF is cached");

    // Sharp corners produce distinct RGB channels on corner texels (unlike single-channel SDF where R==G==B).
    let split_texels = m.data.as_chunks::<4>().0.iter().filter(|px| px[0] != px[1] || px[1] != px[2]).count();
    assert!(split_texels > 16, "expected multi-channel corner splits on 'A', got {split_texels}");

    let bmp = m.rasterize_at(64.0);
    assert!(ink(&bmp) > 10_000);
}
