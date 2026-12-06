// Copyright (c) Vitaly Golik (mjojo)

use hey_core::{Modifiers, MouseButton, MsgSink, Point, Size, UiEvent};
use hey_style::Theme;
use hey_text::Fonts;
use hey_widgets::{fuzzy_score, CommandPalette, MenuItem, Role, Ui};

const VIEWPORT: Size = Size::new(800.0, 600.0);

fn setup() -> (Ui<String>, MsgSink<String>) {
    let mut f = Fonts::new();
    let onest = f.add_file(concat!(env!("CARGO_MANIFEST_DIR"), "/../../design/fonts/onest/Onest[wght].ttf")).unwrap();
    let sink = MsgSink::new();
    let mut ui = Ui::new(Theme::dark(), std::sync::Arc::new(f), vec![onest], sink.clone());
    let item = |l: &str, m: &str| MenuItem::new(l, m.to_string());
    let palette = CommandPalette::new(vec![
        item("&Open file…", "open").shortcut("Ctrl+O"),
        item("Save file", "save"),
        item("Toggle theme", "theme"),
        MenuItem::separator(),
        item("Close window", "close").enabled(false),
        item("Open recent", "recent"),
    ])
    .view("palette");
    let root = ui.root();
    ui.reconcile(root, vec![palette]);
    ui.paint(VIEWPORT);
    (ui, sink)
}

fn key(ui: &mut Ui<String>, code: &str, mods: Modifiers) {
    ui.event(&UiEvent::KeyDown { code: code.into(), mods });
    ui.paint(VIEWPORT);
}

fn open(ui: &mut Ui<String>) {
    key(ui, "p", Modifiers { ctrl: true, shift: true, ..Modifiers::default() });
}

fn typed(ui: &mut Ui<String>, s: &str) {
    for c in s.chars() {
        key(ui, &c.to_string(), Modifiers::default());
        ui.event(&UiEvent::Text(c.to_string()));
    }
    ui.paint(VIEWPORT);
}

fn value(ui: &Ui<String>) -> String {
    let n = ui.a11y_tree().nodes.into_iter().find(|n| n.a11y.role == Role::Dialog).unwrap();
    assert_eq!(n.a11y.label, "Command palette");
    n.a11y.value.unwrap_or_default()
}

#[test]
fn fuzzy_scores_prefer_word_starts_and_runs() {
    assert!(fuzzy_score("opfi", "Open file").is_some());
    assert!(fuzzy_score("xyz", "Open file").is_none());
    assert!(fuzzy_score("", "anything").is_some());
    let words = fuzzy_score("of", "Open file").unwrap();
    let inside = fuzzy_score("of", "Proof").unwrap();
    assert!(words > inside, "{words} > {inside}");
    assert!(fuzzy_score("theme", "Toggle theme").unwrap() > fuzzy_score("theme", "The menu").unwrap_or(i32::MIN));
}

#[test]
fn ctrl_shift_p_opens_filters_and_runs() {
    let (mut ui, sink) = setup();
    open(&mut ui);
    assert_eq!(ui.overlay_count(), 1);
    // The shortcut's own text is not typed into the query.
    ui.event(&UiEvent::Text("P".into()));
    ui.paint(VIEWPORT);
    assert_eq!(value(&ui), ": Open file…", "everything that can run, in order");
    typed(&mut ui, "ore");
    assert_eq!(value(&ui), "ore: Open recent");
    key(&mut ui, "Backspace", Modifiers::default());
    key(&mut ui, "Backspace", Modifiers::default());
    typed(&mut ui, " fi");
    assert_eq!(value(&ui), "o fi: Open file…");
    key(&mut ui, "Enter", Modifiers::default());
    assert_eq!(sink.drain(), ["open"]);
    assert_eq!(ui.overlay_count(), 0);
}

#[test]
fn disabled_items_are_left_out_and_nothing_matches() {
    let (mut ui, sink) = setup();
    key(&mut ui, "F1", Modifiers::default());
    typed(&mut ui, "close");
    assert_eq!(value(&ui), "close: No matching commands");
    key(&mut ui, "Enter", Modifiers::default());
    assert!(sink.drain().is_empty());
    key(&mut ui, "Escape", Modifiers::default());
    assert_eq!(ui.overlay_count(), 0);
}

#[test]
fn arrows_and_the_mouse_pick() {
    let (mut ui, sink) = setup();
    open(&mut ui);
    key(&mut ui, "ArrowUp", Modifiers::default());
    assert_eq!(value(&ui), ": Open recent", "wraps to the last result");
    key(&mut ui, "ArrowDown", Modifiers::default());
    key(&mut ui, "ArrowDown", Modifiers::default());
    assert_eq!(value(&ui), ": Save file");
    // Click the third row.
    let n = ui.a11y_tree().nodes.into_iter().find(|n| n.a11y.role == Role::Dialog).unwrap();
    let r = n.rect;
    assert!(r.x > 0.0 && r.right() < VIEWPORT.w, "centred: {r:?}");
    // Height = border + field (row + 2 × 4) + padding (2 × 8) + 4 rows; the rows end at the bottom border.
    let rh = (r.h - 2.0 - 8.0 - 16.0) / 5.0;
    let third = Point::new(r.x + 40.0, r.bottom() - 1.0 - 1.5 * rh);
    ui.event(&UiEvent::PointerDown { pos: third, button: MouseButton::Left });
    ui.event(&UiEvent::PointerUp { pos: third, button: MouseButton::Left });
    assert_eq!(sink.drain(), ["theme"]);
    assert_eq!(ui.overlay_count(), 0);
}
