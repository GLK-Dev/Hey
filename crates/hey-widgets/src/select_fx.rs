// Copyright (c) Vitaly Golik (mjojo)

//! Selection animation shared by [`crate::List`] and [`crate::Tabs`]: when the selected item
//! changes, the highlight moves in the theme's select style (`Theme::highlight.select`). Progress
//! comes from [`Env::clock_ms`], so every frame depends only on the ticks so far, and a zero
//! `select_ms` (reduced motion) makes the change instant.

use crate::ui::Env;
use hey_core::Rect;
use hey_style::{Easing, SelectStyle};
use std::cell::Cell;

/// Remembers which item the last paint highlighted and when the highlight started to move.
#[derive(Default)]
pub(crate) struct SelectFx {
    /// Item highlighted at the last paint.
    shown: Cell<Option<usize>>,
    /// Whether the widget has been painted; the first paint never animates.
    seen: Cell<bool>,
    /// Item the highlight is moving away from.
    prev: Cell<Option<usize>>,
    /// Clock value when the move started.
    start: Cell<f64>,
}

/// [`SelectFx`] state carried across a view rebuild, with items identified by `T`.
pub(crate) struct FxState<T> {
    shown: Option<T>,
    seen: bool,
    prev: Option<T>,
    start: f64,
}

/// Where to draw the selection highlight this frame.
pub(crate) struct Mark {
    /// The highlight rect, or `None` while it is hidden (the off phase of a blink).
    pub rect: Option<Rect>,
    /// Whether the newly selected item flashes (the last step of a stepped move).
    pub flash: bool,
}

impl SelectFx {
    fn animates(env: &Env) -> bool {
        let hl = &env.theme.highlight;
        hl.select != SelectStyle::Instant && hl.select_ms > 0.0
    }

    /// Progress of the running move from `prev`, if any.
    fn progress(&self, env: &Env) -> Option<(usize, f32)> {
        let prev = self.prev.get()?;
        if !Self::animates(env) {
            return None;
        }
        let t = ((env.clock_ms() - self.start.get()) / env.theme.highlight.select_ms as f64) as f32;
        (t < 1.0).then_some((prev, t.max(0.0)))
    }

    /// Records the item `current` highlighted by this paint and returns the running move as
    /// `(from item, progress 0..1)`, or `None` when the highlight rests on `current`.
    pub fn observe(&self, env: &Env, current: Option<usize>) -> Option<(usize, f32)> {
        if self.shown.get() != current {
            let from = if self.seen.get() { self.shown.get() } else { None };
            self.prev.set(from.filter(|_| current.is_some()));
            self.start.set(env.clock_ms());
            self.shown.set(current);
        }
        self.seen.set(true);
        current?;
        self.progress(env)
    }

    /// True while a move started by an earlier paint has not finished yet.
    pub fn transitioning(&self, env: &Env, current: Option<usize>) -> bool {
        current.is_some() && self.progress(env).is_some()
    }

    /// The state to carry into a rebuilt widget, mapping item indices to stable ids.
    pub fn save<T>(&self, id: impl Fn(usize) -> Option<T>) -> FxState<T> {
        FxState {
            shown: self.shown.get().and_then(&id),
            seen: self.seen.get(),
            prev: self.prev.get().and_then(&id),
            start: self.start.get(),
        }
    }

    /// Restores state saved by [`SelectFx::save`], mapping stable ids back to item indices.
    pub fn load<T>(&self, s: FxState<T>, index: impl Fn(T) -> Option<usize>) {
        self.shown.set(s.shown.and_then(&index));
        self.seen.set(s.seen);
        self.prev.set(s.prev.and_then(&index));
        self.start.set(s.start);
    }
}

/// The highlight for a move from `from` to `to` at progress `t`; `None` means at rest on `to`.
pub(crate) fn mark(env: &Env, from: Rect, to: Rect, t: Option<f32>) -> Mark {
    let Some(t) = t else {
        return Mark { rect: Some(to), flash: false };
    };
    let lerp = |k: f32| {
        Rect::new(from.x + (to.x - from.x) * k, from.y + (to.y - from.y) * k, from.w + (to.w - from.w) * k, from.h + (to.h - from.h) * k)
    };
    match env.theme.highlight.select {
        SelectStyle::Instant => Mark { rect: Some(to), flash: false },
        // Glides with an ease-out curve.
        SelectStyle::Slide => Mark { rect: Some(lerp(Easing::EaseOut.apply(t))), flash: false },
        // Jumps in thirds, landing for the last quarter, when the new item flashes.
        SelectStyle::Step => {
            let k = ((t * 4.0).floor() / 3.0).min(1.0);
            Mark { rect: Some(lerp(k)), flash: t >= 0.75 }
        }
        // Rests on the new item but goes dark once, for the middle third.
        SelectStyle::Blink => Mark { rect: (!(1.0 / 3.0..2.0 / 3.0).contains(&t)).then_some(to), flash: false },
    }
}
