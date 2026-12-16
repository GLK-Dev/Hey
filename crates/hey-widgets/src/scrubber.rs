// Copyright (c) Vitaly Golik (mjojo)

//! `TimelineScrubber`: a zoomable, multi-track time ruler with a draggable playhead. Tracks show
//! keyframes, telemetry curves or labelled spans; dragging snaps magnetically onto keyframes and
//! span edges. With [`TimeUnit::Steps`] and [`TimelineScrubber::history`] it is a visual
//! front-end for `App::time_travel` (seek events carry the snapshot index).
//!
//! The app owns the playhead (it gets [`TimelineScrubber::on_seek`] while dragging); the visible
//! window (zoom and scroll) is widget state that survives rebuilds and follows the playhead.

use crate::a11y::{A11y, Role};
use crate::overlay::{push_text, row_height, text_width};
use crate::ui::{Env, Ui, Widget};
use crate::view::View;
use hey_core::{Callback, Color, Key, Modifiers, MsgSink, NodeId, Point, Rect, Size};
use hey_draw::{Border, DisplayList, DrawCmd};
use hey_layout::Style;
use hey_style::WidgetState;
use std::any::Any;
use std::cell::Cell;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

/// Minimum height of the time ruler on top (it grows with the font).
pub const RULER_H: f32 = 26.0;
/// Minimum height of one track row (it grows with the font).
pub const TRACK_H: f32 = 30.0;
/// How close (in px) the dragged playhead must come to a keyframe or span edge to snap onto it.
pub const SCRUB_SNAP_PX: f32 = 6.0;

const MIN_TICK_PX: f32 = 90.0;

/// What one unit of time on a [`TimelineScrubber`] means.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum TimeUnit {
    /// Milliseconds (continuous, rounded to whole ms).
    #[default]
    Millis,
    /// Frame numbers at the given rate (seeks land on whole frames).
    Frames(f32),
    /// Discrete steps such as recorded messages (seeks land on whole steps; labels read `#n`).
    Steps,
}

impl TimeUnit {
    fn discrete(self) -> bool {
        !matches!(self, TimeUnit::Millis)
    }

    fn round(self, t: f64) -> f64 {
        t.round()
    }

    /// Default arrow-key step for a ruler whose ticks are `tick` apart.
    fn key_step(self, tick: f64) -> f64 {
        if self.discrete() {
            1.0
        } else {
            (tick / 10.0).max(1.0)
        }
    }

    /// Ruler label at `t` for ticks `step` apart.
    fn label(self, t: f64, step: f64) -> String {
        match self {
            TimeUnit::Millis if step >= 1000.0 => format!("{}s", (t / 1000.0).round()),
            TimeUnit::Millis if step >= 100.0 => format!("{:.1}s", t / 1000.0),
            TimeUnit::Millis if step >= 10.0 => format!("{:.2}s", t / 1000.0),
            TimeUnit::Millis => format!("{t:.0}ms"),
            TimeUnit::Frames(_) => format!("{t:.0}"),
            TimeUnit::Steps => format!("#{t:.0}"),
        }
    }

    /// Playhead label (more precise than ruler labels).
    fn readout(self, t: f64) -> String {
        match self {
            TimeUnit::Millis => format!("{:.3}s", t / 1000.0),
            TimeUnit::Frames(fps) if fps > 0.0 => format!("f{t:.0} · {:.2}s", t / fps as f64),
            TimeUnit::Frames(_) => format!("f{t:.0}"),
            TimeUnit::Steps => format!("#{t:.0}"),
        }
    }
}

/// A labelled time range on a span track.
#[derive(Clone, Debug, PartialEq)]
pub struct TimeSpan {
    /// Start time.
    pub start: f64,
    /// End time (`>= start`).
    pub end: f64,
    /// Text drawn inside the span.
    pub label: String,
}

impl TimeSpan {
    /// A span from `start` to `end` (swapped when reversed).
    pub fn new(start: f64, end: f64, label: impl Into<String>) -> Self {
        TimeSpan { start: start.min(end), end: start.max(end), label: label.into() }
    }
}

/// Content of a [`TimelineTrack`].
#[derive(Clone, Debug, PartialEq)]
pub enum TrackData {
    /// Keyframe times (sorted).
    Keys(Vec<f64>),
    /// Telemetry samples `(time, value)` (sorted by time), drawn as a curve scaled to the row.
    Values(Vec<(f64, f32)>),
    /// Labelled ranges (sorted by start).
    Spans(Vec<TimeSpan>),
}

/// One row of a [`TimelineScrubber`].
#[derive(Clone, Debug, PartialEq)]
pub struct TimelineTrack {
    /// Name shown in the left column.
    pub name: String,
    /// What the row shows.
    pub data: TrackData,
}

impl TimelineTrack {
    /// A keyframe track (diamonds, snapping targets).
    pub fn keys(name: impl Into<String>, times: impl IntoIterator<Item = f64>) -> Self {
        let mut v: Vec<f64> = times.into_iter().filter(|t| t.is_finite()).collect();
        v.sort_by(f64::total_cmp);
        TimelineTrack { name: name.into(), data: TrackData::Keys(v) }
    }

    /// A telemetry track: a curve over `(time, value)` samples.
    pub fn values(name: impl Into<String>, samples: impl IntoIterator<Item = (f64, f32)>) -> Self {
        let mut v: Vec<(f64, f32)> = samples.into_iter().filter(|(t, y)| t.is_finite() && y.is_finite()).collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        TimelineTrack { name: name.into(), data: TrackData::Values(v) }
    }

    /// A span track: labelled ranges (their edges are snapping targets).
    pub fn spans(name: impl Into<String>, spans: impl IntoIterator<Item = TimeSpan>) -> Self {
        let mut v: Vec<TimeSpan> = spans.into_iter().filter(|s| s.start.is_finite() && s.end.is_finite()).collect();
        v.sort_by(|a, b| a.start.total_cmp(&b.start));
        TimelineTrack { name: name.into(), data: TrackData::Spans(v) }
    }

    /// Times the playhead snaps to and `,` / `.` jump between.
    fn marks(&self, out: &mut Vec<f64>) {
        match &self.data {
            TrackData::Keys(k) => out.extend_from_slice(k),
            TrackData::Values(_) => {}
            TrackData::Spans(s) => out.extend(s.iter().flat_map(|s| [s.start, s.end])),
        }
    }
}

/// Builder for a timeline scrubber.
pub struct TimelineScrubber<Msg> {
    duration: f64,
    playhead: f64,
    tracks: Vec<TimelineTrack>,
    unit: TimeUnit,
    snap: bool,
    on_seek: Option<Callback<Msg, f64>>,
    width: Option<f32>,
}

impl<Msg: 'static> TimelineScrubber<Msg> {
    /// A scrubber over `0..=duration` with the playhead at `playhead`.
    pub fn new(duration: f64, playhead: f64) -> Self {
        let duration = if duration.is_finite() { duration.max(0.0) } else { 0.0 };
        TimelineScrubber {
            duration,
            playhead: if playhead.is_finite() { playhead.clamp(0.0, duration) } else { 0.0 },
            tracks: Vec::new(),
            unit: TimeUnit::Millis,
            snap: true,
            on_seek: None,
            width: None,
        }
    }

    /// A time-travel scrubber: `len` recorded messages (one keyframe each, `0` is the initial
    /// model) with the cursor at `cursor`. Seek events carry the snapshot index for
    /// `Runtime::seek`.
    pub fn history(len: usize, cursor: usize) -> Self {
        Self::new(len as f64, cursor.min(len) as f64)
            .unit(TimeUnit::Steps)
            .track(TimelineTrack::keys("Messages", (0..=len).map(|i| i as f64)))
    }

    /// Adds a track row.
    pub fn track(mut self, t: TimelineTrack) -> Self {
        self.tracks.push(t);
        self
    }

    /// Adds several track rows.
    pub fn tracks(mut self, t: impl IntoIterator<Item = TimelineTrack>) -> Self {
        self.tracks.extend(t);
        self
    }

    /// Unit of time (labels, rounding and key steps). Default [`TimeUnit::Millis`].
    pub fn unit(mut self, unit: TimeUnit) -> Self {
        self.unit = unit;
        self
    }

    /// Magnetic snapping onto keyframes and span edges while dragging (default on; Alt bypasses).
    pub fn snap(mut self, on: bool) -> Self {
        self.snap = on;
        self
    }

    /// Receives the new playhead time while scrubbing and on keyboard moves.
    pub fn on_seek(mut self, cb: Callback<Msg, f64>) -> Self {
        self.on_seek = Some(cb);
        self
    }

    /// Fixed width instead of growing.
    pub fn width(mut self, w: f32) -> Self {
        self.width = Some(w);
        self
    }

    fn props(&self) -> u64 {
        let mut h = DefaultHasher::new();
        (self.duration.to_bits(), self.playhead.to_bits(), self.snap, self.width.map(f32::to_bits)).hash(&mut h);
        match self.unit {
            TimeUnit::Millis => 0u32.hash(&mut h),
            TimeUnit::Frames(f) => (1u32, f.to_bits()).hash(&mut h),
            TimeUnit::Steps => 2u32.hash(&mut h),
        }
        for t in &self.tracks {
            t.name.hash(&mut h);
            match &t.data {
                TrackData::Keys(k) => k.iter().for_each(|x| x.to_bits().hash(&mut h)),
                TrackData::Values(v) => v.iter().for_each(|(x, y)| (x.to_bits(), y.to_bits()).hash(&mut h)),
                TrackData::Spans(s) => s.iter().for_each(|s| (s.start.to_bits(), s.end.to_bits(), &s.label).hash(&mut h)),
            }
        }
        h.finish()
    }

    /// Adds the scrubber under `parent`.
    pub fn add(self, ui: &mut Ui<Msg>, parent: NodeId) -> NodeId {
        let env = &ui.env;
        let name_w = self.tracks.iter().map(|t| text_width(env, &t.name)).fold(0.0f32, f32::max);
        let name_w = if self.tracks.is_empty() { 0.0 } else { (name_w + 2.0 * env.theme.space(8.0)).clamp(64.0, 220.0) };
        let mut marks = Vec::new();
        for t in &self.tracks {
            t.marks(&mut marks);
        }
        marks.sort_by(f64::total_cmp);
        marks.dedup();
        let text_h = row_height(env) - 2.0 * env.theme.space(4.0);
        let ruler_h = RULER_H.max((text_h + 2.0 * env.theme.space(4.0)).ceil());
        let track_h = TRACK_H.max((text_h + 2.0 * env.theme.space(7.0)).ceil());
        let h = ruler_h + track_h * self.tracks.len() as f32;
        let width = self.width;
        let style = if width.is_some() { Style::leaf() } else { Style::leaf().grow(1.0) }.shrink(0.0);
        let span = self.duration.max(min_span(self.unit, self.duration));
        let w = ScrubWidget {
            duration: self.duration,
            playhead: self.playhead,
            tracks: self.tracks,
            marks,
            unit: self.unit,
            snap: self.snap,
            on_seek: self.on_seek,
            name_w,
            ruler_h,
            track_h,
            text_h,
            win: Window { start: 0.0, span },
            scrubbing: false,
            hover: None,
            rect: Cell::new(Rect::new(0.0, 0.0, 0.0, 0.0)),
        };
        ui.add_widget(parent, style, w, move |_| Size::new(width.unwrap_or(320.0), h))
    }

    /// The scrubber as a view; rebuilt when the playhead, tracks or options change, keeping zoom
    /// and scroll (and an ongoing drag).
    pub fn view(self, key: impl Into<Key>) -> View<Msg> {
        View::leaf(key, self.props(), move |ui, parent| self.add(ui, parent))
    }
}

fn min_span(unit: TimeUnit, duration: f64) -> f64 {
    if unit.discrete() {
        4.0
    } else {
        (duration * 1e-4).max(10.0)
    }
}

/// Visible time window.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Window {
    start: f64,
    span: f64,
}

struct ScrubWidget<Msg> {
    duration: f64,
    playhead: f64,
    tracks: Vec<TimelineTrack>,
    /// Sorted snapping targets of all tracks.
    marks: Vec<f64>,
    unit: TimeUnit,
    snap: bool,
    on_seek: Option<Callback<Msg, f64>>,
    name_w: f32,
    ruler_h: f32,
    track_h: f32,
    /// Height of one line of text.
    text_h: f32,
    win: Window,
    scrubbing: bool,
    /// Pointer in widget-local coordinates.
    hover: Option<Point>,
    rect: Cell<Rect>,
}

struct SavedScrub {
    win: Window,
    scrubbing: bool,
}

/// `1, 2, 5 × 10^k` at least `raw`.
fn nice_step(raw: f64) -> f64 {
    if raw <= 0.0 || !raw.is_finite() {
        return 1.0;
    }
    let mag = 10f64.powf(raw.log10().floor());
    [1.0, 2.0, 5.0, 10.0].into_iter().map(|m| m * mag).find(|s| *s >= raw).unwrap_or(10.0 * mag)
}

fn track_color(env: &Env, i: usize) -> Color {
    let p = &env.theme.palette;
    [p.accent, p.success, p.focus, p.warning, p.media, p.error][i % 6]
}

impl<Msg: 'static> ScrubWidget<Msg> {
    fn time_w(&self, rect: Rect) -> f32 {
        (rect.w - self.name_w).max(1.0)
    }

    fn t_to_x(&self, rect: Rect, t: f64) -> f32 {
        self.name_w + ((t - self.win.start) / self.win.span) as f32 * self.time_w(rect)
    }

    fn x_to_t(&self, rect: Rect, x: f32) -> f64 {
        self.win.start + ((x - self.name_w) / self.time_w(rect)) as f64 * self.win.span
    }

    /// Ruler tick spacing for the current zoom.
    fn tick(&self, rect: Rect) -> f64 {
        let step = nice_step(MIN_TICK_PX as f64 * self.win.span / self.time_w(rect) as f64);
        if self.unit.discrete() {
            step.max(1.0)
        } else {
            step
        }
    }

    fn clamp_window(&mut self) {
        let min = min_span(self.unit, self.duration);
        self.win.span = self.win.span.clamp(min, self.duration.max(min));
        self.win.start = self.win.start.clamp(0.0, (self.duration - self.win.span).max(0.0));
    }

    /// Zooms by `factor` (> 1 zooms in) keeping time under local `x` fixed.
    fn zoom_at(&mut self, rect: Rect, factor: f64, x: f32) {
        let anchor = self.x_to_t(rect, x);
        let frac = ((x - self.name_w) / self.time_w(rect)) as f64;
        self.win.span /= factor;
        self.clamp_window();
        self.win.start = anchor - frac * self.win.span;
        self.clamp_window();
    }

    /// Scrolls so the playhead is visible (paging, not centering).
    fn follow(&mut self) {
        let end = self.win.start + self.win.span;
        if self.playhead < self.win.start || self.playhead > end {
            self.win.start = self.playhead - self.win.span * 0.1;
            self.clamp_window();
        }
    }

    /// Moves the playhead to `t` (rounded and clamped); emits when it changed.
    fn seek(&mut self, t: f64, sink: &MsgSink<Msg>) -> bool {
        let t = self.unit.round(t).clamp(0.0, self.duration);
        if t == self.playhead {
            return false;
        }
        self.playhead = t;
        if let Some(cb) = &self.on_seek {
            cb.emit(sink, t);
        }
        true
    }

    /// Time under local `x`, snapped onto a nearby mark unless Alt is held.
    fn scrub_target(&self, env: &Env, rect: Rect, x: f32) -> f64 {
        let t = self.x_to_t(rect, x);
        if !self.snap || env.modifiers().alt || self.marks.is_empty() {
            return t;
        }
        let i = self.marks.partition_point(|m| *m < t);
        let near = [i.checked_sub(1), Some(i)]
            .into_iter()
            .flatten()
            .filter_map(|j| self.marks.get(j))
            .min_by(|a, b| (*a - t).abs().total_cmp(&(*b - t).abs()));
        match near {
            Some(&m) if (self.t_to_x(rect, m) - x).abs() <= SCRUB_SNAP_PX => m,
            _ => t,
        }
    }

    fn paint_track(&self, env: &Env, rect: Rect, i: usize, row: Rect, out: &mut DisplayList) {
        let c = track_color(env, i);
        let (t0, t1) = (self.win.start, self.win.start + self.win.span);
        let x0 = rect.x;
        match &self.tracks[i].data {
            TrackData::Keys(keys) => {
                let a = keys.partition_point(|k| *k < t0);
                let b = keys.partition_point(|k| *k <= t1);
                let r = 5.0;
                let cy = row.y + row.h / 2.0;
                // Dense keys collapse to one diamond per pixel column.
                let mut last_x = f32::NEG_INFINITY;
                for &k in &keys[a..b] {
                    let x = (x0 + self.t_to_x(rect, k)).round();
                    if x - last_x < 1.0 {
                        continue;
                    }
                    last_x = x;
                    let on = k == self.playhead;
                    let rr = if on { r + 1.5 } else { r };
                    out.push(DrawCmd::Rect {
                        rect: Rect::new(x - rr, cy - rr, 2.0 * rr, 2.0 * rr),
                        fill: if on { env.theme.palette.text } else { c },
                        border: None,
                        chamfer: rr,
                        shadow: None,
                    });
                }
            }
            TrackData::Values(v) => {
                if v.is_empty() {
                    return;
                }
                let (lo, hi) = v.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(l, h), (_, y)| (l.min(*y), h.max(*y)));
                let range = (hi - lo).max(1e-6);
                let pad = 5.0;
                let y_of = |y: f32| row.y + row.h - pad - (y - lo) / range * (row.h - 2.0 * pad);
                let a = v.partition_point(|s| s.0 < t0).saturating_sub(1);
                let b = (v.partition_point(|s| s.0 <= t1) + 1).min(v.len());
                // Per pixel column min/max keeps the curve exact while bounding the command count.
                let mut cols: Vec<(f32, f32, f32, f32, f32)> = Vec::new(); // x, first, last, min, max
                for &(t, y) in &v[a..b] {
                    let x = (x0 + self.t_to_x(rect, t)).round();
                    let yy = y_of(y);
                    match cols.last_mut() {
                        Some(c) if c.0 == x => {
                            c.2 = yy;
                            c.3 = c.3.min(yy);
                            c.4 = c.4.max(yy);
                        }
                        _ => cols.push((x, yy, yy, yy, yy)),
                    }
                }
                for w in cols.windows(2) {
                    out.push(DrawCmd::Line { a: Point::new(w[0].0, w[0].2), b: Point::new(w[1].0, w[1].1), width: 1.5, color: c });
                }
                for col in &cols {
                    if col.4 - col.3 >= 1.0 {
                        out.push(DrawCmd::Line { a: Point::new(col.0, col.3), b: Point::new(col.0, col.4), width: 1.5, color: c });
                    }
                }
            }
            TrackData::Spans(spans) => {
                let pad = 4.0;
                for s in spans.iter().filter(|s| s.end >= t0 && s.start <= t1) {
                    let xa = x0 + self.t_to_x(rect, s.start).max(self.name_w - 2.0);
                    let xb = x0 + self.t_to_x(rect, s.end).min(rect.w + 2.0);
                    let r = Rect::new(xa, row.y + pad, (xb - xa).max(2.0), row.h - 2.0 * pad);
                    out.push(DrawCmd::Rect {
                        rect: r,
                        fill: c.with_alpha(70),
                        border: Some(Border { width: 1.0, color: c }),
                        chamfer: env.theme.chamfer_small().min(r.h / 2.0),
                        shadow: None,
                    });
                    if r.w > 24.0 && !s.label.is_empty() {
                        out.push(DrawCmd::ClipPush(r));
                        push_text(env, &s.label, Point::new(r.x + 6.0, r.y + (r.h - self.text_h) / 2.0), env.theme.palette.text, out);
                        out.push(DrawCmd::ClipPop);
                    }
                }
            }
        }
    }
}

impl<Msg: 'static> Widget<Msg> for ScrubWidget<Msg> {
    fn paint(&self, env: &Env, rect: Rect, state: WidgetState, out: &mut DisplayList) {
        self.rect.set(rect);
        let p = &env.theme.palette;
        out.push(DrawCmd::ClipPush(rect));
        out.push(DrawCmd::fill(rect, p.document));

        // Rows and names.
        for (i, t) in self.tracks.iter().enumerate() {
            let row = Rect::new(rect.x, rect.y + self.ruler_h + i as f32 * self.track_h, rect.w, self.track_h);
            if i % 2 == 1 {
                out.push(DrawCmd::fill(row, p.panel.with_alpha(120)));
            }
            out.push(DrawCmd::fill(Rect::new(row.x, row.y + row.h - 1.0, row.w, 1.0), p.line.with_alpha(120)));
            let name = Rect::new(rect.x, row.y, self.name_w, row.h);
            out.push(DrawCmd::ClipPush(name));
            push_text(env, &t.name, Point::new(name.x + env.theme.space(8.0), row.y + (row.h - self.text_h) / 2.0), p.text_muted, out);
            out.push(DrawCmd::ClipPop);
        }
        if self.name_w > 0.0 {
            out.push(DrawCmd::fill(Rect::new(rect.x + self.name_w - 1.0, rect.y, 1.0, rect.h), p.line));
        }

        // Ruler: major ticks with labels (and faint grid lines through the tracks), minor ticks.
        let ruler = Rect::new(rect.x, rect.y, rect.w, self.ruler_h);
        out.push(DrawCmd::fill(ruler, p.panel));
        out.push(DrawCmd::fill(Rect::new(rect.x, rect.y + self.ruler_h - 1.0, rect.w, 1.0), p.line));
        let tick = self.tick(rect);
        let minor = if self.unit.discrete() && tick < 5.0 { tick } else { tick / 5.0 };
        out.push(DrawCmd::ClipPush(Rect::new(rect.x + self.name_w, rect.y, self.time_w(rect), rect.h)));
        let end = self.win.start + self.win.span;
        let mut t = (self.win.start / minor).floor() * minor;
        let mut n = 0;
        while t <= end + minor && n < 2000 {
            let x = (rect.x + self.t_to_x(rect, t)).round();
            let major = ((t / tick).round() * tick - t).abs() < minor * 0.01;
            if major {
                out.push(DrawCmd::fill(Rect::new(x, rect.y + self.ruler_h * 0.45, 1.0, self.ruler_h * 0.55), p.text_muted));
                out.push(DrawCmd::fill(Rect::new(x, rect.y + self.ruler_h, 1.0, rect.h - self.ruler_h), p.line.with_alpha(80)));
                push_text(
                    env,
                    &self.unit.label(t, tick),
                    Point::new(x + 4.0, rect.y + (self.ruler_h - self.text_h) / 2.0 - 2.0),
                    p.text_muted,
                    out,
                );
            } else {
                out.push(DrawCmd::fill(Rect::new(x, rect.y + self.ruler_h * 0.75, 1.0, self.ruler_h * 0.25), p.line));
            }
            t += minor;
            n += 1;
        }

        for i in 0..self.tracks.len() {
            let row = Rect::new(rect.x, rect.y + self.ruler_h + i as f32 * self.track_h, rect.w, self.track_h);
            self.paint_track(env, rect, i, row, out);
        }

        // Hover guide and playhead.
        if let Some(h) = self.hover.filter(|h| h.x >= self.name_w && !self.scrubbing) {
            out.push(DrawCmd::fill(Rect::new(rect.x + h.x.round(), rect.y, 1.0, rect.h), p.text_muted.with_alpha(90)));
        }
        let px = (rect.x + self.t_to_x(rect, self.playhead)).round();
        out.push(DrawCmd::fill(Rect::new(px - 1.0, rect.y + self.ruler_h - 4.0, 2.0, rect.h - self.ruler_h + 4.0), p.accent));
        let label = self.unit.readout(self.playhead);
        let lw = text_width(env, &label) + 12.0;
        let right = rect.x + rect.w;
        let lx = if px + lw + 2.0 > right { px - lw } else { px };
        let pill = Rect::new(lx, rect.y + 2.0, lw, self.ruler_h - 6.0);
        let pill_ty = pill.y + (pill.h - self.text_h) / 2.0;
        out.push(DrawCmd::Rect { rect: pill, fill: p.accent, border: None, chamfer: env.theme.chamfer_small(), shadow: None });
        out.push(DrawCmd::ClipPush(pill));
        push_text(env, &label, Point::new(pill.x + 6.0, pill_ty), p.on_accent, out);
        out.push(DrawCmd::ClipPop);
        out.push(DrawCmd::ClipPop);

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

    fn pointer_move(&mut self, _env: &Env, rect: Rect, pos: Point) -> bool {
        let local = Point::new(pos.x - rect.x, pos.y - rect.y);
        let inside = local.x >= 0.0 && local.y >= 0.0 && local.x <= rect.w && local.y <= rect.h;
        let new = inside.then_some(local);
        let changed = new.map(|p| p.x) != self.hover.map(|p| p.x);
        self.hover = new;
        changed
    }

    fn press(&mut self, env: &Env, rect: Rect, pos: Point, _clicks: u32, sink: &MsgSink<Msg>) {
        let x = pos.x - rect.x;
        self.hover = Some(Point::new(x, pos.y - rect.y));
        if x < self.name_w {
            return;
        }
        self.scrubbing = true;
        let t = self.scrub_target(env, rect, x);
        self.seek(t, sink);
    }

    fn drag(&mut self, env: &Env, rect: Rect, pos: Point, sink: &MsgSink<Msg>) {
        if !self.scrubbing {
            return;
        }
        let x = (pos.x - rect.x).clamp(self.name_w, rect.w);
        self.hover = Some(Point::new(x, pos.y - rect.y));
        let t = self.scrub_target(env, rect, x);
        self.seek(t, sink);
    }

    fn release(&mut self, _env: &Env, _rect: Rect, _pos: Point, _sink: &MsgSink<Msg>) {
        self.scrubbing = false;
    }

    fn wheel(&mut self, env: &Env, rect: Rect, dx: f32, dy: f32) -> bool {
        if env.modifiers().ctrl {
            let x = self.hover.map_or(self.t_to_x(rect, self.playhead), |h| h.x.max(self.name_w));
            self.zoom_at(rect, (dy as f64 * 0.0025).exp(), x);
        } else {
            let px = if dx != 0.0 { dx } else { dy };
            self.win.start -= px as f64 * self.win.span / self.time_w(rect) as f64;
            self.clamp_window();
        }
        true
    }

    fn key(&mut self, code: &str, mods: Modifiers, sink: &MsgSink<Msg>) -> bool {
        let rect = self.rect.get();
        let step = self.unit.key_step(self.tick(rect)) * if mods.shift { 10.0 } else { 1.0 };
        let px = self.t_to_x(rect, self.playhead);
        match code {
            "ArrowLeft" => {
                self.seek(self.playhead - step, sink);
            }
            "ArrowRight" => {
                self.seek(self.playhead + step, sink);
            }
            "Home" => {
                self.seek(0.0, sink);
            }
            "End" => {
                self.seek(self.duration, sink);
            }
            "," | "PageUp" => {
                let i = self.marks.partition_point(|m| *m < self.playhead);
                let Some(&m) = i.checked_sub(1).and_then(|j| self.marks.get(j)) else { return false };
                self.seek(m, sink);
            }
            "." | "PageDown" => {
                let i = self.marks.partition_point(|m| *m <= self.playhead);
                let Some(&m) = self.marks.get(i) else { return false };
                self.seek(m, sink);
            }
            "+" | "=" => self.zoom_at(rect, 1.5, px),
            "-" => self.zoom_at(rect, 1.0 / 1.5, px),
            "0" => {
                self.win = Window { start: 0.0, span: self.duration };
                self.clamp_window();
            }
            _ => return false,
        }
        self.follow();
        true
    }

    fn a11y(&self) -> Option<A11y> {
        let end = self.win.start + self.win.span;
        Some(A11y::new(Role::Slider, "Timeline").range(0.0, self.duration, self.playhead).value(format!(
            "{}, {} tracks, view {}–{}",
            self.unit.readout(self.playhead),
            self.tracks.len(),
            self.unit.readout(self.win.start),
            self.unit.readout(end)
        )))
    }

    fn save_state(&self) -> Option<Box<dyn Any>> {
        Some(Box::new(SavedScrub { win: self.win, scrubbing: self.scrubbing }))
    }

    fn load_state(&mut self, state: Box<dyn Any>) {
        if let Ok(s) = state.downcast::<SavedScrub>() {
            self.win = s.win;
            self.scrubbing = s.scrubbing;
            self.clamp_window();
            if !self.scrubbing {
                self.follow();
            }
        }
    }
}
