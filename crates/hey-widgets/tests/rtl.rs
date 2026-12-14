// Copyright (c) Vitaly Golik (mjojo)

//! Right-to-left UI (`Ui::set_direction`): mirrored rows, controls that fill from the right, sliders whose
//! arrow keys follow the visual direction and vertical scrollbars at the left edge.

use hey_core::{Callback, Modifiers, MouseButton, MsgSink, Point, Rect, Size, UiEvent};
use hey_draw::DrawCmd;
use hey_layout::{Direction, Style};
use hey_style::Theme;
use hey_text::Fonts;
use hey_widgets::{Label, ProgressBar, Slider, Ui};

const VIEW: Size = Size::new(400.0, 300.0);

fn setup<M: 'static>(sink: MsgSink<M>) -> Ui<M> {
    let mut f = Fonts::new();
    let onest = f.add_file(concat!(env!("CARGO_MANIFEST_DIR"), "/../../design/fonts/onest/Onest[wght].ttf")).unwrap();
    Ui::new(Theme::dark(), std::sync::Arc::new(f), vec![onest], sink)
}

fn rects<M: 'static>(ui: &mut Ui<M>) -> Vec<Rect> {
    ui.paint(VIEW)
        .cmds()
        .iter()
        .filter_map(|c| match c {
            DrawCmd::Rect { rect, .. } => Some(*rect),
            _ => None,
        })
        .collect()
}

#[test]
fn direction_is_shared_by_ui_env_and_tree() {
    let mut ui: Ui<()> = setup(MsgSink::new());
    assert_eq!(ui.direction(), Direction::Ltr);
    assert!(!ui.env.rtl());
    ui.set_direction(Direction::Rtl);
    assert_eq!(ui.direction(), Direction::Rtl);
    assert!(ui.env.rtl());
    assert_eq!(ui.tree.direction(), Direction::Rtl);
    let within = Rect::new(10.0, 0.0, 100.0, 20.0);
    assert_eq!(ui.env.flip(Rect::new(10.0, 0.0, 30.0, 20.0), within), Rect::new(80.0, 0.0, 30.0, 20.0));
}

#[test]
fn progress_bar_fills_from_the_right() {
    let mut ui: Ui<()> = setup(MsgSink::new());
    let root = ui.root();
    let pb = ProgressBar::add(&mut ui, root, 0.25, 200.0);
    ui.set_direction(Direction::Rtl);
    let fill = *rects(&mut ui).last().unwrap();
    let r = ui.tree.rect(pb);
    assert_eq!(r.x + r.w, VIEW.w, "the bar itself starts at the right edge");
    assert!((fill.x + fill.w - (r.x + r.w)).abs() < 0.5, "fill {fill:?} in {r:?}");
    assert!((fill.w - r.w * 0.25).abs() < 0.5);
}

#[test]
fn slider_follows_the_visual_direction() {
    let sink = MsgSink::new();
    let mut ui: Ui<f32> = setup(sink.clone());
    let root = ui.root();
    let sl = Slider::add(&mut ui, root, 0.0, 100.0, 50.0, 200.0, Callback::new(|v| v));
    ui.set_direction(Direction::Rtl);
    ui.paint(VIEW);
    let r = ui.tree.rect(sl);
    // The right end is the minimum.
    let p = Point::new(r.x + r.w - 1.0, r.y + r.h / 2.0);
    ui.event(&UiEvent::PointerDown { pos: p, button: MouseButton::Left });
    ui.event(&UiEvent::PointerUp { pos: p, button: MouseButton::Left });
    let v = sink.drain();
    assert!(v.last().is_some_and(|&v| v < 5.0), "{v:?}");
    // ArrowLeft moves the thumb left, which is towards the maximum.
    ui.paint(VIEW);
    let before = *v.last().unwrap();
    ui.event(&UiEvent::KeyDown { code: "ArrowLeft".into(), mods: Modifiers::default() });
    let up = sink.drain();
    assert!(up.last().is_some_and(|&x| x > before), "ArrowLeft in RTL increases: {up:?}");
}

#[test]
fn vertical_scrollbar_moves_to_the_left_edge() {
    let thumb_x = |dir: Direction| {
        let mut ui: Ui<()> = setup(MsgSink::new());
        let root = ui.root();
        let sv = ui.add_container(root, Style::column().size(200.0, 100.0).scroll(false, true));
        for i in 0..20 {
            Label::add(&mut ui, sv, &format!("Row {i}"));
        }
        ui.set_direction(dir);
        let thumb = *rects(&mut ui).last().unwrap();
        let r = ui.tree.rect(sv);
        assert!(thumb.w < 12.0 && thumb.h > 8.0, "{thumb:?}");
        (thumb.x - r.x, r.x + r.w - (thumb.x + thumb.w))
    };
    let (ltr_left, ltr_right) = thumb_x(Direction::Ltr);
    let (rtl_left, rtl_right) = thumb_x(Direction::Rtl);
    assert!(ltr_right < ltr_left);
    assert!(rtl_left < rtl_right);
    assert_eq!(ltr_right, rtl_left);
}

#[test]
fn horizontal_scrollbar_starts_at_right_and_scrolls_left_in_rtl() {
    let mut ui: Ui<()> = setup(MsgSink::new());
    ui.set_direction(Direction::Rtl);
    let root = ui.root();
    let sv = ui.add_container(root, Style::row().size(200.0, 60.0).scroll(true, false));
    for i in 0..8 {
        let box_node = ui.add_container(sv, Style::column().size(80.0, 40.0));
        Label::add(&mut ui, box_node, &format!("Item {i}"));
    }

    let thumb0 = *rects(&mut ui).last().expect("horizontal scrollbar thumb");
    let r = ui.tree.rect(sv);
    assert_eq!(ui.tree.scroll(sv).x, 0.0);
    // At scroll.x == 0 in RTL, the horizontal thumb sits flush with the right margin of the track.
    assert!(
        (r.right() - thumb0.right()) < 4.0 && (thumb0.x - r.x) > 80.0,
        "RTL horizontal thumb at scroll=0 must start on the right: thumb={thumb0:?}, container={r:?}"
    );

    // Dragging the thumb leftward increases scroll.x into the left overflow.
    let grab_pt = Point::new(thumb0.x + thumb0.w * 0.5, thumb0.y + thumb0.h * 0.5);
    let drag_left = Point::new(r.x + 20.0, grab_pt.y);
    ui.event(&UiEvent::PointerDown { pos: grab_pt, button: MouseButton::Left });
    ui.event(&UiEvent::PointerMove { pos: drag_left });
    ui.event(&UiEvent::PointerUp { pos: drag_left, button: MouseButton::Left });
    let after_drag = ui.tree.scroll(sv).x;
    assert!(after_drag > 100.0, "dragging RTL horizontal thumb left must advance scroll.x, got {after_drag}");

    // Reset to 0 and test track paging (clicking to the left of the right-anchored thumb pages forward).
    ui.tree.set_scroll(sv, Point::new(0.0, 0.0));
    ui.paint(VIEW);
    let track_left = Point::new(r.x + 12.0, thumb0.y + thumb0.h * 0.5);
    ui.event(&UiEvent::PointerDown { pos: track_left, button: MouseButton::Left });
    ui.event(&UiEvent::PointerUp { pos: track_left, button: MouseButton::Left });
    let paged = ui.tree.scroll(sv).x;
    assert!(paged > 50.0, "clicking left of RTL thumb must page forward, got {paged}");

    // Horizontal wheel leftward (dx > 0) advances RTL scroll further.
    ui.event(&UiEvent::Wheel { pos: Point::new(r.x + 50.0, r.y + 20.0), dx: 40.0, dy: 0.0 });
    assert!(ui.tree.scroll(sv).x > paged, "wheel dx > 0 scrolls further left in RTL");
}

#[test]
fn checkmarks_dropdown_chevrons_and_directional_icons_mirror_in_rtl() {
    use hey_widgets::{Checkbox, Dropdown, Icon};
    const SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M2 2 L14 8 L2 14 Z"/></svg>"#;

    let inspect_dir = |dir: Direction| {
        let mut ui: Ui<()> = setup(MsgSink::new());
        ui.env.icons.borrow_mut().cache.add_source("arrow", SVG.to_vec());
        ui.set_direction(dir);
        let root = ui.root();
        let cb = Checkbox::add(&mut ui, root, "Accept", true, Callback::new(|_| ()));
        let dd = Dropdown::add(&mut ui, root, vec!["Alpha".into(), "Beta".into()], 0, 160.0, Callback::new(|_| ()));
        Icon::add_directional(&mut ui, root, "arrow", 16.0);
        let list = ui.paint(VIEW);
        let lines: Vec<(Point, Point)> = list
            .cmds()
            .iter()
            .filter_map(|c| match c {
                DrawCmd::Line { a, b, .. } => Some((*a, *b)),
                _ => None,
            })
            .collect();
        let has_flip_transform = list.cmds().iter().any(|c| match c {
            DrawCmd::PushTransform(xf) => (xf.a + 1.0).abs() < 1e-4,
            _ => false,
        });
        (ui.tree.rect(cb), ui.tree.rect(dd), lines, has_flip_transform)
    };

    let (_, dd_ltr, lines_ltr, flip_ltr) = inspect_dir(Direction::Ltr);
    let (_, dd_rtl, lines_rtl, flip_rtl) = inspect_dir(Direction::Rtl);

    assert!(!flip_ltr, "LTR directional icon does not mirror");
    assert!(flip_rtl, "RTL directional icon emits horizontal mirror PushTransform(-1, 1)");

    // First two lines belong to Checkbox checkmark: short tick `a -> b`, long sweep `b -> d`.
    let (a_l, b_l) = lines_ltr[0];
    let (_, d_l) = lines_ltr[1];
    assert!(a_l.x < b_l.x && b_l.x < d_l.x, "LTR checkmark sweeps left-to-right");

    let (a_r, b_r) = lines_rtl[0];
    let (_, d_r) = lines_rtl[1];
    assert!(a_r.x > b_r.x && b_r.x > d_r.x, "RTL checkmark sweeps right-to-left: {a_r:?} -> {b_r:?} -> {d_r:?}");

    // Next two lines belong to Dropdown chevron `▾`: vertex `b` sits near right edge in LTR and left edge in RTL.
    let chev_ltr_x = lines_ltr[2].1.x;
    let chev_rtl_x = lines_rtl[2].1.x;
    assert!(chev_ltr_x > dd_ltr.x + dd_ltr.w * 0.6, "LTR chevron on right ({chev_ltr_x} in {dd_ltr:?})");
    assert!(chev_rtl_x < dd_rtl.x + dd_rtl.w * 0.4, "RTL chevron on left ({chev_rtl_x} in {dd_rtl:?})");
}

#[test]
fn subtree_direction_override_mirrors_controls_and_text_alignment() {
    use hey_widgets::Checkbox;

    let sink = MsgSink::new();
    let mut ui: Ui<f32> = setup(sink.clone());
    // Root UI stays LTR!
    assert_eq!(ui.direction(), Direction::Ltr);
    let root = ui.root();

    // Override a subtree container to RTL inside an LTR root.
    let rtl_card = ui.add_container(root, Style::column().direction(Direction::Rtl).size(300.0, 180.0));
    let rtl_lbl = Label::add(&mut ui, rtl_card, "Subtree RTL");
    let rtl_sl = Slider::add(&mut ui, rtl_card, 0.0, 100.0, 50.0, 200.0, Callback::new(|v| v));
    let rtl_cb = Checkbox::add(&mut ui, rtl_card, "RTL Check", true, Callback::new(|_| 0.0));

    // Nested LTR override inside the RTL subtree.
    let ltr_inner = ui.add_container(rtl_card, Style::column().direction(Direction::Ltr).size(260.0, 60.0));
    let ltr_lbl = Label::add(&mut ui, ltr_inner, "Nested LTR");

    let list = ui.paint(VIEW);
    let runs: Vec<&hey_draw::GlyphRun> = list
        .cmds()
        .iter()
        .filter_map(|c| match c {
            DrawCmd::Text(r) => Some(r),
            _ => None,
        })
        .collect();

    // First text run is "Subtree RTL" inside the 300px RTL subtree -> aligned near the right edge.
    let rtl_lbl_rect = ui.tree.rect(rtl_lbl);
    let rtl_first_glyph_x = runs[0].glyphs.first().unwrap().x;
    assert!(
        rtl_first_glyph_x > rtl_lbl_rect.x + rtl_lbl_rect.w * 0.5,
        "RTL subtree label must right-align ({rtl_first_glyph_x} inside {rtl_lbl_rect:?})"
    );

    // Last text run is "Nested LTR" inside the nested LTR override -> aligned at the left edge.
    let ltr_lbl_rect = ui.tree.rect(ltr_lbl);
    let ltr_first_glyph_x = runs.last().unwrap().glyphs.first().unwrap().x;
    assert!(
        (ltr_first_glyph_x - ltr_lbl_rect.x).abs() < 2.0,
        "nested LTR override label must left-align ({ltr_first_glyph_x} vs {})",
        ltr_lbl_rect.x
    );

    // Clicking the right end of the Slider inside the RTL subtree maps to its minimum (< 5.0).
    let sl_r = ui.tree.rect(rtl_sl);
    let right_end = Point::new(sl_r.right() - 1.0, sl_r.y + sl_r.h * 0.5);
    ui.event(&UiEvent::PointerDown { pos: right_end, button: MouseButton::Left });
    ui.event(&UiEvent::PointerUp { pos: right_end, button: MouseButton::Left });
    let vals = sink.drain();
    assert!(vals.last().is_some_and(|&v| v < 5.0), "RTL subtree slider minimum is on the right, got {vals:?}");

    // Checkbox inside the RTL subtree mirrors its checkmark right-to-left.
    let cb_r = ui.tree.rect(rtl_cb);
    let cb_line = list
        .cmds()
        .iter()
        .find_map(|c| match c {
            DrawCmd::Line { a, b, .. } if cb_r.contains(*a) => Some((*a, *b)),
            _ => None,
        })
        .expect("RTL subtree checkbox checkmark");
    assert!(cb_line.0.x > cb_line.1.x, "RTL subtree checkbox checkmark mirrors right-to-left");
}
