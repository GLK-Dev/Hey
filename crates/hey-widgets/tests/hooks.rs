// Copyright (c) Vitaly Golik (mjojo)

//! Window-wide shortcuts, context menus and focus notifications.

use hey_core::{Modifiers, MouseButton, MsgSink, NodeId, Point, Rect, Size, UiEvent};
use hey_draw::DisplayList;
use hey_layout::Style;
use hey_style::{Theme, WidgetState};
use hey_text::Fonts;
use hey_widgets::{Env, Ui, Widget};

/// Records what the hooks receive as strings.
struct Probe {
    name: &'static str,
    focusable: bool,
    menu: bool,
}

impl Widget<String> for Probe {
    fn paint(&self, _: &Env, _: Rect, _: WidgetState, _: &mut DisplayList) {}
    fn focusable(&self) -> bool {
        self.focusable
    }
    fn key(&mut self, code: &str, _: Modifiers, sink: &MsgSink<String>) -> bool {
        (code == "x").then(|| sink.send(format!("{} key x", self.name))).is_some()
    }
    fn shortcut(&mut self, _: &Env, _: Rect, code: &str, mods: Modifiers, sink: &MsgSink<String>) -> bool {
        let hit = code == "Alt" || (mods.ctrl && code == "s");
        if hit {
            sink.send(format!("{} shortcut {code}", self.name));
        }
        hit
    }
    fn context_menu(&mut self, _: &Env, _: Rect, _: Point, sink: &MsgSink<String>) -> bool {
        sink.send(format!("{} menu", self.name));
        self.menu
    }
    fn focus_changed(&mut self, focused: bool, sink: &MsgSink<String>) {
        sink.send(format!("{} focus {focused}", self.name));
    }
}

fn setup() -> (Ui<String>, MsgSink<String>, NodeId, NodeId) {
    let f = Fonts::new();
    let sink = MsgSink::new();
    let mut ui = Ui::new(Theme::dark(), std::sync::Arc::new(f), vec![], sink.clone());
    let root = ui.root();
    let region = ui.add_container_widget(root, Style::column().size(200.0, 200.0), Probe { name: "region", focusable: false, menu: true });
    let field = ui.add_widget(region, Style::leaf(), Probe { name: "field", focusable: true, menu: false }, |_| Size::new(100.0, 30.0));
    ui.paint(Size::new(300.0, 300.0));
    (ui, sink, region, field)
}

fn down(code: &str, mods: Modifiers) -> UiEvent {
    UiEvent::KeyDown { code: code.into(), mods }
}

fn up(code: &str) -> UiEvent {
    UiEvent::KeyUp { code: code.into(), mods: Modifiers::default() }
}

#[test]
fn unhandled_keys_become_shortcuts() {
    let (mut ui, sink, _, field) = setup();
    ui.focus(field);
    sink.drain();
    let ctrl = Modifiers { ctrl: true, ..Modifiers::default() };
    ui.event(&down("x", Modifiers::default()));
    ui.event(&down("s", ctrl));
    assert_eq!(sink.drain(), ["field key x", "region shortcut s"], "the focused widget first, then shortcuts in tree order");
}

#[test]
fn a_lone_alt_tap_is_a_shortcut() {
    let (mut ui, sink, _, _) = setup();
    ui.event(&down("Alt", Modifiers::default()));
    ui.event(&up("Alt"));
    assert_eq!(sink.drain(), ["region shortcut Alt"]);
    // Alt used as a modifier is not a tap.
    let alt = Modifiers { alt: true, ..Modifiers::default() };
    ui.event(&down("Alt", Modifiers::default()));
    ui.event(&down("f", alt));
    ui.event(&up("Alt"));
    assert!(sink.drain().iter().all(|m| !m.ends_with("Alt")));
}

#[test]
fn right_click_and_keyboard_ask_for_a_context_menu() {
    let (mut ui, sink, _, field) = setup();
    let p = Point::new(10.0, 10.0);
    ui.event(&UiEvent::PointerDown { pos: p, button: MouseButton::Right });
    assert_eq!(sink.drain(), ["field menu", "region menu", "field focus true"], "the clicked widget, then its ancestors");
    assert_eq!(ui.focused(), Some(field));
    let shift = Modifiers { shift: true, ..Modifiers::default() };
    ui.event(&down("F10", shift));
    assert_eq!(sink.drain(), ["field menu", "region menu"]);
    ui.event(&down("ContextMenu", Modifiers::default()));
    assert_eq!(sink.drain(), ["field menu", "region menu"]);
}

#[test]
fn focus_changes_are_reported() {
    let (mut ui, sink, _, field) = setup();
    ui.focus(field);
    ui.blur();
    assert_eq!(sink.drain(), ["field focus true", "field focus false"]);
    ui.event(&UiEvent::PointerDown { pos: Point::new(10.0, 10.0), button: MouseButton::Left });
    ui.event(&down("Tab", Modifiers::default()));
    let got = sink.drain();
    assert_eq!(got[0], "field focus true");
}
