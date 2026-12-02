// Copyright (c) Vitaly Golik (mjojo)

//! `Toast`: placement in the bottom trailing corner, each theme's entrance
//! (`Theme::highlight.notify`), reduced motion, deterministic frames and accessibility.

use hey_core::{Color, MsgSink, Rect, Size};
use hey_draw::DrawCmd;
use hey_layout::Direction;
use hey_style::{NotifyStyle, Theme};
use hey_text::Fonts;
use hey_widgets::{Toast, Ui};

const VIEW: Size = Size::new(400.0, 300.0);
const IDS: [&str; 3] = ["industrial-dark", "night-ops", "zeta-remastered"];

fn theme(id: &str) -> Theme {
    Theme::builtin(id).expect("built-in theme")
}

/// A painted, empty UI with a toast just opened (nothing ticked since).
fn toast(theme: Theme, dir: Direction) -> Ui<()> {
    let mut f = Fonts::new();
    let onest = f.add_file(concat!(env!("CARGO_MANIFEST_DIR"), "/../../design/fonts/onest/Onest[wght].ttf")).unwrap();
    let mut ui = Ui::new(theme, std::sync::Arc::new(f), vec![onest], MsgSink::new());
    ui.set_direction(dir);
    ui.paint(VIEW);
    Toast::show(&mut ui, "Saved");
    ui
}

fn frame(ui: &mut Ui<()>, ms: f32) -> Vec<DrawCmd> {
    if ms > 0.0 {
        ui.tick(ms);
    }
    ui.paint(VIEW).cmds().to_vec()
}

fn same_rgb(a: Color, b: Color) -> bool {
    (a.r, a.g, a.b) == (b.r, b.g, b.b)
}

/// The toast panel (the rect filled with the panel colour, any alpha) as (rect, alpha).
fn panel(ui: &Ui<()>, cmds: &[DrawCmd]) -> (Rect, u8) {
    let c = ui.env.theme.palette.panel;
    let found: Vec<(Rect, u8)> = cmds
        .iter()
        .filter_map(|cmd| match cmd {
            DrawCmd::Rect { rect, fill, border: Some(_), .. } if same_rgb(*fill, c) => Some((*rect, fill.a)),
            _ => None,
        })
        .collect();
    assert_eq!(found.len(), 1, "one toast panel: {found:?}");
    found[0]
}

/// Whether the accent strip along the top of the toast is drawn.
fn strip(ui: &Ui<()>, cmds: &[DrawCmd]) -> bool {
    let c = ui.env.theme.palette.focus;
    cmds.iter().any(|cmd| matches!(cmd, DrawCmd::Rect { rect, fill, border: None, .. } if same_rgb(*fill, c) && rect.h == 2.0))
}

fn clips(cmds: &[DrawCmd]) -> Vec<Rect> {
    cmds.iter()
        .filter_map(|c| match c {
            DrawCmd::ClipPush(r) => Some(*r),
            _ => None,
        })
        .collect()
}

fn lines(cmds: &[DrawCmd]) -> usize {
    cmds.iter().filter(|c| matches!(c, DrawCmd::Line { .. })).count()
}

#[test]
fn themes_pick_their_notify_style() {
    assert_eq!(theme("industrial-dark").highlight.notify, NotifyStyle::Slide);
    assert_eq!(theme("night-ops").highlight.notify, NotifyStyle::Scan);
    assert_eq!(theme("zeta-remastered").highlight.notify, NotifyStyle::Instant);
    for id in IDS {
        assert_eq!(theme(id).reduced_motion().highlight.notify_ms, 0.0, "{id}");
    }
}

#[test]
fn sits_in_the_bottom_trailing_corner() {
    for (dir, right) in [(Direction::Ltr, true), (Direction::Rtl, false)] {
        let mut ui = toast(theme("industrial-dark").reduced_motion(), dir);
        let cmds = frame(&mut ui, 0.0);
        let (r, _) = panel(&ui, &cmds);
        assert!(r.bottom() < VIEW.h && r.bottom() > VIEW.h - 40.0, "{dir:?}: near the bottom: {r:?}");
        if right {
            assert!(r.right() < VIEW.w && r.x > VIEW.w / 2.0, "LTR: on the right: {r:?}");
        } else {
            assert!(r.x > 0.0 && r.right() < VIEW.w / 2.0, "RTL: on the left: {r:?}");
        }
    }
}

#[test]
fn industrial_slides_in_and_fades() {
    let mut ui = toast(theme("industrial-dark"), Direction::Ltr);
    assert!(ui.transitioning());
    let ms = ui.env.theme.highlight.notify_ms;
    let offset = ui.env.theme.highlight.notify_offset;
    let start = frame(&mut ui, 0.0);
    let mid = frame(&mut ui, ms * 0.3);
    let end = frame(&mut ui, ms);
    let (a, b, c) = (panel(&ui, &start), panel(&ui, &mid), panel(&ui, &end));
    assert!(a.0.x > b.0.x && b.0.x > c.0.x, "moves in from the right: {a:?} {b:?} {c:?}");
    assert!((a.0.x - c.0.x - offset).abs() < 0.01, "starts notify_offset px out");
    assert!(a.1 < b.1 && b.1 < c.1, "fades in");
    assert_eq!(c.1, ui.env.theme.palette.panel.a, "full alpha at rest");
    assert!(!ui.transitioning(), "done after notify_ms");

    // In RTL it comes in from the left.
    let mut rtl = toast(theme("industrial-dark"), Direction::Rtl);
    let cmds = frame(&mut rtl, 0.0);
    let first = panel(&rtl, &cmds).0;
    let cmds = frame(&mut rtl, ms);
    let rest = panel(&rtl, &cmds).0;
    assert!((rest.x - first.x - offset).abs() < 0.01, "{first:?} -> {rest:?}");
}

#[test]
fn night_ops_reveals_behind_a_scan_line() {
    let mut ui = toast(theme("night-ops"), Direction::Ltr);
    let ms = ui.env.theme.highlight.notify_ms;
    let a = frame(&mut ui, ms * 0.25);
    let b = frame(&mut ui, ms * 0.25);
    let (ca, cb) = (clips(&a), clips(&b));
    assert_eq!((ca.len(), cb.len()), (1, 1), "clipped while revealing");
    assert!(ca[0].h < cb[0].h, "the reveal grows downwards: {ca:?} {cb:?}");
    assert_eq!(ca[0].y, cb[0].y, "from the top");
    assert_eq!(lines(&b), 1, "a scan line at the reveal edge");
    let rest = frame(&mut ui, ms);
    assert!(clips(&rest).is_empty() && lines(&rest) == 0, "plain at rest");
    let (_, alpha) = panel(&ui, &rest);
    assert_eq!(alpha, ui.env.theme.palette.panel.a);
    assert!(!ui.transitioning());
}

#[test]
fn zeta_appears_at_once_and_blinks_its_strip() {
    let mut ui = toast(theme("zeta-remastered"), Direction::Ltr);
    let ms = ui.env.theme.highlight.notify_ms;
    let first = frame(&mut ui, 0.0);
    let (r0, alpha) = panel(&ui, &first);
    assert_eq!(alpha, ui.env.theme.palette.panel.a, "full alpha from the first frame");
    assert!(strip(&ui, &first), "lit in the first quarter");
    let dark = frame(&mut ui, ms * 0.3);
    assert!(!strip(&ui, &dark), "dark in the second quarter");
    assert_eq!(panel(&ui, &dark).0, r0, "does not move");
    let lit = frame(&mut ui, ms * 0.25);
    assert!(strip(&ui, &lit), "lit in the third quarter");
    let rest = frame(&mut ui, ms);
    assert!(strip(&ui, &rest), "lit at rest");
    assert!(!ui.transitioning());
}

#[test]
fn reduced_motion_shows_the_final_frame_at_once() {
    for id in IDS {
        let mut ui = toast(theme(id).reduced_motion(), Direction::Ltr);
        assert!(!ui.transitioning(), "{id}");
        let now = ui.render(VIEW).data;
        ui.tick(1000.0);
        assert_eq!(ui.render(VIEW).data, now, "{id}: nothing changes later");
        let cmds = frame(&mut ui, 0.0);
        assert!(clips(&cmds).is_empty() && strip(&ui, &cmds), "{id}");
    }
}

#[test]
fn frames_depend_only_on_ticks() {
    for id in IDS {
        let render = |steps: &[f32]| {
            let mut ui = toast(theme(id), Direction::Ltr);
            for &ms in steps {
                ui.tick(ms);
            }
            ui.render(VIEW).data
        };
        assert_eq!(render(&[30.0, 20.0, 40.0]), render(&[90.0]), "{id}");
    }
}

#[test]
fn settled_frames_match_reduced_motion() {
    for id in IDS {
        let mut animated = toast(theme(id), Direction::Ltr);
        let mut frames = 0;
        while animated.transitioning() {
            animated.tick(16.0);
            animated.paint(VIEW);
            frames += 1;
            assert!(frames < 100, "{id}: never settles");
        }
        // Reduced motion only zeroes durations, so the colours and layout are the same.
        let mut instant = toast(theme(id).reduced_motion(), Direction::Ltr);
        let a = frame(&mut animated, 0.0);
        let b = frame(&mut instant, 0.0);
        assert_eq!(a, b, "{id}");
    }
}

#[test]
fn closes_and_reports_a_status() {
    let mut f = Fonts::new();
    let onest = f.add_file(concat!(env!("CARGO_MANIFEST_DIR"), "/../../design/fonts/onest/Onest[wght].ttf")).unwrap();
    let mut ui: Ui<()> = Ui::new(theme("night-ops"), std::sync::Arc::new(f), vec![onest], MsgSink::new());
    ui.paint(VIEW);
    let id = Toast::show(&mut ui, "Copied");
    assert_eq!(ui.overlay_count(), 1);
    ui.close_overlay(id);
    ui.paint(VIEW);
    assert_eq!(ui.overlay_count(), 0);
    assert!(!ui.transitioning(), "a closed toast stops animating");
}
