// Copyright (c) Vitaly Golik (mjojo)

use crate::geom::Point;

/// Node identifier for diffing between frames (local state is carried over by key).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Index(u64),
    Name(String),
}

impl From<u64> for Key {
    fn from(v: u64) -> Self {
        Key::Index(v)
    }
}

impl From<&str> for Key {
    fn from(v: &str) -> Self {
        Key::Name(v.to_owned())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub logo: bool,
}

impl Modifiers {
    /// The platform's command modifier for shortcuts (copy, paste, undo...): Cmd on macOS, Ctrl elsewhere.
    pub fn command(&self) -> bool {
        self.command_for(cfg!(target_os = "macos"))
    }

    /// The platform's word-wise navigation/deletion modifier: Option on macOS, Ctrl elsewhere.
    pub fn word(&self) -> bool {
        self.word_for(cfg!(target_os = "macos"))
    }

    pub fn command_for(&self, mac: bool) -> bool {
        if mac {
            self.logo
        } else {
            self.ctrl
        }
    }

    pub fn word_for(&self, mac: bool) -> bool {
        if mac {
            self.alt
        } else {
            self.ctrl
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

/// Normalized events independent of winit (positions are in physical pixels).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum UiEvent {
    PointerMove {
        pos: Point,
    },
    PointerDown {
        pos: Point,
        button: MouseButton,
    },
    PointerUp {
        pos: Point,
        button: MouseButton,
    },
    PointerLeave,
    /// Wheel scroll. `pos` and the deltas are physical pixels; `Ui::event` divides them by the DPI scale.
    ///
    /// The sign follows winit and the OS: the deltas say which way the *content* moves, not the
    /// viewport. Wheel down (towards the user) gives `dy < 0`; wheel right or swipe left gives `dx < 0`.
    /// To get the change of a scroll offset (positive = scroll down/right), use
    /// [`UiEvent::scroll_delta`], which negates both.
    Wheel {
        pos: Point,
        dx: f32,
        dy: f32,
    },
    /// `code` is the logical key name ("Enter", "ArrowLeft", "a").
    KeyDown {
        code: String,
        mods: Modifiers,
    },
    KeyUp {
        code: String,
        mods: Modifiers,
    },
    /// Entered text (already accounting for keyboard layout/IME).
    Text(String),
    /// IME composition in progress (not committed); an empty string clears it.
    Preedit(String),
    FocusChanged(bool),
    Resize {
        width: u32,
        height: u32,
    },
    ScaleFactor(f64),
    /// A file is hovering over the window (drag-and-drop), not yet dropped.
    FileHovered(std::path::PathBuf),
    FileDropped(std::path::PathBuf),
    FileHoverCancelled,
}

impl UiEvent {
    /// For a [`UiEvent::Wheel`], how far a scroll offset should move: `(x, y)` with positive values
    /// meaning scroll down/right (wheel down gives `y > 0`). Same units as the event. `None` otherwise.
    pub fn scroll_delta(&self) -> Option<(f32, f32)> {
        match self {
            UiEvent::Wheel { dx, dy, .. } => Some((-dx, -dy)),
            _ => None,
        }
    }
}

/// Mouse cursor shape over an element.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CursorIcon {
    #[default]
    Default,
    /// Clickable element.
    Pointer,
    /// Editable text.
    Text,
    NotAllowed,
    ResizeH,
    ResizeV,
}

#[cfg(test)]
mod modifier_tests {
    use super::Modifiers;

    #[test]
    fn command_key_follows_platform() {
        let ctrl = Modifiers { ctrl: true, ..Default::default() };
        let logo = Modifiers { logo: true, ..Default::default() };
        assert!(ctrl.command_for(false) && !logo.command_for(false));
        assert!(logo.command_for(true) && !ctrl.command_for(true));
    }

    #[test]
    fn scroll_delta_is_viewport_direction() {
        use super::UiEvent;
        use crate::Point;
        let wheel_down = UiEvent::Wheel { pos: Point::new(0.0, 0.0), dx: 0.0, dy: -48.0 };
        assert_eq!(wheel_down.scroll_delta(), Some((-0.0, 48.0)));
        assert_eq!(UiEvent::PointerLeave.scroll_delta(), None);
    }

    #[test]
    fn word_key_follows_platform() {
        let ctrl = Modifiers { ctrl: true, ..Default::default() };
        let alt = Modifiers { alt: true, ..Default::default() };
        assert!(ctrl.word_for(false) && !alt.word_for(false));
        assert!(alt.word_for(true) && !ctrl.word_for(true));
    }
}
