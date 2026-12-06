// Copyright (c) Vitaly Golik (mjojo)

//! The explorer on a fake disk: accessibility and layout audits across text scales and
//! directions, and the main ways to move around.

use explorer::fs::{Entry, FakeFs};
use explorer::{update, view, Model, Msg};
use hey_core::Modifiers;
use hey_layout::Direction;
use hey_test::Harness;
use hey_widgets::{Date, Role};
use std::path::PathBuf;
use std::sync::Arc;

fn day(y: i32, m: u32, d: u32) -> Date {
    Date::new(y, m, d).unwrap()
}

fn home() -> PathBuf {
    PathBuf::from("/home/user")
}

fn disk() -> FakeFs {
    let h = home();
    FakeFs::default()
        .dir(
            &h,
            vec![
                Entry::folder("Documents"),
                Entry::folder("Pictures"),
                Entry::folder(".config"),
                Entry::file("notes.txt", 2_400, day(2026, 11, 20)),
                Entry::file("todo.md", 800, day(2026, 6, 1)),
                Entry::file("backup.tar", 48_000_000, day(2025, 12, 31)),
                Entry::file(".profile", 300, day(2026, 1, 5)),
            ],
        )
        .dir(
            h.join("Documents"),
            vec![
                Entry::folder("Letters"),
                Entry::file("report.pdf", 320_000, day(2026, 10, 2)),
                Entry::file("plan.odt", 41_000, day(2026, 11, 28)),
            ],
        )
        .dir(h.join("Documents").join("Letters"), vec![Entry::file("dear.txt", 1_200, day(2026, 3, 8))])
        .dir(
            h.join("Pictures"),
            (1..=40).map(|i| Entry::file(&format!("photo-{i:02}.jpg"), 2_000_000 + i * 1000, day(2026, 7, 1))).collect(),
        )
}

/// The explorer's model and UI, kept in step the way the shell does it.
struct Explorer {
    h: Harness<Msg>,
    m: Model,
}

impl Explorer {
    fn new(w: f32, h: f32) -> Self {
        let mut e = Explorer { h: Harness::new(w, h), m: Model::new(Arc::new(disk()), home(), day(2026, 12, 3)) };
        e.rebuild();
        e
    }

    fn rebuild(&mut self) {
        let root = self.h.ui.root();
        self.h.ui.reconcile(root, view(&self.m));
        self.h.frame();
    }

    /// Applies what the UI sent until it goes quiet.
    fn pump(&mut self) {
        for _ in 0..8 {
            let msgs = self.h.messages();
            if msgs.is_empty() {
                return;
            }
            for msg in msgs {
                let _ = update(&mut self.m, msg);
            }
            self.rebuild();
        }
    }

    fn key(&mut self, code: &str, mods: Modifiers) {
        self.h.key(code, mods);
        self.pump();
    }

    fn press(&mut self, code: &str) {
        self.key(code, Modifiers::default());
    }

    fn focus(&mut self, key: &str) {
        let n = self.h.ui.node_by_key(&key.into()).unwrap();
        self.h.ui.focus(n);
        self.pump();
    }

    fn value(&self, role: Role) -> String {
        let n = self.h.ui.a11y_tree().nodes.into_iter().find(|n| n.a11y.role == role).unwrap();
        n.a11y.value.unwrap_or_default()
    }

    fn names(&self) -> Vec<String> {
        self.m.rows().iter().map(|e| e.name.clone()).collect()
    }
}

fn ctrl() -> Modifiers {
    Modifiers { ctrl: true, ..Default::default() }
}

fn alt() -> Modifiers {
    Modifiers { alt: true, ..Default::default() }
}

#[test]
fn passes_audits_at_every_text_scale_and_direction() {
    let mut e = Explorer::new(960.0, 640.0);
    e.focus("files");
    e.press("End");
    e.h.text_scale_matrix(&[100, 150, 200], |h| {
        h.direction_matrix(&[Direction::Ltr, Direction::Rtl], |h| {
            let a11y = h.audit();
            assert!(a11y.is_empty(), "{a11y:#?}");
            let layout = h.audit_layout();
            assert!(layout.is_empty(), "{layout:#?}");
        });
    });
}

#[test]
fn folders_come_first_and_hidden_files_wait_for_ctrl_h() {
    let mut e = Explorer::new(960.0, 640.0);
    assert_eq!(e.names(), ["Documents", "Pictures", "backup.tar", "notes.txt", "todo.md"]);
    e.focus("files");
    e.key("h", ctrl());
    assert!(e.m.show_hidden);
    assert_eq!(e.names(), [".config", "Documents", "Pictures", ".profile", "backup.tar", "notes.txt", "todo.md"]);
    e.key("h", ctrl());
    assert_eq!(e.names().len(), 5);
}

#[test]
fn walks_into_folders_with_the_table_and_back_with_alt_up() {
    let mut e = Explorer::new(960.0, 640.0);
    e.focus("files");
    e.press("ArrowDown");
    assert_eq!(e.m.selected, [0]);
    assert!(e.value(Role::Table).starts_with("Name: Documents"), "{}", e.value(Role::Table));
    e.press("Enter");
    assert_eq!(e.m.cwd, home().join("Documents"));
    assert_eq!(e.names(), ["Letters", "plan.odt", "report.pdf"]);
    // Ctrl+O is the File menu's Open.
    e.press("Home");
    assert_eq!(e.m.selected, [0], "{}", e.value(Role::Table));
    e.key("o", ctrl());
    assert_eq!(e.m.cwd, home().join("Documents").join("Letters"));
    assert_eq!(e.names(), ["dear.txt"]);
    // The tree follows, down to the folder.
    assert!(e.value(Role::Tree).starts_with("Letters"), "{}", e.value(Role::Tree));
    e.key("ArrowUp", alt());
    e.key("ArrowUp", alt());
    assert_eq!(e.m.cwd, home());
    // Already at the top: Up does nothing.
    e.key("ArrowUp", alt());
    assert_eq!(e.m.cwd, home());
}

#[test]
fn the_tree_navigates_and_loads_folders_on_demand() {
    let mut e = Explorer::new(960.0, 640.0);
    e.focus("tree");
    e.press("Home");
    e.press("ArrowDown");
    assert_eq!(e.m.cwd, home().join("Documents"));
    assert!(e.value(Role::Tree).starts_with("Documents"), "{}", e.value(Role::Tree));
    // Letters is known now that Documents was read; open it with the keyboard.
    e.press("ArrowRight");
    e.press("ArrowRight");
    assert_eq!(e.m.cwd, home().join("Documents").join("Letters"));
    assert!(e.value(Role::Tree).contains("level 3"), "{}", e.value(Role::Tree));
}

#[test]
fn sorting_and_filters_narrow_the_listing() {
    let mut e = Explorer::new(960.0, 640.0);
    e.press("F5");
    assert_eq!(e.m.note, "Refreshed");
    // Size column, descending: folders still lead.
    let _ = update(&mut e.m, Msg::Table(hey_widgets::TableEvent::Sort(1, hey_widgets::SortOrder::Descending)));
    e.rebuild();
    assert_eq!(e.names(), ["Documents", "Pictures", "backup.tar", "notes.txt", "todo.md"]);
    // Smallest file 2 KB, typed into the number field.
    e.focus("min");
    e.key("a", ctrl());
    e.h.type_text("2");
    e.pump();
    e.press("Enter");
    assert_eq!(e.m.min_kb, 2.0);
    assert_eq!(e.names(), ["Documents", "Pictures", "backup.tar", "notes.txt"]);
    // Changed since 1 Nov 2026.
    let _ = update(&mut e.m, Msg::Since(day(2026, 11, 1)));
    let _ = update(&mut e.m, Msg::SinceOn(true));
    e.rebuild();
    assert_eq!(e.names(), ["Documents", "Pictures", "notes.txt"]);
}

#[test]
fn a_missing_folder_is_reported_in_the_status_line() {
    let mut e = Explorer::new(960.0, 640.0);
    let _ = update(&mut e.m, Msg::Tree(hey_widgets::TreeEvent::Select("/nowhere".into())));
    e.rebuild();
    assert!(e.m.error.as_deref().is_some_and(|s| s.contains("not found")));
    assert_eq!(e.m.cwd, home());
    let status = e.h.ui.a11y_tree().nodes.into_iter().any(|n| n.a11y.label.contains("not found"));
    assert!(status);
}
