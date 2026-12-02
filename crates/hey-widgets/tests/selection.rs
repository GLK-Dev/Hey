// Copyright (c) Vitaly Golik (mjojo)

//! Selection animation in `List` and `Tabs`: each theme's select style
//! (`Theme::highlight.select`), reduced motion, deterministic frames, rebuilds, and the mirrored
//! tab strip in RTL.

use hey_core::{Callback, Color, Insets, Modifiers, MouseButton, MsgSink, NodeId, Point, Rect, Size, UiEvent};
use hey_draw::DrawCmd;
use hey_layout::{Direction, Style};
use hey_style::{SelectStyle, Theme};
use hey_text::Fonts;
use hey_widgets::{List, Tabs, Ui, View};

const VIEW: Size = Size::new(400.0, 300.0);

fn key(c: &str) -> UiEvent {
    UiEvent::KeyDown { code: c.into(), mods: Modifiers::default() }
}

fn theme(id: &str) -> Theme {
    Theme::builtin(id).expect("built-in theme")
}

fn new_ui(theme: Theme) -> Ui<usize> {
    let mut f = Fonts::new();
    let onest = f.add_file(concat!(env!("CARGO_MANIFEST_DIR"), "/../../design/fonts/onest/Onest[wght].ttf")).unwrap();
    Ui::new(theme, std::sync::Arc::new(f), vec![onest], MsgSink::new())
}

/// A focused five-row list with row `selected` highlighted, painted once.
fn list(theme: Theme, selected: usize) -> (Ui<usize>, NodeId) {
    let mut ui = new_ui(theme);
    let root = ui.root();
    let col = ui.add_container(root, Style::column().padding(Insets::all(10.0)));
    let items = (0..5).map(|i| format!("Row {i}")).collect();
    let id = List::add(&mut ui, col, items, 200.0, 5, Callback::new(|i| i));
    ui.paint(VIEW);
    ui.focus(id);
    // From no selection, ArrowDown picks the first row; appearing from nothing never animates.
    for _ in 0..=selected {
        ui.event(&key("ArrowDown"));
    }
    settle(&mut ui);
    (ui, id)
}

/// Paints, then ticks and paints until nothing transitions (the focus ring included).
fn settle(ui: &mut Ui<usize>) {
    ui.paint(VIEW);
    let mut frames = 0;
    while ui.transitioning() {
        ui.tick(16.0);
        ui.paint(VIEW);
        frames += 1;
        assert!(frames < 600, "never settles");
    }
}

/// Rects filled with exactly `c`.
fn filled(cmds: &[DrawCmd], c: Color) -> Vec<Rect> {
    cmds.iter()
        .filter_map(|cmd| match cmd {
            DrawCmd::Rect { rect, fill, .. } if *fill == c => Some(*rect),
            _ => None,
        })
        .collect()
}

fn frame(ui: &mut Ui<usize>, ms: f32) -> Vec<DrawCmd> {
    if ms > 0.0 {
        ui.tick(ms);
    }
    ui.paint(VIEW).cmds().to_vec()
}

/// The list's selection highlight this frame, if drawn.
fn list_mark(ui: &mut Ui<usize>, ms: f32) -> Option<Rect> {
    let c = ui.env.theme.palette.selection;
    let rects = filled(&frame(ui, ms), c);
    assert!(rects.len() <= 1, "one highlight at most: {rects:?}");
    rects.first().copied()
}

fn flash_color(ui: &Ui<usize>) -> Color {
    let f = ui.env.theme.palette.focus;
    f.with_alpha(f.a / 3)
}

#[test]
fn themes_pick_their_select_style() {
    assert_eq!(theme("industrial-dark").highlight.select, SelectStyle::Slide);
    assert_eq!(theme("night-ops").highlight.select, SelectStyle::Step);
    assert_eq!(theme("zeta-remastered").highlight.select, SelectStyle::Blink);
    for id in ["industrial-dark", "night-ops", "zeta-remastered"] {
        assert_eq!(theme(id).reduced_motion().highlight.select_ms, 0.0, "{id}");
    }
}

#[test]
fn first_paint_does_not_animate() {
    for id in ["industrial-dark", "night-ops", "zeta-remastered"] {
        let mut ui = new_ui(theme(id));
        let root = ui.root();
        Tabs::add(&mut ui, root, &["A", "B", "C"], 2, Callback::new(|i| i));
        ui.paint(VIEW);
        assert!(!ui.transitioning(), "{id}");
    }
}

#[test]
fn industrial_slides_the_list_highlight() {
    let (mut ui, _) = list(theme("industrial-dark"), 0);
    let start = list_mark(&mut ui, 0.0).expect("highlight at rest");
    ui.event(&key("End"));
    let first = list_mark(&mut ui, 0.0).expect("highlight while moving");
    assert_eq!(first, start, "the move starts where the highlight was");
    assert!(ui.transitioning());
    let mid = list_mark(&mut ui, 60.0).unwrap();
    let later = list_mark(&mut ui, 60.0).unwrap();
    assert!(start.y < mid.y && mid.y < later.y, "glides down: {start:?} {mid:?} {later:?}");
    let end = list_mark(&mut ui, 100.0).unwrap();
    assert!(!ui.transitioning(), "done after select_ms");
    assert!(end.y > later.y);
    assert_eq!(list_mark(&mut ui, 500.0), Some(end), "rests on the new row");
}

#[test]
fn night_ops_steps_and_flashes() {
    let (mut ui, _) = list(theme("night-ops"), 0);
    let start = list_mark(&mut ui, 0.0).unwrap();
    ui.event(&key("End"));
    let ms = ui.env.theme.highlight.select_ms;
    let a = list_mark(&mut ui, 0.0).unwrap();
    assert_eq!(a, start);
    assert_eq!(list_mark(&mut ui, 1.0), Some(a), "a tiny tick does not move it");
    let b = list_mark(&mut ui, ms * 0.3).unwrap();
    assert!(b.y > a.y, "jumps a step");
    let flash = flash_color(&ui);
    assert!(filled(&frame(&mut ui, 0.0), flash).is_empty(), "no flash before landing");
    let land = frame(&mut ui, ms * 0.5);
    assert_eq!(filled(&land, flash).len(), 1, "the new row flashes on landing");
    assert!(ui.transitioning());
    let rest = frame(&mut ui, ms);
    assert!(filled(&rest, flash).is_empty(), "the flash ends with the move");
    assert!(!ui.transitioning());
}

#[test]
fn zeta_blinks_once() {
    let (mut ui, _) = list(theme("zeta-remastered"), 0);
    ui.event(&key("End"));
    let ms = ui.env.theme.highlight.select_ms;
    let on = list_mark(&mut ui, 0.0).expect("lit at the start");
    assert_eq!(list_mark(&mut ui, ms * 0.5), None, "dark in the middle third");
    assert_eq!(list_mark(&mut ui, ms * 0.3), Some(on), "lit again on the same row");
    list_mark(&mut ui, ms);
    assert!(!ui.transitioning());
}

#[test]
fn reduced_motion_moves_instantly() {
    for id in ["industrial-dark", "night-ops", "zeta-remastered"] {
        let (mut ui, _) = list(theme(id).reduced_motion(), 0);
        let start = list_mark(&mut ui, 0.0).unwrap();
        ui.event(&key("End"));
        let now = list_mark(&mut ui, 0.0).unwrap();
        assert!(now.y > start.y, "{id}: jumps straight to the new row");
        assert!(!ui.transitioning(), "{id}");
    }
}

#[test]
fn settled_frames_match_a_fresh_widget() {
    for id in ["industrial-dark", "night-ops", "zeta-remastered"] {
        let (mut moved, _) = list(theme(id), 0);
        moved.event(&key("ArrowDown"));
        moved.event(&key("ArrowDown"));
        settle(&mut moved);
        let (mut fresh, _) = list(theme(id), 2);
        assert_eq!(moved.render(VIEW).data, fresh.render(VIEW).data, "{id}");
    }
}

#[test]
fn frames_depend_only_on_ticks() {
    let render = |steps: &[f32]| {
        let (mut ui, _) = list(theme("industrial-dark"), 0);
        ui.event(&key("End"));
        ui.paint(VIEW);
        for &ms in steps {
            ui.tick(ms);
        }
        ui.render(VIEW).data
    };
    assert_eq!(render(&[30.0, 20.0, 40.0]), render(&[90.0]));
}

fn tabs_view(active: usize) -> View<usize> {
    View::leaf("tabs", active, move |ui, p| Tabs::add(ui, p, &["One", "Two", "Three"], active, Callback::new(|i| i)))
}

#[test]
fn a_move_survives_a_rebuild() {
    let mut ui = new_ui(theme("industrial-dark"));
    let root = ui.root();
    ui.reconcile(root, vec![tabs_view(0)]);
    ui.paint(VIEW);
    // The app answers the change by rebuilding with the new active tab.
    ui.reconcile(root, vec![tabs_view(2)]);
    ui.paint(VIEW);
    assert!(ui.transitioning(), "the new widget keeps animating from the old tab");
    ui.tick(40.0);
    ui.reconcile(root, vec![tabs_view(2)]);
    ui.paint(VIEW);
    assert!(ui.transitioning(), "a rebuild mid-move does not restart or drop it");
    settle(&mut ui);
    assert!(!ui.transitioning());
}

/// Tab strip rects filled with the panel colour (the highlighted tab).
fn tab_marks(ui: &mut Ui<usize>, tabs: NodeId, ms: f32) -> Vec<Rect> {
    let strip = ui.tree.rect(tabs);
    let c = ui.env.theme.palette.panel;
    filled(&frame(ui, ms), c).into_iter().filter(|r| r.y == strip.y && r.h == strip.h).collect()
}

fn tabs(theme: Theme, dir: Direction) -> (Ui<usize>, NodeId) {
    let mut ui = new_ui(theme);
    ui.set_direction(dir);
    let root = ui.root();
    let id = Tabs::add(&mut ui, root, &["One", "Two", "Three"], 0, Callback::new(|i| i));
    ui.paint(VIEW);
    ui.focus(id);
    settle(&mut ui);
    (ui, id)
}

#[test]
fn tabs_slide_between_tabs() {
    let (mut ui, id) = tabs(theme("industrial-dark"), Direction::Ltr);
    let start = tab_marks(&mut ui, id, 0.0);
    assert_eq!(start.len(), 1);
    ui.event(&key("End"));
    tab_marks(&mut ui, id, 0.0);
    let mid = tab_marks(&mut ui, id, 80.0);
    assert_eq!(mid.len(), 1, "only the moving highlight is lit: {mid:?}");
    assert!(mid[0].x > start[0].x);
    settle(&mut ui);
    let end = tab_marks(&mut ui, id, 0.0);
    assert!(end[0].x > mid[0].x);
}

#[test]
fn tabs_mirror_in_rtl() {
    let (mut ui, id) = tabs(theme("industrial-dark").reduced_motion(), Direction::Rtl);
    let strip = ui.tree.rect(id);
    let first = tab_marks(&mut ui, id, 0.0)[0];
    assert!(first.right() > strip.right() - 1.0 || first.x > strip.x + strip.w / 2.0, "the first tab sits on the right: {first:?}");

    // ArrowLeft moves forward in RTL.
    ui.event(&key("ArrowLeft"));
    let second = tab_marks(&mut ui, id, 0.0)[0];
    assert!(second.x < first.x, "{second:?} left of {first:?}");
    ui.event(&key("ArrowRight"));
    assert_eq!(tab_marks(&mut ui, id, 0.0)[0], first);

    // A click on the left of the strip hits the last tab.
    let end = {
        ui.event(&key("End"));
        tab_marks(&mut ui, id, 0.0)[0]
    };
    ui.event(&key("Home"));
    ui.paint(VIEW);
    let p = Point::new(end.x + 5.0, end.y + end.h / 2.0);
    ui.event(&UiEvent::PointerMove { pos: p });
    ui.event(&UiEvent::PointerDown { pos: p, button: MouseButton::Left });
    ui.event(&UiEvent::PointerUp { pos: p, button: MouseButton::Left });
    assert_eq!(tab_marks(&mut ui, id, 0.0)[0], end);
}
