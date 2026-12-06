// Copyright (c) Vitaly Golik (mjojo)

use hey_core::{Callback, CursorIcon, Modifiers, MouseButton, MsgSink, Point, Size, UiEvent};
use hey_layout::{Axis, Direction};
use hey_style::Theme;
use hey_text::Fonts;
use hey_widgets::{Label, Role, Splitter, Ui, View};

fn ui() -> (Ui<f32>, MsgSink<f32>) {
    let mut f = Fonts::new();
    let onest = f.add_file(concat!(env!("CARGO_MANIFEST_DIR"), "/../../design/fonts/onest/Onest[wght].ttf")).unwrap();
    let sink = MsgSink::new();
    (Ui::new(Theme::dark(), std::sync::Arc::new(f), vec![onest], sink.clone()), sink)
}

fn view(ratio: f32) -> Vec<View<f32>> {
    let pane = |name: &'static str| vec![View::leaf(name, name, move |ui, p| Label::add(ui, p, name))];
    vec![Splitter::new(Axis::Row, ratio).label("Sidebar").view("split", pane("left"), pane("right"), Callback::new(|r| r))]
}

fn key(code: &str) -> UiEvent {
    UiEvent::KeyDown { code: code.into(), mods: Modifiers::default() }
}

/// Runs `ev`, applies the reported ratio and rebuilds, like an app would.
fn step(ui: &mut Ui<f32>, sink: &MsgSink<f32>, ratio: &mut f32, ev: UiEvent) {
    ui.event(&ev);
    if let Some(r) = sink.drain().pop() {
        *ratio = r;
    }
    let root = ui.root();
    ui.reconcile(root, view(*ratio));
    ui.paint(Size::new(406.0, 200.0));
}

#[test]
fn panes_follow_ratio_and_drag() {
    let (mut ui, sink) = ui();
    let root = ui.root();
    let mut ratio = 0.25;
    ui.reconcile(root, view(ratio));
    ui.paint(Size::new(406.0, 200.0));
    let split = ui.node_by_key(&"split".into()).unwrap();
    let kids = ui.tree.children(split).to_vec();
    let (a, b) = (ui.tree.rect(kids[0]), ui.tree.rect(kids[1]));
    assert_eq!((a.w, b.w), (100.0, 300.0), "the 6 px gutter is left out of the ratio");
    let left = ui.node_by_key(&"left".into()).unwrap();

    // Press in the gutter and drag it to the middle.
    let y = 100.0;
    step(&mut ui, &sink, &mut ratio, UiEvent::PointerMove { pos: Point::new(102.0, y) });
    assert_eq!(ui.cursor(), CursorIcon::ResizeH);
    step(&mut ui, &sink, &mut ratio, UiEvent::PointerDown { pos: Point::new(102.0, y), button: MouseButton::Left });
    step(&mut ui, &sink, &mut ratio, UiEvent::PointerMove { pos: Point::new(202.0, y) });
    assert!((ratio - 0.5).abs() < 0.01, "ratio {ratio}");
    step(&mut ui, &sink, &mut ratio, UiEvent::PointerMove { pos: Point::new(302.0, y) });
    assert!((ratio - 0.75).abs() < 0.01, "the drag survives the rebuild: {ratio}");
    step(&mut ui, &sink, &mut ratio, UiEvent::PointerUp { pos: Point::new(302.0, y), button: MouseButton::Left });
    assert_eq!(ui.node_by_key(&"left".into()), Some(left), "the panes keep their content");
    assert_eq!(ui.focused(), Some(split));

    // Keyboard: arrows step 5%, Home/End go to the limits.
    step(&mut ui, &sink, &mut ratio, key("ArrowLeft"));
    assert!((ratio - 0.70).abs() < 0.01, "ratio {ratio}");
    step(&mut ui, &sink, &mut ratio, key("End"));
    assert_eq!(ratio, 0.9);
    step(&mut ui, &sink, &mut ratio, key("ArrowRight"));
    assert_eq!(ratio, 0.9, "clamped to the limit");
    step(&mut ui, &sink, &mut ratio, key("Home"));
    assert_eq!(ratio, 0.1);

    let node = ui.a11y_tree().nodes.into_iter().find(|n| n.a11y.role == Role::Splitter).unwrap();
    assert_eq!(node.a11y.label, "Sidebar");
    assert_eq!(node.a11y.range, Some((10.0, 90.0, 10.0)));
}

#[test]
fn rtl_mirrors_panes_and_arrows() {
    let (mut ui, sink) = ui();
    ui.set_direction(Direction::Rtl);
    let root = ui.root();
    let mut ratio = 0.25;
    ui.reconcile(root, view(ratio));
    ui.paint(Size::new(406.0, 200.0));
    let split = ui.node_by_key(&"split".into()).unwrap();
    let first = ui.tree.rect(ui.tree.children(split)[0]);
    assert_eq!((first.x, first.w), (306.0, 100.0), "the first pane is on the right");
    ui.focus(split);
    step(&mut ui, &sink, &mut ratio, key("ArrowLeft"));
    assert!((ratio - 0.30).abs() < 0.01, "left grows the right-hand first pane: {ratio}");
    // Dragging the gutter to the left grows the first pane as well.
    step(&mut ui, &sink, &mut ratio, UiEvent::PointerDown { pos: Point::new(406.0 - 122.0, 50.0), button: MouseButton::Left });
    step(&mut ui, &sink, &mut ratio, UiEvent::PointerMove { pos: Point::new(406.0 - 202.0, 50.0) });
    assert!((ratio - 0.5).abs() < 0.01, "ratio {ratio}");
}

#[test]
fn press_outside_the_gutter_does_not_drag() {
    let (mut ui, sink) = ui();
    let root = ui.root();
    let mut ratio = 0.5;
    ui.reconcile(root, view(ratio));
    ui.paint(Size::new(406.0, 200.0));
    // A pane takes the press: the splitter never sees it.
    step(&mut ui, &sink, &mut ratio, UiEvent::PointerDown { pos: Point::new(20.0, 100.0), button: MouseButton::Left });
    step(&mut ui, &sink, &mut ratio, UiEvent::PointerMove { pos: Point::new(300.0, 100.0) });
    assert_eq!(ratio, 0.5);
}
