// Copyright (c) Vitaly Golik (mjojo)

//! Indeterminate progress (`ProgressBar::indeterminate`): each theme's wait style
//! (`Theme::highlight.wait`), the looping clock that drives it, reduced motion, RTL, and that
//! determinate bars are unchanged.

use hey_core::{Color, Insets, MsgSink, NodeId, Rect, Size};
use hey_draw::DrawCmd;
use hey_layout::{Direction, Style};
use hey_style::{Theme, WaitStyle};
use hey_text::Fonts;
use hey_widgets::{ProgressBar, Ui};

const VIEW: Size = Size::new(240.0, 60.0);

fn setup(theme: Theme, indeterminate: bool) -> (Ui<()>, NodeId) {
    let mut f = Fonts::new();
    let onest = f.add_file(concat!(env!("CARGO_MANIFEST_DIR"), "/../../design/fonts/onest/Onest[wght].ttf")).unwrap();
    let mut ui = Ui::new(theme, std::sync::Arc::new(f), vec![onest], MsgSink::new());
    let root = ui.root();
    let col = ui.add_container(root, Style::column().padding(Insets::all(20.0)));
    let bar = if indeterminate { ProgressBar::indeterminate(&mut ui, col, 160.0) } else { ProgressBar::add(&mut ui, col, 0.5, 160.0) };
    ui.paint(VIEW);
    (ui, bar)
}

fn theme(id: &str) -> Theme {
    Theme::builtin(id).expect("built-in theme")
}

/// Advances the clock by `ms` and paints one frame.
fn at(ui: &mut Ui<()>, ms: f32) -> Vec<DrawCmd> {
    if ms > 0.0 {
        ui.tick(ms);
    }
    ui.paint(VIEW).cmds().to_vec()
}

/// The bar's track: the one rect filled with the palette's `line` colour.
fn track(ui: &Ui<()>, cmds: &[DrawCmd]) -> Rect {
    let line = ui.env.theme.palette.line;
    let tracks: Vec<Rect> = cmds
        .iter()
        .filter_map(|c| match c {
            DrawCmd::Rect { rect, fill, .. } if *fill == line => Some(*rect),
            _ => None,
        })
        .collect();
    assert_eq!(tracks.len(), 1, "one track");
    tracks[0]
}

fn same_rgb(a: Color, b: Color) -> bool {
    (a.r, a.g, a.b) == (b.r, b.g, b.b)
}

/// Rects filled with the bar colour (any alpha), as (rect, alpha).
fn fills(ui: &Ui<()>, cmds: &[DrawCmd]) -> Vec<(Rect, u8)> {
    let c = ui.env.theme.palette.focus;
    cmds.iter()
        .filter_map(|cmd| match cmd {
            DrawCmd::Rect { rect, fill, .. } if same_rgb(*fill, c) && fill.a > 0 => Some((*rect, fill.a)),
            _ => None,
        })
        .collect()
}

/// Advances the clock by `ms`, paints and returns the bar-coloured fills.
fn fills_at(ui: &mut Ui<()>, ms: f32) -> Vec<(Rect, u8)> {
    let cmds = at(ui, ms);
    fills(ui, &cmds)
}

fn line_xs(cmds: &[DrawCmd]) -> Vec<f32> {
    cmds.iter()
        .filter_map(|c| match c {
            DrawCmd::Line { a, .. } => Some(a.x),
            _ => None,
        })
        .collect()
}

#[test]
fn indeterminate_bar_loops_without_transitioning() {
    let (ui, _) = setup(theme("industrial-dark"), true);
    assert!(ui.animating(), "an indeterminate bar keeps requesting frames");
    assert!(ui.looping());
    assert!(!ui.transitioning(), "loops are not transitions, so tests can still settle");
}

#[test]
fn industrial_sweeps_a_segment() {
    let (mut ui, _) = setup(theme("industrial-dark"), true);
    assert_eq!(ui.env.theme.highlight.wait, WaitStyle::Segment);
    let period = ui.env.theme.highlight.wait_period_ms;
    let mid = at(&mut ui, period * 0.5);
    let t = track(&ui, &mid);
    let seg = fills(&ui, &mid);
    assert_eq!(seg.len(), 1, "one segment");
    let (r, _) = seg[0];
    assert!((r.w - t.w * 0.3).abs() < 0.5, "a segment 30% wide: {r:?} in {t:?}");
    assert!(r.x >= t.x && r.right() <= t.right() + 0.01);
    let later = fills_at(&mut ui, period * 0.1);
    assert!(later[0].0.x > r.x, "the segment moves in reading direction");
}

#[test]
fn night_ops_steps_a_fading_trail() {
    let (mut ui, _) = setup(theme("night-ops"), true);
    assert_eq!(ui.env.theme.highlight.wait, WaitStyle::Trail);
    let period = ui.env.theme.highlight.wait_period_ms;
    let first = fills_at(&mut ui, period * 0.5);
    assert_eq!(first.len(), 4, "the head and three fading cells");
    let mut by_x = first.clone();
    by_x.sort_by(|a, b| a.0.x.total_cmp(&b.0.x));
    let alphas: Vec<u8> = by_x.iter().map(|f| f.1).collect();
    assert!(alphas.windows(2).all(|w| w[0] < w[1]), "the trail fades behind the head: {alphas:?}");
    // Cells jump rather than glide: a tiny tick keeps them, a longer one moves the head on.
    assert_eq!(fills_at(&mut ui, 1.0), first);
    let moved = fills_at(&mut ui, period * 0.25);
    assert_ne!(moved, first, "the head steps on");
}

#[test]
fn zeta_drifts_clipped_stripes() {
    let (mut ui, _) = setup(theme("zeta-remastered"), true);
    assert_eq!(ui.env.theme.highlight.wait, WaitStyle::Stripes);
    let period = ui.env.theme.highlight.wait_period_ms;
    let cmds = at(&mut ui, 0.0);
    let t = track(&ui, &cmds);
    assert!(cmds.iter().any(|c| matches!(c, DrawCmd::ClipPush(r) if *r == t)), "stripes are clipped to the bar");
    let xs = line_xs(&cmds);
    assert!(xs.len() >= 3, "several stripes: {xs:?}");
    let later = line_xs(&at(&mut ui, period * 0.25));
    assert_ne!(later, xs, "the stripes drift");
    // One full cycle brings back the starting frame.
    let wrapped = line_xs(&at(&mut ui, period * 0.75));
    for (a, b) in wrapped.iter().zip(&xs) {
        assert!((a - b).abs() < 0.01, "{wrapped:?} vs {xs:?}");
    }
}

#[test]
fn reduced_motion_shows_a_still_pattern() {
    for id in ["industrial-dark", "night-ops", "zeta-remastered"] {
        let (mut ui, _) = setup(theme(id).reduced_motion(), true);
        assert!(!ui.animating(), "{id}: nothing loops under reduced motion");
        assert!(!ui.looping());
        let before = at(&mut ui, 0.0);
        assert!(!fills(&ui, &before).is_empty() || !line_xs(&before).is_empty(), "{id}: a still pattern is drawn");
        let a = ui.render(VIEW).data;
        ui.tick(500.0);
        assert_eq!(ui.render(VIEW).data, a, "{id}: the frame does not change");
    }
}

#[test]
fn frames_depend_only_on_ticks() {
    let render = |steps: &[f32]| {
        let (mut ui, _) = setup(theme("night-ops"), true);
        for &ms in steps {
            ui.tick(ms);
        }
        ui.render(VIEW).data
    };
    assert_eq!(render(&[100.0, 200.0, 50.0]), render(&[350.0]));
}

#[test]
fn determinate_bars_are_unchanged() {
    for id in ["industrial-dark", "night-ops", "zeta-remastered"] {
        let (mut ui, _) = setup(theme(id), false);
        assert!(!ui.animating(), "{id}: a determinate bar does not animate");
        let cmds = at(&mut ui, 0.0);
        let t = track(&ui, &cmds);
        let f = fills(&ui, &cmds);
        assert_eq!(f.len(), 1, "{id}: track plus one fill");
        assert_eq!(f[0].0, Rect::new(t.x, t.y, t.w * 0.5, t.h));
        assert_eq!(f[0].1, ui.env.theme.palette.focus.a);
    }
}

#[test]
fn set_switches_between_modes() {
    let (mut ui, bar) = setup(theme("industrial-dark"), true);
    assert!(ui.looping());
    ProgressBar::set(&mut ui, bar, 0.25);
    assert!(!ui.looping() && !ui.animating(), "a value stops the loop");
    ProgressBar::set_indeterminate(&mut ui, bar);
    assert!(ui.looping());
}

#[test]
fn rtl_mirrors_the_pattern() {
    let segment = |dir: Direction| {
        let (mut ui, _) = setup(theme("industrial-dark"), true);
        ui.set_direction(dir);
        let period = ui.env.theme.highlight.wait_period_ms;
        let cmds = at(&mut ui, period * 0.4);
        (track(&ui, &cmds), fills(&ui, &cmds)[0].0)
    };
    let (t, ltr) = segment(Direction::Ltr);
    let (_, rtl) = segment(Direction::Rtl);
    assert!((rtl.x - (2.0 * t.x + t.w - ltr.right())).abs() < 0.01, "{ltr:?} vs {rtl:?}");

    let stripes = |dir: Direction| {
        let (mut ui, _) = setup(theme("zeta-remastered"), true);
        ui.set_direction(dir);
        let cmds = at(&mut ui, 100.0);
        let t = track(&ui, &cmds);
        (t, line_xs(&cmds))
    };
    let (t, ltr) = stripes(Direction::Ltr);
    let (_, rtl) = stripes(Direction::Rtl);
    for (a, b) in ltr.iter().zip(&rtl) {
        assert!((b - (2.0 * t.x + t.w - a)).abs() < 0.01);
    }
}
