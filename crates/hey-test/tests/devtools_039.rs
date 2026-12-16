// Copyright (c) Vitaly Golik (mjojo)

//! Headless verification of the `0.3.9` Live DevTools Studio: OKLCH theme knobs that round-trip
//! to a valid `themes.json`, `#[test]` generation from recorded input (the generated snippet is
//! checked in as a golden file and compiled into this test binary below), click-to-pick with the
//! box model and APCA badge, the dirty-tile heatmap, and the time-travel filmstrip.

use hey_core::{Callback, Insets, Modifiers, MouseButton, Point, UiEvent};
use hey_layout::Style;
use hey_shell::{App, Command, Runtime};
use hey_style::{Theme, ThemeTuning, Variant};
use hey_test::{Harness, TestApp};
use hey_widgets::{Button, Label, StudioAction, View};

const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/devtools_recorded_test.rs");

// The snippet the Studio generated for `studio_generates_the_golden_replay_test`: compiling and
// passing here is the acceptance check that generated tests work as written.
include!("golden/devtools_recorded_test.rs");

#[derive(Clone, Debug, Default)]
struct Model {
    n: u32,
}

#[derive(Clone, Debug)]
enum Msg {
    Inc,
}

fn update(m: &mut Model, msg: Msg) -> Command<Msg> {
    match msg {
        Msg::Inc => m.n += 1,
    }
    Command::none()
}

fn view(m: &Model) -> Vec<View<Msg>> {
    let count = format!("Count: {}", m.n);
    // Content sits right of the docked studio panel so clicks reach the app.
    vec![View::container(
        "page",
        Style::column().padding(Insets { left: 420.0, top: 40.0, right: 20.0, bottom: 20.0 }).gap(12.0),
        vec![
            View::leaf("plus", (), |ui, p| Button::add(ui, p, "Plus", Variant::Primary, Callback::new(|_| Msg::Inc))),
            View::leaf("count", m.n, move |ui, p| Label::add(ui, p, &count)),
        ],
    )]
}

fn build_app() -> Runtime<Model, Msg> {
    App::new(Model::default()).update(update).view(view).time_travel().build().expect("runtime builds")
}

fn app() -> TestApp<Model, Msg> {
    TestApp::new(build_app(), 800.0, 600.0)
}

fn drag(app: &mut TestApp<Model, Msg>, from: Point, to: Point) {
    app.send(UiEvent::PointerMove { pos: from });
    app.send(UiEvent::PointerDown { pos: from, button: MouseButton::Left });
    app.send(UiEvent::PointerMove { pos: to });
    app.send(UiEvent::PointerUp { pos: to, button: MouseButton::Left });
}

#[test]
fn studio_generates_the_golden_replay_test() {
    let mut app = app();
    app.click_label("Plus");
    app.click_label("Plus");
    app.type_text("x");
    assert_eq!(app.model().n, 2);
    let code = app.rt.devtools_test("recorded_interaction", "build_app()");
    assert!(code.contains("assert!(app.find(\"Count: 2\").is_some()"), "{code}");
    assert!(code.contains("UiEvent::PointerDown"), "{code}");
    if std::env::var_os("HEY_UPDATE_GOLDEN").is_some() {
        std::fs::write(GOLDEN, &code).unwrap();
    } else {
        let golden = std::fs::read_to_string(GOLDEN).unwrap().replace("\r\n", "\n");
        assert_eq!(golden, code, "generated test changed; rerun with HEY_UPDATE_GOLDEN=1");
    }
}

#[test]
fn generated_test_stops_at_the_shown_snapshot() {
    let mut app = app();
    app.click_label("Plus");
    app.click_label("Plus");
    assert!(app.rt.seek(1));
    let code = app.rt.devtools_test("t", "build_app()");
    assert_eq!(code.matches("UiEvent::PointerDown").count(), 1, "{code}");
    assert!(code.contains("\"Count: 1\""), "{code}");
}

#[test]
fn studio_knob_drag_retints_the_app_and_exports_valid_themes_json() {
    let mut app = app();
    assert!(app.rt.set_devtools(true));
    app.frame();
    let base = app.rt.ui.env.theme.clone();
    let l = app.rt.ui.studio_layout().expect("studio open");
    assert_eq!(l.knobs.len(), 10);
    // Drag the hue knob to its far right (360 degrees) and the small chamfer to zero.
    let hue = l.knobs[0];
    drag(&mut app, Point::new(hue.x + 2.0, hue.y + hue.h * 0.5), Point::new(hue.right() + 50.0, hue.y + hue.h * 0.5));
    let ch = l.knobs[3];
    drag(&mut app, Point::new(ch.x + ch.w * 0.5, ch.y + ch.h * 0.5), Point::new(ch.x - 30.0, ch.y + ch.h * 0.5));
    let k = app.rt.ui.studio_tuning().unwrap();
    assert_eq!((k.accent_hue, k.chamfer[0]), (360.0, 0.0));
    let live = app.rt.ui.env.theme.clone();
    assert_ne!(live.palette.accent, base.palette.accent);
    assert_eq!(live.chamfer[0], 0.0);
    assert_eq!(app.model().n, 0, "panel input never reaches the app");

    let json = app.rt.ui.export_studio_theme("studio").unwrap();
    let back = Theme::from_json(&json, "studio").expect("valid themes.json");
    assert_eq!(back.palette.accent, live.palette.accent);
    assert_eq!(back.chamfer, live.chamfer);
    assert_eq!(ThemeTuning::from_themes_json(&json, "studio"), Some(k));

    // Reset restores the base theme; closing keeps the tuned theme live.
    let reset = l.buttons[2];
    app.click_at(Point::new(reset.x + reset.w * 0.5, reset.y + reset.h * 0.5));
    assert_eq!(app.rt.ui.env.theme.palette.accent, ThemeTuning::from_theme(&base).apply(&base).palette.accent);
    app.rt.set_devtools(false);
    assert!(app.rt.ui.studio_layout().is_none());
}

#[test]
fn filmstrip_seeks_time_travel_history() {
    let mut app = app();
    app.click_label("Plus");
    app.click_label("Plus");
    app.click_label("Plus");
    app.rt.set_devtools(true);
    app.frame();
    let f = app.rt.ui.studio_layout().unwrap().film;
    drag(&mut app, Point::new(f.x + f.w * 0.5, f.y + f.h * 0.5), Point::new(f.x - 10.0, f.y + f.h * 0.5));
    assert_eq!(app.rt.history_cursor(), 0);
    assert_eq!(app.model().n, 0);
    drag(&mut app, Point::new(f.x + 1.0, f.y + f.h * 0.5), Point::new(f.right() + 10.0, f.y + f.h * 0.5));
    assert_eq!((app.rt.history_cursor(), app.model().n), (3, 3));
}

fn harness() -> (Harness<Msg>, hey_core::NodeId) {
    let mut h = Harness::<Msg>::new(800.0, 600.0);
    let root = h.ui.root();
    h.ui.reconcile(
        root,
        vec![View::container(
            "page",
            Style::column().padding(Insets { left: 420.0, top: 40.0, right: 20.0, bottom: 20.0 }),
            vec![View::leaf("plus", (), |ui, p| Button::add(ui, p, "Plus", Variant::Primary, Callback::new(|_| Msg::Inc)))],
        )],
    );
    h.frame();
    let id =
        h.ui.a11y_tree()
            .nodes
            .into_iter()
            .find(|n| n.a11y.label == "Plus")
            .map(|n| hey_widgets::Ui::<Msg>::a11y_to_node(n.id).unwrap())
            .unwrap();
    (h, id)
}

#[test]
fn alt_click_picks_a_widget_with_box_model_and_apca_badge() {
    let (mut h, plus) = harness();
    h.ui.set_inspector(true);
    h.frame();
    let r = h.ui.tree.rect(plus);
    let c = Point::new(r.x + r.w * 0.5, r.y + r.h * 0.5);
    let alt = Modifiers { alt: true, ..Modifiers::default() };
    h.send(UiEvent::KeyDown { code: "Alt".into(), mods: alt });
    h.send(UiEvent::PointerDown { pos: c, button: MouseButton::Left });
    h.send(UiEvent::PointerUp { pos: c, button: MouseButton::Left });
    h.send(UiEvent::KeyUp { code: "Alt".into(), mods: Modifiers::default() });
    assert!(h.sink.drain().is_empty(), "the pick click does not press the button");
    let picked = h.ui.inspector_picked().expect("picked");
    assert!(picked == plus || h.ui.tree.rect(picked).contains(c));
    h.frame();
    let lc = h.ui.apca_badge(plus).expect("button text has a contrast badge");
    assert!(lc.abs() >= 45.0, "Lc {lc}");
    h.ui.inspector_pick(None);
    assert_eq!(h.ui.inspector_picked(), None);
}

#[test]
fn heatmap_marks_repainted_tiles_and_cools_down() {
    let (mut h, plus) = harness();
    h.ui.set_inspector(true);
    h.frame();
    h.frame();
    assert_eq!(h.ui.inspector_hot_tiles(), 0, "a static frame is cold");
    let r = h.ui.tree.rect(plus);
    h.send(UiEvent::PointerMove { pos: Point::new(r.x + 4.0, r.y + 4.0) });
    h.frame();
    assert!(h.ui.inspector_hot_tiles() > 0, "hovering the button repaints its tiles");
    for _ in 0..8 {
        h.frame();
    }
    assert_eq!(h.ui.inspector_hot_tiles(), 0);
}

#[test]
fn studio_buttons_report_actions() {
    let (mut h, _) = harness();
    h.ui.set_studio(true);
    h.ui.set_studio_history(4, 4);
    h.frame();
    let l = h.ui.studio_layout().unwrap();
    for b in &l.buttons[..2] {
        let c = Point::new(b.x + b.w * 0.5, b.y + b.h * 0.5);
        h.send(UiEvent::PointerDown { pos: c, button: MouseButton::Left });
        h.send(UiEvent::PointerUp { pos: c, button: MouseButton::Left });
    }
    let f = l.film;
    h.send(UiEvent::PointerDown { pos: Point::new(f.x + f.w * 0.5, f.y + f.h * 0.5), button: MouseButton::Left });
    h.send(UiEvent::PointerUp { pos: Point::new(f.x + f.w * 0.5, f.y + f.h * 0.5), button: MouseButton::Left });
    assert_eq!(h.ui.take_studio_actions(), vec![StudioAction::ExportTheme, StudioAction::GenerateTest, StudioAction::Seek(2)]);
    assert!(h.ui.take_studio_actions().is_empty());
    h.ui.set_studio_status("Wrote themes.json");
    h.frame();
    h.ui.set_studio(false);
    assert!(h.ui.inspector_enabled(), "closing the studio keeps the inspector");
}
