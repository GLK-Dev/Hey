// Copyright (c) Vitaly Golik (mjojo)

use hey_core::{Callback, Modifiers, MouseButton, MsgSink, Point, Rect, Size, UiEvent};
use hey_layout::Direction;
use hey_style::Theme;
use hey_text::Fonts;
use hey_widgets::{Role, TreeEvent, TreeItem, TreeView, Ui, View};

const ROWS: usize = 8;

/// `/a` (open, with `/a/x` and lazy `/a/y`), `/b` (lazy), `/c`. `loaded` fills `/a/y` and `/b`.
fn items(loaded: &[&str]) -> Vec<TreeItem> {
    let lazy = |id: &str, label: &str, kids: Vec<TreeItem>| {
        let it = TreeItem::new(id, label);
        if loaded.contains(&id) {
            it.children(kids)
        } else {
            it.lazy()
        }
    };
    vec![
        TreeItem::new("/a", "alpha")
            .open()
            .children(vec![TreeItem::new("/a/x", "x-ray"), lazy("/a/y", "yankee", vec![TreeItem::new("/a/y/1", "one")])]),
        lazy("/b", "bravo", vec![TreeItem::new("/b/1", "b-one"), TreeItem::new("/b/2", "b-two")]),
        TreeItem::new("/c", "charlie"),
    ]
}

fn view(loaded: &[&str]) -> Vec<View<TreeEvent>> {
    vec![TreeView::new(items(loaded)).label("Folders").rows_visible(ROWS).view("tree", Callback::new(|e| e))]
}

struct Fixture {
    ui: Ui<TreeEvent>,
    sink: MsgSink<TreeEvent>,
    rect: Rect,
    rh: f32,
}

impl Fixture {
    fn new(dir: Direction) -> Self {
        let mut f = Fonts::new();
        let onest = f.add_file(concat!(env!("CARGO_MANIFEST_DIR"), "/../../design/fonts/onest/Onest[wght].ttf")).unwrap();
        let sink = MsgSink::new();
        let mut ui = Ui::new(Theme::dark(), std::sync::Arc::new(f), vec![onest], sink.clone());
        ui.set_direction(dir);
        let root = ui.root();
        ui.reconcile(root, view(&[]));
        ui.paint(Size::new(400.0, 400.0));
        let node = ui.node_by_key(&"tree".into()).unwrap();
        let rect = ui.tree.rect(node);
        ui.focus(node);
        Fixture { ui, sink, rect, rh: (rect.h - 2.0) / ROWS as f32 }
    }

    fn rebuild(&mut self, loaded: &[&str]) {
        let root = self.ui.root();
        self.ui.reconcile(root, view(loaded));
        self.ui.paint(Size::new(400.0, 400.0));
    }

    fn key(&mut self, code: &str) -> Vec<TreeEvent> {
        self.ui.event(&UiEvent::KeyDown { code: code.into(), mods: Modifiers::default() });
        self.ui.paint(Size::new(400.0, 400.0));
        self.sink.drain()
    }

    /// Point `x` px from the start edge of visible row `row`.
    fn at(&self, row: usize, x: f32) -> Point {
        let y = self.rect.y + 1.0 + self.rh * (row as f32 + 0.5);
        let x = if self.ui.env.rtl() { self.rect.x + self.rect.w - 1.0 - x } else { self.rect.x + 1.0 + x };
        Point::new(x, y)
    }

    fn click(&mut self, p: Point) -> Vec<TreeEvent> {
        self.ui.event(&UiEvent::PointerDown { pos: p, button: MouseButton::Left });
        self.ui.event(&UiEvent::PointerUp { pos: p, button: MouseButton::Left });
        self.ui.paint(Size::new(400.0, 400.0));
        self.sink.drain()
    }

    fn value(&self) -> String {
        let n = self.ui.a11y_tree().nodes.into_iter().find(|n| n.a11y.role == Role::Tree).unwrap();
        assert_eq!(n.a11y.label, "Folders");
        n.a11y.value.unwrap_or_default()
    }
}

fn sel(id: &str) -> TreeEvent {
    TreeEvent::Select(id.into())
}

#[test]
fn keyboard_walks_expands_and_collapses() {
    let mut f = Fixture::new(Direction::Ltr);
    // Rows: alpha, x-ray, yankee, bravo, charlie.
    assert_eq!(f.key("ArrowDown"), [sel("/a")]);
    assert_eq!(f.value(), "alpha, expanded; level 1; 1 of 3");
    assert_eq!(f.key("ArrowRight"), [sel("/a/x")], "open: Right goes to the first child");
    assert_eq!(f.key("ArrowLeft"), [sel("/a")], "a leaf: Left goes to the parent");
    assert_eq!(f.key("ArrowLeft"), [TreeEvent::Collapse("/a".into())]);
    assert_eq!(f.key("ArrowDown"), [sel("/b")], "the children are hidden");
    assert_eq!(f.key("ArrowRight"), [TreeEvent::Expand("/b".into())], "lazy: the app is asked to load");
    assert_eq!(f.key("ArrowRight"), [], "nothing to enter until the children arrive");
    f.rebuild(&["/b"]);
    assert_eq!(f.key("ArrowRight"), [sel("/b/1")]);
    assert_eq!(f.value(), "b-one; level 2; 1 of 2");
    assert_eq!(f.key("End"), [sel("/c")]);
    assert_eq!(f.key("Enter"), [TreeEvent::Activate("/c".into())]);
    f.ui.event(&UiEvent::Text("b".into()));
    assert_eq!(f.sink.drain(), [sel("/b")], "typing jumps to the next item starting with the letter");
}

#[test]
fn collapsing_an_ancestor_moves_the_selection_to_it() {
    let mut f = Fixture::new(Direction::Ltr);
    f.key("ArrowDown");
    f.key("ArrowDown");
    assert_eq!(f.key("ArrowDown"), [sel("/a/y")]);
    // Click the arrow of alpha.
    assert_eq!(f.click(f.at(0, 10.0)), [TreeEvent::Collapse("/a".into()), sel("/a")]);
}

#[test]
fn mouse_selects_toggles_and_activates() {
    let mut f = Fixture::new(Direction::Ltr);
    assert_eq!(f.click(f.at(3, 60.0)), [sel("/b")]);
    let got = f.click(f.at(3, 60.0));
    assert_eq!(got, [TreeEvent::Activate("/b".into()), TreeEvent::Expand("/b".into())], "a double click activates and expands");
    // The arrow of yankee (depth 1) is one indent further.
    let ind = 16.0;
    assert_eq!(f.click(f.at(2, ind + 10.0)), [TreeEvent::Expand("/a/y".into())]);
}

#[test]
fn expansion_and_selection_survive_rebuilds() {
    let mut f = Fixture::new(Direction::Ltr);
    f.key("ArrowDown");
    f.key("ArrowLeft"); // collapse alpha
    f.key("ArrowDown");
    f.key("ArrowRight"); // expand bravo (lazy)
    f.sink.drain();
    f.rebuild(&["/b"]);
    // alpha stays collapsed although it is `open()`, bravo shows its children, the selection stays.
    assert_eq!(f.value(), "bravo, expanded; level 1; 2 of 3");
    assert_eq!(f.key("ArrowDown"), [sel("/b/1")]);
    assert_eq!(f.key("Home"), [sel("/a")]);
    assert_eq!(f.key("ArrowDown"), [sel("/b")], "alpha is still collapsed");
}

#[test]
fn right_to_left_swaps_the_arrow_keys_and_mirrors_rows() {
    let mut f = Fixture::new(Direction::Rtl);
    f.key("ArrowDown");
    assert_eq!(f.key("ArrowLeft"), [sel("/a/x")], "Left goes into the branch in RTL");
    assert_eq!(f.key("ArrowRight"), [sel("/a")]);
    assert_eq!(f.key("ArrowRight"), [TreeEvent::Collapse("/a".into())]);
    // The arrow sits at the right edge.
    assert_eq!(f.click(f.at(0, 10.0)), [TreeEvent::Expand("/a".into())]);
}

#[test]
fn the_app_moves_the_selection_by_changing_selected() {
    let mut f = Fixture::new(Direction::Ltr);
    let build = |ui: &mut Ui<TreeEvent>, selected: &str| {
        let tree = TreeView::new(items(&["/b"])).label("Folders").rows_visible(ROWS).selected(selected);
        let root = ui.root();
        ui.reconcile(root, vec![tree.view("tree", Callback::new(|e| e))]);
        ui.paint(Size::new(400.0, 400.0));
    };
    // A new `selected` wins and expands the collapsed `/b` so that it shows.
    build(&mut f.ui, "/b/2");
    assert!(f.value().starts_with("b-two; level 2"), "{}", f.value());
    // The same `selected` again keeps what the user picked since.
    f.key("Home");
    build(&mut f.ui, "/b/2");
    assert!(f.value().starts_with("alpha"), "{}", f.value());
    build(&mut f.ui, "/c");
    assert!(f.value().starts_with("charlie"), "{}", f.value());
    // Alt+arrows are left to menus and app shortcuts.
    let alt = Modifiers { alt: true, ..Default::default() };
    assert!(!f.ui.event(&UiEvent::KeyDown { code: "ArrowUp".into(), mods: alt }));
    assert!(f.value().starts_with("charlie"));
}

#[test]
fn cached_tree_builds_its_items_only_when_the_revision_changes() {
    use std::cell::Cell;
    use std::rc::Rc;
    let mut f = Fonts::new();
    let onest = f.add_file(concat!(env!("CARGO_MANIFEST_DIR"), "/../../design/fonts/onest/Onest[wght].ttf")).unwrap();
    let sink = MsgSink::new();
    let mut ui: Ui<TreeEvent> = Ui::new(Theme::dark(), std::sync::Arc::new(f), vec![onest], sink);
    let root = ui.root();
    let built = Rc::new(Cell::new(0usize));
    let view = |revision: u64| {
        let built = built.clone();
        let t = TreeView::cached(revision, move || {
            built.set(built.get() + 1);
            vec![TreeItem::new("/", "root")
                .open()
                .children((0..100_000).map(|i| TreeItem::new(format!("/{i}"), format!("item {i}"))).collect())]
        });
        vec![t.rows_visible(ROWS).view("tree", Callback::new(|e| e))]
    };
    ui.reconcile(root, view(1));
    ui.paint(Size::new(400.0, 300.0));
    assert_eq!(built.get(), 1);
    ui.reconcile(root, view(1));
    ui.reconcile(root, view(1));
    assert_eq!(built.get(), 1, "the same revision builds and hashes nothing");
    ui.reconcile(root, view(2));
    assert_eq!(built.get(), 2, "a new revision rebuilds the tree");
}
