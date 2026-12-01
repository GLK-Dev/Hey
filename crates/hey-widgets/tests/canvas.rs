// Copyright (c) Vitaly Golik (mjojo)

use hey_core::{Color, Modifiers, MouseButton, MsgSink, Point, Rect, Size, UiEvent};
use hey_draw::{DisplayList, DrawCmd};
use hey_layout::Style;
use hey_style::Theme;
use hey_text::Fonts;
use hey_widgets::{Canvas, CanvasEvent, Ui};

fn ui() -> (Ui<CanvasEvent>, MsgSink<CanvasEvent>) {
    let mut f = Fonts::new();
    let onest = f.add_file(concat!(env!("CARGO_MANIFEST_DIR"), "/../../design/fonts/onest/Onest[wght].ttf")).unwrap();
    let sink = MsgSink::new();
    (Ui::new(Theme::dark(), std::sync::Arc::new(f), vec![onest], sink.clone()), sink)
}

/// A 50×40 canvas preceded by a 30 px spacer, so its origin is not the window origin.
fn canvas(ui: &mut Ui<CanvasEvent>, c: Canvas<CanvasEvent>) -> Rect {
    let root = ui.root();
    let col = ui.add_container(root, Style::column());
    ui.add_container(col, Style::leaf().size(10.0, 30.0));
    let id = c.size(50.0, 40.0).add(ui, col);
    ui.paint(Size::new(300.0, 200.0));
    ui.tree.rect(id)
}

/// Reports every event it gets.
fn echo() -> Canvas<CanvasEvent> {
    Canvas::new(|_, _, _, _| {}).on_event(|ev, _| Some(ev.clone()))
}

#[test]
fn paint_is_translated_and_clipped() {
    let (mut ui, _) = ui();
    let red = Color::rgb(255, 0, 0);
    let c = Canvas::new(move |_, size, _, out| out.push(DrawCmd::fill(Rect::new(0.0, 0.0, size.w, size.h), red)));
    let r = canvas(&mut ui, c);
    assert!(r.y >= 30.0);
    let list = ui.paint(Size::new(300.0, 200.0));
    let cmds = list.cmds();
    let i = cmds.iter().position(|c| *c == DrawCmd::ClipPush(r)).expect("canvas clip");
    assert!(matches!(cmds[i + 1], DrawCmd::Rect { rect, fill, .. } if rect == r && fill == red));
    assert_eq!(cmds[i + 2], DrawCmd::ClipPop);
}

#[test]
fn from_list_draws_the_prepared_list() {
    let (mut ui, _) = ui();
    let mut l = DisplayList::new();
    l.push(DrawCmd::fill(Rect::new(5.0, 5.0, 10.0, 10.0), Color::rgb(0, 255, 0)));
    let r = canvas(&mut ui, Canvas::from_list(l));
    let list = ui.paint(Size::new(300.0, 200.0));
    let want = Rect::new(r.x + 5.0, r.y + 5.0, 10.0, 10.0);
    assert!(list.cmds().iter().any(|c| matches!(c, DrawCmd::Rect { rect, .. } if *rect == want)));
}

#[test]
fn pointer_events_arrive_in_local_coordinates() {
    let (mut ui, sink) = ui();
    let r = canvas(&mut ui, echo());
    let p = Point::new(r.x + 7.0, r.y + 9.0);
    let local = Point::new(7.0, 9.0);
    ui.event(&UiEvent::PointerMove { pos: p });
    ui.event(&UiEvent::PointerDown { pos: p, button: MouseButton::Left });
    ui.event(&UiEvent::PointerMove { pos: Point::new(p.x + 100.0, p.y) });
    ui.event(&UiEvent::PointerMove { pos: p });
    ui.event(&UiEvent::PointerUp { pos: p, button: MouseButton::Left });
    assert_eq!(
        sink.drain(),
        [
            CanvasEvent::Hover { pos: local },
            CanvasEvent::Press { pos: local, clicks: 1 },
            CanvasEvent::Drag { pos: Point::new(107.0, 9.0) },
            CanvasEvent::Drag { pos: local },
            CanvasEvent::Click { pos: local },
        ]
    );
}

#[test]
fn handler_returning_none_leaves_events_unhandled() {
    let (mut ui, sink) = ui();
    let c = Canvas::new(|_, _, _, _| {}).on_event(|ev, size| match ev {
        CanvasEvent::Wheel { .. } => None,
        _ => Some(CanvasEvent::Hover { pos: Point::new(size.w, size.h) }),
    });
    let r = canvas(&mut ui, c);
    let p = Point::new(r.x + 1.0, r.y + 1.0);
    assert!(!ui.event(&UiEvent::Wheel { pos: p, dx: 0.0, dy: -40.0 }));
    assert!(sink.drain().is_empty());
    ui.event(&UiEvent::PointerMove { pos: p });
    assert_eq!(sink.drain(), [CanvasEvent::Hover { pos: Point::new(r.w, r.h) }]);
}

#[test]
fn focused_canvas_gets_keys_text_and_ime() {
    let (mut ui, sink) = ui();
    let r = canvas(&mut ui, echo().focusable().ime_area(Rect::new(3.0, 4.0, 1.0, 16.0)));
    let p = Point::new(r.x + 1.0, r.y + 1.0);
    ui.event(&UiEvent::PointerDown { pos: p, button: MouseButton::Left });
    ui.event(&UiEvent::PointerUp { pos: p, button: MouseButton::Left });
    sink.drain();
    let mods = Modifiers { ctrl: true, ..Default::default() };
    assert!(ui.event(&UiEvent::KeyDown { code: "z".into(), mods }));
    ui.event(&UiEvent::Preedit("ni".into()));
    ui.event(&UiEvent::Text("你".into()));
    assert_eq!(
        sink.drain(),
        [CanvasEvent::Key { code: "z".into(), mods }, CanvasEvent::Preedit("ni".into()), CanvasEvent::Text("你".into())]
    );
    assert_eq!(ui.ime_area(), Some(Rect::new(r.x + 3.0, r.y + 4.0, 1.0, 16.0)));
}

#[test]
fn unfocusable_canvas_ignores_keys() {
    let (mut ui, sink) = ui();
    let r = canvas(&mut ui, echo());
    let p = Point::new(r.x + 1.0, r.y + 1.0);
    ui.event(&UiEvent::PointerDown { pos: p, button: MouseButton::Left });
    ui.event(&UiEvent::PointerUp { pos: p, button: MouseButton::Left });
    sink.drain();
    ui.event(&UiEvent::Text("a".into()));
    assert!(sink.drain().is_empty());
}
