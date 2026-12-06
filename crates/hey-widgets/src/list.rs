// Copyright (c) Vitaly Golik (mjojo)

use crate::a11y::{A11y, Role};
use crate::select_fx::{mark, FxState, SelectFx};
use crate::ui::{Env, Ui, Widget};
use crate::widgets::text_style;
use hey_core::{Callback, Modifiers, MsgSink, NodeId, Point, Rect, Size};
use hey_draw::{Border, DisplayList, DrawCmd};
use hey_layout::Style;
use hey_style::WidgetState;
use hey_text::layout;
use std::borrow::Cow;
use std::cell::Cell;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

/// List of rows with single selection: wheel scrolling, arrows/Home/End/PageUp/PageDown,
/// click to select. Only visible rows are drawn. Selection is a `Callback<Msg, usize>`. When the
/// selection changes, the highlight moves in the theme's select style (`Theme::highlight.select`).
pub struct List<Msg> {
    items: Items,
    selected: Option<usize>,
    on_select: Callback<Msg, usize>,
    scroll: Cell<f32>,
    follow: Cell<bool>,
    /// Row height and visible height at the last paint.
    row_h: Cell<f32>,
    view_h: Cell<f32>,
    fx: SelectFx,
}

/// Where the rows come from: stored strings, or a function asked only for the rows on screen.
enum Items {
    Owned {
        items: Vec<String>,
        /// Stable identity of each row (the row index for unkeyed lists).
        keys: Vec<u64>,
    },
    Lazy {
        count: usize,
        get: Rc<dyn Fn(usize) -> String>,
    },
}

impl Items {
    fn len(&self) -> usize {
        match self {
            Items::Owned { items, .. } => items.len(),
            Items::Lazy { count, .. } => *count,
        }
    }

    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn get(&self, i: usize) -> Option<Cow<'_, str>> {
        match self {
            Items::Owned { items, .. } => items.get(i).map(|s| Cow::Borrowed(s.as_str())),
            Items::Lazy { count, get } => (i < *count).then(|| Cow::Owned(get(i))),
        }
    }

    /// Lazy rows are identified by their index.
    fn key(&self, i: usize) -> Option<u64> {
        match self {
            Items::Owned { keys, .. } => keys.get(i).copied(),
            Items::Lazy { count, .. } => (i < *count).then_some(i as u64),
        }
    }

    fn position(&self, key: u64) -> Option<usize> {
        match self {
            Items::Owned { keys, .. } => keys.iter().position(|x| *x == key),
            Items::Lazy { count, .. } => usize::try_from(key).ok().filter(|i| i < count),
        }
    }
}

impl<Msg: 'static> List<Msg> {
    /// `rows` is the height in visible rows.
    pub fn add(ui: &mut Ui<Msg>, parent: NodeId, items: Vec<String>, width: f32, rows: usize, on_select: Callback<Msg, usize>) -> NodeId {
        let keys = (0..items.len() as u64).collect();
        Self::build(ui, parent, items, keys, width, rows, on_select)
    }

    /// Like [`List::add`], but every row has a stable key. When the view is rebuilt with a changed item list, the
    /// selection and scroll position follow the row with the same key instead of staying at the same index.
    /// The callback still receives the row index.
    pub fn add_keyed<K: Hash>(
        ui: &mut Ui<Msg>,
        parent: NodeId,
        items: Vec<(K, String)>,
        width: f32,
        rows: usize,
        on_select: Callback<Msg, usize>,
    ) -> NodeId {
        let (keys, items): (Vec<u64>, Vec<String>) = items
            .into_iter()
            .map(|(k, s)| {
                let mut h = DefaultHasher::new();
                k.hash(&mut h);
                (h.finish(), s)
            })
            .unzip();
        Self::build(ui, parent, items, keys, width, rows, on_select)
    }

    /// A list of `count` rows that are produced on demand: `row(i)` is called only for the rows on screen,
    /// so a million rows cost no memory. Rows are identified by their index, so after a rebuild the
    /// selection stays at the same index.
    pub fn add_lazy(
        ui: &mut Ui<Msg>,
        parent: NodeId,
        count: usize,
        row: impl Fn(usize) -> String + 'static,
        width: f32,
        rows: usize,
        on_select: Callback<Msg, usize>,
    ) -> NodeId {
        Self::build_items(ui, parent, Items::Lazy { count, get: Rc::new(row) }, width, rows, on_select)
    }

    fn build(
        ui: &mut Ui<Msg>,
        parent: NodeId,
        items: Vec<String>,
        keys: Vec<u64>,
        width: f32,
        rows: usize,
        on_select: Callback<Msg, usize>,
    ) -> NodeId {
        Self::build_items(ui, parent, Items::Owned { items, keys }, width, rows, on_select)
    }

    fn build_items(ui: &mut Ui<Msg>, parent: NodeId, items: Items, width: f32, rows: usize, on_select: Callback<Msg, usize>) -> NodeId {
        let env = ui.env.clone();
        let row_h = Self::row_height(&env);
        let h = row_h * rows as f32 + 2.0;
        let w = List {
            items,
            selected: None,
            on_select,
            scroll: Cell::new(0.0),
            follow: Cell::new(false),
            row_h: Cell::new(row_h),
            view_h: Cell::new(h - 2.0),
            fx: SelectFx::default(),
        };
        ui.add_widget(parent, Style::leaf(), w, move |_| Size::new(width, h))
    }

    fn row_height(env: &Env) -> f32 {
        (layout(&env.fonts, "Ag", &text_style(env, None, false)).height + 2.0 * env.theme.space(4.0)).ceil()
    }

    fn max_scroll(&self) -> f32 {
        (self.items.len() as f32 * self.row_h.get() - self.view_h.get()).max(0.0)
    }

    fn select(&mut self, i: usize, sink: &MsgSink<Msg>) {
        if self.selected != Some(i) {
            self.selected = Some(i);
            self.on_select.emit(sink, i);
        }
        self.follow.set(true);
    }
}

impl<Msg: 'static> Widget<Msg> for List<Msg> {
    fn save_state(&self) -> Option<Box<dyn std::any::Any>> {
        let key = self.selected.and_then(|i| self.items.key(i));
        Some(Box::new((key, self.scroll.get(), self.fx.save(|i| self.items.key(i)))))
    }

    fn load_state(&mut self, state: Box<dyn std::any::Any>) {
        if let Ok(s) = state.downcast::<(Option<u64>, f32, FxState<u64>)>() {
            let (key, scroll, fx) = *s;
            self.fx.load(fx, |k| self.items.position(k));
            self.selected = key.and_then(|k| self.items.position(k));
            self.scroll.set(scroll.clamp(0.0, self.max_scroll()));
            self.follow.set(false);
        }
    }

    fn a11y(&self) -> Option<A11y> {
        Some(A11y::new(Role::List, "").value(self.selected.and_then(|i| self.items.get(i)).map(Cow::into_owned).unwrap_or_default()))
    }
    fn paint(&self, env: &Env, rect: Rect, state: WidgetState, out: &mut DisplayList) {
        let t = &env.theme;
        let p = &t.palette;
        out.push(DrawCmd::Rect {
            rect,
            fill: if state.disabled() { p.panel } else { p.document },
            border: Some(Border { width: 1.0, color: if state.focused() { p.focus } else { p.line } }),
            chamfer: t.chamfer_small(),
            shadow: None,
        });
        let rh = Self::row_height(env);
        let view_h = (rect.h - 2.0).max(1.0);
        self.row_h.set(rh);
        self.view_h.set(view_h);
        let mut sc = self.scroll.get();
        if self.follow.replace(false) {
            if let Some(s) = self.selected {
                let (top, bottom) = (s as f32 * rh, (s + 1) as f32 * rh);
                if bottom - sc > view_h {
                    sc = bottom - view_h;
                } else if top < sc {
                    sc = top;
                }
            }
        }
        sc = sc.clamp(0.0, self.max_scroll());
        self.scroll.set(sc);

        let clip = Rect::new(rect.x + 1.0, rect.y + 1.0, rect.w - 2.0, view_h);
        out.push(DrawCmd::ClipPush(clip));
        let mv = self.fx.observe(env, self.selected);
        if let Some(cur) = self.selected {
            let row = |i: usize| Rect::new(clip.x, clip.y + i as f32 * rh - sc, clip.w, rh);
            let visible = |r: &Rect| r.bottom() > clip.y && r.y < clip.bottom();
            let m = mark(env, mv.map_or(row(cur), |(f, _)| row(f)), row(cur), mv.map(|(_, t)| t));
            if let Some(r) = m.rect.filter(visible) {
                out.push(DrawCmd::fill(r, p.selection));
            }
            if m.flash && visible(&row(cur)) {
                out.push(DrawCmd::fill(row(cur), p.focus.with_alpha(p.focus.a / 3)));
            }
        }
        let first = (sc / rh).floor() as usize;
        let last = (((sc + view_h) / rh).ceil() as usize).min(self.items.len());
        let color = if state.disabled() { p.text_disabled } else { p.text };
        let pad = t.space(10.0);
        for i in first..last {
            let Some(item) = self.items.get(i) else { break };
            let y = clip.y + i as f32 * rh - sc;
            let l = layout(&env.fonts, &item, &text_style(env, None, false));
            let origin = Point::new(clip.x + pad, y + (rh - l.height) / 2.0);
            for run in l.to_runs(origin, color) {
                out.push(DrawCmd::Text(run));
            }
        }
        let max = self.max_scroll();
        if max > 0.0 {
            let total = self.items.len() as f32 * rh;
            let bar_h = (view_h * view_h / total).max(t.space(16.0)).min(view_h);
            let bar_y = clip.y + (view_h - bar_h) * sc / max;
            let w = t.space(3.0);
            out.push(DrawCmd::fill(Rect::new(clip.x + clip.w - w - 1.0, bar_y, w, bar_h), p.line));
        }
        out.push(DrawCmd::ClipPop);
    }
    fn transitioning(&self, env: &Env) -> bool {
        self.fx.transitioning(env, self.selected)
    }
    fn focusable(&self) -> bool {
        true
    }
    fn click(&mut self, _env: &Env, rect: Rect, pos: Point, sink: &MsgSink<Msg>) {
        let i = ((pos.y - rect.y - 1.0 + self.scroll.get()) / self.row_h.get()).floor();
        if i >= 0.0 && (i as usize) < self.items.len() {
            self.select(i as usize, sink);
        }
    }
    fn wheel(&mut self, _env: &Env, _rect: Rect, _dx: f32, dy: f32) -> bool {
        let old = self.scroll.get();
        let new = (old - dy).clamp(0.0, self.max_scroll());
        self.scroll.set(new);
        new != old
    }
    fn key(&mut self, code: &str, mods: Modifiers, sink: &MsgSink<Msg>) -> bool {
        // Alt combinations belong to menus and app shortcuts.
        if mods.alt || self.items.is_empty() {
            return false;
        }
        let last = self.items.len() - 1;
        let page = ((self.view_h.get() / self.row_h.get()).floor() as usize).max(2) - 1;
        let cur = self.selected;
        let to = match code {
            "ArrowDown" => cur.map_or(0, |c| (c + 1).min(last)),
            "ArrowUp" => cur.map_or(0, |c| c.saturating_sub(1)),
            "PageDown" => cur.map_or(0, |c| (c + page).min(last)),
            "PageUp" => cur.map_or(0, |c| c.saturating_sub(page)),
            "Home" => 0,
            "End" => last,
            _ => return false,
        };
        self.select(to, sink);
        true
    }
}
