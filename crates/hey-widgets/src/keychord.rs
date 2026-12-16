// Copyright (c) Vitaly Golik (mjojo)

//! Multi-stroke key chords (`Ctrl+K Ctrl+S`, `g g`), the declarative [`KeyMap`] and the
//! leader-key hint overlay. The chord state machine itself lives in [`Ui`].

use crate::a11y::{A11y, Role};
use crate::menu::Shortcut;
use crate::overlay::{panel, push_text, row_height, text_width};
use crate::ui::{Env, Ui, Widget};
use crate::view::View;
use hey_core::{Callback, Key, NodeId, Point, Rect, Size};
use hey_draw::DisplayList;
use hey_layout::Style;
use hey_style::WidgetState;
use std::collections::hash_map::DefaultHasher;
use std::fmt;
use std::hash::{Hash, Hasher};

/// Pause after the first stroke of a chord before the hint overlay lists the continuations.
pub const CHORD_HINT_DELAY_MS: f64 = 400.0;

/// A sequence of one or more key strokes, such as `Ctrl+K Ctrl+S` or `g g`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Keychord(Vec<Shortcut>);

impl Keychord {
    /// Parses strokes separated by whitespace, each in [`Shortcut::parse`] syntax:
    /// `"Ctrl+K Ctrl+S"`, `"g g"`, `"Ctrl+K V"`. Write the space bar as `Space`.
    /// `None` if there is no stroke or one of them does not parse.
    pub fn parse(s: &str) -> Option<Keychord> {
        let strokes: Option<Vec<Shortcut>> = s.split_whitespace().map(Shortcut::parse).collect();
        strokes.filter(|v| !v.is_empty()).map(Keychord)
    }

    /// The strokes, in order.
    pub fn strokes(&self) -> &[Shortcut] {
        &self.0
    }

    /// Number of strokes.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Always `false`: a parsed chord has at least one stroke.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Display for Keychord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, s) in self.0.iter().enumerate() {
            if i > 0 {
                f.write_str(" ")?;
            }
            write!(f, "{s}")?;
        }
        Ok(())
    }
}

/// One chord of a [`KeyMap`]: what to press, what it does (shown in hints) and the message.
pub struct KeyBinding<Msg> {
    /// Strokes to press.
    pub chord: Keychord,
    /// Human-readable action, shown in the hint overlay.
    pub label: String,
    /// Message sent when the last stroke lands.
    pub on_press: Callback<Msg, ()>,
}

impl<Msg> Clone for KeyBinding<Msg> {
    fn clone(&self) -> Self {
        Self { chord: self.chord.clone(), label: self.label.clone(), on_press: self.on_press.clone() }
    }
}

/// Window-wide key chords, declared in the view like any other node (it takes no space).
///
/// Keys reach a key map only when the focused widget did not handle them, exactly like
/// [`Widget::shortcut`]s, so `g g` never fires while typing into a text field. The first stroke of
/// a longer chord is held as a pending prefix; after [`CHORD_HINT_DELAY_MS`] a hint overlay lists
/// the continuations. Escape, a click or a stroke that continues no chord cancels the prefix (that
/// stroke is swallowed). A chord that is complete wins over longer chords sharing its prefix.
///
/// ```ignore
/// KeyMap::new()
///     .bind("Ctrl+K Ctrl+S", "Save all", Callback::new(|_| Msg::SaveAll))
///     .bind("g g", "Go to top", Callback::new(|_| Msg::Top))
///     .view("keys")
/// ```
pub struct KeyMap<Msg> {
    bindings: Vec<KeyBinding<Msg>>,
}

impl<Msg> Default for KeyMap<Msg> {
    fn default() -> Self {
        Self { bindings: Vec::new() }
    }
}

impl<Msg: 'static> KeyMap<Msg> {
    /// Empty key map.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds `chord` (see [`Keychord::parse`]) sending `on_press`. An unparsable chord is ignored
    /// (and reported by a debug assertion).
    pub fn bind(mut self, chord: &str, label: impl Into<String>, on_press: Callback<Msg, ()>) -> Self {
        match Keychord::parse(chord) {
            Some(chord) => self.bindings.push(KeyBinding { chord, label: label.into(), on_press }),
            None => debug_assert!(false, "invalid key chord {chord:?}"),
        }
        self
    }

    /// The bindings, in declaration order.
    pub fn bindings(&self) -> &[KeyBinding<Msg>] {
        &self.bindings
    }

    /// Adds the key map to `ui` under `parent` as a hidden node.
    pub fn add(ui: &mut Ui<Msg>, parent: NodeId, map: Self) -> NodeId {
        ui.add_widget(parent, Style::leaf().hidden(), map, |_| Size::new(0.0, 0.0))
    }

    /// Keyed declarative [`View`]. It is rebuilt when a chord or label changes; callbacks are
    /// taken from the first build, so keep them free of changing data (send plain messages).
    pub fn view(self, key: impl Into<Key>) -> View<Msg> {
        let mut h = DefaultHasher::new();
        for b in &self.bindings {
            (&b.chord, &b.label).hash(&mut h);
        }
        View::leaf(key, h.finish(), move |ui, parent| Self::add(ui, parent, self))
    }
}

impl<Msg: 'static> Widget<Msg> for KeyMap<Msg> {
    fn paint(&self, _env: &Env, _rect: Rect, _state: WidgetState, _out: &mut DisplayList) {}
    fn keychords(&self) -> &[KeyBinding<Msg>] {
        &self.bindings
    }
}

/// Hint overlay of a pending chord: the prefix on top, then one row per continuation.
pub(crate) struct ChordHints {
    pub(crate) prefix: String,
    pub(crate) rows: Vec<(String, String)>,
}

impl ChordHints {
    /// Size of the overlay for `env`.
    pub(crate) fn size(&self, env: &Env) -> Size {
        let t = &env.theme;
        let keys = self.rows.iter().map(|(k, _)| text_width(env, k)).fold(0.0f32, f32::max);
        let labels = self.rows.iter().map(|(_, l)| text_width(env, l)).fold(0.0f32, f32::max);
        let w = (keys + t.space(24.0) + labels).max(text_width(env, &self.prefix)) + 2.0 * t.space(12.0);
        let h = row_height(env) * (self.rows.len() + 1) as f32 + 2.0 * t.space(8.0);
        Size::new(w.ceil(), h.ceil())
    }
}

impl<Msg: 'static> Widget<Msg> for ChordHints {
    fn a11y(&self) -> Option<A11y> {
        let rows: Vec<String> = self.rows.iter().map(|(k, l)| format!("{k}: {l}")).collect();
        Some(A11y::new(Role::Tooltip, format!("{} … {}", self.prefix, rows.join(", "))))
    }
    fn paint(&self, env: &Env, rect: Rect, _state: WidgetState, out: &mut DisplayList) {
        let t = &env.theme;
        panel(env, rect, out);
        let (x, rh) = (rect.x + t.space(12.0), row_height(env));
        let mut y = rect.y + t.space(8.0);
        push_text(env, &format!("{} …", self.prefix), Point::new(x, y), t.palette.text_muted, out);
        let key_w = self.rows.iter().map(|(k, _)| text_width(env, k)).fold(0.0f32, f32::max);
        for (k, l) in &self.rows {
            y += rh;
            push_text(env, k, Point::new(x, y), t.palette.accent, out);
            push_text(env, l, Point::new(x + key_w + t.space(24.0), y), t.palette.text, out);
        }
    }
}
