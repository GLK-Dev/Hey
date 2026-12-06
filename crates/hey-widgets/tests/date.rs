// Copyright (c) Vitaly Golik (mjojo)

use hey_core::{Callback, Modifiers, MouseButton, MsgSink, Point, Rect, Size, UiEvent};
use hey_layout::{Direction, Style};
use hey_style::Theme;
use hey_text::Fonts;
use hey_widgets::{Date, DatePicker, Role, Ui, View};

const VIEWPORT: Size = Size::new(500.0, 500.0);

fn date(y: i32, m: u32, d: u32) -> Date {
    Date::new(y, m, d).unwrap()
}

fn view(picker: DatePicker) -> Vec<View<String>> {
    let p = picker.label("Due").view("due", Callback::new(|d: Date| format!("due {d}")));
    vec![View::container("page", Style::column(), vec![p])]
}

fn setup(locale: &str, dir: Direction, picker: DatePicker) -> (Ui<String>, MsgSink<String>) {
    let mut f = Fonts::new();
    let onest = f.add_file(concat!(env!("CARGO_MANIFEST_DIR"), "/../../design/fonts/onest/Onest[wght].ttf")).unwrap();
    let sink = MsgSink::new();
    let mut ui = Ui::new(Theme::dark(), std::sync::Arc::new(f), vec![onest], sink.clone());
    ui.set_locale(locale);
    ui.set_direction(dir);
    let root = ui.root();
    ui.reconcile(root, view(picker));
    ui.paint(VIEWPORT);
    let due = ui.node_by_key(&"due".into()).unwrap();
    ui.focus(due);
    (ui, sink)
}

fn key(ui: &mut Ui<String>, code: &str, mods: Modifiers) {
    ui.event(&UiEvent::KeyDown { code: code.into(), mods });
    ui.paint(VIEWPORT);
}

fn none() -> Modifiers {
    Modifiers::default()
}

fn field(ui: &Ui<String>) -> String {
    let n = ui.a11y_tree().nodes.into_iter().find(|n| n.a11y.role == Role::DateInput).unwrap();
    n.a11y.value.unwrap_or_default()
}

/// The calendar's month, its keyboard day and its rectangle.
fn calendar(ui: &Ui<String>) -> Option<(String, String, Rect)> {
    let n = ui.a11y_tree().nodes.into_iter().find(|n| n.a11y.role == Role::Dialog)?;
    Some((n.a11y.label, n.a11y.value.unwrap_or_default(), n.rect))
}

fn click(ui: &mut Ui<String>, p: Point) {
    ui.event(&UiEvent::PointerMove { pos: p });
    ui.event(&UiEvent::PointerDown { pos: p, button: MouseButton::Left });
    ui.event(&UiEvent::PointerUp { pos: p, button: MouseButton::Left });
    ui.paint(VIEWPORT);
}

/// Centre of grid cell `(row, col)` counted from the left edge, or of the header for row `None`.
fn cell(r: Rect, row: Option<usize>, col: usize) -> Point {
    let (pad, rh, cw) = (9.0, (r.h - 18.0) / 8.0, (r.w - 18.0) / 7.0);
    let y = match row {
        None => r.y + pad + rh / 2.0,
        Some(row) => r.y + pad + (row as f32 + 2.5) * rh,
    };
    Point::new(r.x + pad + (col as f32 + 0.5) * cw, y)
}

#[test]
fn dates_count_days_weeks_and_months() {
    assert!(Date::new(2023, 2, 29).is_none());
    assert!(Date::new(2024, 2, 29).is_some());
    assert!(Date::new(0, 1, 1).is_none() && Date::new(2024, 13, 1).is_none());
    assert_eq!(date(1970, 1, 1).days_since_epoch(), 0);
    assert_eq!(date(2026, 12, 3).weekday(), 3, "a Thursday");
    assert_eq!(date(2000, 3, 1).add_days(-1), date(2000, 2, 29));
    assert_eq!(date(1900, 3, 1).add_days(-1), date(1900, 2, 28));
    let mut d = date(1, 1, 1);
    let mut n = d.days_since_epoch();
    while d.year() < 9999 {
        assert_eq!(Date::from_days_since_epoch(n), d);
        d = d.add_days(37);
        n += 37;
    }
    assert_eq!(date(2024, 1, 31).add_months(1), date(2024, 2, 29));
    assert_eq!(date(2024, 3, 15).add_months(-15), date(2022, 12, 15));
    assert_eq!(date(9999, 12, 1).add_days(1000), date(9999, 12, 31), "kept within the years 1 to 9999");
    assert_eq!(date(2, 1, 1).add_months(-100), date(1, 1, 1));
    assert!(date(2024, 1, 2) > date(2023, 12, 31));
}

#[test]
fn keyboard_changes_days_and_walks_the_calendar() {
    let (mut ui, sink) = setup("en-US", Direction::Ltr, DatePicker::new(date(2026, 12, 3)));
    assert_eq!(field(&ui), "12/03/2026");
    key(&mut ui, "ArrowUp", none());
    assert_eq!(sink.drain(), ["due 2026-12-04"]);
    assert_eq!(field(&ui), "12/04/2026");
    key(&mut ui, "Enter", none());
    assert_eq!(ui.overlay_count(), 1);
    assert_eq!(calendar(&ui).unwrap().0, "December 2026");
    key(&mut ui, "ArrowRight", none());
    key(&mut ui, "ArrowDown", none());
    assert_eq!(calendar(&ui).unwrap().1, "12/12/2026");
    key(&mut ui, "PageDown", none());
    assert_eq!(calendar(&ui).unwrap().0, "January 2027");
    key(&mut ui, "PageUp", Modifiers { shift: true, ..Modifiers::default() });
    key(&mut ui, "End", none());
    assert_eq!(calendar(&ui).unwrap().1, "01/31/2026");
    assert!(sink.drain().is_empty(), "walking does not choose");
    key(&mut ui, "Enter", none());
    assert_eq!(sink.drain(), ["due 2026-01-31"]);
    assert_eq!(ui.overlay_count(), 0);
    assert_eq!(field(&ui), "01/31/2026");
    // Alt+Down opens too, and Escape closes without choosing.
    key(&mut ui, "ArrowDown", Modifiers { alt: true, ..Modifiers::default() });
    assert_eq!(ui.overlay_count(), 1);
    key(&mut ui, "Escape", none());
    assert_eq!(ui.overlay_count(), 0);
    assert!(sink.drain().is_empty());
}

#[test]
fn weeks_start_on_the_locales_first_day() {
    // December 2026 begins on a Tuesday.
    for (locale, day) in [("en-US", "2026-12-16"), ("ru", "2026-12-17")] {
        let (mut ui, sink) = setup(locale, Direction::Ltr, DatePicker::new(date(2026, 12, 3)));
        key(&mut ui, "Enter", none());
        let r = calendar(&ui).unwrap().2;
        click(&mut ui, cell(r, Some(2), 3));
        assert_eq!(sink.drain(), [format!("due {day}")], "{locale}");
    }
}

#[test]
fn right_to_left_mirrors_the_grid_and_the_arrows() {
    let (mut ui, sink) = setup("he", Direction::Rtl, DatePicker::new(date(2026, 12, 3)));
    let due = ui.node_by_key(&"due".into()).unwrap();
    let f = ui.tree.rect(due);
    click(&mut ui, Point::new(f.x + 10.0, f.y + f.h / 2.0));
    let (_, _, r) = calendar(&ui).unwrap();
    assert!((r.right() - f.right()).abs() < 0.5, "aligned with the field's start");
    // The previous month is on the right.
    click(&mut ui, cell(r, None, 6));
    assert_eq!(calendar(&ui).unwrap().1, "2026-11-03");
    click(&mut ui, cell(r, None, 0));
    // Sunday is the rightmost column: November 29, then two weeks on.
    click(&mut ui, cell(r, Some(2), 6));
    assert_eq!(sink.drain(), ["due 2026-12-13"]);
    // Left goes forward a day.
    key(&mut ui, "Enter", none());
    key(&mut ui, "ArrowLeft", none());
    assert_eq!(calendar(&ui).unwrap().1, "2026-12-14");
}

#[test]
fn days_outside_the_range_cannot_be_chosen() {
    let picker = DatePicker::new(date(2026, 12, 3)).range(date(2026, 12, 1), date(2026, 12, 10));
    let (mut ui, sink) = setup("en-US", Direction::Ltr, picker);
    key(&mut ui, "ArrowDown", none());
    key(&mut ui, "ArrowDown", none());
    key(&mut ui, "ArrowDown", none());
    assert_eq!(sink.drain(), ["due 2026-12-02", "due 2026-12-01"]);
    key(&mut ui, " ", none());
    let r = calendar(&ui).unwrap().2;
    click(&mut ui, cell(r, Some(2), 3));
    assert!(sink.drain().is_empty(), "December 16 is past the end");
    assert_eq!(ui.overlay_count(), 1);
    key(&mut ui, "ArrowDown", none());
    key(&mut ui, "ArrowDown", none());
    assert_eq!(calendar(&ui).unwrap().1, "12/10/2026", "the keyboard stops at the end");
}
