// Copyright (c) Vitaly Golik (mjojo)

//! Tile damage tracking must give the pixels of a full redraw, text included: the bounds of a glyph run
//! are estimated, so moving text across tile edges is the case to check.

use hey_core::{Color, Point, Rect};
use hey_draw::{DisplayList, DrawCmd, UiRenderer, Viewport};
use hey_render_cpu::CpuRenderer;
use hey_text::{layout, Fonts, TextStyle};
use std::sync::Arc;

#[test]
fn moving_text_matches_a_full_redraw() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../design/fonts");
    let mut f = Fonts::new();
    let onest = f.add_file(format!("{root}/onest/Onest[wght].ttf")).unwrap();
    let arabic = f.add_file(format!("{root}/notosansarabic/NotoSansArabic[wdth,wght].ttf")).unwrap();
    let f = Arc::new(f);
    let (w, h) = (330, 210);
    let vp = Viewport { width: w, height: h, scale: 1.0 };

    let scene = |dx: f32, dy: f32, size: f32, text: &str| {
        let mut st = TextStyle::new(vec![onest, arabic], size);
        st.wrap = false;
        let mut l = DisplayList::new();
        l.push(DrawCmd::fill(Rect::new(0.0, 0.0, w as f32, h as f32), Color::rgb(24, 26, 34)));
        let big = layout(&f, text, &st);
        for run in big.to_runs(Point::new(10.0 + dx, 20.0 + dy), Color::rgb(230, 232, 238)) {
            l.push(DrawCmd::Text(run));
        }
        // A second, static run, so some tiles keep their pixels.
        let small = layout(&f, "static footer مرحبا", &TextStyle::new(vec![onest, arabic], 14.0));
        for run in small.to_runs(Point::new(8.0, 190.0), Color::rgb(79, 195, 247)) {
            l.push(DrawCmd::Text(run));
        }
        l
    };

    let mut inc = CpuRenderer::new(w, h);
    inc.fonts = Some(f.clone());
    let frames = [
        (0.0, 0.0, 20.0, "Tile damage"),
        (1.0, 0.0, 20.0, "Tile damage"),
        (63.5, 30.25, 20.0, "Tile damage"),
        (63.5, 30.25, 56.0, "Big Gg"),
        (120.0, 70.0, 56.0, "Big Gg"),
        (5.0, 5.0, 28.0, "مرحبا بالعالم Hey"),
        (5.0, 5.0, 28.0, "fi fl ffi -> =>"),
        (0.0, 0.0, 20.0, "Tile damage"),
    ];
    for (i, (dx, dy, size, text)) in frames.iter().enumerate() {
        let list = scene(*dx, *dy, *size, text);
        inc.render(&list, vp);
        let mut full = CpuRenderer::new(w, h);
        full.fonts = Some(f.clone());
        full.tile_damage = false;
        full.render(&list, vp);
        if inc.fb.data != full.fb.data {
            let p = inc.fb.data.iter().zip(&full.fb.data).position(|(a, b)| a != b).unwrap() / 4;
            panic!("frame {i}: first difference at ({}, {})", p as u32 % w, p as u32 / w);
        }
    }
    let s = inc.tile_stats();
    assert!(s.dirty < s.total, "the last frame reuses some tiles: {s:?}");
}
