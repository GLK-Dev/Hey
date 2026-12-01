// Copyright (c) Vitaly Golik (mjojo)

use hey_core::Callback;
use hey_shell::{App, Command, TaskState};
use hey_style::Variant;
use hey_test::TestApp;
use hey_widgets::{Button, View};
use std::time::Duration;

#[derive(Debug)]
enum Msg {
    Inc,
    Load,
    Loaded(Result<u32, String>),
    Remind,
    Reminded,
}

#[derive(Default)]
struct Model {
    n: u32,
    task: TaskState<u32>,
    reminded: bool,
}

fn view(m: &Model) -> Vec<View<Msg>> {
    let mut v = vec![
        View::leaf("inc", m.n, |ui, p| Button::add(ui, p, "Plus", Variant::Primary, Callback::new(|_| Msg::Inc))),
        View::leaf("remind", (), |ui, p| Button::add(ui, p, "Remind", Variant::Secondary, Callback::new(|_| Msg::Remind))),
    ];
    if !m.task.is_loading() {
        v.push(View::leaf("load", (), |ui, p| Button::add(ui, p, "Load", Variant::Primary, Callback::new(|_| Msg::Load))));
    }
    v
}

fn update(m: &mut Model, msg: Msg) -> Command<Msg> {
    match msg {
        Msg::Inc => m.n += 1,
        Msg::Load => {
            m.task = TaskState::Loading;
            return Command::perform(
                || {
                    std::thread::sleep(Duration::from_millis(30));
                    Ok::<u32, String>(42)
                },
                Msg::Loaded,
            );
        }
        Msg::Loaded(r) => m.task = TaskState::from_result(r),
        Msg::Remind => return Command::after(Duration::from_secs(60), Msg::Reminded),
        Msg::Reminded => m.reminded = true,
    }
    Command::none()
}

fn app() -> TestApp<Model, Msg> {
    let rt = App::new(Model::default()).update(update).view(view).build().unwrap();
    TestApp::new(rt, 320.0, 200.0)
}

#[test]
fn click_by_label_runs_update() {
    let mut app = app();
    app.click_label("Plus");
    app.click_label("Plus");
    assert_eq!(app.model().n, 2);
    assert!(app.stats().messages >= 1);
}

#[test]
fn settle_waits_for_background_tasks() {
    let mut app = app();
    app.click_label("Load");
    assert!(app.model().task.is_loading());
    assert!(app.find("Load").is_none(), "the Load button is hidden while loading");
    app.settle();
    assert_eq!(app.model().task, TaskState::Success(42));
    assert_eq!(app.rt.tasks_in_flight(), 0);
    assert!(app.find("Load").is_some());
}

#[test]
fn advance_fires_timers_without_sleeping() {
    let mut app = app();
    app.click_label("Remind");
    app.advance(Duration::from_secs(59));
    assert!(!app.model().reminded);
    app.advance(Duration::from_secs(1));
    assert!(app.model().reminded);
}

#[test]
fn frames_are_deterministic() {
    let (mut a, mut b) = (app(), app());
    assert_eq!(a.frame_hash(), b.frame_hash());
    a.click_label("Plus");
    // Clicking leaves hover on the button; move both pointers away so only the model differs.
    a.click_at(hey_core::Point::new(310.0, 190.0));
    b.click_at(hey_core::Point::new(310.0, 190.0));
    a.settle();
    b.settle();
    let h = a.frame_hash();
    assert_eq!(h, a.frame_hash(), "repeated renders of one state are identical");
    b.click_label("Plus");
    b.click_at(hey_core::Point::new(310.0, 190.0));
    b.settle();
    assert_eq!(h, b.frame_hash());
}

#[test]
#[should_panic(expected = "no widget labelled")]
fn click_label_panics_on_missing_widget() {
    app().click_label("Nope");
}
