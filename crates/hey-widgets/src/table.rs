// Copyright (c) Vitaly Golik (mjojo)

//! Data table: header row, sorting, resizable columns, keyed rows and multi-select.

use crate::a11y::{A11y, Role};
use crate::overlay::row_height;
use crate::select_fx::{mark, FxState, SelectFx};
use crate::ui::{Env, Ui, Widget};
use crate::view::View;
use crate::widgets::text_style;
use hey_core::{Callback, Color, CursorIcon, Key, Modifiers, MsgSink, NodeId, Point, Rect, Size};
use hey_draw::{Border, DisplayList, DrawCmd};
use hey_layout::Style;
use hey_style::WidgetState;
use hey_text::layout;
use std::any::Any;
use std::borrow::Cow;
use std::cell::Cell;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

/// Distance from a column edge in the header that grabs it for resizing.
const GRAB: f32 = 4.0;
/// Width change per Ctrl+arrow press.
const KEY_RESIZE: f32 = 16.0;

/// A table column: title, width in logical px and behaviour.
#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    title: String,
    width: f32,
    min: f32,
    numeric: bool,
    sortable: bool,
}

impl Column {
    /// A sortable column `width` px wide.
    pub fn new(title: impl Into<String>, width: f32) -> Self {
        Column { title: title.into(), width: width.max(1.0), min: 32.0, numeric: false, sortable: true }
    }

    /// Narrowest width the user can resize the column to (32 px by default).
    pub fn min_width(mut self, px: f32) -> Self {
        self.min = px.max(1.0);
        self
    }

    /// Aligns the cells to the end edge, as numbers are.
    pub fn numeric(mut self) -> Self {
        self.numeric = true;
        self
    }

    /// Whether clicking the header asks to sort by this column (`true` by default).
    pub fn sortable(mut self, on: bool) -> Self {
        self.sortable = on;
        self
    }
}

/// A row: a stable key and one text per column.
#[derive(Clone, Debug, PartialEq)]
pub struct TableRow {
    key: u64,
    cells: Vec<String>,
}

impl TableRow {
    /// A row identified by `key`. Selection, the keyboard cursor and the scroll position follow the
    /// key when the rows are rebuilt in another order (after sorting) or with rows added or removed.
    pub fn new<S: Into<String>>(key: impl Hash, cells: impl IntoIterator<Item = S>) -> Self {
        let mut h = DefaultHasher::new();
        key.hash(&mut h);
        TableRow { key: h.finish(), cells: cells.into_iter().map(Into::into).collect() }
    }
}

/// Where a table gets its rows: a vector, or a function asked only for the rows on screen.
#[derive(Clone)]
enum Rows {
    Owned(Vec<TableRow>),
    Lazy { count: usize, revision: u64, get: Rc<dyn Fn(usize) -> TableRow> },
}

impl std::fmt::Debug for Rows {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Rows::Owned(v) => f.debug_tuple("Owned").field(&v.len()).finish(),
            Rows::Lazy { count, revision, .. } => f.debug_struct("Lazy").field("count", count).field("revision", revision).finish(),
        }
    }
}

impl Rows {
    fn len(&self) -> usize {
        match self {
            Rows::Owned(v) => v.len(),
            Rows::Lazy { count, .. } => *count,
        }
    }

    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn get(&self, i: usize) -> Option<Cow<'_, TableRow>> {
        match self {
            Rows::Owned(v) => v.get(i).map(Cow::Borrowed),
            Rows::Lazy { count, get, .. } => (i < *count).then(|| Cow::Owned(get(i))),
        }
    }

    fn key(&self, i: usize) -> Option<u64> {
        self.get(i).map(|r| r.key)
    }

    fn position(&self, key: u64) -> Option<usize> {
        match self {
            Rows::Owned(v) => v.iter().position(|r| r.key == key),
            Rows::Lazy { count, get, .. } => (0..*count).find(|&i| get(i).key == key),
        }
    }

    fn hash_into(&self, h: &mut DefaultHasher) {
        match self {
            Rows::Owned(v) => {
                for r in v {
                    (r.key, &r.cells).hash(h);
                }
            }
            // The app vouches for the content with `revision`; nothing is read.
            Rows::Lazy { count, revision, .. } => (count, revision).hash(h),
        }
    }
}

/// Sort direction shown in a column header.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SortOrder {
    /// Smallest first.
    Ascending,
    /// Largest first.
    Descending,
}

impl SortOrder {
    /// The other direction.
    pub fn reversed(self) -> Self {
        match self {
            SortOrder::Ascending => SortOrder::Descending,
            SortOrder::Descending => SortOrder::Ascending,
        }
    }
}

/// What the user did with a [`Table`].
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum TableEvent {
    /// The selected rows changed (indices into the rows, ascending). Also sent when a rebuild
    /// moves the selected rows to other indices.
    Selection(Vec<usize>),
    /// Enter or a double click on a row.
    Activate(usize),
    /// The user asked to sort by a column (a header click, or Ctrl+Enter on the current
    /// column). The app sorts the rows and builds the table with [`Table::sort`].
    Sort(usize, SortOrder),
    /// The user resized a column to a width in logical px. The table keeps the width itself;
    /// store it to restore the layout next time.
    ColumnWidth(usize, f32),
}

/// A data table with a header row. Rows are keyed; the app owns them and their order.
///
/// Mouse: click a row to select it, Ctrl+click to toggle, Shift+click for a range, double-click to
/// activate; click a header to sort; drag a header edge to resize. Keyboard: arrows, Page Up/Down,
/// Home and End move (Shift extends the selection, Ctrl moves without selecting), Space selects
/// (Ctrl+Space toggles), Ctrl+A selects all, Enter activates, Left and Right pick the current
/// column (mirrored in right-to-left layouts), Ctrl+Left/Right resize it, Ctrl+Enter sorts by it,
/// and typing a letter jumps to the next row starting with it.
///
/// ```no_run
/// # use hey_widgets::{Column, Table, TableEvent, TableRow, View};
/// # use hey_core::Callback;
/// # enum Msg { Table(TableEvent) }
/// let view: View<Msg> = Table::new(
///     vec![Column::new("Name", 200.0), Column::new("Size", 80.0).numeric()],
///     vec![TableRow::new("a.txt", ["a.txt", "12 KB"]), TableRow::new("b.png", ["b.png", "2 MB"])],
/// )
/// .label("Files")
/// .view("files", Callback::new(Msg::Table));
/// ```
#[derive(Clone, Debug)]
pub struct Table {
    columns: Vec<Column>,
    rows: Rows,
    label: String,
    sort: Option<(usize, SortOrder)>,
    visible: usize,
    multi: bool,
    style: Style,
}

impl Table {
    /// A table with `columns` and `rows`.
    pub fn new(columns: Vec<Column>, rows: Vec<TableRow>) -> Self {
        Table { columns, rows: Rows::Owned(rows), label: "Table".into(), sort: None, visible: 8, multi: true, style: Style::leaf() }
    }

    /// A table of `count` rows that are produced on demand: `row(i)` is called only for the rows on
    /// screen (and for the keys of the selection), so a million rows cost no memory and no hashing.
    ///
    /// The table cannot see inside `row`, so it is rebuilt only when `count` or `revision` changes: bump
    /// `revision` whenever the content or the order of the rows changes (after sorting, say).
    pub fn lazy(columns: Vec<Column>, count: usize, revision: u64, row: impl Fn(usize) -> TableRow + 'static) -> Self {
        let rows = Rows::Lazy { count, revision, get: Rc::new(row) };
        Table { columns, rows, label: "Table".into(), sort: None, visible: 8, multi: true, style: Style::leaf() }
    }

    /// Accessible name ("Table" by default).
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    /// Shows a sort arrow on `column` (the app has sorted the rows that way).
    pub fn sort(mut self, column: usize, order: SortOrder) -> Self {
        self.sort = Some((column, order));
        self
    }

    /// Height in rows below the header when the layout does not stretch the table (8 by default).
    pub fn rows_visible(mut self, rows: usize) -> Self {
        self.visible = rows.max(1);
        self
    }

    /// Allows only one selected row.
    pub fn single_select(mut self) -> Self {
        self.multi = false;
        self
    }

    /// Layout style of the table node (`Style::leaf()` by default; add `grow` to fill a pane).
    pub fn style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    fn props(&self) -> u64 {
        let mut h = DefaultHasher::new();
        for c in &self.columns {
            (&c.title, c.width.to_bits(), c.min.to_bits(), c.numeric, c.sortable).hash(&mut h);
        }
        self.rows.hash_into(&mut h);
        (&self.label, self.sort, self.visible, self.multi, format!("{:?}", self.style)).hash(&mut h);
        h.finish()
    }

    /// Adds the table under `parent`.
    pub fn add<Msg: 'static>(self, ui: &mut Ui<Msg>, parent: NodeId, on_event: Callback<Msg, TableEvent>) -> NodeId {
        let rh = row_height(&ui.env);
        let width = self.columns.iter().map(|c| c.width).sum::<f32>().min(480.0) + 2.0;
        let height = rh * (self.visible + 1) as f32 + 2.0;
        let n = self.rows.len();
        let w = TableWidget {
            widths: self.columns.iter().map(|c| c.width).collect(),
            columns: self.columns,
            rows: self.rows,
            label: self.label,
            sort: self.sort,
            multi: self.multi,
            on_event,
            sink: ui.sink(),
            selected: vec![false; n],
            anchor: None,
            cursor: None,
            col: 0,
            scroll: Cell::new(0.0),
            scroll_x: Cell::new(0.0),
            follow: Cell::new(false),
            row_h: Cell::new(rh),
            inner: Cell::new(Rect::new(0.0, 0.0, width, height)),
            hover_row: None,
            hot_edge: None,
            drag: Drag::None,
            last_press: None,
            fx: SelectFx::default(),
            rtl: Cell::new(ui.env.rtl()),
        };
        ui.add_widget(parent, self.style, w, move |_| Size::new(width, height))
    }

    /// The table as a view: it is rebuilt when the columns, rows or options change, keeping the
    /// selection, scroll position and column widths.
    pub fn view<Msg: 'static>(self, key: impl Into<Key>, on_event: Callback<Msg, TableEvent>) -> View<Msg> {
        View::leaf(key, self.props(), move |ui, parent| self.add(ui, parent, on_event))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    None,
    Resize { col: usize, from_x: f32, from_w: f32 },
    Header(usize),
    Rows,
}

struct TableWidget<Msg> {
    columns: Vec<Column>,
    widths: Vec<f32>,
    rows: Rows,
    label: String,
    sort: Option<(usize, SortOrder)>,
    multi: bool,
    on_event: Callback<Msg, TableEvent>,
    /// Re-reports the selection when a rebuild moves it.
    sink: MsgSink<Msg>,
    selected: Vec<bool>,
    anchor: Option<usize>,
    cursor: Option<usize>,
    /// Current column for the keyboard (resize and sort).
    col: usize,
    scroll: Cell<f32>,
    scroll_x: Cell<f32>,
    follow: Cell<bool>,
    row_h: Cell<f32>,
    /// Inside of the frame at the last paint.
    inner: Cell<Rect>,
    hover_row: Option<usize>,
    /// Header edge under the pointer (the column to its start side).
    hot_edge: Option<usize>,
    drag: Drag,
    /// Row of the previous press, for double clicks.
    last_press: Option<usize>,
    fx: SelectFx,
    rtl: Cell<bool>,
}

/// State carried across rebuilds, with rows identified by key.
struct Saved {
    selected: Vec<u64>,
    old_indices: Vec<usize>,
    anchor: Option<u64>,
    cursor: Option<u64>,
    col: usize,
    scroll: (f32, f32),
    configured: Vec<f32>,
    widths: Vec<f32>,
    fx: FxState<u64>,
}

impl<Msg: 'static> TableWidget<Msg> {
    fn selection(&self) -> Vec<usize> {
        self.selected.iter().enumerate().filter_map(|(i, s)| s.then_some(i)).collect()
    }

    fn total_w(&self) -> f32 {
        self.widths.iter().sum()
    }

    /// Pointer position with right-to-left mirroring undone: all geometry is left to right.
    fn virt(&self, rect: Rect, pos: Point) -> Point {
        if self.rtl.get() {
            Point::new(rect.x + rect.x + rect.w - pos.x, pos.y)
        } else {
            pos
        }
    }

    fn inner_of(rect: Rect) -> Rect {
        Rect::new(rect.x + 1.0, rect.y + 1.0, (rect.w - 2.0).max(0.0), (rect.h - 2.0).max(0.0))
    }

    fn body(&self, inner: Rect) -> Rect {
        let rh = self.row_h.get();
        Rect::new(inner.x, inner.y + rh, inner.w, (inner.h - rh).max(0.0))
    }

    fn col_x(&self, inner: Rect, i: usize) -> f32 {
        inner.x - self.scroll_x.get() + self.widths[..i.min(self.widths.len())].iter().sum::<f32>()
    }

    fn max_scroll(&self, inner: Rect) -> (f32, f32) {
        let body = self.body(inner);
        ((self.total_w() - inner.w).max(0.0), (self.rows.len() as f32 * self.row_h.get() - body.h).max(0.0))
    }

    fn edge_at(&self, inner: Rect, v: Point) -> Option<usize> {
        if v.y < inner.y || v.y >= inner.y + self.row_h.get() {
            return None;
        }
        (0..self.widths.len()).find(|&i| (v.x - self.col_x(inner, i + 1)).abs() <= GRAB)
    }

    fn col_at(&self, inner: Rect, x: f32) -> Option<usize> {
        (0..self.widths.len()).find(|&i| x >= self.col_x(inner, i) && x < self.col_x(inner, i + 1))
    }

    fn row_at(&self, inner: Rect, y: f32) -> Option<usize> {
        let body = self.body(inner);
        if y < body.y || y >= body.bottom() {
            return None;
        }
        let i = ((y - body.y + self.scroll.get()) / self.row_h.get()).floor();
        (i >= 0.0 && (i as usize) < self.rows.len()).then_some(i as usize)
    }

    fn page(&self) -> usize {
        let body = self.body(self.inner.get());
        ((body.h / self.row_h.get()).floor() as usize).max(2) - 1
    }

    /// Runs a selection change and reports it if the selection differs afterwards.
    fn change(&mut self, sink: &MsgSink<Msg>, f: impl FnOnce(&mut Self)) {
        let before = self.selection();
        f(self);
        self.follow.set(true);
        let after = self.selection();
        if after != before {
            self.on_event.emit(sink, TableEvent::Selection(after));
        }
    }

    fn select_only(&mut self, r: usize) {
        self.selected.iter_mut().for_each(|s| *s = false);
        self.selected[r] = true;
        self.anchor = Some(r);
        self.cursor = Some(r);
    }

    fn toggle(&mut self, r: usize) {
        if self.multi {
            self.selected[r] = !self.selected[r];
            self.anchor = Some(r);
            self.cursor = Some(r);
        } else {
            self.select_only(r);
        }
    }

    fn extend(&mut self, r: usize) {
        if !self.multi {
            return self.select_only(r);
        }
        let a = self.anchor.unwrap_or(r).min(self.rows.len() - 1);
        let (lo, hi) = (a.min(r), a.max(r));
        for (i, s) in self.selected.iter_mut().enumerate() {
            *s = (lo..=hi).contains(&i);
        }
        self.anchor = Some(a);
        self.cursor = Some(r);
    }

    fn set_width(&mut self, col: usize, w: f32, sink: &MsgSink<Msg>) {
        let w = w.max(self.columns[col].min).round();
        if w != self.widths[col] {
            self.widths[col] = w;
            self.on_event.emit(sink, TableEvent::ColumnWidth(col, w));
        }
    }

    fn sort_by(&self, col: usize, sink: &MsgSink<Msg>) {
        if self.columns.get(col).is_some_and(|c| c.sortable) {
            let order = match self.sort {
                Some((c, o)) if c == col => o.reversed(),
                _ => SortOrder::Ascending,
            };
            self.on_event.emit(sink, TableEvent::Sort(col, order));
        }
    }

    /// Scroll offsets that keep the cursor row and the current column in view.
    fn follow_scroll(&self, inner: Rect) {
        let (max_x, max_y) = self.max_scroll(inner);
        let body = self.body(inner);
        let rh = self.row_h.get();
        let mut sc = self.scroll.get();
        let mut sx = self.scroll_x.get();
        if self.follow.replace(false) {
            if let Some(c) = self.cursor {
                let (top, bottom) = (c as f32 * rh, (c + 1) as f32 * rh);
                if bottom - sc > body.h {
                    sc = bottom - body.h;
                }
                if top < sc {
                    sc = top;
                }
            }
            let start: f32 = self.widths[..self.col.min(self.widths.len())].iter().sum();
            let end = start + self.widths.get(self.col).copied().unwrap_or(0.0);
            if end - sx > inner.w {
                sx = end - inner.w;
            }
            if start < sx {
                sx = start;
            }
        }
        self.scroll.set(sc.clamp(0.0, max_y));
        self.scroll_x.set(sx.clamp(0.0, max_x));
    }

    fn text(env: &Env, s: &str, cell: Rect, end: bool, mirror: &dyn Fn(Rect) -> Rect, color: Color, out: &mut DisplayList) {
        let l = layout(&env.fonts, s, &text_style(env, None, false));
        let pad = env.theme.space(8.0);
        let x = if end { cell.x + cell.w - pad - l.width } else { cell.x + pad };
        let r = mirror(Rect::new(x, cell.y + (cell.h - l.height) / 2.0, l.width, l.height));
        for run in l.to_runs(Point::new(r.x, r.y), color) {
            out.push(DrawCmd::Text(run));
        }
    }
}

impl<Msg: 'static> Widget<Msg> for TableWidget<Msg> {
    fn paint(&self, env: &Env, rect: Rect, state: WidgetState, out: &mut DisplayList) {
        let t = &env.theme;
        let p = &t.palette;
        self.rtl.set(env.rtl());
        let rh = row_height(env);
        self.row_h.set(rh);
        let inner = Self::inner_of(rect);
        self.inner.set(inner);
        self.follow_scroll(inner);
        let mirror = |r: Rect| env.flip(r, inner);
        out.push(DrawCmd::Rect {
            rect,
            fill: if state.disabled() { p.panel } else { p.document },
            border: Some(Border { width: 1.0, color: if state.focused() { p.focus } else { p.line } }),
            chamfer: t.chamfer_small(),
            shadow: None,
        });
        out.push(DrawCmd::ClipPush(inner));
        let text_color = if state.disabled() { p.text_disabled } else { p.text };

        // Header.
        let header = Rect::new(inner.x, inner.y, inner.w, rh);
        out.push(DrawCmd::fill(header, p.panel));
        for (i, c) in self.columns.iter().enumerate() {
            let cell = Rect::new(self.col_x(inner, i), header.y, self.widths[i], rh);
            if cell.x + cell.w < inner.x || cell.x > inner.x + inner.w {
                continue;
            }
            let arrow = self.sort.filter(|s| s.0 == i).map(|s| s.1);
            let room = if arrow.is_some() { env.theme.space(14.0) } else { 0.0 };
            out.push(DrawCmd::ClipPush(mirror(Rect::new(cell.x, cell.y, (cell.w - room).max(0.0), cell.h))));
            Self::text(env, &c.title, Rect::new(cell.x, cell.y, cell.w - room, cell.h), c.numeric, &mirror, p.text_muted, out);
            out.push(DrawCmd::ClipPop);
            if let Some(o) = arrow {
                let cx = cell.x + cell.w - env.theme.space(10.0);
                let cy = cell.y + rh / 2.0;
                let d = if o == SortOrder::Ascending { -2.5 } else { 2.5 };
                let m = |x: f32| if env.rtl() { inner.x + inner.x + inner.w - x } else { x };
                for sx in [-4.0, 4.0] {
                    out.push(DrawCmd::Line {
                        a: Point::new(m(cx + sx), cy - d),
                        b: Point::new(m(cx), cy + d),
                        width: 1.5,
                        color: p.text_muted,
                    });
                }
            }
            if state.focused() && i == self.col {
                out.push(DrawCmd::fill(mirror(Rect::new(cell.x, cell.y + rh - 2.0, cell.w, 2.0)), p.focus));
            }
            let edge = if self.hot_edge == Some(i) || matches!(self.drag, Drag::Resize { col, .. } if col == i) { p.focus } else { p.line };
            out.push(DrawCmd::fill(mirror(Rect::new(cell.x + cell.w - 1.0, cell.y + 4.0, 1.0, rh - 8.0)), edge));
        }
        out.push(DrawCmd::fill(Rect::new(inner.x, inner.y + rh - 1.0, inner.w, 1.0), p.line));

        // Rows: only the visible ones.
        let body = self.body(inner);
        out.push(DrawCmd::ClipPush(body));
        let sc = self.scroll.get();
        let row = |i: usize| Rect::new(inner.x, body.y + i as f32 * rh - sc, inner.w, rh);
        let first = (sc / rh).floor() as usize;
        let last = (((sc + body.h) / rh).ceil() as usize).min(self.rows.len());
        let current = self.cursor.filter(|&c| self.selected.get(c).copied().unwrap_or(false));
        for i in first..last {
            if self.selected[i] && Some(i) != current {
                out.push(DrawCmd::fill(row(i), p.selection));
            } else if self.hover_row == Some(i) && !self.selected[i] {
                out.push(DrawCmd::fill(row(i), p.control_hover));
            }
        }
        let mv = self.fx.observe(env, current);
        if let Some(cur) = current {
            let m = mark(env, mv.map_or(row(cur), |(f, _)| row(f)), row(cur), mv.map(|(_, t)| t));
            if let Some(r) = m.rect {
                out.push(DrawCmd::fill(r, p.selection));
            }
            if m.flash {
                out.push(DrawCmd::fill(row(cur), p.focus.with_alpha(p.focus.a / 3)));
            }
        }
        if let (Some(c), true) = (self.cursor, state.focused()) {
            if current.is_none() {
                out.push(DrawCmd::Rect {
                    rect: row(c),
                    fill: Color::rgba(0, 0, 0, 0),
                    border: Some(Border { width: 1.0, color: p.focus }),
                    chamfer: 0.0,
                    shadow: None,
                });
            }
        }
        // Each visible row is fetched once, not once per column.
        let visible: Vec<Cow<TableRow>> = (first..last).filter_map(|i| self.rows.get(i)).collect();
        for (ci, c) in self.columns.iter().enumerate() {
            let x = self.col_x(inner, ci);
            let w = self.widths[ci];
            if x + w < inner.x || x > inner.x + inner.w {
                continue;
            }
            out.push(DrawCmd::ClipPush(mirror(Rect::new(x, body.y, w, body.h))));
            for (i, r) in (first..last).zip(&visible) {
                let color = if self.selected[i] { p.on_selection } else { text_color };
                let s = r.cells.get(ci).map_or("", String::as_str);
                Self::text(env, s, Rect::new(x, row(i).y, w, rh), c.numeric, &mirror, color, out);
            }
            out.push(DrawCmd::ClipPop);
        }
        out.push(DrawCmd::ClipPop);

        // Scroll thumbs.
        let (max_x, max_y) = self.max_scroll(inner);
        let th = t.space(3.0);
        if max_y > 0.0 {
            let total = self.rows.len() as f32 * rh;
            let bar = (body.h * body.h / total).max(t.space(16.0)).min(body.h);
            let y = body.y + (body.h - bar) * sc / max_y;
            out.push(DrawCmd::fill(mirror(Rect::new(inner.x + inner.w - th - 1.0, y, th, bar)), p.line));
        }
        if max_x > 0.0 {
            let bar = (inner.w * inner.w / self.total_w()).max(t.space(16.0)).min(inner.w);
            let x = inner.x + (inner.w - bar) * self.scroll_x.get() / max_x;
            out.push(DrawCmd::fill(mirror(Rect::new(x, inner.y + inner.h - th - 1.0, bar, th)), p.line));
        }
        out.push(DrawCmd::ClipPop);
    }

    fn transitioning(&self, env: &Env) -> bool {
        self.fx.transitioning(env, self.cursor.filter(|&c| self.selected.get(c).copied().unwrap_or(false)))
    }

    fn focusable(&self) -> bool {
        true
    }

    fn cursor(&self) -> CursorIcon {
        if self.hot_edge.is_some() || matches!(self.drag, Drag::Resize { .. }) {
            CursorIcon::ResizeH
        } else {
            CursorIcon::Default
        }
    }

    fn pointer_move(&mut self, _env: &Env, rect: Rect, pos: Point) -> bool {
        let inner = Self::inner_of(rect);
        let v = self.virt(rect, pos);
        let (row, edge) = (self.row_at(inner, v.y), self.edge_at(inner, v));
        let changed = row != self.hover_row || edge != self.hot_edge;
        self.hover_row = row;
        self.hot_edge = edge;
        changed
    }

    fn press(&mut self, env: &Env, rect: Rect, pos: Point, clicks: u32, sink: &MsgSink<Msg>) {
        let inner = Self::inner_of(rect);
        let v = self.virt(rect, pos);
        self.drag = Drag::None;
        if let Some(col) = self.edge_at(inner, v) {
            self.drag = Drag::Resize { col, from_x: v.x, from_w: self.widths[col] };
            return;
        }
        if v.y < inner.y + self.row_h.get() {
            if let Some(c) = self.col_at(inner, v.x) {
                self.col = c;
                self.drag = Drag::Header(c);
            }
            return;
        }
        let Some(r) = self.row_at(inner, v.y) else { return };
        let mods = env.modifiers();
        self.change(sink, |t| {
            if mods.ctrl {
                t.toggle(r);
            } else if mods.shift {
                t.extend(r);
            } else {
                t.select_only(r);
            }
        });
        // A double click on the same row; the click counter of `Ui` counts presses anywhere on the table.
        if clicks >= 2 && self.last_press == Some(r) && !mods.ctrl && !mods.shift {
            self.on_event.emit(sink, TableEvent::Activate(r));
            self.last_press = None;
        } else {
            self.last_press = Some(r);
        }
        self.drag = Drag::Rows;
    }

    fn drag(&mut self, _env: &Env, rect: Rect, pos: Point, sink: &MsgSink<Msg>) {
        let inner = Self::inner_of(rect);
        let v = self.virt(rect, pos);
        match self.drag {
            Drag::Resize { col, from_x, from_w } => self.set_width(col, from_w + v.x - from_x, sink),
            Drag::Rows if self.multi && !self.rows.is_empty() => {
                let body = self.body(inner);
                let y = v.y.clamp(body.y, body.bottom() - 1.0);
                if let Some(r) = self.row_at(inner, y) {
                    if self.cursor != Some(r) {
                        self.change(sink, |t| t.extend(r));
                    }
                }
            }
            _ => {}
        }
    }

    fn click(&mut self, _env: &Env, rect: Rect, pos: Point, sink: &MsgSink<Msg>) {
        let inner = Self::inner_of(rect);
        let v = self.virt(rect, pos);
        if let Drag::Header(c) = self.drag {
            if v.y < inner.y + self.row_h.get() && self.col_at(inner, v.x) == Some(c) {
                self.sort_by(c, sink);
            }
        }
        self.drag = Drag::None;
    }

    fn wheel(&mut self, _env: &Env, rect: Rect, dx: f32, dy: f32) -> bool {
        let (max_x, max_y) = self.max_scroll(Self::inner_of(rect));
        let (ox, oy) = (self.scroll_x.get(), self.scroll.get());
        self.scroll.set((oy - dy).clamp(0.0, max_y));
        self.scroll_x.set((ox - dx).clamp(0.0, max_x));
        self.scroll.get() != oy || self.scroll_x.get() != ox
    }

    fn key(&mut self, code: &str, mods: Modifiers, sink: &MsgSink<Msg>) -> bool {
        // Alt combinations belong to menus and app shortcuts (Alt+Up: parent folder).
        if mods.alt {
            return false;
        }
        let n = self.rows.len();
        match code {
            "ArrowLeft" | "ArrowRight" => {
                let toward_end = (code == "ArrowRight") != self.rtl.get();
                if mods.ctrl {
                    if let Some(&w) = self.widths.get(self.col) {
                        self.set_width(self.col, w + if toward_end { KEY_RESIZE } else { -KEY_RESIZE }, sink);
                    }
                } else if toward_end {
                    self.col = (self.col + 1).min(self.columns.len().saturating_sub(1));
                } else {
                    self.col = self.col.saturating_sub(1);
                }
                self.follow.set(true);
                return true;
            }
            "Enter" if mods.ctrl => {
                self.sort_by(self.col, sink);
                return true;
            }
            _ => {}
        }
        if n == 0 {
            return false;
        }
        let last = n - 1;
        let cur = self.cursor.map(|c| c.min(last));
        let target = match code {
            "ArrowDown" => Some(cur.map_or(0, |c| (c + 1).min(last))),
            "ArrowUp" => Some(cur.map_or(0, |c| c.saturating_sub(1))),
            "PageDown" => Some(cur.map_or(0, |c| (c + self.page()).min(last))),
            "PageUp" => Some(cur.map_or(0, |c| c.saturating_sub(self.page()))),
            "Home" => Some(0),
            "End" => Some(last),
            _ => None,
        };
        if let Some(t) = target {
            self.change(sink, |s| {
                if mods.shift {
                    s.extend(t);
                } else if mods.ctrl {
                    s.cursor = Some(t);
                } else {
                    s.select_only(t);
                }
            });
            return true;
        }
        match code {
            " " => {
                let c = cur.unwrap_or(0);
                self.change(sink, |s| {
                    if mods.ctrl {
                        s.toggle(c);
                    } else if mods.shift {
                        s.extend(c);
                    } else {
                        s.select_only(c);
                    }
                });
                true
            }
            "a" if mods.ctrl && self.multi => {
                self.change(sink, |s| s.selected.iter_mut().for_each(|x| *x = true));
                true
            }
            "Enter" => {
                if let Some(c) = cur {
                    self.on_event.emit(sink, TableEvent::Activate(c));
                }
                true
            }
            _ => false,
        }
    }

    fn text(&mut self, text: &str, sink: &MsgSink<Msg>) -> bool {
        let mut chars = text.chars();
        let (Some(ch), None) = (chars.next(), chars.next()) else { return false };
        if ch.is_whitespace() || self.rows.is_empty() {
            return false;
        }
        let ch = ch.to_lowercase().to_string();
        let n = self.rows.len();
        let start = self.cursor.map_or(0, |c| c + 1);
        let hit = (0..n)
            .map(|k| (start + k) % n)
            .find(|&i| self.rows.get(i).is_some_and(|r| r.cells.first().is_some_and(|s| s.to_lowercase().starts_with(&ch))));
        match hit {
            Some(i) => {
                self.change(sink, |s| s.select_only(i));
                true
            }
            None => false,
        }
    }

    fn context_menu(&mut self, _env: &Env, rect: Rect, pos: Point, sink: &MsgSink<Msg>) -> bool {
        let inner = Self::inner_of(rect);
        let v = self.virt(rect, pos);
        if let Some(r) = self.row_at(inner, v.y) {
            if !self.selected[r] {
                self.change(sink, |s| s.select_only(r));
            }
        }
        // The menu itself comes from an ancestor (`ContextMenu`) for the selected rows.
        false
    }

    fn a11y(&self) -> Option<A11y> {
        let sel = self.selection();
        let value = match self.cursor.and_then(|c| self.rows.get(c).map(|r| (c, r))) {
            Some((c, r)) => {
                let cells: Vec<String> = self.columns.iter().zip(&r.cells).map(|(col, s)| format!("{}: {s}", col.title)).collect();
                format!("{}; row {} of {}; {} selected", cells.join(", "), c + 1, self.rows.len(), sel.len())
            }
            None => format!("{} rows", self.rows.len()),
        };
        Some(A11y::new(Role::Table, self.label.clone()).value(value))
    }

    fn save_state(&self) -> Option<Box<dyn Any>> {
        let key = |i: usize| self.rows.key(i);
        Some(Box::new(Saved {
            selected: self.selection().into_iter().filter_map(key).collect(),
            old_indices: self.selection(),
            anchor: self.anchor.and_then(key),
            cursor: self.cursor.and_then(key),
            col: self.col,
            scroll: (self.scroll.get(), self.scroll_x.get()),
            configured: self.columns.iter().map(|c| c.width).collect(),
            widths: self.widths.clone(),
            fx: self.fx.save(key),
        }))
    }

    fn load_state(&mut self, state: Box<dyn Any>) {
        let Ok(s) = state.downcast::<Saved>() else { return };
        let index = |k: u64| self.rows.position(k);
        for k in &s.selected {
            if let Some(i) = index(*k) {
                self.selected[i] = true;
            }
        }
        self.anchor = s.anchor.and_then(index);
        self.cursor = s.cursor.and_then(index);
        self.fx.load(s.fx, index);
        self.col = s.col.min(self.columns.len().saturating_sub(1));
        self.scroll.set(s.scroll.0);
        self.scroll_x.set(s.scroll.1);
        // A width the user dragged survives unless the app now configures that column differently.
        for (i, c) in self.columns.iter().enumerate() {
            if s.configured.get(i) == Some(&c.width) {
                if let Some(&w) = s.widths.get(i) {
                    self.widths[i] = w;
                }
            }
        }
        let now = self.selection();
        if now != s.old_indices {
            self.on_event.emit(&self.sink, TableEvent::Selection(now));
        }
    }
}
