// Copyright (c) Vitaly Golik (mjojo)

//! Per-theme hover and focus effects (`Theme::highlight`): what each style draws while it runs,
//! that it settles into a still frame, and that reduced motion shows the final state at once.

use hey_core::{Callback, Color, Insets, MsgSink, NodeId, Point, Size, UiEvent};
use hey_draw::DrawCmd;
use hey_layout::Style;
use hey_style::{Highlight, Theme, Variant};
use hey_text::Fonts;
use hey_widgets::{Button, Ui};

const VIEW: Size = Size::new(240.0, 120.0);
/// The button sits at (PAD, PAD), so focus rings are the only rects that start left of it.
const PAD: f32 = 20.0;

fn setup(theme: Theme) -> (Ui<()>, NodeId) {
    let mut f = Fonts::new();
    let onest = f.add_file(concat!(env!("CARGO_MANIFEST_DIR"), "/../../design/fonts/onest/Onest[wght].ttf")).unwrap();
    let mut ui = Ui::new(theme, std::sync::Arc::new(f), vec![onest], MsgSink::new());
    let root = ui.root();
    let col = ui.add_container(root, Style::column().padding(Insets::all(PAD)));
    let b = Button::add(&mut ui, col, "Highlight", Variant::Secondary, Callback::new(|_| ()));
    ui.paint(VIEW);
    (ui, b)
}

fn theme(id: &str) -> Theme {
    Theme::builtin(id).expect("built-in theme")
}

fn hover(ui: &mut Ui<()>, b: NodeId) {
    ui.event(&UiEvent::PointerMove { pos: Point::new(PAD + 10.0, PAD + 8.0) });
    assert_eq!(ui.hovered(), Some(b));
}

/// Advances the clock by `ms` and paints one frame.
fn at(ui: &mut Ui<()>, ms: f32) -> Vec<DrawCmd> {
    if ms > 0.0 {
        ui.tick(ms);
    }
    ui.paint(VIEW).cmds().to_vec()
}

fn settle(ui: &mut Ui<()>) {
    let mut frames = 0;
    while ui.animating() {
        ui.tick(16.0);
        ui.paint(VIEW);
        frames += 1;
        assert!(frames < 600, "the effect never settles");
    }
}

fn lines(cmds: &[DrawCmd]) -> usize {
    cmds.iter().filter(|c| matches!(c, DrawCmd::Line { .. })).count()
}

fn clips(cmds: &[DrawCmd]) -> usize {
    cmds.iter().filter(|c| matches!(c, DrawCmd::ClipPush(_))).count()
}

fn shadows(cmds: &[DrawCmd]) -> Vec<f32> {
    cmds.iter()
        .filter_map(|c| match c {
            DrawCmd::Rect { shadow: Some(s), .. } => Some(s.blur),
            _ => None,
        })
        .collect()
}

/// Focus rings: transparent outlined rects outside the button, as (outset in px, colour).
fn rings(cmds: &[DrawCmd]) -> Vec<(f32, Color)> {
    cmds.iter()
        .filter_map(|c| match c {
            DrawCmd::Rect { rect, fill, border: Some(b), .. } if *fill == Color::TRANSPARENT && rect.x < PAD - 0.5 => {
                Some((PAD - rect.x, b.color))
            }
            _ => None,
        })
        .collect()
}

fn fills(cmds: &[DrawCmd], color: Color) -> usize {
    cmds.iter().filter(|c| matches!(c, DrawCmd::Rect { fill, .. } if *fill == color)).count()
}

fn plain(mut t: Theme) -> Theme {
    t.highlight = Highlight::default();
    t
}

#[test]
fn plain_highlight_adds_no_effects() {
    let (mut ui, b) = setup(plain(Theme::dark()));
    hover(&mut ui, b);
    ui.focus(b);
    let first = at(&mut ui, 0.0);
    assert_eq!((lines(&first), clips(&first)), (0, 0));
    assert!(shadows(&first).is_empty());
    assert_eq!(rings(&first).len(), 1, "a plain ring appears in place");
    settle(&mut ui);
    assert_eq!(rings(&at(&mut ui, 0.0)), rings(&first));
}

#[test]
fn industrial_hover_sweeps_once_in_amber() {
    let t = theme("industrial-dark");
    let amber = t.highlight.hover_color.expect("industrial sets a sweep colour");
    let (mut ui, b) = setup(t);
    hover(&mut ui, b);
    let mid = at(&mut ui, 0.0);
    let mid = [mid, at(&mut ui, 100.0)].concat();
    let band: Vec<_> = mid
        .iter()
        .filter_map(|c| match c {
            DrawCmd::Line { color, .. } => Some(*color),
            _ => None,
        })
        .collect();
    assert_eq!(band.len(), 2, "one band per frame");
    assert!(band.iter().all(|c| c.with_alpha(255) == amber.with_alpha(255)));
    assert_eq!(clips(&mid), 2, "the band is clipped to the control");
    let end = at(&mut ui, 150.0);
    assert_eq!((lines(&end), clips(&end)), (0, 0), "the sweep runs once");
    settle(&mut ui);
    assert!(!ui.animating());
}

#[test]
fn industrial_focus_ring_contracts_onto_the_control() {
    let (mut ui, b) = setup(theme("industrial-dark"));
    ui.focus(b);
    let r0 = rings(&at(&mut ui, 0.0));
    let r1 = rings(&at(&mut ui, 60.0));
    let r2 = rings(&at(&mut ui, 40.0));
    assert!(ui.animating());
    settle(&mut ui);
    let rest = rings(&at(&mut ui, 0.0));
    assert_eq!([r0.len(), r1.len(), r2.len(), rest.len()], [1, 1, 1, 1]);
    assert!(r0[0].0 > r1[0].0 && r1[0].0 > r2[0].0 && r2[0].0 >= rest[0].0, "{r0:?} {r1:?} {r2:?} {rest:?}");
    assert!((r0[0].0 - rest[0].0 - 6.0).abs() < 0.01, "starts 6 px out");
}

#[test]
fn night_ops_hover_glows_around_the_outline() {
    let t = theme("night-ops");
    let blur = t.highlight.glow_blur;
    assert!(blur > 0.0);
    let (mut ui, b) = setup(t);
    hover(&mut ui, b);
    at(&mut ui, 0.0);
    settle(&mut ui);
    let cmds = at(&mut ui, 0.0);
    assert_eq!(shadows(&cmds), vec![blur]);
    assert_eq!(lines(&cmds), 0);
}

#[test]
fn night_ops_focus_ring_blinks_twice_then_stays() {
    let t = theme("night-ops");
    let (ms, blinks) = (t.highlight.focus_ms, t.highlight.focus_blinks);
    assert_eq!(blinks, 2);
    let (mut ui, b) = setup(t);
    ui.focus(b);
    let mut seen = vec![!rings(&at(&mut ui, 0.0)).is_empty()];
    let half = ms / 2.0;
    seen.push(!rings(&at(&mut ui, half)).is_empty());
    for _ in 0..4 {
        seen.push(!rings(&at(&mut ui, ms)).is_empty());
    }
    // 0, ms/2 (on), 1.5ms (off), 2.5ms (on), 3.5ms (off), 4.5ms (on for good).
    assert_eq!(seen, [true, true, false, true, false, true]);
    assert!(!ui.animating());
    assert_eq!(rings(&at(&mut ui, 1000.0)).len(), 1);
}

#[test]
fn zeta_hover_gloss_and_double_focus_ring() {
    let (mut ui, b) = setup(theme("zeta-remastered"));
    let gloss = Color::rgba(255, 255, 255, 46);
    assert_eq!(fills(&at(&mut ui, 0.0), gloss), 0);
    hover(&mut ui, b);
    ui.focus(b);
    let first = at(&mut ui, 0.0);
    assert_eq!(rings(&first).len(), 2, "the double ring appears at once");
    settle(&mut ui);
    let cmds = at(&mut ui, 0.0);
    assert_eq!(fills(&cmds, gloss), 1);
    let r = rings(&cmds);
    assert_eq!(r.len(), 2);
    assert!(r[0].0 > r[1].0, "the outer ring is drawn first");
    assert_eq!(r[0].1.a, 150);
}

#[test]
fn reduced_motion_shows_the_final_state_at_once() {
    for id in ["industrial-dark", "night-ops", "zeta-remastered"] {
        let (mut ui, b) = setup(theme(id).reduced_motion());
        hover(&mut ui, b);
        ui.focus(b);
        let first = at(&mut ui, 0.0);
        assert_eq!(lines(&first), 0, "{id}: no sweep");
        assert!(!rings(&first).is_empty(), "{id}: the ring shows at once");
        settle(&mut ui);
        assert_eq!(first, at(&mut ui, 0.0), "{id}: the first frame is already final");
    }
}

#[test]
fn settled_effects_paint_identical_frames() {
    for id in ["industrial-dark", "night-ops", "zeta-remastered"] {
        let (mut ui, b) = setup(theme(id));
        hover(&mut ui, b);
        ui.focus(b);
        at(&mut ui, 0.0);
        settle(&mut ui);
        let a = ui.render(VIEW).data;
        ui.tick(5000.0);
        assert!(a == ui.render(VIEW).data, "{id}: settled frames differ");
    }
}
