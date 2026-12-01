// Copyright (c) Vitaly Golik (mjojo)

//! Colour glyphs (`Fonts::color_glyph`) on the fixtures built by `tests/fonts/make_color_fonts.py`:
//! `COLR` v0 layers, `COLR` v1 gradients and composites, and `sbix` PNG strikes.

use hey_text::{Fonts, GlyphImage, DEFAULT_FONT};

fn load(file: &str) -> (Fonts, u32) {
    let mut f = Fonts::new();
    let path = format!("{}/tests/fonts/{file}", env!("CARGO_MANIFEST_DIR"));
    let id = f.add_file(path).unwrap();
    (f, id)
}

fn glyph(f: &Fonts, font: u32, ch: char, size_px: f32) -> std::sync::Arc<GlyphImage> {
    let g = f.glyph_index(font, ch).unwrap();
    f.color_glyph(font, g, size_px).expect("colour glyph")
}

/// RGBA of the pixel whose bottom-left corner is `x` pixels right of the pen and `y` pixels above
/// the baseline; transparent outside the image.
fn px(img: &GlyphImage, x: i32, y: i32) -> [u8; 4] {
    let col = x - img.xmin;
    let row = img.ymin + img.h as i32 - 1 - y;
    if col < 0 || row < 0 || col >= img.w as i32 || row >= img.h as i32 {
        return [0; 4];
    }
    let i = (row as usize * img.w as usize + col as usize) * 4;
    img.data[i..i + 4].try_into().unwrap()
}

fn near(a: [u8; 4], b: [u8; 4], tol: u8) -> bool {
    a.iter().zip(b).all(|(&x, y)| x.abs_diff(y) <= tol)
}

#[test]
fn colr_v0_layers_blend_in_order() {
    let (f, id) = load("color-v0.ttf");
    let img = glyph(&f, id, 'A', 100.0);
    // The square spans x 10..90 and y 0..80 at 100 px.
    assert!(img.xmin <= 10 && img.xmin + img.w as i32 >= 90, "{:?}", (img.xmin, img.w));
    assert!(img.ymin <= 0 && img.ymin + img.h as i32 >= 80, "{:?}", (img.ymin, img.h));
    assert!(near(px(&img, 70, 40), [255, 0, 0, 255], 1), "{:?}", px(&img, 70, 40));
    // Half-transparent blue over red.
    assert!(near(px(&img, 30, 40), [128, 0, 128, 255], 2), "{:?}", px(&img, 30, 40));
    assert_eq!(px(&img, 95, 40)[3], 0);
    assert_eq!(px(&img, 50, 85)[3], 0);
    // Edges are anti-aliased: the right edge sits on a pixel boundary, so it is crisp.
    assert_eq!(px(&img, 89, 40)[3], 255);
}

#[test]
fn glyphs_without_colour_data_return_none() {
    let (f, id) = load("color-v0.ttf");
    let b = f.glyph_index(id, 'B').unwrap();
    assert!(f.color_glyph(id, b, 32.0).is_none());
    let mut plain = Fonts::new();
    let onest = plain.add_bytes(DEFAULT_FONT).unwrap();
    let a = plain.glyph_index(onest, 'a').unwrap();
    assert!(plain.color_glyph(onest, a, 32.0).is_none());
    // Cached either way.
    assert!(plain.color_glyph(onest, a, 32.0).is_none());
}

#[test]
fn colr_v1_linear_gradient_runs_left_to_right() {
    let (f, id) = load("color-v1.ttf");
    let img = glyph(&f, id, 'A', 100.0);
    let left = px(&img, 10, 40);
    let mid = px(&img, 50, 40);
    let right = px(&img, 89, 40);
    assert!(left[0] > 245 && left[2] < 10, "{left:?}");
    assert!(right[2] > 245 && right[0] < 10, "{right:?}");
    assert!(near(mid, [128, 0, 128, 255], 4), "{mid:?}");
    let reds: Vec<u8> = (10..90).map(|x| px(&img, x, 40)[0]).collect();
    assert!(reds.windows(2).all(|w| w[0] >= w[1]), "{reds:?}");
    // The gradient is horizontal: rows agree.
    assert_eq!(px(&img, 50, 5), px(&img, 50, 75));
}

#[test]
fn colr_v1_src_in_keeps_the_source_inside_the_backdrop() {
    let (f, id) = load("color-v1.ttf");
    let img = glyph(&f, id, 'B', 100.0);
    assert!(near(px(&img, 30, 40), [0, 0, 255, 255], 1), "{:?}", px(&img, 30, 40));
    assert_eq!(px(&img, 70, 40)[3], 0, "{:?}", px(&img, 70, 40));
}

#[test]
fn sbix_png_is_placed_and_scaled() {
    let (f, id) = load("color-sbix.ttf");
    let img = glyph(&f, id, 'A', 100.0);
    assert_eq!((img.xmin, img.ymin, img.w, img.h), (10, 0, 80, 80));
    assert_eq!(px(&img, 20, 70), [255, 0, 0, 255], "top-left quadrant is red");
    assert_eq!(px(&img, 70, 70), [0, 255, 0, 255]);
    assert_eq!(px(&img, 20, 10), [0, 255, 0, 255]);

    let half = glyph(&f, id, 'A', 50.0);
    assert_eq!((half.xmin, half.ymin, half.w, half.h), (5, 0, 40, 40));
    assert_eq!(px(&half, 10, 35), [255, 0, 0, 255]);
    assert_eq!(px(&half, 35, 5), [0, 255, 0, 255]);
}

#[test]
fn segoe_ui_emoji_renders_in_colour() {
    let path = "C:/Windows/Fonts/seguiemj.ttf";
    if !std::path::Path::new(path).exists() {
        eprintln!("skipped: {path} not found");
        return;
    }
    let mut f = Fonts::new();
    let id = f.add_file(path).unwrap();
    let img = glyph(&f, id, '\u{1F600}', 32.0);
    assert!(img.w >= 20 && img.h >= 20, "{:?}", (img.w, img.h));
    let mut colours: Vec<[u8; 3]> =
        img.data.as_chunks::<4>().0.iter().filter(|p| p[3] == 255).map(|p| [p[0] / 32, p[1] / 32, p[2] / 32]).collect();
    colours.sort_unstable();
    colours.dedup();
    assert!(colours.len() >= 3, "a grinning face has several colours: {colours:?}");
}
