// Copyright (c) Vitaly Golik (mjojo)

use hey_core::{Modifiers, MouseButton, MsgSink, Point, Size, UiEvent};
use hey_draw::DisplayList;
use hey_layout::{Direction, Style};
use hey_style::{Theme, WidgetState};
use hey_text::Fonts;
use hey_widgets::{ContextMenu, Env, MenuBar, MenuItem, Role, Shortcut, Ui, View, Widget};

/// A focusable field that reports typed text.
struct Field;

impl Widget<String> for Field {
    fn paint(&self, _: &Env, _: hey_core::Rect, _: WidgetState, _: &mut DisplayList) {}
    fn focusable(&self) -> bool {
        true
    }
    fn text(&mut self, text: &str, sink: &MsgSink<String>) -> bool {
        sink.send(format!("typed {text}"));
        true
    }
}

const VIEWPORT: Size = Size::new(500.0, 300.0);

fn item(label: &str, msg: &str) -> MenuItem<String> {
    MenuItem::new(label, msg.to_string())
}

fn view() -> Vec<View<String>> {
    let bar = MenuBar::new()
        .menu(
            "&File",
            vec![
                item("&Open", "open").shortcut("Ctrl+O"),
                MenuItem::separator(),
                item("&Save", "save").enabled(false),
                item("E&xit", "exit"),
            ],
        )
        .menu("&View", vec![item("&Grid", "grid").checked(true), item("&List", "list")])
        .view("bar");
    let field = View::leaf("field", 0u8, |ui: &mut Ui<String>, p| ui.add_widget(p, Style::leaf(), Field, |_| Size::new(100.0, 30.0)));
    let region =
        ContextMenu::view("region", Style::column().grow(1.0), vec![item("&Rename", "rename"), item("&Delete", "delete")], vec![field]);
    vec![View::container("page", Style::column().grow(1.0), vec![bar, region])]
}

fn setup(dir: Direction) -> (Ui<String>, MsgSink<String>) {
    let mut f = Fonts::new();
    let onest = f.add_file(concat!(env!("CARGO_MANIFEST_DIR"), "/../../design/fonts/onest/Onest[wght].ttf")).unwrap();
    let sink = MsgSink::new();
    let mut ui = Ui::new(Theme::dark(), std::sync::Arc::new(f), vec![onest], sink.clone());
    ui.set_direction(dir);
    let root = ui.root();
    ui.reconcile(root, view());
    ui.paint(VIEWPORT);
    (ui, sink)
}

fn key(ui: &mut Ui<String>, code: &str, mods: Modifiers) {
    ui.event(&UiEvent::KeyDown { code: code.into(), mods });
    ui.paint(VIEWPORT);
}

fn alt() -> Modifiers {
    Modifiers { alt: true, ..Modifiers::default() }
}

fn none() -> Modifiers {
    Modifiers::default()
}

fn menu_value(ui: &Ui<String>) -> Option<(String, String)> {
    ui.a11y_tree().nodes.into_iter().find(|n| n.a11y.role == Role::Menu).map(|n| (n.a11y.label, n.a11y.value.unwrap_or_default()))
}

#[test]
fn shortcuts_parse_match_and_print() {
    let s = Shortcut::parse("ctrl+shift+p").unwrap();
    assert_eq!(s.to_string(), "Ctrl+Shift+P");
    let cs = Modifiers { ctrl: true, shift: true, ..Modifiers::default() };
    assert!(s.matches("P", cs) && s.matches("p", cs));
    assert!(!s.matches("p", Modifiers { ctrl: true, ..Modifiers::default() }));
    assert_eq!(Shortcut::parse("Ctrl++").unwrap().to_string(), "Ctrl++");
    assert_eq!(Shortcut::parse("Del").unwrap().to_string(), "Delete");
    assert_eq!(Shortcut::parse("Alt+F4").unwrap().to_string(), "Alt+F4");
    assert!(Shortcut::parse("Ctrl+Hyper+X").is_none());
    assert!(Shortcut::parse("Ctrl+").is_none());
}

#[test]
fn mouse_opens_a_menu_and_chooses() {
    let (mut ui, sink) = setup(Direction::Ltr);
    let bar = ui.node_by_key(&"bar".into()).unwrap();
    let r = ui.tree.rect(bar);
    let file = Point::new(r.x + 10.0, r.y + r.h / 2.0);
    ui.event(&UiEvent::PointerDown { pos: file, button: MouseButton::Left });
    ui.event(&UiEvent::PointerUp { pos: file, button: MouseButton::Left });
    ui.paint(VIEWPORT);
    assert_eq!(ui.overlay_count(), 1);
    assert_eq!(menu_value(&ui).unwrap().0, "File");
    // Hovering the View title switches menus.
    let view_title = Point::new(r.x + 60.0, file.y);
    ui.event(&UiEvent::PointerMove { pos: view_title });
    ui.paint(VIEWPORT);
    assert_eq!(menu_value(&ui).unwrap().0, "View");
    assert_eq!(ui.overlay_count(), 1);
    // The first row of the View menu.
    let row = Point::new(r.x + 70.0, r.bottom() + 12.0);
    ui.event(&UiEvent::PointerMove { pos: row });
    ui.event(&UiEvent::PointerDown { pos: row, button: MouseButton::Left });
    ui.event(&UiEvent::PointerUp { pos: row, button: MouseButton::Left });
    assert_eq!(sink.drain(), ["grid"]);
    assert_eq!(ui.overlay_count(), 0);
}

#[test]
fn keyboard_opens_walks_and_chooses_without_typing() {
    let (mut ui, sink) = setup(Direction::Ltr);
    let field = ui.node_by_key(&"field".into()).unwrap();
    ui.focus(field);
    // Alt+F opens File; its text does not reach the field.
    key(&mut ui, "Alt", none());
    key(&mut ui, "f", alt());
    ui.event(&UiEvent::Text("f".into()));
    assert_eq!(ui.overlay_count(), 1);
    assert_eq!(menu_value(&ui).unwrap(), ("File".into(), "Open, Ctrl+O".into()), "the first item is picked");
    key(&mut ui, "ArrowDown", none());
    assert_eq!(menu_value(&ui).unwrap().1, "Exit", "the separator and the disabled item are skipped");
    key(&mut ui, "ArrowRight", none());
    assert_eq!(menu_value(&ui).unwrap(), ("View".into(), "Grid, checked".into()));
    key(&mut ui, "ArrowRight", none());
    assert_eq!(menu_value(&ui).unwrap().0, "File", "wraps around");
    // A mnemonic letter chooses; the letter is not typed into the field.
    key(&mut ui, "x", none());
    ui.event(&UiEvent::Text("x".into()));
    assert_eq!(sink.drain(), ["exit"]);
    assert_eq!(ui.overlay_count(), 0);
    // Typing works again afterwards.
    key(&mut ui, "a", none());
    ui.event(&UiEvent::Text("a".into()));
    assert_eq!(sink.drain(), ["typed a"]);
    // A lone Alt tap and F10 open the first menu; Escape closes.
    key(&mut ui, "Alt", none());
    ui.event(&UiEvent::KeyUp { code: "Alt".into(), mods: none() });
    assert_eq!(ui.overlay_count(), 1);
    key(&mut ui, "Escape", none());
    key(&mut ui, "F10", none());
    assert_eq!(menu_value(&ui).unwrap().0, "File");
}

#[test]
fn accelerators_work_from_anywhere() {
    let (mut ui, sink) = setup(Direction::Ltr);
    let field = ui.node_by_key(&"field".into()).unwrap();
    ui.focus(field);
    key(&mut ui, "o", Modifiers { ctrl: true, ..Modifiers::default() });
    assert_eq!(sink.drain(), ["open"]);
    assert_eq!(ui.overlay_count(), 0);
}

#[test]
fn right_to_left_mirrors_titles_and_arrows() {
    let (mut ui, _) = setup(Direction::Rtl);
    let bar = ui.node_by_key(&"bar".into()).unwrap();
    let r = ui.tree.rect(bar);
    key(&mut ui, "v", alt());
    let node = ui.a11y_tree().nodes.into_iter().find(|n| n.a11y.role == Role::Menu).unwrap();
    assert!(node.rect.right() <= r.right(), "the menu opens under its title");
    key(&mut ui, "ArrowLeft", none());
    assert_eq!(menu_value(&ui).unwrap().0, "File", "Left goes to the next menu in RTL, wrapping");
}

#[test]
fn context_menu_opens_at_the_pointer_and_stays_on_screen() {
    let (mut ui, sink) = setup(Direction::Ltr);
    let p = Point::new(VIEWPORT.w - 5.0, VIEWPORT.h - 5.0);
    ui.event(&UiEvent::PointerDown { pos: p, button: MouseButton::Right });
    ui.paint(VIEWPORT);
    let node = ui.a11y_tree().nodes.into_iter().find(|n| n.a11y.role == Role::Menu).unwrap();
    assert!(node.rect.right() <= VIEWPORT.w && node.rect.bottom() <= VIEWPORT.h, "{:?}", node.rect);
    assert!(node.rect.bottom() <= p.y, "opens upwards near the bottom edge");
    key(&mut ui, "d", none());
    assert_eq!(sink.drain(), ["delete"]);
    // Shift+F10 opens it from the keyboard too.
    let field = ui.node_by_key(&"field".into()).unwrap();
    ui.focus(field);
    key(&mut ui, "F10", Modifiers { shift: true, ..Modifiers::default() });
    assert_eq!(ui.overlay_count(), 1);
}
