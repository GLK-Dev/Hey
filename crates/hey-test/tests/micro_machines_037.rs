// Copyright (c) Vitaly Golik (mjojo)

//! Headless `Harness` verification for `0.3.7`:
//! 1. `VectorMachine` trim-path draw-on, value binding and spring *Magic Replace* state morphs
//!    (deterministic command streams, interruptible mid-flight, settling with `!ui.animating()`).
//! 2. `MagneticReticle` pull/aura that never moves layout or hit-testing, and its reduced-motion bypass.
//! 3. Procedural `SoundCue`s from real interactions, the auto-mute rules and `SoundSynth` determinism.

use hey_core::{Callback, MouseButton, Point, UiEvent};
use hey_draw::{DisplayList, DrawCmd, Transform2D};
use hey_layout::Style;
use hey_style::Theme;
use hey_test::Harness;
use hey_widgets::{
    Button, MagneticReticle, Slider, SoundCue, SoundKind, SoundSynth, TrimPath, VectorBinding, VectorIcon, VectorMachine, View,
};

fn lines(list: &DisplayList) -> Vec<(Point, Point)> {
    list.cmds()
        .iter()
        .filter_map(|c| match c {
            DrawCmd::Line { a, b, .. } => Some((*a, *b)),
            _ => None,
        })
        .collect()
}

fn stroke_len(list: &DisplayList) -> f32 {
    lines(list).iter().map(|(a, b)| ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt()).sum()
}

fn icon_view(on: bool) -> Vec<View<()>> {
    vec![VectorMachine::toggle(VectorIcon::Play, VectorIcon::Pause, on).size(48.0).label("Play").view("pp")]
}

#[test]
fn checkmark_draws_on_and_settles() {
    let mut h = Harness::<()>::new(200.0, 120.0);
    let root = h.ui.root();
    h.ui.reconcile(root, vec![VectorMachine::checkmark().size(48.0).label("Done").view("check")]);
    let first = h.ui.paint(h.viewport);
    assert!(stroke_len(&first) < 1.0, "draw-on starts from an empty stroke");
    assert!(h.ui.animating());

    let full = VectorIcon::Check.outline().length() * 2.0; // 48 px box over a 24-unit viewbox
    let mut prev = 0.0;
    for _ in 0..6 {
        h.advance(16);
        let l = stroke_len(&h.ui.paint(h.viewport));
        assert!(l >= prev - 1e-3, "trim end grows monotonically early on: {l} < {prev}");
        prev = l;
    }
    h.settle();
    let settled = stroke_len(&h.ui.paint(h.viewport));
    assert!((settled - full).abs() < 0.05 * full, "settled stroke {settled} vs {full}");
    assert!(!h.ui.animating());
}

#[test]
fn magic_replace_morphs_deterministically_and_is_interruptible() {
    let run = || {
        let mut h = Harness::<()>::new(200.0, 120.0);
        let root = h.ui.root();
        h.ui.reconcile(root, icon_view(false));
        h.settle();
        let play = h.ui.paint(h.viewport);
        h.ui.reconcile(root, icon_view(true));
        let mut frames = Vec::new();
        for _ in 0..5 {
            h.advance(16);
            frames.push(h.ui.paint(h.viewport).dump());
        }
        // Flip back mid-flight: the reverse morph starts from the shape on screen, not from Pause.
        let mid = lines(&h.ui.paint(h.viewport));
        h.ui.reconcile(root, icon_view(false));
        let after_flip = lines(&h.ui.paint(h.viewport));
        assert_eq!(mid.len(), after_flip.len());
        let jump: f32 = mid.iter().zip(&after_flip).map(|(p, q)| (p.0.x - q.0.x).abs() + (p.0.y - q.0.y).abs()).fold(0.0, f32::max);
        assert!(jump < 0.5, "interrupting a morph must not snap ({jump} px)");
        h.settle();
        assert!(!h.ui.animating());
        let back = h.ui.paint(h.viewport);
        assert_eq!(lines(&back), lines(&play), "the machine settles exactly on the original state");
        frames
    };
    let a = run();
    assert_eq!(a, run(), "identical input gives identical command streams");
    assert_ne!(a.first(), a.last(), "the morph moves between frames");
}

#[test]
fn value_binding_drives_trim_and_rotation_and_reduced_motion_jumps() {
    let mut h = Harness::<()>::new(200.0, 120.0);
    let root = h.ui.root();
    let ring = |v: f32| vec![VectorMachine::<()>::progress_ring(v).size(48.0).label("Upload").view("ring")];
    h.ui.reconcile(root, ring(0.25));
    h.settle();
    let quarter = stroke_len(&h.ui.paint(h.viewport));
    h.ui.reconcile(root, ring(0.75));
    h.settle();
    let three = stroke_len(&h.ui.paint(h.viewport));
    assert!((three / quarter - 3.0).abs() < 0.05, "trim follows the value: {quarter} -> {three}");
    let a11y = h.ui.a11y_tree();
    assert!(a11y.nodes.iter().any(|n| n.a11y.range.is_some_and(|r| (r.2 - 0.75).abs() < 1e-6)));

    // Rotation binding: a chevron at value 1 points down (90 degrees).
    let chev = |v: f32| {
        vec![VectorMachine::<()>::new([VectorIcon::ChevronRight])
            .bind(VectorBinding::Rotate { from_deg: 0.0, to_deg: 90.0 })
            .value(v)
            .size(24.0)
            .view("chev")]
    };
    h.ui.reconcile(root, chev(1.0));
    h.settle();
    let down = lines(&h.ui.paint(h.viewport));
    let tip = down.iter().map(|l| l.1.y).fold(f32::MIN, f32::max);
    let top = down.iter().map(|l| l.0.y.min(l.1.y)).fold(f32::MAX, f32::min);
    assert!(tip - top < 10.0, "rotated chevron is wide and flat, not tall: {top}..{tip}");

    let mut r = Harness::<()>::with_theme(Theme::dark().reduced_motion(), 200.0, 120.0);
    let root = r.ui.root();
    r.ui.reconcile(root, vec![VectorMachine::checkmark().size(48.0).view("check")]);
    let l = stroke_len(&r.ui.paint(r.viewport));
    assert!(l > 0.9 * VectorIcon::Check.outline().length() * 2.0, "reduced motion skips the draw-on");
    assert!(!r.ui.animating());
    r.ui.reconcile(root, vec![VectorMachine::<()>::spinner().view("spin")]);
    let a = r.ui.paint(r.viewport).dump();
    r.advance(300);
    assert_eq!(a, r.ui.paint(r.viewport).dump(), "spinners stand still under reduced motion");
}

#[test]
fn spinner_rotates_its_trim_window_with_the_clock() {
    let mut h = Harness::<()>::new(200.0, 120.0);
    let root = h.ui.root();
    h.ui.reconcile(root, vec![VectorMachine::<()>::spinner().size(48.0).view("spin")]);
    let a = h.ui.paint(h.viewport);
    h.advance(275);
    let b = h.ui.paint(h.viewport);
    assert!(h.ui.looping());
    assert_ne!(lines(&a), lines(&b));
    assert!((stroke_len(&a) - stroke_len(&b)).abs() < 0.5, "only the window rotates; its length stays");
    assert_eq!(TrimPath::new(0.0, 0.72).offset(0.25).ranges().len(), 1);
}

fn magnet_ui(h: &mut Harness<u32>, reticle: MagneticReticle) -> hey_core::NodeId {
    let root = h.ui.root();
    h.ui.reconcile(
        root,
        vec![View::container(
            "bar",
            Style::row().padding(hey_core::Insets::all(40.0)),
            vec![VectorMachine::toggle(VectorIcon::Copy, VectorIcon::Check, false)
                .size(24.0)
                .label("Copy")
                .on_click(Callback::new(|()| 7))
                .view("copy")
                .magnetic(reticle)],
        )],
    );
    h.frame();
    h.ui.node_by_key(&"copy".into()).expect("icon node")
}

#[test]
fn magnetic_reticle_pulls_paint_but_not_hit_boxes() {
    let mut h = Harness::<u32>::new(240.0, 140.0);
    let id = magnet_ui(&mut h, MagneticReticle::new().max_pull(3.0));
    let rect = h.ui.tree.rect(id);
    let probe = Point::new(rect.x + 1.0, rect.y + rect.h / 2.0);
    assert_eq!(h.ui.hit(probe), Some(id));

    // Hover near the right edge: content leans right by at most 3 px.
    h.send(UiEvent::PointerMove { pos: Point::new(rect.right() + 4.0, rect.y + rect.h / 2.0) });
    h.settle();
    let off = h.ui.magnetic_offset(id).unwrap();
    assert!(off.x > 1.0 && off.x <= 3.0 + 1e-3 && off.y.abs() < 1e-3, "{off:?}");
    let list = h.ui.paint(h.viewport);
    assert!(list.cmds().iter().any(|c| matches!(c, DrawCmd::PushTransform(t) if *t == Transform2D::translate(off.x, off.y))));
    assert!(list.validate().is_ok());

    // Hit-box invariance: the layout rect and hit-testing at the old edge are unchanged.
    assert_eq!(h.ui.tree.rect(id), rect);
    assert_eq!(h.ui.hit(probe), Some(id));
    h.send(UiEvent::PointerMove { pos: probe });
    h.send(UiEvent::PointerDown { pos: probe, button: MouseButton::Left });
    h.send(UiEvent::PointerUp { pos: probe, button: MouseButton::Left });
    assert_eq!(h.messages(), vec![7]);

    // Leaving releases the pull back to rest.
    h.send(UiEvent::PointerLeave);
    h.settle();
    assert_eq!(h.ui.magnetic_offset(id), Some(Point::new(0.0, 0.0)));
    assert!(!h.ui.animating());
}

#[test]
fn magnetic_reticle_is_bypassed_under_reduced_motion() {
    let mut h = Harness::<u32>::with_theme(Theme::dark().reduced_motion(), 240.0, 140.0);
    let id = magnet_ui(&mut h, MagneticReticle::new());
    let rect = h.ui.tree.rect(id);
    h.send(UiEvent::PointerMove { pos: Point::new(rect.right() + 2.0, rect.y) });
    assert_eq!(h.ui.magnetic_offset(id), Some(Point::new(0.0, 0.0)));
    assert!(!h.ui.animating());
    let list = h.ui.paint(h.viewport);
    assert!(!list.cmds().iter().any(|c| matches!(c, DrawCmd::PushTransform(_))));
}

#[test]
fn interactions_post_sound_cues_with_auto_mute() {
    let mut h = Harness::<f32>::new(300.0, 120.0);
    let root = h.ui.root();
    let slider = Slider::add(&mut h.ui, root, 0.0, 1.0, 0.5, 200.0, Callback::new(|v| v));
    let button = Button::add(&mut h.ui, root, "Go", Default::default(), Callback::new(|()| -1.0));
    h.frame();

    // Off by default.
    h.click(button);
    assert!(h.ui.drain_sound_cues().is_empty());

    h.ui.set_sound(true);
    h.click(button);
    assert_eq!(h.ui.drain_sound_cues().iter().map(|c| c.kind).collect::<Vec<_>>(), vec![SoundKind::Tick]);

    // Slider steps are detents; a faster step rate raises the pitch.
    h.ui.focus(slider);
    h.press("ArrowRight");
    h.advance(250);
    h.press("ArrowRight");
    let slow = h.ui.drain_sound_cues();
    h.advance(16);
    h.press("ArrowRight");
    let fast = h.ui.drain_sound_cues();
    assert_eq!(slow.last().map(|c| c.kind), Some(SoundKind::Detent));
    assert!(fast[0].pitch > slow.last().unwrap().pitch, "{fast:?} vs {slow:?}");

    // OS mute and reduced motion silence everything.
    h.ui.set_os_muted(true);
    h.press("ArrowLeft");
    h.ui.cue(SoundCue::pluck());
    assert!(h.ui.drain_sound_cues().is_empty());
    h.ui.set_os_muted(false);
    h.ui.set_theme(Theme::dark().reduced_motion());
    assert!(!h.ui.sound_enabled());
    h.press("ArrowLeft");
    assert!(h.ui.drain_sound_cues().is_empty());
}

#[test]
fn vector_machine_morph_posts_a_snap_and_synth_is_deterministic() {
    let mut h = Harness::<()>::new(200.0, 120.0);
    h.ui.set_sound(true);
    let root = h.ui.root();
    h.ui.reconcile(root, icon_view(false));
    h.settle();
    assert!(h.ui.drain_sound_cues().is_empty(), "the first paint is not a state change");
    h.ui.reconcile(root, icon_view(true));
    h.frame();
    let cues = h.ui.drain_sound_cues();
    assert_eq!(cues.iter().map(|c| c.kind).collect::<Vec<_>>(), vec![SoundKind::Snap]);

    let synth = SoundSynth::new(44_100);
    let a = synth.render(&cues[0]);
    assert_eq!(a, synth.render(&cues[0]));
    assert!(a.iter().all(|s| s.abs() <= 1.0));
}
