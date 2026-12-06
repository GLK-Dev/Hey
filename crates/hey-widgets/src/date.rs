// Copyright (c) Vitaly Golik (mjojo)

//! Calendar dates and a date field with a month calendar popup.

use crate::a11y::{A11y, Role};
use crate::overlay::{panel, row_height, text_width};
use crate::ui::{Env, OverlayKind, Overlays, Ui, Widget};
use crate::view::View;
use crate::widgets::text_style;
use hey_core::{Callback, Color, CursorIcon, Key, Modifiers, MsgSink, NodeId, Point, Rect, Size};
use hey_draw::{Border, DisplayList, DrawCmd};
use hey_i18n::{first_weekday, format_date, month_names, weekday_names};
use hey_layout::Style;
use hey_style::WidgetState;
use hey_text::layout;
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::hash_map::DefaultHasher;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

/// A day of the proleptic Gregorian calendar between the years 1 and 9999.
///
/// ```
/// use hey_widgets::Date;
/// let d = Date::new(2024, 1, 31).unwrap();
/// assert_eq!(d.add_months(1), Date::new(2024, 2, 29).unwrap());
/// assert_eq!(d.add_days(1).to_string(), "2024-02-01");
/// assert_eq!(d.weekday(), 2); // a Wednesday
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    year: i32,
    month: u8,
    day: u8,
}

/// Days from 1970-01-01 to 0001-01-01 and to 9999-12-31.
const FIRST_DAY: i64 = -719_162;
const LAST_DAY: i64 = 2_932_896;

impl Date {
    /// The date, or `None` if there is no such day or the year is outside 1..=9999.
    pub fn new(year: i32, month: u32, day: u32) -> Option<Date> {
        let ok = (1..=9999).contains(&year) && (1..=12).contains(&month) && day >= 1 && day <= Self::days_in_month(year, month);
        ok.then_some(Date { year, month: month as u8, day: day as u8 })
    }

    /// The year.
    pub fn year(self) -> i32 {
        self.year
    }

    /// The month, 1 to 12.
    pub fn month(self) -> u32 {
        u32::from(self.month)
    }

    /// The day of the month, 1 to 31.
    pub fn day(self) -> u32 {
        u32::from(self.day)
    }

    /// Days in `month` (1 to 12) of `year`; 0 for a month that does not exist.
    pub fn days_in_month(year: i32, month: u32) -> u32 {
        match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
            2 => 28,
            _ => 0,
        }
    }

    /// Days since 1970-01-01 (negative before it).
    pub fn days_since_epoch(self) -> i64 {
        let (m, d) = (i64::from(self.month), i64::from(self.day));
        let y = i64::from(self.year) - i64::from(m <= 2);
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    /// The date `days` after 1970-01-01, kept within the years 1 to 9999.
    pub fn from_days_since_epoch(days: i64) -> Date {
        let z = days.clamp(FIRST_DAY, LAST_DAY) + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = doy - (153 * mp + 2) / 5 + 1;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = yoe + era * 400 + i64::from(month <= 2);
        Date { year: year as i32, month: month as u8, day: day as u8 }
    }

    /// The day of the week, counted from Monday: 0 is Monday, 6 is Sunday.
    pub fn weekday(self) -> usize {
        (self.days_since_epoch() + 3).rem_euclid(7) as usize
    }

    /// The date `n` days later (earlier if `n` is negative).
    pub fn add_days(self, n: i64) -> Date {
        Self::from_days_since_epoch(self.days_since_epoch().saturating_add(n))
    }

    /// The same day `n` months later (earlier if negative); the day is cut to the month's length,
    /// so January 31 plus one month is the end of February.
    pub fn add_months(self, n: i32) -> Date {
        let m = (i64::from(self.year) * 12 + i64::from(self.month) - 1 + i64::from(n)).clamp(12, 9999 * 12 + 11);
        let (year, month) = ((m / 12) as i32, (m % 12) as u32 + 1);
        let day = self.day().min(Self::days_in_month(year, month));
        Date { year, month: month as u8, day: day as u8 }
    }

    /// The first day of the month.
    pub fn first_of_month(self) -> Date {
        Date { day: 1, ..self }
    }

    /// The last day of the month.
    pub fn last_of_month(self) -> Date {
        Date { day: Self::days_in_month(self.year, self.month()) as u8, ..self }
    }
}

/// ISO 8601: `2024-02-29`.
impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

/// A date field that opens a month calendar. The date is shown in the order of the [`Ui`]'s
/// locale ([`Ui::set_locale`]), and the calendar's weeks start on the locale's first weekday.
///
/// In the field Up and Down change the day; Enter, Space, F4, Alt+Down or a click open the
/// calendar. In the calendar the arrows move by a day and a week (mirrored in right-to-left
/// layouts), Page Up and Page Down by a month (Shift: a year), Home and End to the month's
/// ends; Enter or a click chooses, Escape closes. Days outside the range can't be chosen.
///
/// ```no_run
/// # use hey_widgets::{Date, DatePicker, View};
/// # use hey_core::Callback;
/// # enum Msg { Due(Date) }
/// let due = Date::new(2026, 12, 3).unwrap();
/// let v: View<Msg> = DatePicker::new(due).label("Due date").view("due", Callback::new(Msg::Due));
/// ```
pub struct DatePicker {
    date: Date,
    min: Date,
    max: Date,
    label: String,
    width: f32,
    style: Style,
}

impl DatePicker {
    /// A field showing `date`.
    pub fn new(date: Date) -> Self {
        DatePicker {
            date,
            min: Date::from_days_since_epoch(FIRST_DAY),
            max: Date::from_days_since_epoch(LAST_DAY),
            label: String::new(),
            width: 160.0,
            style: Style::leaf(),
        }
    }

    /// Only days within `min..=max` can be chosen.
    pub fn range(mut self, min: Date, max: Date) -> Self {
        (self.min, self.max) = (min.min(max), min.max(max));
        self
    }

    /// Name for screen readers.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    /// Width in logical px (160 by default).
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// Layout style of the field.
    pub fn style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    fn props(&self) -> u64 {
        let mut h = DefaultHasher::new();
        (self.date, self.min, self.max, &self.label, self.width.to_bits(), format!("{:?}", self.style)).hash(&mut h);
        h.finish()
    }

    /// Adds the field under `parent`; `on_change` gets each chosen date.
    pub fn add<Msg: 'static>(self, ui: &mut Ui<Msg>, parent: NodeId, on_change: Callback<Msg, Date>) -> NodeId {
        let env = &ui.env;
        let rh = row_height(env);
        let size = Size::new(env.theme.space(self.width), rh + 2.0 * env.theme.space(2.0));
        let pad = env.theme.space(8.0);
        let calendar = Size::new(7.0 * env.theme.space(36.0) + 2.0 * pad + 2.0, 8.0 * rh + 2.0 * pad + 2.0);
        let date = self.date.clamp(self.min, self.max);
        let w = DateField {
            shared: Rc::new(Shared { date: Cell::new(date), open: Cell::new(false) }),
            min: self.min,
            max: self.max,
            label: self.label,
            on_change,
            overlays: ui.overlays(),
            locale: RefCell::new(env.locale.clone()),
            rtl: Cell::new(env.rtl()),
            rect: Cell::new(Rect::new(0.0, 0.0, size.w, size.h)),
            calendar,
        };
        ui.add_widget(parent, self.style, w, move |_| size)
    }

    /// The field as a view, rebuilt when the date or the options change.
    pub fn view<Msg: 'static>(self, key: impl Into<Key>, on_change: Callback<Msg, Date>) -> View<Msg> {
        View::leaf(key, self.props(), move |ui, parent| self.add(ui, parent, on_change))
    }
}

/// Shared by the field and its calendar.
struct Shared {
    date: Cell<Date>,
    open: Cell<bool>,
}

struct DateField<Msg> {
    shared: Rc<Shared>,
    min: Date,
    max: Date,
    label: String,
    on_change: Callback<Msg, Date>,
    overlays: Overlays<Msg>,
    /// Locale and direction at the last paint, for opening from the keyboard.
    locale: RefCell<String>,
    rtl: Cell<bool>,
    rect: Cell<Rect>,
    calendar: Size,
}

impl<Msg: 'static> DateField<Msg> {
    fn open(&self) {
        if self.shared.open.get() {
            return;
        }
        let (r, s, vp) = (self.rect.get(), self.calendar, self.overlays.viewport());
        let x = if self.rtl.get() { r.right() - s.w } else { r.x };
        let below = r.bottom() + 2.0;
        let y = if below + s.h > vp.h && r.y - 2.0 - s.h >= 0.0 { r.y - 2.0 - s.h } else { below };
        let rect = Rect::new(x.clamp(0.0, (vp.w - s.w).max(0.0)), y, s.w, s.h);
        let locale = self.locale.borrow().clone();
        let cal = Calendar {
            shared: self.shared.clone(),
            cursor: self.shared.date.get(),
            min: self.min,
            max: self.max,
            on_change: self.on_change.clone(),
            overlays: self.overlays.clone(),
            first: first_weekday(&locale),
            locale,
            rtl: self.rtl.get(),
        };
        self.shared.open.set(true);
        self.overlays.open(rect, cal, OverlayKind::Popup);
    }

    fn shown(&self) -> String {
        let d = self.shared.date.get();
        format_date(&self.locale.borrow(), d.year(), d.month(), d.day())
    }
}

fn centred(env: &Env, s: &str, cell: Rect, color: Color, out: &mut DisplayList) {
    let l = layout(&env.fonts, s, &text_style(env, None, false));
    let origin = Point::new(cell.x + (cell.w - l.width) / 2.0, cell.y + (cell.h - l.height) / 2.0);
    for run in l.to_runs(origin, color) {
        out.push(DrawCmd::Text(run));
    }
}

fn shrink(r: Rect) -> Rect {
    Rect::new(r.x + 1.0, r.y + 1.0, r.w - 2.0, r.h - 2.0)
}

/// A chevron at `c` pointing left (`dir` = -1) or right (1).
fn chevron(out: &mut DisplayList, c: Point, dir: f32, k: f32, color: Color) {
    let tip = Point::new(c.x + dir * k / 2.0, c.y);
    for side in [-1.0, 1.0] {
        out.push(DrawCmd::Line { a: Point::new(c.x - dir * k / 2.0, c.y + side * k), b: tip, width: 1.5, color });
    }
}

impl<Msg: 'static> Widget<Msg> for DateField<Msg> {
    fn paint(&self, env: &Env, rect: Rect, state: WidgetState, out: &mut DisplayList) {
        self.rect.set(rect);
        self.rtl.set(env.rtl());
        if *self.locale.borrow() != env.locale {
            *self.locale.borrow_mut() = env.locale.clone();
        }
        let p = &env.theme.palette;
        out.push(DrawCmd::Rect {
            rect,
            fill: if state.disabled() { p.panel } else { p.document },
            border: Some(Border { width: 1.0, color: if state.focused() || state.hovered() { p.focus } else { p.line } }),
            chamfer: env.theme.chamfer_small(),
            shadow: None,
        });
        let color = if state.disabled() { p.text_disabled } else { p.text };
        let pad = env.theme.space(10.0);
        let text = self.shown();
        let w = text_width(env, &text);
        let r = env.flip(Rect::new(rect.x + pad, rect.y, w, rect.h), rect);
        centred(env, &text, r, color, out);
        // A small calendar sheet at the end.
        let k = env.theme.space(6.0);
        let icon = env.flip(Rect::new(rect.right() - pad - 2.0 * k, rect.y + rect.h / 2.0 - k, 2.0 * k, 2.0 * k), rect);
        out.push(DrawCmd::Rect {
            rect: icon,
            fill: Color::TRANSPARENT,
            border: Some(Border { width: 1.0, color }),
            chamfer: 0.0,
            shadow: None,
        });
        out.push(DrawCmd::fill(Rect::new(icon.x, icon.y, icon.w, k * 0.6), color));
    }

    fn focusable(&self) -> bool {
        true
    }

    fn cursor(&self) -> CursorIcon {
        CursorIcon::Pointer
    }

    fn a11y(&self) -> Option<A11y> {
        Some(A11y::new(Role::DateInput, self.label.clone()).value(self.shown()))
    }

    fn click(&mut self, _env: &Env, _rect: Rect, _pos: Point, _sink: &MsgSink<Msg>) {
        self.open();
    }

    fn activate(&mut self, _sink: &MsgSink<Msg>) {
        self.open();
    }

    fn key(&mut self, code: &str, mods: Modifiers, sink: &MsgSink<Msg>) -> bool {
        let by = match code {
            "F4" => {
                self.open();
                return true;
            }
            "ArrowDown" if mods.alt => {
                self.open();
                return true;
            }
            "ArrowUp" => 1,
            "ArrowDown" => -1,
            _ => return false,
        };
        let old = self.shared.date.get();
        let d = old.add_days(by).clamp(self.min, self.max);
        if d != old {
            self.shared.date.set(d);
            self.on_change.emit(sink, d);
        }
        true
    }

    fn save_state(&self) -> Option<Box<dyn Any>> {
        Some(Box::new(self.shared.clone()))
    }

    fn load_state(&mut self, state: Box<dyn Any>) {
        // An open calendar keeps talking to the new field.
        if let Ok(s) = state.downcast::<Rc<Shared>>() {
            if s.open.get() {
                s.date.set(self.shared.date.get());
                self.shared = *s;
            }
        }
    }
}

/// The month calendar popup.
struct Calendar<Msg> {
    shared: Rc<Shared>,
    /// The day the keyboard is on.
    cursor: Date,
    min: Date,
    max: Date,
    on_change: Callback<Msg, Date>,
    overlays: Overlays<Msg>,
    locale: String,
    first: usize,
    rtl: bool,
}

/// What is under a point of the calendar.
enum Hit {
    Month(i32),
    Day(Date),
}

impl<Msg: 'static> Calendar<Msg> {
    /// The header row, the weekday row and the first row of days; cells are `cell` wide.
    fn grid(env: &Env, rect: Rect) -> (Rect, f32, f32) {
        let pad = env.theme.space(8.0);
        let rh = row_height(env);
        let inner = Rect::new(rect.x + 1.0 + pad, rect.y + 1.0 + pad, rect.w - 2.0 - 2.0 * pad, rect.h - 2.0 - 2.0 * pad);
        (inner, rh, inner.w / 7.0)
    }

    /// The first day shown: the start of the week holding the 1st of the cursor's month.
    fn start(&self) -> Date {
        let first = self.cursor.first_of_month();
        let back = (first.weekday() + 7 - self.first) % 7;
        first.add_days(-(back as i64))
    }

    /// The rectangle of grid cell `(row, col)`, mirrored in RTL.
    fn cell(&self, inner: Rect, rh: f32, cw: f32, row: usize, col: usize) -> Rect {
        let col = if self.rtl { 6 - col } else { col };
        Rect::new(inner.x + col as f32 * cw, inner.y + (2 + row) as f32 * rh, cw, rh)
    }

    fn hit(&self, env: &Env, rect: Rect, pos: Point) -> Option<Hit> {
        let (inner, rh, cw) = Self::grid(env, rect);
        if pos.y >= inner.y && pos.y < inner.y + rh {
            let start_side = pos.x < inner.x + cw;
            let end_side = pos.x >= inner.right() - cw;
            return match (start_side, end_side) {
                (true, _) => Some(Hit::Month(if self.rtl { 1 } else { -1 })),
                (_, true) => Some(Hit::Month(if self.rtl { -1 } else { 1 })),
                _ => None,
            };
        }
        let start = self.start();
        (0..42)
            .map(|i| (i, self.cell(inner, rh, cw, i / 7, i % 7)))
            .find(|(_, r)| r.contains(pos))
            .map(|(i, _)| Hit::Day(start.add_days(i as i64)))
    }

    fn choose(&mut self, d: Date, sink: &MsgSink<Msg>) {
        if d < self.min || d > self.max {
            return;
        }
        let changed = self.shared.date.get() != d;
        self.shared.date.set(d);
        self.overlays.close_top();
        if changed {
            self.on_change.emit(sink, d);
        }
    }

    fn go(&mut self, d: Date) {
        self.cursor = d.clamp(self.min, self.max);
    }
}

impl<Msg> Drop for Calendar<Msg> {
    fn drop(&mut self) {
        self.shared.open.set(false);
    }
}

impl<Msg: 'static> Widget<Msg> for Calendar<Msg> {
    fn paint(&self, env: &Env, rect: Rect, _state: WidgetState, out: &mut DisplayList) {
        panel(env, rect, out);
        let p = &env.theme.palette;
        let (inner, rh, cw) = Self::grid(env, rect);
        // Header: previous and next month at the start and end, the month in the middle.
        let title = format!("{} {}", month_names(&self.locale)[self.cursor.month() as usize - 1], self.cursor.year());
        centred(env, &title, Rect::new(inner.x, inner.y, inner.w, rh), p.text, out);
        let k = env.theme.space(4.0);
        let (back, fwd) = if self.rtl { (1.0, -1.0) } else { (-1.0, 1.0) };
        let cy = inner.y + rh / 2.0;
        chevron(out, Point::new(inner.x + cw / 2.0, cy), back, k, p.text);
        chevron(out, Point::new(inner.right() - cw / 2.0, cy), fwd, k, p.text);
        let names = weekday_names(&self.locale);
        for col in 0..7 {
            let mut r = self.cell(inner, rh, cw, 0, col);
            r.y -= rh;
            centred(env, names[(self.first + col) % 7], r, p.text_muted, out);
        }
        let start = self.start();
        let chosen = self.shared.date.get();
        for i in 0..42 {
            let d = start.add_days(i as i64);
            let r = self.cell(inner, rh, cw, i / 7, i % 7);
            let usable = d >= self.min && d <= self.max;
            let mut color = if !usable {
                p.text_disabled
            } else if d.month() != self.cursor.month() {
                p.text_muted
            } else {
                p.text
            };
            if d == chosen {
                out.push(DrawCmd::Rect { rect: shrink(r), fill: p.accent, border: None, chamfer: env.theme.chamfer_small(), shadow: None });
                color = p.on_accent;
            }
            if d == self.cursor {
                out.push(DrawCmd::Rect {
                    rect: shrink(r),
                    fill: Color::TRANSPARENT,
                    border: Some(Border { width: 1.0, color: p.focus }),
                    chamfer: env.theme.chamfer_small(),
                    shadow: None,
                });
            }
            centred(env, &d.day().to_string(), r, color, out);
        }
    }

    fn focusable(&self) -> bool {
        true
    }

    fn cursor(&self) -> CursorIcon {
        CursorIcon::Pointer
    }

    fn a11y(&self) -> Option<A11y> {
        let c = self.cursor;
        let month = format!("{} {}", month_names(&self.locale)[c.month() as usize - 1], c.year());
        Some(A11y::new(Role::Dialog, month).value(format_date(&self.locale, c.year(), c.month(), c.day())))
    }

    fn click(&mut self, env: &Env, rect: Rect, pos: Point, sink: &MsgSink<Msg>) {
        match self.hit(env, rect, pos) {
            Some(Hit::Month(n)) => self.go(self.cursor.add_months(n)),
            Some(Hit::Day(d)) => self.choose(d, sink),
            None => {}
        }
    }

    fn key(&mut self, code: &str, mods: Modifiers, sink: &MsgSink<Msg>) -> bool {
        let side = if self.rtl { -1 } else { 1 };
        let c = self.cursor;
        let to = match code {
            "ArrowLeft" => c.add_days(-side),
            "ArrowRight" => c.add_days(side),
            "ArrowUp" => c.add_days(-7),
            "ArrowDown" => c.add_days(7),
            "PageUp" => c.add_months(if mods.shift { -12 } else { -1 }),
            "PageDown" => c.add_months(if mods.shift { 12 } else { 1 }),
            "Home" => c.first_of_month(),
            "End" => c.last_of_month(),
            "Enter" | "NumpadEnter" | " " | "Space" => {
                self.choose(c, sink);
                return true;
            }
            _ => return false,
        };
        self.go(to);
        true
    }
}
