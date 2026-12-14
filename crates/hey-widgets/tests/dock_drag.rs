// Copyright (c) Vitaly Golik (mjojo)

//! Pointer drag-and-drop of dock tabs (`dock_view_interactive`, `DockEvent`, `Dock::apply`).

use hey_core::{Callback, MouseButton, MsgSink, Point, Size, UiEvent};
use hey_draw::DrawCmd;
use hey_layout::Axis;
use hey_style::Theme;
use hey_text::{Fonts, DEFAULT_FONT};
use hey_widgets::{dock_view_interactive, Dock, DockEvent, DockNode, DropZone, Label, PanelId, Ui, View};

const VIEW: Size = Size::new(600.0, 400.0);

fn setup(sink: MsgSink<DockEvent>) -> Ui<DockEvent> {
    let mut f = Fonts::new();
    let onest = f.add_bytes(DEFAULT_FONT).unwrap();
    Ui::new(Theme::dark(), std::sync::Arc::new(f), vec![onest], sink)
}

fn title(p: PanelId) -> String {
    match p {
        1 => "Inspector".into(),
        2 => "Console".into(),
        3 => "Viewport".into(),
        _ => format!("Panel {p}"),
    }
}

fn content(p: PanelId) -> Vec<View<DockEvent>> {
    let label = title(p);
    vec![View::leaf("lbl", p, move |ui, parent| Label::add(ui, parent, &label))]
}

fn sync(ui: &mut Ui<DockEvent>, dock: &Dock) {
    let root = ui.root();
    let v = dock_view_interactive(dock.main().expect("main dock"), &title, &content, &Callback::new(|ev| ev));
    ui.reconcile(root, vec![v]);
    ui.paint(VIEW);
}

#[test]
fn click_selects_tab_and_pointer_drag_moves_tab_to_center_and_splits() {
    let sink = MsgSink::new();
    let mut ui = setup(sink.clone());
    // Left half (0..300): [1 ("Inspector"), 2 ("Console")]; Right half (300..600): [3 ("Viewport")].
    let mut dock = Dock::new(DockNode::split(Axis::Row, 0.5, DockNode::group([1, 2]), DockNode::group([3])));
    sync(&mut ui, &dock);

    // 1. Clicking tab 2 ("Console") at (~120, 14) without dragging selects panel 2.
    let tab2_pt = Point::new(130.0, 14.0);
    ui.event(&UiEvent::PointerDown { pos: tab2_pt, button: MouseButton::Left });
    ui.event(&UiEvent::PointerUp { pos: tab2_pt, button: MouseButton::Left });
    let evs = sink.drain();
    assert_eq!(evs, vec![DockEvent::Select(2)]);
    for e in evs {
        assert!(dock.apply(e));
    }
    sync(&mut ui, &dock);

    // 2. Drag tab 2 ("Console") across to the center of right group [3] at (450, 200).
    let right_center = Point::new(450.0, 200.0);
    ui.event(&UiEvent::PointerDown { pos: tab2_pt, button: MouseButton::Left });
    ui.event(&UiEvent::PointerMove { pos: right_center });
    let drag_frame = ui.paint(VIEW);
    assert!(
        drag_frame.cmds().iter().any(|c| matches!(c, DrawCmd::PushLayer { opacity, .. } if (*opacity - 0.92).abs() < 0.02)),
        "active tab drag must draw floating ghost tab pill in PushLayer"
    );
    ui.event(&UiEvent::PointerUp { pos: right_center, button: MouseButton::Left });

    let evs = sink.drain();
    assert_eq!(
        evs,
        vec![DockEvent::Move { panel: 2, target: 3, zone: DropZone::Center }],
        "releasing dragged tab over right group center re-tabs it"
    );
    for e in evs {
        assert!(dock.apply(e));
    }
    assert_eq!(
        dock.main(),
        Some(&DockNode::split(Axis::Row, 0.5, DockNode::group([1]), DockNode::Group { panels: vec![3, 2], active: 1 }))
    );
    sync(&mut ui, &dock);

    // 3. Drag tab 2 ("Console") from right group [3, 2] onto the bottom edge of left group [1] at (150, 385) -> DropZone::Bottom!
    let right_tab2 = Point::new(430.0, 14.0);
    let left_bottom = Point::new(150.0, 385.0);
    ui.event(&UiEvent::PointerDown { pos: right_tab2, button: MouseButton::Left });
    ui.event(&UiEvent::PointerMove { pos: left_bottom });
    ui.paint(VIEW);
    ui.event(&UiEvent::PointerUp { pos: left_bottom, button: MouseButton::Left });

    let evs = sink.drain();
    assert_eq!(evs, vec![DockEvent::Move { panel: 2, target: 1, zone: DropZone::Bottom }]);
    for e in evs {
        assert!(dock.apply(e));
    }
    assert_eq!(dock.panels(), vec![1, 2, 3]);
    assert!(matches!(
        dock.main(),
        Some(DockNode::Split {
            axis: Axis::Row,
            first,
            ..
        }) if matches!(**first, DockNode::Split { axis: Axis::Column, .. })
    ));
}

#[test]
fn dragging_tab_to_edge_of_its_own_multitab_group_splits_it_out() {
    let sink = MsgSink::new();
    let mut ui = setup(sink.clone());
    let mut dock = Dock::new(DockNode::group([1, 2]));
    sync(&mut ui, &dock);

    // Drag tab 2 ("Console") to the right edge (585, 200) of its own group -> splits [1] | [2]!
    let tab2_pt = Point::new(130.0, 14.0);
    let right_edge = Point::new(585.0, 200.0);
    ui.event(&UiEvent::PointerDown { pos: tab2_pt, button: MouseButton::Left });
    ui.event(&UiEvent::PointerMove { pos: right_edge });
    ui.paint(VIEW);
    ui.event(&UiEvent::PointerUp { pos: right_edge, button: MouseButton::Left });

    let evs = sink.drain();
    assert_eq!(evs, vec![DockEvent::Move { panel: 2, target: 1, zone: DropZone::Right }]);
    for e in evs {
        assert!(dock.apply(e));
    }
    assert_eq!(dock.main(), Some(&DockNode::split(Axis::Row, 0.5, DockNode::group([1]), DockNode::group([2]))));
}
