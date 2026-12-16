// Copyright (c) Vitaly Golik (mjojo)

//! Line diffs ([`TextDiff`], Myers O(ND) with intra-line change ranges) and the virtualized
//! [`DiffView`] widget: side-by-side or unified, unchanged runs folded behind expandable rows,
//! a change map on the scrollbar and `n` / `p` change navigation. Structured state diffs go
//! through [`DiffView::debug`], which diffs pretty-printed `Debug` output.

use crate::a11y::{A11y, Role};
use crate::overlay::{push_text, row_height, text_width};
use crate::ui::{Env, Ui, Widget};
use crate::view::View;
use hey_core::{Color, Key, Modifiers, MsgSink, NodeId, Point, Rect, Size};
use hey_draw::{Border, DisplayList, DrawCmd};
use hey_layout::Style;
use hey_style::WidgetState;
use std::any::Any;
use std::cell::Cell;
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::fmt::Debug;
use std::hash::{Hash, Hasher};
use std::ops::Range;

/// Edit distance above which the middle of a diff is reported as one replaced block (bounds
/// time and memory on unrelated inputs).
pub const DIFF_MAX_EDITS: usize = 2000;

/// What happened to a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DiffOp {
    /// In both texts.
    Equal,
    /// Only in the old text.
    Delete,
    /// Only in the new text.
    Insert,
}

/// One line of a [`TextDiff`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffLine {
    /// Kind of change.
    pub op: DiffOp,
    /// 1-based line number in the old text (`None` for inserts).
    pub old_no: Option<usize>,
    /// 1-based line number in the new text (`None` for deletes).
    pub new_no: Option<usize>,
    /// Line text without the line break.
    pub text: String,
    /// Byte range of the changed part when the line pairs with a similar line on the other
    /// side (common prefix and suffix excluded).
    pub emph: Option<(usize, usize)>,
}

/// A `@@ -a,b +c,d @@` hunk: changed lines plus context.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffHunk {
    /// First old line (1-based; the line before the hunk when `old_len` is 0).
    pub old_start: usize,
    /// Old lines covered.
    pub old_len: usize,
    /// First new line (1-based; the line before the hunk when `new_len` is 0).
    pub new_start: usize,
    /// New lines covered.
    pub new_len: usize,
    /// Range into [`TextDiff::lines`].
    pub lines: Range<usize>,
}

/// A line-by-line diff of two texts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextDiff {
    /// Every line of both texts in order.
    pub lines: Vec<DiffLine>,
}

impl TextDiff {
    /// Diffs `old` against `new` line by line.
    pub fn new(old: &str, new: &str) -> Self {
        let a: Vec<&str> = old.lines().collect();
        let b: Vec<&str> = new.lines().collect();
        let mut ids: HashMap<&str, u32> = HashMap::new();
        let mut ia = Vec::with_capacity(a.len());
        for s in &a {
            let n = ids.len() as u32;
            ia.push(*ids.entry(s).or_insert(n));
        }
        let mut ib = Vec::with_capacity(b.len());
        for s in &b {
            let n = ids.len() as u32;
            ib.push(*ids.entry(s).or_insert(n));
        }
        let ops = edit_script(&ia, &ib);
        let (mut x, mut y) = (0, 0);
        let mut lines = Vec::with_capacity(ops.len());
        for op in ops {
            let (text, old_no, new_no) = match op {
                DiffOp::Equal => (a[x], Some(x + 1), Some(y + 1)),
                DiffOp::Delete => (a[x], Some(x + 1), None),
                DiffOp::Insert => (b[y], None, Some(y + 1)),
            };
            match op {
                DiffOp::Equal => {
                    x += 1;
                    y += 1;
                }
                DiffOp::Delete => x += 1,
                DiffOp::Insert => y += 1,
            }
            lines.push(DiffLine { op, old_no, new_no, text: text.to_string(), emph: None });
        }
        mark_intraline(&mut lines);
        TextDiff { lines }
    }

    /// Lines only in the new text.
    pub fn added(&self) -> usize {
        self.lines.iter().filter(|l| l.op == DiffOp::Insert).count()
    }

    /// Lines only in the old text.
    pub fn removed(&self) -> usize {
        self.lines.iter().filter(|l| l.op == DiffOp::Delete).count()
    }

    /// No line changed.
    pub fn is_identical(&self) -> bool {
        self.lines.iter().all(|l| l.op == DiffOp::Equal)
    }

    /// Hunks with `context` unchanged lines around every change (close changes merge).
    pub fn hunks(&self, context: usize) -> Vec<DiffHunk> {
        let changed: Vec<usize> = (0..self.lines.len()).filter(|&i| self.lines[i].op != DiffOp::Equal).collect();
        let mut ranges: Vec<Range<usize>> = Vec::new();
        for &i in &changed {
            let r = i.saturating_sub(context)..(i + 1 + context).min(self.lines.len());
            match ranges.last_mut() {
                Some(last) if r.start <= last.end => last.end = r.end,
                _ => ranges.push(r),
            }
        }
        let (mut old_before, mut new_before) = (vec![0; self.lines.len() + 1], vec![0; self.lines.len() + 1]);
        for (i, l) in self.lines.iter().enumerate() {
            old_before[i + 1] = old_before[i] + usize::from(l.op != DiffOp::Insert);
            new_before[i + 1] = new_before[i] + usize::from(l.op != DiffOp::Delete);
        }
        ranges
            .into_iter()
            .map(|r| {
                let old_len = old_before[r.end] - old_before[r.start];
                let new_len = new_before[r.end] - new_before[r.start];
                DiffHunk {
                    old_start: old_before[r.start] + usize::from(old_len > 0),
                    old_len,
                    new_start: new_before[r.start] + usize::from(new_len > 0),
                    new_len,
                    lines: r,
                }
            })
            .collect()
    }

    /// Unified patch text (`@@` headers, ` `/`-`/`+` prefixed lines), without file headers.
    pub fn unified(&self, context: usize) -> String {
        let mut s = String::new();
        for h in self.hunks(context) {
            s.push_str(&format!("@@ -{},{} +{},{} @@\n", h.old_start, h.old_len, h.new_start, h.new_len));
            for l in &self.lines[h.lines] {
                s.push(match l.op {
                    DiffOp::Equal => ' ',
                    DiffOp::Delete => '-',
                    DiffOp::Insert => '+',
                });
                s.push_str(&l.text);
                s.push('\n');
            }
        }
        s
    }
}

/// Shortest edit script (Myers) after trimming the common prefix and suffix.
fn edit_script(a: &[u32], b: &[u32]) -> Vec<DiffOp> {
    let pre = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let suf = a[pre..].iter().rev().zip(b[pre..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (ma, mb) = (&a[pre..a.len() - suf], &b[pre..b.len() - suf]);
    let mut ops = vec![DiffOp::Equal; pre];
    ops.extend(myers(ma, mb).unwrap_or_else(|| {
        let mut v = vec![DiffOp::Delete; ma.len()];
        v.extend(std::iter::repeat_n(DiffOp::Insert, mb.len()));
        v
    }));
    ops.extend(std::iter::repeat_n(DiffOp::Equal, suf));
    ops
}

/// Myers' O(ND) diff; `None` when more than [`DIFF_MAX_EDITS`] edits are needed.
fn myers(a: &[u32], b: &[u32]) -> Option<Vec<DiffOp>> {
    let (n, m) = (a.len() as i64, b.len() as i64);
    let max = (n + m) as usize;
    if max == 0 {
        return Some(Vec::new());
    }
    let off = max as i64 + 1;
    let mut v = vec![0i64; 2 * max + 3];
    // trace[d] holds V[-d..=d] after round d.
    let mut trace: Vec<Vec<i64>> = Vec::new();
    for d in 0..=(max.min(DIFF_MAX_EDITS) as i64) {
        let mut k = -d;
        let mut done = false;
        while k <= d {
            let mut x = if k == -d || (k != d && v[(off + k - 1) as usize] < v[(off + k + 1) as usize]) {
                v[(off + k + 1) as usize]
            } else {
                v[(off + k - 1) as usize] + 1
            };
            let mut y = x - k;
            while x < n && y < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            v[(off + k) as usize] = x;
            if x >= n && y >= m {
                done = true;
                break;
            }
            k += 2;
        }
        trace.push(v[(off - d) as usize..=(off + d) as usize].to_vec());
        if done {
            return Some(backtrack(&trace, n, m));
        }
    }
    None
}

fn backtrack(trace: &[Vec<i64>], n: i64, m: i64) -> Vec<DiffOp> {
    let at = |d: i64, k: i64| trace[d as usize][(k + d) as usize];
    let (mut x, mut y) = (n, m);
    let mut out = Vec::new();
    for d in (1..trace.len() as i64).rev() {
        let k = x - y;
        let prev_k = if k == -d || (k != d && at(d - 1, k - 1) < at(d - 1, k + 1)) { k + 1 } else { k - 1 };
        let px = at(d - 1, prev_k);
        let py = px - prev_k;
        while x > px && y > py {
            out.push(DiffOp::Equal);
            x -= 1;
            y -= 1;
        }
        out.push(if x == px { DiffOp::Insert } else { DiffOp::Delete });
        x = px;
        y = py;
    }
    out.extend(std::iter::repeat_n(DiffOp::Equal, x as usize));
    out.reverse();
    out
}

/// Pairs the i-th deleted with the i-th inserted line of every change block and marks the part
/// between their common prefix and suffix.
fn mark_intraline(lines: &mut [DiffLine]) {
    let mut i = 0;
    while i < lines.len() {
        if lines[i].op == DiffOp::Equal {
            i += 1;
            continue;
        }
        let start = i;
        while i < lines.len() && lines[i].op != DiffOp::Equal {
            i += 1;
        }
        let dels: Vec<usize> = (start..i).filter(|&j| lines[j].op == DiffOp::Delete).collect();
        let ins: Vec<usize> = (start..i).filter(|&j| lines[j].op == DiffOp::Insert).collect();
        for (&d, &n) in dels.iter().zip(&ins) {
            let (a, b) = (&lines[d].text, &lines[n].text);
            let pre: usize = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).map(|(c, _)| c.len_utf8()).sum();
            let max_suf = a.len().min(b.len()) - pre;
            let suf: usize = a[pre..]
                .chars()
                .rev()
                .zip(b[pre..].chars().rev())
                .take_while(|(x, y)| x == y)
                .map(|(c, _)| c.len_utf8())
                .sum::<usize>()
                .min(max_suf);
            if pre + suf == 0 {
                continue;
            }
            let (ea, eb) = ((pre, a.len() - suf), (pre, b.len() - suf));
            lines[d].emph = (ea.0 < ea.1).then_some(ea);
            lines[n].emph = (eb.0 < eb.1).then_some(eb);
        }
    }
}

/// Layout of a [`DiffView`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DiffMode {
    /// Old on the left, new on the right, changes aligned.
    #[default]
    SideBySide,
    /// One column with `-` / `+` lines.
    Unified,
}

/// Builder for a diff viewer.
pub struct DiffView {
    old: String,
    new: String,
    mode: DiffMode,
    context: usize,
    height: Option<f32>,
}

impl DiffView {
    /// Diffs `old` against `new`.
    pub fn new(old: impl Into<String>, new: impl Into<String>) -> Self {
        DiffView { old: old.into(), new: new.into(), mode: DiffMode::SideBySide, context: 3, height: None }
    }

    /// Diffs pretty-printed (`{:#?}`) values: a structured state diff (e.g. two models).
    pub fn debug(old: &impl Debug, new: &impl Debug) -> Self {
        Self::new(format!("{old:#?}"), format!("{new:#?}"))
    }

    /// Side-by-side (default) or unified.
    pub fn mode(mut self, mode: DiffMode) -> Self {
        self.mode = mode;
        self
    }

    /// Unchanged lines kept around changes; longer unchanged runs fold. Default 3.
    pub fn context(mut self, lines: usize) -> Self {
        self.context = lines;
        self
    }

    /// Fixed height instead of growing.
    pub fn height(mut self, h: f32) -> Self {
        self.height = Some(h);
        self
    }

    fn props(&self) -> u64 {
        let mut h = DefaultHasher::new();
        (&self.old, &self.new, self.mode, self.context, self.height.map(f32::to_bits)).hash(&mut h);
        h.finish()
    }

    /// Adds the viewer under `parent`.
    pub fn add<Msg: 'static>(self, ui: &mut Ui<Msg>, parent: NodeId) -> NodeId {
        let diff = TextDiff::new(&self.old, &self.new);
        let rh = row_height(&ui.env);
        let digits = diff.lines.iter().filter_map(|l| l.old_no.max(l.new_no)).max().unwrap_or(1).to_string().len();
        let num_w = text_width(&ui.env, &"0".repeat(digits.max(2))) + 12.0;
        let height = self.height;
        let style = if height.is_some() { Style::leaf().shrink(0.0) } else { Style::leaf().grow(1.0) };
        let mut w = DiffWidget {
            diff,
            mode: self.mode,
            context: self.context,
            expanded: HashSet::new(),
            rows: Vec::new(),
            changes: Vec::new(),
            current: None,
            scroll: 0.0,
            scroll_x: 0.0,
            rh,
            num_w,
            rect: Cell::new(Rect::new(0.0, 0.0, 0.0, 0.0)),
        };
        w.rebuild_rows();
        ui.add_widget(parent, style, w, move |_| Size::new(320.0, height.unwrap_or(240.0)))
    }

    /// The viewer as a view; rebuilt when the texts or options change, keeping scroll, folds
    /// and the current change.
    pub fn view<Msg: 'static>(self, key: impl Into<Key>) -> View<Msg> {
        View::leaf(key, self.props(), move |ui, parent| self.add(ui, parent))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Row {
    /// Unified: one line.
    Uni(usize),
    /// Side by side: old line, new line.
    Split(Option<usize>, Option<usize>),
    /// Hidden unchanged lines `start..end` (indices into `lines`).
    Fold { start: usize, end: usize },
}

struct DiffWidget {
    diff: TextDiff,
    mode: DiffMode,
    context: usize,
    /// Start indices of folds the user opened.
    expanded: HashSet<usize>,
    rows: Vec<Row>,
    /// First row of every change block.
    changes: Vec<usize>,
    current: Option<usize>,
    scroll: f32,
    scroll_x: f32,
    rh: f32,
    num_w: f32,
    rect: Cell<Rect>,
}

struct SavedDiff {
    expanded: HashSet<usize>,
    current: Option<usize>,
    scroll: f32,
    scroll_x: f32,
}

const SCROLLBAR_W: f32 = 12.0;
const SIGN_W: f32 = 16.0;
const TAB: &str = "    ";

impl DiffWidget {
    fn rebuild_rows(&mut self) {
        let lines = &self.diff.lines;
        let n = lines.len();
        let c = self.context;
        let mut rows = Vec::with_capacity(n);
        let mut changes = Vec::new();
        let any_change = !self.diff.is_identical();
        let mut i = 0;
        while i < n {
            if lines[i].op == DiffOp::Equal {
                let s = i;
                while i < n && lines[i].op == DiffOp::Equal {
                    i += 1;
                }
                // Keep `c` lines next to changes; fold the middle when it hides at least 2 lines.
                let keep_head = if s == 0 { 0 } else { c };
                let keep_tail = if i == n { 0 } else { c };
                let (fs, fe) = (s + keep_head, i.saturating_sub(keep_tail));
                let fold = any_change && fe > fs + 1 && !self.expanded.contains(&fs);
                for j in s..i {
                    if fold && j == fs {
                        rows.push(Row::Fold { start: fs, end: fe });
                    }
                    if fold && (fs..fe).contains(&j) {
                        continue;
                    }
                    rows.push(match self.mode {
                        DiffMode::Unified => Row::Uni(j),
                        DiffMode::SideBySide => Row::Split(Some(j), Some(j)),
                    });
                }
            } else {
                let s = i;
                while i < n && lines[i].op != DiffOp::Equal {
                    i += 1;
                }
                changes.push(rows.len());
                match self.mode {
                    DiffMode::Unified => rows.extend((s..i).map(Row::Uni)),
                    DiffMode::SideBySide => {
                        let dels: Vec<usize> = (s..i).filter(|&j| lines[j].op == DiffOp::Delete).collect();
                        let ins: Vec<usize> = (s..i).filter(|&j| lines[j].op == DiffOp::Insert).collect();
                        for k in 0..dels.len().max(ins.len()) {
                            rows.push(Row::Split(dels.get(k).copied(), ins.get(k).copied()));
                        }
                    }
                }
            }
        }
        self.rows = rows;
        self.changes = changes;
    }

    fn view_h(&self) -> f32 {
        self.rect.get().h
    }

    fn max_scroll(&self) -> f32 {
        (self.rows.len() as f32 * self.rh - self.view_h()).max(0.0)
    }

    fn set_scroll(&mut self, s: f32) -> bool {
        let new = s.clamp(0.0, self.max_scroll());
        let changed = new != self.scroll;
        self.scroll = new;
        changed
    }

    /// Scrolls change block `i` near the top and makes it current.
    fn go_to_change(&mut self, i: usize) {
        self.current = Some(i);
        let row = self.changes[i] as f32;
        self.set_scroll((row - 2.0).max(0.0) * self.rh);
    }

    /// Change block containing `row` (rows between blocks belong to none).
    fn change_of(&self, row: usize) -> Option<usize> {
        let i = self.changes.partition_point(|&c| c <= row).checked_sub(1)?;
        let is_change = |r: usize| match self.rows.get(r) {
            Some(Row::Uni(j)) => self.diff.lines[*j].op != DiffOp::Equal,
            Some(Row::Split(a, b)) => a != b,
            _ => false,
        };
        (self.changes[i]..=row).all(is_change).then_some(i)
    }

    fn line_bg(&self, env: &Env, op: DiffOp) -> Option<Color> {
        let p = &env.theme.palette;
        match op {
            DiffOp::Equal => None,
            DiffOp::Delete => Some(p.error.with_alpha(45)),
            DiffOp::Insert => Some(p.success.with_alpha(45)),
        }
    }

    /// One side of a row: number gutter, sign, text with the intra-line range highlighted.
    fn paint_cell(&self, env: &Env, cell: Rect, line: Option<usize>, show: (bool, bool), out: &mut DisplayList) {
        let p = &env.theme.palette;
        let Some(j) = line else {
            out.push(DrawCmd::fill(cell, p.panel.with_alpha(160)));
            return;
        };
        let l = &self.diff.lines[j];
        if let Some(bg) = self.line_bg(env, l.op) {
            out.push(DrawCmd::fill(cell, bg));
        }
        let ty = cell.y + (self.rh - row_height(env)) / 2.0 + 1.0;
        let mut x = cell.x;
        let num = |n: Option<usize>, x: f32, out: &mut DisplayList| {
            if let Some(n) = n {
                let s = n.to_string();
                push_text(env, &s, Point::new(x + self.num_w - 6.0 - text_width(env, &s), ty), p.text_muted, out);
            }
        };
        if show.0 {
            num(l.old_no, x, out);
            x += self.num_w;
        }
        if show.1 {
            num(l.new_no, x, out);
            x += self.num_w;
        }
        let sign = match l.op {
            DiffOp::Equal => "",
            DiffOp::Delete => "-",
            DiffOp::Insert => "+",
        };
        let sc = if l.op == DiffOp::Delete { p.error } else { p.success };
        push_text(env, sign, Point::new(x + 4.0, ty), sc, out);
        x += SIGN_W;
        let text_clip = Rect::new(x, cell.y, (cell.x + cell.w - x).max(0.0), cell.h);
        out.push(DrawCmd::ClipPush(text_clip));
        let tx = x - self.scroll_x;
        let shown = l.text.replace('\t', TAB);
        if let Some((a, b)) = l.emph {
            let pre = l.text[..a].replace('\t', TAB);
            let mid = l.text[a..b].replace('\t', TAB);
            let x0 = tx + advance(env, &pre);
            let strong = if l.op == DiffOp::Delete { p.error } else { p.success };
            out.push(DrawCmd::fill(Rect::new(x0, cell.y + 2.0, advance(env, &mid).max(2.0), cell.h - 4.0), strong.with_alpha(90)));
        }
        push_text(env, &shown, Point::new(tx, ty), p.text, out);
        out.push(DrawCmd::ClipPop);
    }

    fn paint_fold(&self, env: &Env, r: Rect, start: usize, end: usize, out: &mut DisplayList) {
        let p = &env.theme.palette;
        out.push(DrawCmd::fill(r, p.panel));
        let s = format!("··· {} unchanged lines", end - start);
        let ty = r.y + (self.rh - row_height(env)) / 2.0 + 1.0;
        push_text(env, &s, Point::new(r.x + self.num_w + SIGN_W, ty), p.accent, out);
    }
}

impl<Msg: 'static> Widget<Msg> for DiffWidget {
    fn paint(&self, env: &Env, rect: Rect, state: WidgetState, out: &mut DisplayList) {
        self.rect.set(rect);
        let p = &env.theme.palette;
        out.push(DrawCmd::ClipPush(rect));
        out.push(DrawCmd::fill(rect, p.document));
        let body_w = (rect.w - SCROLLBAR_W).max(0.0);
        let first = (self.scroll / self.rh).floor() as usize;
        let count = (rect.h / self.rh).ceil() as usize + 1;
        let half = (body_w / 2.0).floor();
        for (ri, row) in self.rows.iter().enumerate().skip(first).take(count) {
            let y = rect.y + ri as f32 * self.rh - self.scroll;
            let r = Rect::new(rect.x, y, body_w, self.rh);
            match *row {
                Row::Fold { start, end } => self.paint_fold(env, r, start, end, out),
                Row::Uni(j) => self.paint_cell(env, r, Some(j), (true, true), out),
                Row::Split(a, b) => {
                    self.paint_cell(env, Rect::new(r.x, y, half - 1.0, self.rh), a, (true, false), out);
                    self.paint_cell(env, Rect::new(r.x + half, y, body_w - half, self.rh), b, (false, true), out);
                }
            }
            if self.current.is_some() && self.change_of(ri) == self.current {
                out.push(DrawCmd::fill(Rect::new(rect.x, y, 3.0, self.rh), p.accent));
            }
        }
        if self.mode == DiffMode::SideBySide {
            out.push(DrawCmd::fill(Rect::new(rect.x + half - 1.0, rect.y, 1.0, rect.h), p.line));
        }

        // Scrollbar track with a change map and the thumb.
        let track = Rect::new(rect.x + body_w, rect.y, SCROLLBAR_W, rect.h);
        out.push(DrawCmd::fill(track, p.panel));
        let total = (self.rows.len() as f32 * self.rh).max(1.0);
        let mut last_y = f32::NEG_INFINITY;
        for &c in &self.changes {
            let y = (rect.y + c as f32 * self.rh / total * rect.h).round();
            if y - last_y < 2.0 {
                continue;
            }
            last_y = y;
            let color = match self.rows[c] {
                Row::Uni(j) if self.diff.lines[j].op == DiffOp::Delete => p.error,
                Row::Split(Some(_), None) => p.error,
                Row::Split(Some(_), Some(_)) => p.warning,
                _ => p.success,
            };
            out.push(DrawCmd::fill(Rect::new(track.x + 2.0, y, SCROLLBAR_W - 4.0, 2.0), color));
        }
        if total > rect.h {
            let th = (rect.h / total * rect.h).max(16.0);
            let ty = rect.y + self.scroll / self.max_scroll().max(1.0) * (rect.h - th);
            out.push(DrawCmd::Rect {
                rect: Rect::new(track.x + 1.0, ty, SCROLLBAR_W - 2.0, th),
                fill: p.text_muted.with_alpha(70),
                border: None,
                chamfer: env.theme.chamfer_small(),
                shadow: None,
            });
        }
        if state.focused() {
            out.push(DrawCmd::Rect {
                rect,
                fill: Color::TRANSPARENT,
                border: Some(Border { width: 1.0, color: p.focus }),
                chamfer: 0.0,
                shadow: None,
            });
        }
        out.push(DrawCmd::ClipPop);
    }

    fn focusable(&self) -> bool {
        true
    }

    fn press(&mut self, _env: &Env, rect: Rect, pos: Point, _clicks: u32, _sink: &MsgSink<Msg>) {
        let local = Point::new(pos.x - rect.x, pos.y - rect.y);
        if local.x >= rect.w - SCROLLBAR_W {
            // Jump: centre the clicked spot of the track.
            let total = self.rows.len() as f32 * self.rh;
            self.set_scroll(local.y / rect.h * total - rect.h / 2.0);
            return;
        }
        let ri = ((local.y + self.scroll) / self.rh) as usize;
        match self.rows.get(ri) {
            Some(Row::Fold { start, .. }) => {
                self.expanded.insert(*start);
                self.rebuild_rows();
            }
            Some(_) => self.current = self.change_of(ri).or(self.current),
            None => {}
        }
    }

    fn wheel(&mut self, env: &Env, _rect: Rect, dx: f32, dy: f32) -> bool {
        if env.modifiers().shift || dx != 0.0 {
            let d = if dx != 0.0 { dx } else { dy };
            let old = self.scroll_x;
            self.scroll_x = (self.scroll_x - d).max(0.0);
            return old != self.scroll_x;
        }
        self.set_scroll(self.scroll - dy)
    }

    fn key(&mut self, code: &str, mods: Modifiers, _sink: &MsgSink<Msg>) -> bool {
        if mods.ctrl || mods.alt {
            return false;
        }
        let page = (self.view_h() - self.rh).max(self.rh);
        match code {
            "ArrowDown" => {
                self.set_scroll(self.scroll + self.rh);
            }
            "ArrowUp" => {
                self.set_scroll(self.scroll - self.rh);
            }
            "PageDown" | " " => {
                self.set_scroll(self.scroll + page);
            }
            "PageUp" => {
                self.set_scroll(self.scroll - page);
            }
            "Home" => {
                self.set_scroll(0.0);
                self.scroll_x = 0.0;
            }
            "End" => {
                self.set_scroll(f32::MAX);
            }
            "ArrowRight" => self.scroll_x += 40.0,
            "ArrowLeft" => self.scroll_x = (self.scroll_x - 40.0).max(0.0),
            "n" | "N" | "F7" if !self.changes.is_empty() => {
                let back = code == "N" || (code == "F7" && mods.shift);
                let n = self.changes.len();
                let next = match (self.current, back) {
                    (None, false) => 0,
                    (None, true) => n - 1,
                    (Some(c), false) => (c + 1).min(n - 1),
                    (Some(c), true) => c.saturating_sub(1),
                };
                self.go_to_change(next);
            }
            "p" | "P" if !self.changes.is_empty() => {
                let prev = self.current.map_or(self.changes.len() - 1, |c| c.saturating_sub(1));
                self.go_to_change(prev);
            }
            "e" | "E" => {
                let folds: Vec<usize> =
                    self.rows.iter().filter_map(|r| if let Row::Fold { start, .. } = r { Some(*start) } else { None }).collect();
                if folds.is_empty() {
                    return false;
                }
                self.expanded.extend(folds);
                self.rebuild_rows();
            }
            "c" | "C" if !self.expanded.is_empty() => {
                self.expanded.clear();
                self.rebuild_rows();
                self.set_scroll(self.scroll);
            }
            _ => return false,
        }
        true
    }

    fn a11y(&self) -> Option<A11y> {
        let first = (self.scroll / self.rh).floor() as usize;
        let shown = ((self.view_h() / self.rh).floor() as usize).max(1);
        let last = (first + shown).min(self.rows.len());
        let cur = self.current.map_or(String::new(), |c| format!(", at change {} of {}", c + 1, self.changes.len()));
        Some(A11y::new(Role::Generic, "Diff").value(format!(
            "+{} -{}, {} changes{}, rows {}-{} of {}",
            self.diff.added(),
            self.diff.removed(),
            self.changes.len(),
            cur,
            if self.rows.is_empty() { 0 } else { first + 1 },
            last,
            self.rows.len()
        )))
    }

    fn save_state(&self) -> Option<Box<dyn Any>> {
        Some(Box::new(SavedDiff { expanded: self.expanded.clone(), current: self.current, scroll: self.scroll, scroll_x: self.scroll_x }))
    }

    fn load_state(&mut self, state: Box<dyn Any>) {
        if let Ok(s) = state.downcast::<SavedDiff>() {
            self.expanded = s.expanded;
            self.rebuild_rows();
            self.current = s.current.filter(|c| *c < self.changes.len());
            self.scroll = s.scroll;
            self.scroll_x = s.scroll_x;
        }
    }
}

/// Pen advance of `s`, trailing spaces included (layout widths trim them).
fn advance(env: &Env, s: &str) -> f32 {
    if s.is_empty() {
        return 0.0;
    }
    text_width(env, &format!("{s}|")) - text_width(env, "|")
}
