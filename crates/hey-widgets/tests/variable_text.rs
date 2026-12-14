// Copyright (c) Vitaly Golik (mjojo)

//! Spring-driven variable-font typography (`VariableLabel`, `VariableAxis`):
//! hover & press weight springs, mid-flight velocity preservation, scroll-speed modulation,
//! and `prefers-reduced-motion` (`Theme::fast_ms <= 0`).

use hey_core::{MsgSink, Point, Size, UiEvent};
use hey_draw::DrawCmd;
use hey_layout::Style;
use hey_motion::Spring;
use hey_style::Theme;
use hey_text::{Fonts, DEFAULT_FONT};
use hey_widgets::{Label, Ui, VariableAxis, VariableLabel};

const VIEW: Size = Size::new(360.0, 180.0);

fn setup(theme: Theme) -> Ui<()> {
    let mut f = Fonts::new();
    let onest = f.add_bytes(DEFAULT_FONT).unwrap();
    Ui::new(theme, std::sync::Arc::new(f), vec![onest], MsgSink::new())
}

fn first_run_font(ui: &mut Ui<()>) -> u32 {
    ui.paint(VIEW)
        .cmds()
        .iter()
        .find_map(|c| match c {
            DrawCmd::Text(r) => Some(r.font),
            _ => None,
        })
        .expect("expected DrawCmd::Text")
}

fn frame_ink(ui: &mut Ui<()>) -> u64 {
    let fb = ui.render(VIEW);
    let bg = ui.env.theme.palette.desktop;
    fb.data
        .as_chunks::<4>()
        .0
        .iter()
        .map(|px| (px[0].abs_diff(bg.r) as u64) + (px[1].abs_diff(bg.g) as u64) + (px[2].abs_diff(bg.b) as u64))
        .sum()
}

#[test]
fn hover_springs_weight_smoothly_and_preserves_velocity_on_interruption() {
    let mut ui = setup(Theme::dark());
    let root = ui.root();
    let axes = vec![VariableAxis::weight(400.0).on_hover(850.0).with_spring(Spring::DEFAULT)];
    let id = VariableLabel::add(&mut ui, root, VariableLabel::new("Hey Variable", axes).font_size(32.0));

    let base_font = first_run_font(&mut ui);
    let rest_ink = frame_ink(&mut ui);
    assert!(!ui.animating(), "resting VariableLabel must not animate");

    let r = ui.tree.rect(id);
    let inside = Point::new(r.x + r.w * 0.5, r.y + r.h * 0.5);
    ui.event(&UiEvent::PointerMove { pos: inside });
    ui.paint(VIEW);
    assert!(ui.animating(), "hover retargets the weight spring");

    ui.tick(32.0);
    let mid_font = first_run_font(&mut ui);
    let mid_ink = frame_ink(&mut ui);
    assert_ne!(mid_font, base_font, "mid-spring uses a dynamic varied FontId");
    assert!(mid_ink > rest_ink, "heavier mid-spring glyphs draw more ink ({mid_ink} > {rest_ink})");

    // Interrupt mid-flight by leaving hover: spring reverses smoothly without jumping back to rest in 1 tick.
    ui.event(&UiEvent::PointerMove { pos: Point::new(VIEW.w - 2.0, VIEW.h - 2.0) });
    ui.paint(VIEW);
    ui.tick(16.0);
    let rebound_ink = frame_ink(&mut ui);
    assert!(rebound_ink > rest_ink, "interrupted spring glides back continuously rather than snapping");

    let mut guards = 0;
    while ui.animating() {
        ui.tick(16.0);
        ui.paint(VIEW);
        guards += 1;
        assert!(guards < 400, "variable-font spring failed to settle");
    }
    assert_eq!(first_run_font(&mut ui), base_font, "settled spring returns to exact base FontId");
    assert_eq!(frame_ink(&mut ui), rest_ink);
}

#[test]
fn scroll_speed_drives_variable_font_axes_and_decays_to_rest() {
    let mut ui = setup(Theme::dark());
    let root = ui.root();
    let scroller = ui.add_container(root, Style::column().size(320.0, 120.0).scroll(false, true));
    let axes = vec![VariableAxis::weight(350.0).on_scroll(320.0).clamp(100.0, 900.0)];
    let var_id = VariableLabel::add(&mut ui, scroller, VariableLabel::new("Scroll Kinetic", axes).font_size(28.0));
    for i in 0..18 {
        Label::add(&mut ui, scroller, &format!("Scrollable line {i}"));
    }

    ui.paint(VIEW);
    let rest_font = ui
        .paint(VIEW)
        .cmds()
        .iter()
        .find_map(|c| match c {
            DrawCmd::Text(r) => Some(r.font),
            _ => None,
        })
        .unwrap();

    let r = ui.tree.rect(var_id);
    // Flick mouse wheel down over the scroll container.
    ui.event(&UiEvent::Wheel { pos: Point::new(r.x + 10.0, r.y + 10.0), dx: 0.0, dy: -90.0 });
    ui.paint(VIEW);
    assert!(ui.animating(), "scroll impulse drives variable-font spring");
    ui.tick(24.0);
    let moving_font = first_run_font(&mut ui);
    assert_ne!(moving_font, rest_font, "scroll speed modulates variable-font weight");

    let mut steps = 0;
    while ui.animating() {
        ui.tick(24.0);
        ui.paint(VIEW);
        steps += 1;
        assert!(steps < 400, "scroll-driven variable-font spring did not settle");
    }
    assert_eq!(first_run_font(&mut ui), rest_font, "decays back to resting axis value");
}

#[test]
fn reduced_motion_snaps_variable_font_axes_immediately() {
    let mut theme = Theme::dark();
    theme.fast_ms = 0.0;
    let mut ui = setup(theme);
    let root = ui.root();
    let axes = vec![VariableAxis::weight(400.0).on_hover(800.0)];
    let id = VariableLabel::add(&mut ui, root, VariableLabel::new("Instant", axes).font_size(28.0));

    let rest_ink = frame_ink(&mut ui);
    let r = ui.tree.rect(id);
    ui.event(&UiEvent::PointerMove { pos: Point::new(r.x + 8.0, r.y + 8.0) });
    let hover_ink = frame_ink(&mut ui);
    assert!(!ui.animating(), "prefers-reduced-motion must not animate");
    assert!(hover_ink > rest_ink * 12 / 10, "snaps immediately to bold weight ({hover_ink} vs {rest_ink})");
}
