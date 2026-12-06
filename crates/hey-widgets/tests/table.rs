// Copyright (c) Vitaly Golik (mjojo)

use hey_core::{Callback, CursorIcon, Modifiers, MouseButton, MsgSink, Point, Rect, Size, UiEvent};
use hey_layout::Direction;
use hey_style::Theme;
use hey_text::Fonts;
use hey_widgets::{Column, Role, SortOrder, Table, TableEvent, TableRow, Ui, View};

const VISIBLE: usize = 5;

fn ui() -> (Ui<TableEvent>, MsgSink<TableEvent>) {
    let mut f = Fonts::new();
    let onest = f.add_file(concat!(env!("CARGO_MANIFEST_DIR"), "/../../design/fonts/onest/Onest[wght].ttf")).unwrap();
    let sink = MsgSink::new();
    (Ui::new(Theme::dark(), std::sync::Arc::new(f), vec![onest], sink.clone()), sink)
}

fn names(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("{}file{i}", (b'a' + (i % 26) as u8) as char)).collect()
}

fn view(names: &[String], sort: Option<(usize, SortOrder)>) -> Vec<View<TableEvent>> {
    let rows = names.iter().map(|n| TableRow::new(n, [n.clone(), format!("{} KB", n.len())])).collect();
    let mut t =
        Table::new(vec![Column::new("Name", 120.0), Column::new("Size", 80.0).numeric()], rows).label("Files").rows_visible(VISIBLE);
    if let Some((c, o)) = sort {
        t = t.sort(c, o);
    }
    vec![t.view("table", Callback::new(|e| e))]
}

struct Fixture {
    ui: Ui<TableEvent>,
    sink: MsgSink<TableEvent>,
    names: Vec<String>,
    rect: Rect,
    rh: f32,
}

impl Fixture {
    fn new(n: usize) -> Self {
        let (mut ui, sink) = ui();
        let names = names(n);
        let root = ui.root();
        ui.reconcile(root, view(&names, None));
        ui.paint(Size::new(400.0, 300.0));
        let node = ui.node_by_key(&"table".into()).unwrap();
        let rect = ui.tree.rect(node);
        let rh = (rect.h - 2.0) / (VISIBLE + 1) as f32;
        Fixture { ui, sink, names, rect, rh }
    }

    fn rebuild(&mut self, sort: Option<(usize, SortOrder)>) {
        let root = self.ui.root();
        self.ui.reconcile(root, view(&self.names, sort));
        self.ui.paint(Size::new(400.0, 300.0));
    }

    /// Point in the middle of the first cell of visible row `i` (`None`: the header).
    fn at(&self, row: Option<usize>, x: f32) -> Point {
        let y = self.rect.y + 1.0 + self.rh * row.map_or(0.5, |r| r as f32 + 1.5);
        Point::new(self.rect.x + x, y)
    }

    fn click(&mut self, p: Point) -> Vec<TableEvent> {
        self.ui.event(&UiEvent::PointerDown { pos: p, button: MouseButton::Left });
        self.ui.event(&UiEvent::PointerUp { pos: p, button: MouseButton::Left });
        self.ui.paint(Size::new(400.0, 300.0));
        self.sink.drain()
    }

    fn key(&mut self, code: &str, mods: Modifiers) -> Vec<TableEvent> {
        self.ui.event(&UiEvent::KeyDown { code: code.into(), mods });
        self.ui.paint(Size::new(400.0, 300.0));
        self.sink.drain()
    }

    fn hold(&mut self, code: &str, down: bool) {
        let mods = Modifiers { ctrl: code == "Control" && down, shift: code == "Shift" && down, ..Modifiers::default() };
        let ev = if down { UiEvent::KeyDown { code: code.into(), mods } } else { UiEvent::KeyUp { code: code.into(), mods } };
        self.ui.event(&ev);
    }

    fn a11y(&self) -> (String, String) {
        let n = self.ui.a11y_tree().nodes.into_iter().find(|n| n.a11y.role == Role::Table).unwrap();
        (n.a11y.label, n.a11y.value.unwrap_or_default())
    }
}

fn none() -> Modifiers {
    Modifiers::default()
}

fn shift() -> Modifiers {
    Modifiers { shift: true, ..Modifiers::default() }
}

fn ctrl() -> Modifiers {
    Modifiers { ctrl: true, ..Modifiers::default() }
}

fn sel(v: &[usize]) -> TableEvent {
    TableEvent::Selection(v.to_vec())
}

#[test]
fn mouse_selects_toggles_and_extends() {
    let mut f = Fixture::new(10);
    assert_eq!(f.click(f.at(Some(1), 20.0)), [sel(&[1])]);
    f.hold("Control", true);
    assert_eq!(f.click(f.at(Some(3), 20.0)), [sel(&[1, 3])]);
    assert_eq!(f.click(f.at(Some(1), 20.0)), [sel(&[3])], "Ctrl+click toggles");
    f.hold("Control", false);
    f.hold("Shift", true);
    // The Ctrl+click on row 1 moved the anchor there.
    assert_eq!(f.click(f.at(Some(0), 20.0)), [sel(&[0, 1])], "Shift+click extends from the anchor");
    assert_eq!(f.click(f.at(Some(4), 20.0)), [sel(&[1, 2, 3, 4])]);
    f.hold("Shift", false);
    // A double click activates.
    let p = f.at(Some(2), 20.0);
    f.click(p);
    let got = f.click(p);
    assert!(got.contains(&TableEvent::Activate(2)), "{got:?}");
    assert_eq!(f.a11y().0, "Files");
}

#[test]
fn keyboard_moves_extends_and_activates() {
    let mut f = Fixture::new(20);
    let node = f.ui.node_by_key(&"table".into()).unwrap();
    f.ui.focus(node);
    assert_eq!(f.key("ArrowDown", none()), [sel(&[0])]);
    assert_eq!(f.key("ArrowDown", none()), [sel(&[1])]);
    assert_eq!(f.key("ArrowDown", shift()), [sel(&[1, 2])]);
    assert_eq!(f.key("ArrowDown", ctrl()), [], "Ctrl moves the cursor only");
    assert_eq!(f.key(" ", ctrl()), [sel(&[1, 2, 3])], "Ctrl+Space toggles the cursor row");
    assert_eq!(f.key("End", none()), [sel(&[19])]);
    let (_, value) = f.a11y();
    assert!(value.contains("row 20 of 20") && value.contains("1 selected"), "{value}");
    assert_eq!(f.key("Home", none()), [sel(&[0])]);
    assert_eq!(f.key("PageDown", none()).len(), 1);
    assert_eq!(f.key("Enter", none()).len(), 1);
    assert_eq!(f.key("a", ctrl()), [sel(&(0..20).collect::<Vec<_>>())]);
    // Typing jumps to the next row starting with the letter.
    f.ui.event(&UiEvent::Text("c".into()));
    assert_eq!(f.sink.drain(), [sel(&[2])]);
}

#[test]
fn header_click_and_ctrl_enter_ask_to_sort() {
    let mut f = Fixture::new(4);
    assert_eq!(f.click(f.at(None, 20.0)), [TableEvent::Sort(0, SortOrder::Ascending)]);
    f.rebuild(Some((0, SortOrder::Ascending)));
    assert_eq!(f.click(f.at(None, 20.0)), [TableEvent::Sort(0, SortOrder::Descending)], "again: reversed");
    assert_eq!(f.click(f.at(None, 150.0)), [TableEvent::Sort(1, SortOrder::Ascending)]);
    // The keyboard: Right picks the next column, Ctrl+Enter sorts by it.
    f.key("ArrowLeft", none());
    assert_eq!(f.key("Enter", ctrl()), [TableEvent::Sort(0, SortOrder::Descending)]);
}

#[test]
fn columns_resize_by_drag_and_keys_and_survive_rebuilds() {
    let mut f = Fixture::new(4);
    let edge = f.at(None, 1.0 + 120.0);
    f.ui.event(&UiEvent::PointerMove { pos: edge });
    assert_eq!(f.ui.cursor(), CursorIcon::ResizeH);
    f.ui.event(&UiEvent::PointerDown { pos: edge, button: MouseButton::Left });
    f.ui.event(&UiEvent::PointerMove { pos: Point::new(edge.x + 40.0, edge.y) });
    f.ui.event(&UiEvent::PointerUp { pos: Point::new(edge.x + 40.0, edge.y), button: MouseButton::Left });
    assert_eq!(f.sink.drain().last(), Some(&TableEvent::ColumnWidth(0, 160.0)));
    f.rebuild(Some((1, SortOrder::Ascending)));
    // The second column now starts at 160: clicking at 150 hits the first one.
    assert_eq!(f.click(f.at(None, 150.0)), [TableEvent::Sort(0, SortOrder::Ascending)], "the dragged width survives the rebuild");
    assert_eq!(f.key("ArrowLeft", ctrl()), [TableEvent::ColumnWidth(0, 144.0)]);
    // Never narrower than the minimum.
    for _ in 0..20 {
        f.key("ArrowLeft", ctrl());
    }
    assert_eq!(f.key("ArrowRight", ctrl()), [TableEvent::ColumnWidth(0, 48.0)]);
}

#[test]
fn selection_follows_keys_after_a_reorder() {
    let mut f = Fixture::new(5);
    f.click(f.at(Some(1), 20.0));
    f.names.reverse();
    f.rebuild(None);
    assert_eq!(f.sink.drain(), [sel(&[3])], "the selected row moved: the new index is reported");
    let (_, value) = f.a11y();
    assert!(value.starts_with("Name: bfile1"), "{value}");
    f.names.remove(3);
    f.rebuild(None);
    assert_eq!(f.sink.drain(), [sel(&[])], "the selected row is gone");
}

#[test]
fn right_to_left_mirrors_columns_and_arrows() {
    let mut f = Fixture::new(4);
    f.ui.set_direction(Direction::Rtl);
    f.ui.paint(Size::new(400.0, 300.0));
    let r = f.rect;
    // The first column is now on the right edge.
    let first = Point::new(r.x + r.w - 20.0, f.at(None, 0.0).y);
    assert_eq!(f.click(first), [TableEvent::Sort(0, SortOrder::Ascending)]);
    f.key("ArrowLeft", none());
    assert_eq!(f.key("Enter", ctrl()), [TableEvent::Sort(1, SortOrder::Ascending)], "Left goes to the next column in RTL");
}

#[test]
fn lazy_table_reads_only_the_visible_rows() {
    use std::cell::Cell;
    use std::rc::Rc;
    const N: usize = 1_000_000;
    let calls = Rc::new(Cell::new(0usize));
    let build = |revision: u64| {
        let calls = calls.clone();
        let t = Table::lazy(vec![Column::new("Name", 120.0)], N, revision, move |i| {
            calls.set(calls.get() + 1);
            TableRow::new(i, [format!("row{i}")])
        })
        .rows_visible(VISIBLE);
        vec![t.view("table", Callback::new(|e| e))]
    };
    let (mut ui, _sink) = ui();
    let root = ui.root();
    ui.reconcile(root, build(1));
    ui.paint(Size::new(400.0, 300.0));
    let first = calls.get();
    assert!(first > 0 && first <= 2 * (VISIBLE + 2), "painted {first} rows of {N}");

    // Same count and revision: the view is not rebuilt and the rows are not read again for hashing.
    let before = calls.get();
    ui.reconcile(root, build(1));
    assert_eq!(calls.get(), before);
}
