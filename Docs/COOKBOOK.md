# Hey cookbook

Short recipes. Imports are the ones from [Getting started](GETTING_STARTED.md).

## Run background work

`Command::perform` runs the closure on a worker thread and maps its result to a `Msg`.

```rust
fn update(m: &mut Model, msg: Msg) -> Command<Msg> {
    match msg {
        Msg::Load => Command::perform(|| std::fs::read_to_string("data.txt"), |r| Msg::Loaded(r.map_err(|e| e.to_string()))),
        Msg::Loaded(r) => {
            m.data = r;
            Command::none()
        }
    }
}
```

`TaskState::from_result` and `is_loading` help to model "loading / ready / failed" in the model.

## Run something at startup

```rust
App::new(model).update(update).view(view).init(Command::msg(Msg::Load)).run()
```

## Combine commands

`Command::batch([Command::msg(Msg::A), Command::perform(work, Msg::B)])`.

## Native dialogs and clipboard

`hey_shell::{open_file, open_files, save_file, pick_folder, confirm, message}` wrap `rfd`. The system clipboard is installed by the shell; text widgets use it for Ctrl/Cmd+C/X/V.

## Switch theme

`App::auto_theme(true)` follows the OS (light/dark, high contrast, reduced motion). To switch manually, call `Ui::set_theme`.

## Scrolling and DPI

Layout and widget events use logical pixels; `Ui::paint` returns physical ones (`Ui::set_scale`, set by the shell from the window). Raw input given to `Ui::event` is physical: pointer positions and `UiEvent::Wheel` deltas are divided by the scale. In your own input code, send a wheel line step as `40.0 * scale`, which is what the shell does. Scroll offsets (`LayoutTree::scroll`) stay logical.

## Overlays: menus, dropdowns, modals, tooltips

Widgets open overlays through `Ui::overlays()`. The stack handles outside-click dismissal and Escape; `Ui::trap_focus` keeps focus inside a modal. See `Dropdown`, `Menu`, `Modal` and `Tooltip` in `hey-widgets`.

## Menu bar, context menus and shortcuts

A `MenuItem` is a label (`&` marks the Alt mnemonic), a message, an optional shortcut, and an enabled or checked state. The same items can go into the menu bar, a context menu and the command palette. The menu bar also fires the shortcuts while the window has focus.

```rust
let file = vec![
    MenuItem::new("&Open", Msg::Open).shortcut("Ctrl+O").enabled(m.selection.is_some()),
    MenuItem::separator(),
    MenuItem::new("&Refresh", Msg::Refresh).shortcut("F5"),
];
let view_menu = vec![MenuItem::new("Show &hidden files", Msg::ToggleHidden).shortcut("Ctrl+H").checked(m.show_hidden)];
let bar = MenuBar::new().menu("&File", file.clone()).menu("&View", view_menu).label("Main menu").view("menubar");
// Right click or Shift+F10 inside `children` opens `file` at the pointer.
let area = ContextMenu::view("files-menu", Style::column().grow(1.0), file, vec![table]);
```

A focused widget sees keys before shortcuts do. Pick shortcuts that the focused widgets leave alone: Ctrl+Enter in a `Table`, for example, sorts by the current column. Lists, trees, tables and splitters ignore every Alt combination, so Alt+Up and the like are free for the app.

## Command palette

`CommandPalette::new(items).view("palette")` opens on Ctrl+Shift+P (also F1; change it with `.shortcut`). It fuzzy-matches the labels as the user types (`fuzzy_score` is public) and shows each item's shortcut. Disabled items are left out. Add the palette as the last child of the window so its overlay can cover the whole window.

## Splitter

```rust
Splitter::new(Axis::Row, m.split).label("Folders and files").limits(0.15, 0.85)
    .view("split", vec![tree], vec![files], Callback::new(Msg::Split))
```

The callback gets the new ratio. Keep it in the model, because the view sets the ratio again on every rebuild. The handle works with the keyboard (arrows, Home, End) and mirrors itself in right-to-left layouts.

## Table

```rust
let columns = vec![Column::new("Name", 200.0).min_width(80.0), Column::new("Size", 90.0).numeric()];
let rows = files.iter().map(|f| TableRow::new(&f.name, vec![f.name.clone(), f.size_text()])).collect();
Table::new(columns, rows).label("Files").sort(m.sort_col, m.sort_order).style(Style::leaf().grow(1.0))
    .view("files", Callback::new(Msg::Table))
```

The table virtualises its rows. It sends `TableEvent::Sort`, `Selection`, `Activate` (Enter or double click) and `ColumnWidth`. The app sorts the rows itself. A row key (the first argument of `TableRow::new`) keeps the selection on the same rows across sorting and rebuilds.

## TreeView

```rust
fn item(dir: &Dir) -> TreeItem {
    let it = TreeItem::new(dir.path_str(), &dir.name);
    match &dir.children {
        Some(kids) => it.children(kids.iter().map(item).collect()),
        None => it.lazy(), // TreeEvent::Expand(id) asks the app to load it
    }
}
TreeView::new(vec![item(&m.root).open()]).label("Folders").selected(m.current.clone())
    .view("tree", Callback::new(Msg::Tree))
```

Ids must be unique and stable, and the user's expand state survives rebuilds. `selected` moves the selection when its value changes and expands the item's ancestors. This lets the tree follow navigation that happens somewhere else in the app.

## Numbers and dates

```rust
NumberInput::new(m.size).range(0.0, 1e9).step(10.0).decimals(0).label("Smallest file, KB")
    .view("min", Callback::new(Msg::MinSize))
DatePicker::new(m.since).range(first, last).label("Changed since").view("since", Callback::new(Msg::Since))
```

`NumberInput` formats and parses in the UI locale (`Ui::set_locale`, `hey_i18n::parse_number`). It applies the value on Enter or when focus leaves, clamps and rounds it, and puts the last good text back if the input is invalid. Arrow keys step by one step, and Shift+arrows or PageUp/PageDown by ten. `DatePicker` opens its calendar on click, F4 or Alt+Down. The week starts on the locale's first day (`hey_i18n::first_weekday`), and `Date` handles the calendar arithmetic.

## Accessibility

`Ui::a11y_tree()` builds an AccessKit tree from widget roles and labels, and `hey-shell` exposes it to the OS. Custom widgets provide a role by implementing `Widget::a11y`.

Make accessibility a test, not a hope. `Harness::audit()` returns the problems of the current screen: controls without a name, targets under 24 px, controls the keyboard cannot reach, Tab order that disagrees with reading order, and focusable controls that no key sequence reaches. Fail the build when it is not empty (`examples/explorer/tests/explorer.rs` runs it at 100, 150 and 200 % text scale in both directions):

```rust
let issues = h.audit();
assert!(issues.is_empty(), "{issues:#?}");
```

A group of related controls such as radio buttons is one Tab stop and the arrow keys move inside it. A custom widget joins a group by returning `Some(Roving { group, current })` from `Widget::roving`.

## Localisation

`hey-i18n` loads Fluent bundles and formats numbers and dates per locale. Text layout handles bidirectional (RTL) runs.

## Test a scenario

```rust
use hey_test::Harness;

#[test]
fn click_type_undo() {
    let mut h = Harness::<String>::new(320.0, 80.0);
    let root = h.ui.root();
    let input = TextInput::add(&mut h.ui, root, "", 240.0, Callback::new(|s| s));
    h.frame();
    h.click(input);
    h.type_text("Hello");
    assert_eq!(h.messages().last().unwrap(), "Hello");
    h.undo();
    h.screenshot(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden"), "after_undo");
}
```

The first run writes the golden PNG; later runs compare pixel by pixel. Set `HEY_UPDATE_GOLDEN=1` to refresh references. `Harness::command("z", shift)` uses Cmd on macOS and Ctrl elsewhere.

## Test update logic without a window

`App::build()` returns a `Runtime` with `pump()`, `frame(size)` and `model()`, so the whole MVU loop can run headlessly.

## Benchmarks

```text
cargo bench -p hey-layout --bench layout
cargo bench -p hey-widgets --bench frame
```
