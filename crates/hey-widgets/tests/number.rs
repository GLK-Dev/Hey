// Copyright (c) Vitaly Golik (mjojo)

use hey_core::{Callback, Modifiers, MouseButton, MsgSink, Point, Size, UiEvent};
use hey_layout::{Direction, Style};
use hey_style::Theme;
use hey_text::Fonts;
use hey_widgets::{NumberInput, Role, Ui, View};

const VIEWPORT: Size = Size::new(400.0, 200.0);

fn view(label: &str) -> Vec<View<String>> {
    let on = |k: &'static str| Callback::new(move |v: f64| format!("{k} {v}"));
    let price = NumberInput::new(1234.5).range(0.0, 10_000.0).step(0.5).decimals(1).label(label).view("price", on("price"));
    let count = NumberInput::new(3.0).label("Count").view("count", on("count"));
    vec![View::container("page", Style::column(), vec![price, count])]
}

fn setup(locale: &str, dir: Direction) -> (Ui<String>, MsgSink<String>) {
    let mut f = Fonts::new();
    let onest = f.add_file(concat!(env!("CARGO_MANIFEST_DIR"), "/../../design/fonts/onest/Onest[wght].ttf")).unwrap();
    let sink = MsgSink::new();
    let mut ui = Ui::new(Theme::dark(), std::sync::Arc::new(f), vec![onest], sink.clone());
    ui.set_locale(locale);
    ui.set_direction(dir);
    let root = ui.root();
    ui.reconcile(root, view("Price"));
    ui.paint(VIEWPORT);
    let price = ui.node_by_key(&"price".into()).unwrap();
    ui.focus(price);
    (ui, sink)
}

fn key(ui: &mut Ui<String>, code: &str, mods: Modifiers) {
    ui.event(&UiEvent::KeyDown { code: code.into(), mods });
    ui.paint(VIEWPORT);
}

fn none() -> Modifiers {
    Modifiers::default()
}

fn retype(ui: &mut Ui<String>, s: &str) {
    key(ui, "a", Modifiers { ctrl: true, ..Modifiers::default() });
    ui.event(&UiEvent::Text(s.into()));
    ui.paint(VIEWPORT);
}

fn shown(ui: &Ui<String>, label: &str) -> String {
    let n = ui.a11y_tree().nodes.into_iter().find(|n| n.a11y.role == Role::SpinButton && n.a11y.label == label).unwrap();
    n.a11y.value.unwrap_or_default()
}

#[test]
fn typing_is_read_on_enter_and_when_focus_leaves() {
    let (mut ui, sink) = setup("de-DE", Direction::Ltr);
    assert_eq!(shown(&ui, "Price"), "1.234,5");
    retype(&mut ui, "99,25");
    assert_eq!(shown(&ui, "Price"), "99,25");
    assert!(sink.drain().is_empty(), "typing alone reports nothing");
    key(&mut ui, "Enter", none());
    assert_eq!(sink.drain(), ["price 99.3"], "rounded to one decimal");
    assert_eq!(shown(&ui, "Price"), "99,3");
    // Letters are not typed; a number out of range is clamped when focus leaves.
    retype(&mut ui, "x-5y");
    assert_eq!(shown(&ui, "Price"), "-5");
    let count = ui.node_by_key(&"count".into()).unwrap();
    ui.focus(count);
    ui.paint(VIEWPORT);
    assert_eq!(sink.drain(), ["price 0"]);
    assert_eq!(shown(&ui, "Price"), "0,0");
}

#[test]
fn text_that_is_not_a_number_is_put_back_and_escape_undoes() {
    let (mut ui, sink) = setup("en-US", Direction::Ltr);
    retype(&mut ui, "1.2.3");
    key(&mut ui, "Enter", none());
    assert!(sink.drain().is_empty());
    assert_eq!(shown(&ui, "Price"), "1,234.5");
    retype(&mut ui, "7");
    key(&mut ui, "Escape", none());
    assert_eq!(shown(&ui, "Price"), "1,234.5");
    assert!(sink.drain().is_empty());
}

#[test]
fn arrows_step_and_stop_at_the_ends() {
    let (mut ui, sink) = setup("en-US", Direction::Ltr);
    key(&mut ui, "ArrowUp", none());
    key(&mut ui, "ArrowDown", Modifiers { shift: true, ..Modifiers::default() });
    assert_eq!(sink.drain(), ["price 1235", "price 1230"]);
    // Typed text is read before stepping.
    retype(&mut ui, "9999.8");
    key(&mut ui, "PageUp", none());
    assert_eq!(sink.drain(), ["price 9999.8", "price 10000"]);
    key(&mut ui, "ArrowUp", none());
    assert!(sink.drain().is_empty(), "already at the maximum");
}

#[test]
fn steppers_sit_at_the_end_and_mirror_in_rtl() {
    for (dir, end_x) in [(Direction::Ltr, 1.0), (Direction::Rtl, 0.0)] {
        let (mut ui, sink) = setup("en-US", dir);
        let price = ui.node_by_key(&"price".into()).unwrap();
        let r = ui.tree.rect(price);
        let x = if end_x > 0.5 { r.right() - 5.0 } else { r.x + 5.0 };
        for (y, msg) in [(r.y + 4.0, "price 1235"), (r.bottom() - 4.0, "price 1234.5")] {
            let p = Point::new(x, y);
            ui.event(&UiEvent::PointerMove { pos: p });
            ui.event(&UiEvent::PointerDown { pos: p, button: MouseButton::Left });
            ui.event(&UiEvent::PointerUp { pos: p, button: MouseButton::Left });
            ui.paint(VIEWPORT);
            assert_eq!(sink.drain(), [msg], "{dir:?}");
        }
    }
}

#[test]
fn the_locale_and_unfinished_typing_survive() {
    let (mut ui, _) = setup("en-US", Direction::Ltr);
    ui.set_locale("ru");
    ui.paint(VIEWPORT);
    assert_eq!(shown(&ui, "Price"), "1\u{a0}234,5");
    retype(&mut ui, "12,");
    // A rebuild with the same number keeps the typing.
    let root = ui.root();
    ui.reconcile(root, view("Cost"));
    ui.paint(VIEWPORT);
    assert_eq!(shown(&ui, "Cost"), "12,");
    let n = ui.a11y_tree().nodes.into_iter().find(|n| n.a11y.label == "Cost").unwrap();
    assert_eq!(n.a11y.range, Some((0.0, 10_000.0, 1234.5)));
}
