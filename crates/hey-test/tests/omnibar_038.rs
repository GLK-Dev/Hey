// Copyright (c) Vitaly Golik (mjojo)

//! Headless verification of the `0.3.8` `OmniBar`: fuzzy command search, typed argument slots
//! (number validation, choice filtering), live preview, stepping back and running.

use hey_core::Modifiers;
use hey_layout::Style;
use hey_test::Harness;
use hey_widgets::{OmniArg, OmniBar, OmniCommand, View};

#[derive(Clone, Debug, PartialEq)]
enum Msg {
    GoTo(usize, usize),
    Theme(String),
    Reload,
}

const CTRL: Modifiers = Modifiers { shift: false, ctrl: true, alt: false, logo: false };

fn bar() -> View<Msg> {
    OmniBar::new(vec![
        OmniCommand::new("Go to line", |a| Msg::GoTo(a.number("line").unwrap() as usize, a.number("column").unwrap_or(1.0) as usize))
            .arg(OmniArg::number("line"))
            .arg(OmniArg::number("column").optional())
            .preview(|a| format!("Jump to {}:{}", a.get("line").unwrap_or("?"), a.get("column").unwrap_or("1"))),
        OmniCommand::new("Set theme", |a| Msg::Theme(a.get("theme").unwrap().to_string()))
            .arg(OmniArg::choice("theme", ["Dark", "Light", "High contrast"])),
        OmniCommand::new("Reload window", |_| Msg::Reload),
    ])
    .view("omni")
}

fn open() -> Harness<Msg> {
    let mut h = Harness::<Msg>::new(900.0, 700.0);
    let root = h.ui.root();
    h.ui.reconcile(root, vec![View::container("page", Style::column(), vec![bar()])]);
    h.frame();
    let base = h.ui.overlay_count();
    assert!(h.key("p", CTRL));
    assert_eq!(h.ui.overlay_count(), base + 1);
    // The text event the OS pairs with the shortcut's key press is eaten, not typed into the bar.
    h.type_text("p");
    assert!(value(&h).starts_with(": "));
    h
}

/// The bar's accessible value (`query: picked` or `chips, slot: value, preview`).
fn value(h: &Harness<Msg>) -> String {
    h.ui.a11y_tree().nodes.iter().find(|n| n.a11y.label == "Omnibar").and_then(|n| n.a11y.value.clone()).expect("omnibar open")
}

#[test]
fn command_without_arguments_runs_on_enter() {
    let mut h = open();
    h.type_text("relo");
    assert_eq!(value(&h), "relo: Reload window");
    h.press("Enter");
    assert_eq!(h.sink.drain(), vec![Msg::Reload]);
    assert!(h.ui.a11y_tree().nodes.iter().all(|n| n.a11y.label != "Omnibar"), "running closes the bar");
}

#[test]
fn number_slots_validate_preview_live_and_run() {
    let mut h = open();
    h.type_text("goto");
    h.press("Tab");
    assert_eq!(value(&h), "Go to line, line: , Jump to ?:1");
    h.type_text("4x2");
    assert_eq!(value(&h), "Go to line, line: 42, Jump to 42:1", "non-numeric characters are dropped");
    h.press("Tab");
    h.type_text("7");
    assert_eq!(value(&h), "Go to line, line: 42, column: 7, Jump to 42:7");
    h.press("Enter");
    assert_eq!(h.sink.drain(), vec![Msg::GoTo(42, 7)]);

    // An optional slot may stay empty.
    h.key("p", CTRL);
    h.type_text("p");
    h.type_text("goto");
    h.press("Tab");
    h.type_text("5");
    h.press("Tab");
    h.press("Enter");
    assert_eq!(h.sink.drain(), vec![Msg::GoTo(5, 1)]);
}

#[test]
fn invalid_slot_does_not_advance_and_backspace_steps_back() {
    let mut h = open();
    h.type_text("goto");
    h.press("Enter");
    h.press("Enter");
    assert!(value(&h).contains("line: "), "an empty number slot does not commit");
    assert!(h.sink.drain().is_empty());
    h.type_text("-");
    h.press("Enter");
    assert!(value(&h).contains("line: -"), "`-` alone is not a number");

    h.press("Backspace");
    h.type_text("3");
    h.press("Tab");
    assert!(value(&h).contains("line: 3, column: "));
    h.press("Backspace");
    assert!(value(&h).contains("line: 3"), "Backspace in an empty slot reopens the previous one");
    h.press("Backspace");
    h.press("Backspace");
    assert_eq!(value(&h), "goto: Go to line", "and from the first slot back to the search");
}

#[test]
fn choice_slot_filters_options_and_commits_the_pick() {
    let mut h = open();
    h.type_text("theme");
    h.press("Enter");
    assert_eq!(value(&h), "Set theme, theme: Dark");
    h.type_text("hc");
    assert_eq!(value(&h), "Set theme, theme: High contrast");
    h.press("Enter");
    assert_eq!(h.sink.drain(), vec![Msg::Theme("High contrast".into())]);
}

#[test]
fn escape_closes_without_sending() {
    let mut h = open();
    h.type_text("goto");
    h.press("Tab");
    h.type_text("10");
    h.press("Escape");
    assert!(h.sink.drain().is_empty());
    assert!(h.ui.a11y_tree().nodes.iter().all(|n| n.a11y.label != "Omnibar"));
}
