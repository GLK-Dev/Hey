// Copyright (c) Vitaly Golik (mjojo)

//! Headless verification of the `0.3.8` `TimelineScrubber`: scrubbing with magnetic snapping,
//! continuous seeks across rebuilds, keyboard stepping and keyframe jumps, zoom, playhead
//! following, the time-travel preset and culling of dense tracks.

use hey_core::{Callback, Modifiers, MouseButton, Point, Rect, UiEvent};
use hey_layout::Style;
use hey_test::Harness;
use hey_widgets::{TimeSpan, TimeUnit, TimelineScrubber, TimelineTrack, View, RULER_H};

type H = Harness<f64>;

const WIDTH: f32 = 1000.0;

fn tracks() -> Vec<TimelineTrack> {
    vec![
        TimelineTrack::keys("Keys", [100.0, 250.0, 900.0]),
        TimelineTrack::values("Fps", (0..100).map(|i| (i as f64 * 10.0, (i as f32 * 0.3).sin()))),
        TimelineTrack::spans("Clips", [TimeSpan::new(400.0, 600.0, "intro")]),
    ]
}

fn scrubber(playhead: f64, unit: TimeUnit) -> View<f64> {
    TimelineScrubber::new(1000.0, playhead).unit(unit).tracks(tracks()).width(WIDTH).on_seek(Callback::new(|t| t)).view("scrub")
}

fn mount(h: &mut H, v: View<f64>) -> Rect {
    let root = h.ui.root();
    h.ui.reconcile(root, vec![View::container("page", Style::column(), vec![v])]);
    h.frame();
    let page = h.ui.tree.children(root)[0];
    h.ui.tree.rect(h.ui.tree.children(page)[0])
}

fn harness(playhead: f64) -> (H, Rect) {
    let mut h = H::new(1100.0, 400.0);
    let r = mount(&mut h, scrubber(playhead, TimeUnit::Millis));
    (h, r)
}

fn value(h: &H) -> String {
    h.ui.a11y_tree().nodes.iter().find(|n| n.a11y.label == "Timeline").and_then(|n| n.a11y.value.clone()).unwrap()
}

/// Screen x of time `t` with the full 0..1000 window (`name_w` read back from the widget).
fn x_of(r: Rect, name_w: f32, t: f64) -> f32 {
    r.x + name_w + (t as f32 / 1000.0) * (r.w - name_w)
}

/// The name column width, derived from where a press at time 0 lands.
fn name_w(h: &mut H, r: Rect) -> f32 {
    // Scan right from the left edge until a press seeks.
    for x in 0..300 {
        h.click_at(Point::new(r.x + x as f32, r.y + RULER_H + 5.0));
        if !h.sink.drain().is_empty() {
            return x as f32;
        }
    }
    panic!("no seek");
}

#[test]
fn press_and_drag_scrub_with_magnetic_snap() {
    let (mut h, r) = harness(500.0);
    let nw = name_w(&mut h, r);
    // Dropping 4 px off the 250 ms keyframe snaps onto it.
    h.click_at(Point::new(x_of(r, nw, 250.0) + 4.0, r.y + 10.0));
    assert_eq!(h.sink.drain(), vec![250.0]);
    // Alt bypasses snapping.
    let alt = Modifiers { alt: true, ..Default::default() };
    h.send(UiEvent::KeyDown { code: "Alt".into(), mods: alt });
    h.click_at(Point::new(x_of(r, nw, 250.0) + 4.0, r.y + 10.0));
    h.send(UiEvent::KeyUp { code: "Alt".into(), mods: Modifiers::default() });
    let ev = h.sink.drain();
    assert!(ev.len() == 1 && ev[0] > 252.0 && ev[0] < 258.0, "{ev:?}");
    // Span edges snap too.
    h.click_at(Point::new(x_of(r, nw, 600.0) - 3.0, r.y + 10.0));
    assert_eq!(h.sink.drain(), vec![600.0]);
}

#[test]
fn seeks_stream_while_dragging_even_when_the_app_rebuilds() {
    let (mut h, r) = harness(0.0);
    let nw = name_w(&mut h, r);
    h.click_at(Point::new(x_of(r, nw, 0.0), r.y + 10.0));
    h.sink.drain();
    let from = Point::new(x_of(r, nw, 0.0), r.y + 10.0);
    h.send(UiEvent::PointerMove { pos: from });
    h.send(UiEvent::PointerDown { pos: from, button: MouseButton::Left });
    let mut seen = Vec::new();
    for t in [150.0, 330.0, 470.0] {
        h.send(UiEvent::PointerMove { pos: Point::new(x_of(r, nw, t), r.y + 10.0) });
        let ev = h.sink.drain();
        assert_eq!(ev.len(), 1, "one seek per move: {ev:?}");
        // The app feeds the playhead back, which rebuilds the leaf mid-drag.
        mount(&mut h, scrubber(ev[0], TimeUnit::Millis));
        seen.push(ev[0]);
    }
    h.send(UiEvent::PointerUp { pos: Point::new(x_of(r, nw, 470.0), r.y + 10.0), button: MouseButton::Left });
    assert_eq!(seen.len(), 3);
    assert!((seen[2] - 470.0).abs() <= 1.0, "{seen:?}");
    assert!(value(&h).starts_with("0.470s") || value(&h).starts_with("0.469s") || value(&h).starts_with("0.471s"), "{}", value(&h));
}

#[test]
fn keyboard_steps_and_jumps_between_keyframes() {
    let mut h = H::new(1100.0, 400.0);
    let r = mount(
        &mut h,
        TimelineScrubber::new(1000.0, 300.0)
            .unit(TimeUnit::Frames(30.0))
            .tracks(tracks())
            .width(WIDTH)
            .on_seek(Callback::new(|t| t))
            .view("scrub"),
    );
    h.click_at(Point::new(r.x + 2.0, r.y + RULER_H + 5.0)); // focus via the name column (no seek)
    assert!(h.sink.drain().is_empty());
    h.press("ArrowRight");
    h.press("ArrowLeft");
    h.press("ArrowLeft");
    assert_eq!(h.sink.drain(), vec![301.0, 300.0, 299.0]);
    h.key("ArrowRight", Modifiers { shift: true, ..Default::default() });
    assert_eq!(h.sink.drain(), vec![309.0]);
    // `.` / `,` jump between keyframes and span edges of all tracks.
    h.press(".");
    h.press(".");
    h.press(",");
    assert_eq!(h.sink.drain(), vec![400.0, 600.0, 400.0]);
    h.press("Home");
    h.press("End");
    assert_eq!(h.sink.drain(), vec![0.0, 1000.0]);
    assert!(value(&h).starts_with("f1000 · 33.33s"), "{}", value(&h));
}

#[test]
fn zoom_keeps_the_pointer_time_and_view_follows_the_playhead() {
    let (mut h, r) = harness(0.0);
    assert!(value(&h).ends_with("view 0.000s–1.000s"), "{}", value(&h));
    let ctrl = Modifiers { ctrl: true, ..Default::default() };
    h.send(UiEvent::KeyDown { code: "Control".into(), mods: ctrl });
    let p = Point::new(r.x + r.w * 0.75, r.y + 40.0);
    h.send(UiEvent::PointerMove { pos: p });
    h.send(UiEvent::Wheel { pos: p, dx: 0.0, dy: 400.0 });
    h.send(UiEvent::KeyUp { code: "Control".into(), mods: Modifiers::default() });
    let v = value(&h);
    assert!(!v.ends_with("view 0.000s–1.000s"), "zoomed in: {v}");

    // The app moves the playhead (playback) out of view: the window pages to it.
    mount(&mut h, scrubber(50.0, TimeUnit::Millis));
    let v = value(&h);
    let view = v.split("view ").nth(1).unwrap();
    let start: f64 = view.split('s').next().unwrap().parse().unwrap();
    assert!(start <= 0.050, "{v}");

    h.click_at(Point::new(r.x + 2.0, r.y + RULER_H + 5.0));
    h.press("0");
    assert!(value(&h).ends_with("view 0.000s–1.000s"), "{}", value(&h));
}

#[test]
fn history_preset_seeks_snapshot_indices() {
    let mut h = H::new(1100.0, 400.0);
    let r = mount(&mut h, TimelineScrubber::history(12, 12).width(WIDTH).on_seek(Callback::new(|t| t)).view("tt"));
    let v = h.ui.a11y_tree().nodes.iter().find(|n| n.a11y.label == "Timeline").unwrap().a11y.clone();
    assert_eq!(v.range, Some((0.0, 12.0, 12.0)));
    h.click_at(Point::new(r.x + 2.0, r.y + RULER_H + 5.0));
    h.press("ArrowLeft");
    h.press("Home");
    h.press(".");
    assert_eq!(h.sink.drain(), vec![11.0, 0.0, 1.0]);
}

#[test]
fn dense_tracks_are_bounded_by_pixels() {
    let mut h = H::new(1100.0, 400.0);
    let dense = TimelineScrubber::<f64>::new(1_000_000.0, 0.0)
        .track(TimelineTrack::keys("Keys", (0..200_000).map(|i| i as f64 * 5.0)))
        .track(TimelineTrack::values("Cpu", (0..200_000).map(|i| (i as f64 * 5.0, (i % 97) as f32))))
        .width(WIDTH)
        .view("dense");
    mount(&mut h, dense);
    let cmds = h.ui.paint(h.viewport).len();
    assert!(cmds < 6000, "{cmds} draw commands");
}
