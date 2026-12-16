// Copyright (c) Vitaly Golik (mjojo)

//! Headless verification of `0.3.8` multi-stroke key chords: `KeyMap` dispatch, prefix
//! cancellation (Escape, wrong stroke, click), the delayed hint overlay, and focus priority.

use hey_core::{Callback, Modifiers, Point, UiEvent};
use hey_layout::Style;
use hey_test::Harness;
use hey_widgets::{KeyMap, Keychord, TextInput, View, CHORD_HINT_DELAY_MS};

#[derive(Clone, Debug, PartialEq)]
enum Msg {
    SaveAll,
    Top,
    Zen,
    Typed,
}

const CTRL: Modifiers = Modifiers { shift: false, ctrl: true, alt: false, logo: false };

fn keymap() -> View<Msg> {
    KeyMap::new()
        .bind("Ctrl+K Ctrl+S", "Save all", Callback::new(|_| Msg::SaveAll))
        .bind("Ctrl+K Z", "Zen mode", Callback::new(|_| Msg::Zen))
        .bind("g g", "Go to top", Callback::new(|_| Msg::Top))
        .view("keys")
}

fn harness(extra: Vec<View<Msg>>) -> Harness<Msg> {
    let mut h = Harness::<Msg>::new(800.0, 600.0);
    let root = h.ui.root();
    let mut views = vec![keymap()];
    views.extend(extra);
    h.ui.reconcile(root, vec![View::container("page", Style::column(), views)]);
    h.frame();
    h
}

#[test]
fn keychord_parses_and_displays() {
    let c = Keychord::parse("Ctrl+K  Ctrl+S").unwrap();
    assert_eq!((c.len(), c.to_string()), (2, "Ctrl+K Ctrl+S".to_string()));
    assert!(Keychord::parse("").is_none());
    assert!(Keychord::parse("Ctrl+").is_none());
}

#[test]
fn two_stroke_chord_fires_after_second_stroke() {
    let mut h = harness(vec![]);
    assert!(h.key("k", CTRL));
    assert_eq!(h.ui.pending_chord().as_deref(), Some("Ctrl+K"));
    assert!(h.sink.drain().is_empty());
    assert!(h.key("s", CTRL));
    assert_eq!(h.sink.drain(), vec![Msg::SaveAll]);
    assert_eq!(h.ui.pending_chord(), None);

    assert!(h.press("g"));
    assert!(h.press("g"));
    assert_eq!(h.sink.drain(), vec![Msg::Top]);
}

#[test]
fn escape_wrong_stroke_and_click_cancel_the_prefix() {
    let mut h = harness(vec![]);
    h.key("k", CTRL);
    assert!(h.press("Escape"), "Escape is swallowed while a prefix is pending");
    assert_eq!(h.ui.pending_chord(), None);

    h.key("k", CTRL);
    assert!(h.press("q"), "a stroke that continues nothing is swallowed");
    assert_eq!(h.ui.pending_chord(), None);
    assert!(h.sink.drain().is_empty());

    h.key("k", CTRL);
    h.send(UiEvent::PointerDown { pos: Point::new(400.0, 300.0), button: hey_core::MouseButton::Left });
    assert_eq!(h.ui.pending_chord(), None);

    // Modifier keys alone do not break a chord.
    h.key("k", CTRL);
    assert!(!h.key("Control", CTRL));
    h.press("z");
    assert_eq!(h.sink.drain(), vec![Msg::Zen]);
}

#[test]
fn hint_overlay_opens_after_delay_and_lists_continuations() {
    let mut h = harness(vec![]);
    let base = h.ui.overlay_count();
    h.key("k", CTRL);
    assert!(h.ui.animating(), "the clock keeps running until the hint shows");
    h.advance((CHORD_HINT_DELAY_MS as u64) - 50);
    assert_eq!(h.ui.overlay_count(), base);
    h.advance(100);
    assert_eq!(h.ui.overlay_count(), base + 1);
    assert_eq!(h.ui.chord_hints(), vec![("Ctrl+S".to_string(), "Save all".to_string()), ("Z".to_string(), "Zen mode".to_string())]);
    let tree = h.ui.a11y_tree();
    assert!(tree.nodes.iter().any(|n| n.a11y.label.contains("Ctrl+K") && n.a11y.label.contains("Zen mode")));

    h.press("Escape");
    assert_eq!(h.ui.overlay_count(), base, "cancelling closes the hint");
    assert!(!h.ui.animating());
}

#[test]
fn focused_text_input_keeps_plain_keys() {
    let field = View::leaf("name", (), |ui, p| TextInput::add(ui, p, "", 200.0, Callback::new(|_| Msg::Typed)));
    let mut h = harness(vec![field]);
    let page = h.ui.tree.children(h.ui.root())[0];
    let input = h.ui.tree.children(page)[1];
    h.click(input);
    h.press("g");
    h.type_text("g");
    h.press("g");
    h.type_text("g");
    assert_eq!(h.ui.pending_chord(), None);
    assert!(!h.sink.drain().contains(&Msg::Top), "typing `gg` into a field never fires `g g`");
    // Modified chords still work from inside the field.
    h.key("k", CTRL);
    h.key("s", CTRL);
    assert!(h.sink.drain().contains(&Msg::SaveAll));
}
