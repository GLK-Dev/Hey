// Copyright (c) Vitaly Golik (mjojo)

//! Headless verification of the `0.3.8` `NodeGraph`: typed port wiring with magnetic snapping,
//! wire pick-up, node dragging, marquee selection, panning, zooming, the minimap and culling.

use hey_core::{Callback, Modifiers, MouseButton, Point, Rect, UiEvent};
use hey_layout::Style;
use hey_test::Harness;
use hey_widgets::{GraphEvent, GraphNode, NodeGraph, View, Wire, WireStyle};

type H = Harness<GraphEvent>;

/// Node width for these short titles and labels (the minimum).
const W: f32 = 140.0;
/// Centre of port row 0, below the 26 px header.
const PORT0: f32 = 26.0 + 11.0;

fn nodes() -> Vec<GraphNode> {
    vec![
        GraphNode::new(1, "Source", Point::new(40.0, 40.0)).output("out", "f32").output("img", "image"),
        GraphNode::new(2, "Scale", Point::new(320.0, 40.0)).input("in", "f32").output("out", "f32"),
        GraphNode::new(3, "Blur", Point::new(320.0, 220.0)).input("img", "image"),
    ]
}

fn harness(wires: Vec<Wire>, style: WireStyle) -> (H, Rect) {
    let mut h = H::new(900.0, 600.0);
    let root = h.ui.root();
    let g = NodeGraph::new(nodes(), wires).wire_style(style).size(900.0, 600.0).on_event(Callback::new(|e| e)).view("graph");
    h.ui.reconcile(root, vec![View::container("page", Style::column(), vec![g])]);
    h.frame();
    let page = h.ui.tree.children(root)[0];
    let r = h.ui.tree.rect(h.ui.tree.children(page)[0]);
    (h, r)
}

fn at(r: Rect, x: f32, y: f32) -> Point {
    Point::new(r.x + x, r.y + y)
}

fn drag(h: &mut H, from: Point, to: Point) {
    h.send(UiEvent::PointerMove { pos: from });
    h.send(UiEvent::PointerDown { pos: from, button: MouseButton::Left });
    let steps = 6;
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        h.send(UiEvent::PointerMove { pos: Point::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t) });
    }
    h.send(UiEvent::PointerUp { pos: to, button: MouseButton::Left });
}

fn graph_value(h: &H) -> String {
    h.ui.a11y_tree().nodes.iter().find(|n| n.a11y.label == "Node graph").and_then(|n| n.a11y.value.clone()).unwrap()
}

#[test]
fn wire_snaps_magnetically_onto_a_compatible_port() {
    let (mut h, r) = harness(vec![], WireStyle::Bezier);
    // Drop 15 px off the input port: within the snap radius.
    drag(&mut h, at(r, 40.0 + W, 40.0 + PORT0), at(r, 320.0 - 12.0, 40.0 + PORT0 + 9.0));
    assert_eq!(h.sink.drain(), vec![GraphEvent::Connected(Wire::new(1, 0, 2, 0))]);
}

#[test]
fn incompatible_types_do_not_connect_and_reverse_drag_works() {
    let (mut h, r) = harness(vec![], WireStyle::Chamfer);
    // `image` output onto the `f32` input: refused.
    drag(&mut h, at(r, 40.0 + W, 40.0 + PORT0 + 22.0), at(r, 320.0, 40.0 + PORT0));
    assert!(h.sink.drain().is_empty());
    // From the input back to the matching output.
    drag(&mut h, at(r, 320.0, 220.0 + PORT0), at(r, 40.0 + W, 40.0 + PORT0 + 22.0));
    assert_eq!(h.sink.drain(), vec![GraphEvent::Connected(Wire::new(1, 1, 3, 0))]);
}

#[test]
fn dragging_a_wired_input_picks_the_wire_up() {
    let (mut h, r) = harness(vec![Wire::new(1, 0, 2, 0)], WireStyle::Bezier);
    drag(&mut h, at(r, 320.0, 40.0 + PORT0), at(r, 600.0, 500.0));
    assert_eq!(h.sink.drain(), vec![GraphEvent::Disconnected(Wire::new(1, 0, 2, 0))]);
}

#[test]
fn node_drag_moves_on_release_and_marquee_selects() {
    let (mut h, r) = harness(vec![], WireStyle::Bezier);
    drag(&mut h, at(r, 60.0, 50.0), at(r, 160.0, 110.0));
    assert_eq!(h.sink.drain(), vec![GraphEvent::Selected(vec![1]), GraphEvent::Moved(vec![(1, Point::new(140.0, 100.0))])]);

    // Shift+drag over Scale and Blur from empty space adds both to the selection.
    let shift = Modifiers { shift: true, ..Default::default() };
    h.send(UiEvent::KeyDown { code: "Shift".into(), mods: shift });
    drag(&mut h, at(r, 300.0, 20.0), at(r, 500.0, 300.0));
    h.send(UiEvent::KeyUp { code: "Shift".into(), mods: Modifiers::default() });
    assert_eq!(h.sink.drain(), vec![GraphEvent::Selected(vec![1, 2, 3])]);
    assert!(graph_value(&h).contains("3 selected"));

    h.press("Delete");
    assert_eq!(h.sink.drain(), vec![GraphEvent::Deleted(vec![1, 2, 3])]);
    // A click on empty space clears the selection.
    h.click_at(at(r, 700.0, 100.0));
    assert_eq!(h.sink.drain(), vec![GraphEvent::Selected(vec![])]);
}

#[test]
fn pan_zoom_and_minimap() {
    let (mut h, r) = harness(vec![], WireStyle::Bezier);
    drag(&mut h, at(r, 700.0, 100.0), at(r, 600.0, 50.0));
    let ev = h.sink.drain();
    assert!(matches!(ev.last(), Some(GraphEvent::ViewChanged(v)) if v.pan == Point::new(-100.0, -50.0) && v.zoom == 1.0), "{ev:?}");

    // Ctrl+wheel zooms around the pointer, which stays over the same graph point.
    let ctrl = Modifiers { ctrl: true, ..Default::default() };
    h.send(UiEvent::KeyDown { code: "Control".into(), mods: ctrl });
    let p = at(r, 400.0, 300.0);
    h.send(UiEvent::PointerMove { pos: p });
    h.send(UiEvent::Wheel { pos: p, dx: 0.0, dy: 200.0 });
    h.send(UiEvent::KeyUp { code: "Control".into(), mods: Modifiers::default() });
    assert!(graph_value(&h).contains("zoom 165%"), "{}", graph_value(&h));

    // Keyboard: `0` resets the zoom, `F` fits all nodes (zoom capped at 150%).
    h.press("0");
    assert!(graph_value(&h).ends_with("zoom 100%"));
    h.press("f");
    assert!(graph_value(&h).ends_with("zoom 150%"), "{}", graph_value(&h));
    h.sink.drain();

    // A click in the minimap (bottom-right 180x120) recentres the view.
    h.click_at(at(r, 900.0 - 8.0 - 90.0, 600.0 - 8.0 - 60.0));
    assert!(matches!(h.sink.drain().last(), Some(GraphEvent::ViewChanged(_))));
}

#[test]
fn view_and_selection_survive_a_rebuild() {
    let (mut h, r) = harness(vec![], WireStyle::Bezier);
    h.click_at(at(r, 60.0, 50.0));
    h.press("+");
    let before = graph_value(&h);
    assert!(before.contains("1 selected") && before.contains("zoom 125%"));
    let root = h.ui.root();
    let g = NodeGraph::new(nodes(), vec![Wire::new(1, 0, 2, 0)]).size(900.0, 600.0).on_event(Callback::new(|e| e)).view("graph");
    h.ui.reconcile(root, vec![View::container("page", Style::column(), vec![g])]);
    h.frame();
    assert_eq!(graph_value(&h), before.replace("0 wires", "1 wires"));
}

#[test]
fn offscreen_nodes_are_culled() {
    let mut h = H::new(900.0, 600.0);
    let root = h.ui.root();
    let many: Vec<GraphNode> = (0..2000)
        .map(|i| GraphNode::new(i, format!("N{i}"), Point::new((i % 50) as f32 * 200.0, (i / 50) as f32 * 120.0)).input("a", "f32"))
        .collect();
    let g = NodeGraph::new(many, vec![]).size(900.0, 600.0).view("graph");
    h.ui.reconcile(root, vec![g]);
    let fb_cmds = {
        h.frame();
        h.render();
        h.ui.paint(h.viewport).len()
    };
    // 2000 nodes would be well over 10k commands; only the ~25 visible ones are drawn.
    assert!(fb_cmds < 2500, "{fb_cmds} draw commands");
}
