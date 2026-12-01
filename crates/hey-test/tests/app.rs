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
    /// How many `Loaded` messages `update` has seen.
    loads: u32,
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
        Msg::Loaded(r) => {
            m.loads += 1;
            m.task = TaskState::from_result(r);
        }
        Msg::Remind => return Command::after(Duration::from_secs(60), Msg::Reminded),
        Msg::Reminded => m.reminded = true,
    }
    Command::none()
}

fn app() -> TestApp<Model, Msg> {
    let rt = App::new(Model::default()).update(update).view(view).build().unwrap();
    TestApp::new(rt, 320.0, 200.0)
}

fn encode(m: &Msg) -> Option<String> {
    match m {
        Msg::Loaded(Ok(n)) => Some(format!("loaded {n}")),
        Msg::Loaded(Err(e)) => Some(format!("failed {e}")),
        Msg::Reminded => Some("reminded".into()),
        _ => None,
    }
}

fn decode(s: &str) -> Option<Msg> {
    let (kind, arg) = s.split_once(' ').unwrap_or((s, ""));
    Some(match kind {
        "loaded" => Msg::Loaded(Ok(arg.parse().ok()?)),
        "failed" => Msg::Loaded(Err(arg.into())),
        "reminded" => Msg::Reminded,
        _ => return None,
    })
}

fn recording_app() -> TestApp<Model, Msg> {
    let rt = App::new(Model::default()).update(update).view(view).record_messages(encode, decode).build().unwrap();
    TestApp::new(rt, 320.0, 200.0)
}

/// Clicks Load and Remind, lets the task and the timer deliver, and records the session.
fn record_session() -> (hey_test::Recording, Model) {
    let mut app = recording_app();
    app.start_recording();
    app.click_label("Load");
    app.click_label("Remind");
    app.settle();
    app.advance(Duration::from_secs(60));
    app.checkpoint();
    let rec = app.stop_recording();
    let m = app.model();
    (rec, Model { n: m.n, task: m.task.clone(), reminded: m.reminded, loads: m.loads })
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

#[test]
fn records_external_messages_but_not_ui_ones() {
    let (rec, live) = record_session();
    let msgs: Vec<_> = rec
        .entries
        .iter()
        .filter_map(|(ms, e)| match e {
            hey_test::Entry::Msg(m) => Some((*ms, m.as_str())),
            _ => None,
        })
        .collect();
    // Clicks (Load, Remind) re-derive on replay; only the task result and the timer are recorded.
    assert_eq!(msgs, [(0, "loaded 42"), (60_000, "reminded")]);
    assert_eq!(live.task, TaskState::Success(42));
    assert!(live.reminded);
    assert_eq!(hey_test::Recording::parse(&rec.to_text()).unwrap(), rec);
}

#[test]
fn replay_reproduces_frames_from_recorded_messages() {
    let (rec, _) = record_session();
    let mut app = recording_app();
    app.replay(&rec).unwrap();
    assert_eq!(app.model().task, TaskState::Success(42));
    assert!(app.model().reminded);
    // The live task result was dropped, so `update` saw exactly one `Loaded`.
    assert_eq!(app.model().loads, 1);
}

#[test]
fn replay_uses_the_recorded_result_not_the_live_one() {
    let (rec, _) = record_session();
    let text = rec.to_text().replace(r"msg loaded\s42", r"msg loaded\s7");
    let edited = hey_test::Recording::parse(&text).unwrap();
    let mut app = recording_app();
    // The view does not show the value, so the checkpoint still matches.
    app.replay(&edited).unwrap();
    assert_eq!(app.model().task, TaskState::Success(7));
    assert_eq!(app.model().loads, 1);
    // Replay mode ends with the replay: live task results are applied again.
    app.click_label("Load");
    app.settle();
    assert_eq!(app.model().task, TaskState::Success(42));
}

#[test]
fn messages_are_not_recorded_without_a_codec() {
    let mut app = app();
    app.start_recording();
    app.click_label("Load");
    app.settle();
    let rec = app.stop_recording();
    assert!(rec.entries.iter().all(|(_, e)| !matches!(e, hey_test::Entry::Msg(_))));
    assert!(!rec.entries.is_empty());
}
