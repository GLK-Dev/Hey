#[test]
fn recorded_interaction() {
    #[allow(unused_imports)]
    use hey_core::{Modifiers, MouseButton, Point, UiEvent};
    let mut app = hey_test::TestApp::new(build_app(), 800.0, 600.0);
    let events = [
        UiEvent::PointerMove { pos: Point::new(600.0, 56.0) },
        UiEvent::PointerDown { pos: Point::new(600.0, 56.0), button: MouseButton::Left },
        UiEvent::PointerUp { pos: Point::new(600.0, 56.0), button: MouseButton::Left },
        UiEvent::PointerMove { pos: Point::new(600.0, 56.0) },
        UiEvent::PointerDown { pos: Point::new(600.0, 56.0), button: MouseButton::Left },
        UiEvent::PointerUp { pos: Point::new(600.0, 56.0), button: MouseButton::Left },
        UiEvent::Text("x".into()),
    ];
    for ev in events {
        app.send(ev);
    }
    assert!(app.find("Plus").is_some(), "missing {:?}", "Plus");
    assert!(app.find("Count: 2").is_some(), "missing {:?}", "Count: 2");
}
