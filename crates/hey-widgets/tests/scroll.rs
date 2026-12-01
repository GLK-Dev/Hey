// Copyright (c) Vitaly Golik (mjojo)

use hey_core::{MouseButton, MsgSink, NodeId, Point, Size, UiEvent};
use hey_draw::DrawCmd;
use hey_layout::Style;
use hey_style::Theme;
use hey_text::Fonts;
use hey_widgets::{Label, Ui};

const VIEW: Size = Size { w: 300.0, h: 200.0 };

fn setup() -> (Ui<()>, NodeId) {
    let mut f = Fonts::new();
    let onest = f.add_file(concat!(env!("CARGO_MANIFEST_DIR"), "/../../design/fonts/onest/Onest[wght].ttf")).unwrap();
    let mut ui = Ui::new(Theme::dark(), std::sync::Arc::new(f), vec![onest], MsgSink::new());
    let root = ui.root();
    let sv = ui.add_container(root, Style::column().size(200.0, 100.0).scroll(false, true));
    for i in 0..20 {
        Label::add(&mut ui, sv, &format!("Row {i}"));
    }
    ui.paint(VIEW);
    (ui, sv)
}

fn wheel(ui: &mut Ui<()>, dy: f32) -> bool {
    let r = ui.tree.rect(ui.tree.children(ui.root())[0]);
    ui.event(&UiEvent::Wheel { pos: Point::new(r.x + 20.0, r.y + 20.0), dx: 0.0, dy })
}

#[test]
fn wheel_on_child_scrolls_container() {
    let (mut ui, sv) = setup();
    assert_eq!(ui.tree.scroll(sv).y, 0.0);
    assert!(wheel(&mut ui, -30.0));
    assert_eq!(ui.tree.scroll(sv).y, 30.0);
    // Clamped at the top and at the bottom.
    assert!(wheel(&mut ui, 100.0));
    assert_eq!(ui.tree.scroll(sv).y, 0.0);
    assert!(!wheel(&mut ui, 100.0));
    assert!(wheel(&mut ui, -100_000.0));
    assert_eq!(ui.tree.scroll(sv).y, ui.tree.max_scroll(sv).y);
}

#[test]
fn wheel_deltas_are_physical_and_scaled_by_dpi() {
    let (mut ui, sv) = setup();
    ui.set_scale(2.0);
    ui.paint(Size::new(600.0, 400.0));
    let r = ui.tree.rect(sv);
    // Pointer and delta both arrive in physical pixels: 60 physical = 30 logical.
    assert!(ui.event(&UiEvent::Wheel { pos: Point::new((r.x + 20.0) * 2.0, (r.y + 20.0) * 2.0), dx: 0.0, dy: -60.0 }));
    assert_eq!(ui.tree.scroll(sv).y, 30.0);
}

#[test]
fn content_is_clipped_and_scrollbar_drawn_on_top() {
    let (mut ui, _) = setup();
    let list = ui.paint(VIEW);
    let cmds = list.cmds();
    assert!(cmds.iter().any(|c| matches!(c, DrawCmd::ClipPush(_))));
    let pop = cmds.iter().rposition(|c| matches!(c, DrawCmd::ClipPop)).unwrap();
    // The thumb is the last command: drawn after the clip is closed.
    assert!(pop < cmds.len() - 1);
    assert!(matches!(cmds.last(), Some(DrawCmd::Rect { .. })));
}

#[test]
fn thumb_drag_scrolls_proportionally() {
    let (mut ui, sv) = setup();
    let r = ui.tree.rect(sv);
    let max = ui.tree.max_scroll(sv).y;
    assert!(max > 0.0);
    // Thumb sits at the right edge, at the top of the track.
    let grab = Point::new(r.x + r.w - 6.0, r.y + 6.0);
    assert!(ui.event(&UiEvent::PointerDown { pos: grab, button: MouseButton::Left }));
    // Drag well past the bottom: scroll is clamped to the maximum.
    ui.event(&UiEvent::PointerMove { pos: Point::new(grab.x, r.y + r.h + 500.0) });
    assert_eq!(ui.tree.scroll(sv).y, max);
    ui.event(&UiEvent::PointerMove { pos: Point::new(grab.x, r.y - 500.0) });
    assert_eq!(ui.tree.scroll(sv).y, 0.0);
    ui.event(&UiEvent::PointerUp { pos: grab, button: MouseButton::Left });
    // After release, moves no longer scroll.
    ui.event(&UiEvent::PointerMove { pos: Point::new(grab.x, r.y + 80.0) });
    assert_eq!(ui.tree.scroll(sv).y, 0.0);
}

#[test]
fn track_click_pages() {
    let (mut ui, sv) = setup();
    let r = ui.tree.rect(sv);
    // Below the thumb on the track: one page down.
    let below = Point::new(r.x + r.w - 6.0, r.y + r.h - 6.0);
    assert!(ui.event(&UiEvent::PointerDown { pos: below, button: MouseButton::Left }));
    ui.event(&UiEvent::PointerUp { pos: below, button: MouseButton::Left });
    assert!(ui.tree.scroll(sv).y > 0.0);
}

/// Ticks the UI at 60 Hz until nothing animates; returns the number of frames.
fn settle(ui: &mut Ui<()>) -> usize {
    let mut frames = 0;
    while ui.animating() {
        ui.tick(16.0);
        frames += 1;
        assert!(frames < 600, "animation did not settle");
    }
    frames
}

#[test]
fn smooth_scroll_glides_to_the_exact_target() {
    let (mut ui, sv) = setup();
    assert!(!ui.smooth_scroll(), "smooth scrolling is opt-in");
    ui.set_smooth_scroll(true);
    assert!(wheel(&mut ui, -30.0));
    // Nothing moves before the first tick.
    assert_eq!(ui.tree.scroll(sv).y, 0.0);
    assert!(ui.animating());
    ui.tick(16.0);
    let mid = ui.tree.scroll(sv).y;
    assert!(mid > 0.0 && mid < 30.0, "mid-flight offset {mid}");
    // A second notch adds to the target, not to the current offset.
    assert!(wheel(&mut ui, -30.0));
    assert!(settle(&mut ui) > 1);
    assert_eq!(ui.tree.scroll(sv).y, 60.0);
    // Past the end: the target clamps to the maximum.
    assert!(wheel(&mut ui, -100_000.0));
    settle(&mut ui);
    assert_eq!(ui.tree.scroll(sv).y, ui.tree.max_scroll(sv).y);
}

#[test]
fn smooth_scroll_is_deterministic() {
    let run = || {
        let (mut ui, sv) = setup();
        ui.set_smooth_scroll(true);
        wheel(&mut ui, -45.0);
        (0..5)
            .map(|_| {
                ui.tick(16.0);
                ui.tree.scroll(sv).y.to_bits()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(run(), run());
}

#[test]
fn smooth_scroll_respects_reduced_motion_and_thumb_drags() {
    let (mut ui, sv) = setup();
    ui.set_smooth_scroll(true);
    let mut theme = Theme::dark();
    theme.fast_ms = 0.0;
    ui.set_theme(theme);
    ui.paint(VIEW);
    assert!(wheel(&mut ui, -30.0));
    assert_eq!(ui.tree.scroll(sv).y, 30.0, "reduced motion scrolls immediately");
    assert!(!ui.animating());

    let (mut ui, sv) = setup();
    ui.set_smooth_scroll(true);
    wheel(&mut ui, -30.0);
    ui.tick(16.0);
    // Grabbing the thumb stops the glide where it is.
    let r = ui.tree.rect(sv);
    let at = ui.tree.scroll(sv).y;
    ui.event(&UiEvent::PointerDown { pos: Point::new(r.x + r.w - 6.0, r.y + 6.0), button: MouseButton::Left });
    assert_eq!(ui.tree.scroll(sv).y, at);
    assert!(!ui.animating());
    // Turning smooth scrolling off finishes any glide at its target.
    wheel(&mut ui, -20.0);
    ui.set_smooth_scroll(false);
    assert!(!ui.animating());
    assert_eq!(ui.tree.scroll(sv).y, at + 20.0);
}
