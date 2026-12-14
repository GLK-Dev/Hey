// Copyright (c) Vitaly Golik (mjojo)

//! Layout morphing by key (`View::morph`): a moved node glides from its old painted position.

use hey_core::{Callback, MsgSink, Size};
use hey_draw::DrawCmd;
use hey_layout::Style;
use hey_style::{Theme, Variant};
use hey_text::Fonts;
use hey_widgets::{Button, Ui, View};

const VIEW: Size = Size::new(240.0, 160.0);

fn setup(theme: Theme) -> Ui<()> {
    let mut f = Fonts::new();
    let onest = f.add_file(concat!(env!("CARGO_MANIFEST_DIR"), "/../../design/fonts/onest/Onest[wght].ttf")).unwrap();
    Ui::new(theme, std::sync::Arc::new(f), vec![onest], MsgSink::new())
}

fn btn(key: &'static str, morph: bool) -> View<()> {
    let v = View::leaf(key, (), move |ui, p| Button::add(ui, p, key, Variant::Secondary, Callback::new(|_| ())));
    if morph {
        v.morph()
    } else {
        v
    }
}

fn column(keys: &[&'static str], morph: bool) -> Vec<View<()>> {
    vec![View::container("col", Style::column(), keys.iter().map(|&k| btn(k, morph)).collect())]
}

fn pixels(ui: &mut Ui<()>) -> Vec<u8> {
    ui.render(VIEW).data
}

/// Painted rects, rounded and sorted. Pixels cannot compare the first frame after a reorder: the buttons are
/// painted in the new order, so their shared anti-aliased border row blends the other way round.
fn rects(ui: &mut Ui<()>) -> Vec<[i32; 4]> {
    let mut v: Vec<[i32; 4]> = ui
        .paint(VIEW)
        .cmds()
        .iter()
        .filter_map(|c| match c {
            DrawCmd::Rect { rect: r, .. } => Some([r.x, r.y, r.w, r.h].map(|f| (f * 100.0).round() as i32)),
            _ => None,
        })
        .collect();
    v.sort();
    v
}

/// Pixels of a fresh `Ui` that shows `views` without any animation.
fn still(views: Vec<View<()>>) -> Vec<u8> {
    let mut ui = setup(Theme::dark());
    let root = ui.root();
    ui.reconcile(root, views);
    pixels(&mut ui)
}

fn settle(ui: &mut Ui<()>) -> usize {
    let mut frames = 0;
    while ui.animating() {
        ui.tick(16.0);
        ui.paint(VIEW);
        frames += 1;
        assert!(frames < 600, "the morph never settles");
    }
    frames
}

#[test]
fn reordered_keys_glide_to_the_new_layout() {
    let mut ui = setup(Theme::dark());
    let root = ui.root();
    ui.reconcile(root, column(&["A", "B"], true));
    let before = rects(&mut ui);
    let first = pixels(&mut ui);
    assert!(!ui.animating(), "the first appearance does not animate");

    ui.reconcile(root, column(&["B", "A"], true));
    assert_eq!(rects(&mut ui), before, "the first frame after the move still shows the old positions");
    assert!(ui.animating());
    ui.tick(16.0);
    assert_ne!(rects(&mut ui), before);
    let mid = pixels(&mut ui);
    assert_ne!(mid, first);

    let after = still(column(&["B", "A"], false));
    assert_ne!(mid, after, "one tick is mid-flight");
    assert!(settle(&mut ui) > 2);
    assert_eq!(pixels(&mut ui), after, "the morph lands exactly on the layout position");
}

#[test]
fn morph_is_deterministic() {
    let run = || {
        let mut ui = setup(Theme::dark());
        let root = ui.root();
        ui.reconcile(root, column(&["A", "B", "C"], true));
        ui.paint(VIEW);
        ui.reconcile(root, column(&["C", "A", "B"], true));
        let mut frames = vec![pixels(&mut ui)];
        for _ in 0..5 {
            ui.tick(16.0);
            frames.push(pixels(&mut ui));
        }
        frames
    };
    assert_eq!(run(), run());
}

#[test]
fn a_key_moving_to_another_parent_morphs_too() {
    let two = |left: &[&'static str], right: &[&'static str]| {
        let side =
            |key: &'static str, keys: &[&'static str]| View::container(key, Style::column(), keys.iter().map(|&k| btn(k, true)).collect());
        vec![View::container("row", Style::row(), vec![side("left", left), side("right", right)])]
    };
    let mut ui = setup(Theme::dark());
    let root = ui.root();
    ui.reconcile(root, two(&["A"], &["B"]));
    let before = rects(&mut ui);
    ui.reconcile(root, two(&[], &["B", "A"]));
    assert_eq!(rects(&mut ui), before, "the shared element starts where it was");
    assert!(ui.animating());
    settle(&mut ui);
    assert_eq!(pixels(&mut ui), still(two(&[], &["B", "A"])));
}

#[test]
fn reduced_motion_moves_immediately() {
    let mut theme = Theme::dark();
    theme.fast_ms = 0.0;
    let mut ui = setup(theme);
    let root = ui.root();
    ui.reconcile(root, column(&["A", "B"], true));
    ui.paint(VIEW);
    ui.reconcile(root, column(&["B", "A"], true));
    let now = pixels(&mut ui);
    assert!(!ui.animating());

    let mut theme = Theme::dark();
    theme.fast_ms = 0.0;
    let mut plain = setup(theme);
    let root = plain.root();
    plain.reconcile(root, column(&["B", "A"], false));
    assert_eq!(now, pixels(&mut plain));
}

struct SurfaceBox {
    fill: hey_core::Color,
    chamfer: f32,
}

impl hey_widgets::Widget<()> for SurfaceBox {
    fn paint(&self, _env: &hey_widgets::Env, rect: hey_core::Rect, _state: hey_style::WidgetState, out: &mut hey_draw::DisplayList) {
        out.push(DrawCmd::Rect { rect, fill: self.fill, border: None, chamfer: self.chamfer, shadow: None });
    }
}

#[test]
fn morphs_size_chamfer_oklab_colour_and_group_opacity_without_bleeding() {
    let card = |w: f32, h: f32, chamfer: f32, hex: u32, opacity: f32| -> Vec<View<()>> {
        let fill = hey_core::Color::hex(hex);
        let inner = View::leaf("inner", hex, move |ui, p| {
            let st = Style::leaf().size(40.0, 20.0);
            ui.add_widget(p, st, SurfaceBox { fill, chamfer: 0.0 }, move |_| Size::new(40.0, 20.0))
        });
        vec![View::widget("card", Style::column().size(w, h), (chamfer.to_bits(), hex), move |_| SurfaceBox { fill, chamfer }, vec![inner])
            .morph_opacity(opacity)]
    };

    let mut ui = setup(Theme::dark());
    let root = ui.root();
    ui.reconcile(root, card(80.0, 40.0, 2.0, 0x1E88E5, 1.0));
    let initial = ui.paint(VIEW);
    assert!(!initial.cmds().iter().any(|c| matches!(c, DrawCmd::PushLayer { .. })), "opaque resting morph emits no offscreen layer");

    // Retarget size (80x40 -> 180x90), chamfer (2 -> 18), colour (blue -> coral), and opacity (1.0 -> 0.45).
    ui.reconcile(root, card(180.0, 90.0, 18.0, 0xFF7043, 0.45));
    ui.paint(VIEW);
    assert!(ui.animating());
    ui.tick(32.0);
    let mid = ui.paint(VIEW);

    let layer_op = mid.cmds().iter().find_map(|c| match c {
        DrawCmd::PushLayer { opacity, .. } => Some(*opacity),
        _ => None,
    });
    assert!(layer_op.is_some_and(|a| a > 0.45 && a < 1.0), "expected intermediate PushLayer opacity, got {layer_op:?}");
    assert!(mid.cmds().iter().any(|c| matches!(c, DrawCmd::PopLayer)));

    let (mid_rect, mid_chamfer, mid_fill) = mid
        .cmds()
        .iter()
        .find_map(|c| match c {
            DrawCmd::Rect { rect, chamfer, fill, .. } => Some((*rect, *chamfer, *fill)),
            _ => None,
        })
        .expect("primary rect");
    assert!(mid_rect.w > 82.0 && mid_rect.w < 178.0, "intermediate width {}", mid_rect.w);
    assert!(mid_rect.h > 41.0 && mid_rect.h < 89.0, "intermediate height {}", mid_rect.h);
    assert!(mid_chamfer > 2.5 && mid_chamfer < 17.5, "intermediate chamfer {mid_chamfer}");
    assert_ne!(mid_fill, hey_core::Color::hex(0x1E88E5));
    assert_ne!(mid_fill, hey_core::Color::hex(0xFF7043));

    // Verify group opacity isolation (zero internal alpha bleeding): overlapping same-colour parent & child
    // inside PushLayer render identically across the child overlap and the parent-only region!
    settle(&mut ui);
    let fb = ui.render(VIEW);
    let at = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * fb.width + x) * 4) as usize;
        [fb.data[i], fb.data[i + 1], fb.data[i + 2], fb.data[i + 3]]
    };
    // (10, 10) is covered by BOTH parent SurfaceBox AND child SurfaceBox; (120, 60) is parent SurfaceBox only.
    assert_eq!(at(10, 10), at(120, 60), "PushLayer prevents internal alpha bleeding on overlapping children");
}
