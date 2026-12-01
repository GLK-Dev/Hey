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
