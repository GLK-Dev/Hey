// Copyright (c) Vitaly Golik (mjojo)

//! Per-theme highlight and feedback styles: how hover, focus, selection, waiting and
//! notifications look and move. Parsed from the `highlight` block of a theme in `themes.json`.

use hey_core::Color;
use serde_json::Value;

macro_rules! style_enum {
    ($(#[$m:meta])* $name:ident { $($(#[$vm:meta])* $v:ident = $s:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
        pub enum $name {
            $($(#[$vm])* $v),+
        }
        impl $name {
            /// Every value, in declaration order.
            pub const ALL: &'static [$name] = &[$($name::$v),+];
            /// Parses the token value used in `themes.json`.
            pub fn parse(s: &str) -> Option<$name> {
                match s {
                    $($s => Some($name::$v),)+
                    _ => None,
                }
            }
            /// The token value used in `themes.json`.
            pub fn as_str(self) -> &'static str {
                match self {
                    $($name::$v => $s),+
                }
            }
        }
    };
}

style_enum! {
    /// How a control reacts to the pointer.
    HoverStyle {
        /// Plain colour fade to the hover fill.
        #[default]
        Fill = "fill",
        /// A 45° light band sweeps across the control once.
        Sweep = "sweep",
        /// The outline glows (a blurred shadow in the hover colour).
        Glow = "glow",
        /// A gloss highlight covers the top half.
        Gloss = "gloss",
    }
}

style_enum! {
    /// How the keyboard focus ring appears.
    FocusStyle {
        /// The ring appears in place.
        #[default]
        Ring = "ring",
        /// The ring starts wider and contracts onto the control.
        Contract = "contract",
        /// The ring blinks `focus_blinks` times, then stays.
        Blink = "blink",
        /// A double ring appears at once.
        Double = "double",
    }
}

style_enum! {
    /// How a selection moves between items (lists, tabs).
    SelectStyle {
        /// The selection jumps without animation.
        #[default]
        Instant = "instant",
        /// The selection bar slides to the new item.
        Slide = "slide",
        /// The selection moves in discrete steps and the new item flashes.
        Step = "step",
        /// The selection jumps and the new item blinks once.
        Blink = "blink",
    }
}

style_enum! {
    /// How an indeterminate progress indicator moves.
    WaitStyle {
        /// A segment runs along the track.
        #[default]
        Segment = "segment",
        /// Cells light up in turn and leave a fading trail.
        Trail = "trail",
        /// Diagonal stripes march along the track.
        Stripes = "stripes",
    }
}

style_enum! {
    /// How a notification (toast) enters.
    NotifyStyle {
        /// Fades in.
        #[default]
        Fade = "fade",
        /// Slides in by `notify_offset` from the trailing edge while fading in.
        Slide = "slide",
        /// A scan line reveals it from top to bottom.
        Scan = "scan",
        /// Appears at once; its top strip blinks.
        Instant = "instant",
    }
}

/// Highlight and feedback styles of a theme. All durations are in ms and become zero
/// under [`Theme::reduced_motion`](crate::Theme::reduced_motion).
#[derive(Clone, Debug, PartialEq)]
pub struct Highlight {
    /// Display name of the style family.
    pub name: String,
    /// Hover effect.
    pub hover: HoverStyle,
    /// Duration of the hover effect.
    pub hover_ms: f32,
    /// Colour of the sweep band or glow; `None` uses the theme accent.
    pub hover_color: Option<Color>,
    /// Blur radius of the hover glow in px (0 = no glow).
    pub glow_blur: f32,
    /// Focus ring entrance.
    pub focus: FocusStyle,
    /// Duration of the focus entrance (for `Blink`, the duration of one blink).
    pub focus_ms: f32,
    /// Number of blinks for [`FocusStyle::Blink`].
    pub focus_blinks: u32,
    /// Selection movement.
    pub select: SelectStyle,
    /// Duration of the selection movement.
    pub select_ms: f32,
    /// Indeterminate progress style.
    pub wait: WaitStyle,
    /// Period of one indeterminate progress cycle; zero draws a still pattern.
    pub wait_period_ms: f32,
    /// Notification entrance.
    pub notify: NotifyStyle,
    /// Duration of the notification entrance.
    pub notify_ms: f32,
    /// Slide distance of [`NotifyStyle::Slide`] in px.
    pub notify_offset: f32,
}

impl Default for Highlight {
    fn default() -> Self {
        Highlight {
            name: "Plain".into(),
            hover: HoverStyle::Fill,
            hover_ms: 120.0,
            hover_color: None,
            glow_blur: 0.0,
            focus: FocusStyle::Ring,
            focus_ms: 0.0,
            focus_blinks: 0,
            select: SelectStyle::Instant,
            select_ms: 0.0,
            wait: WaitStyle::Segment,
            wait_period_ms: 1400.0,
            notify: NotifyStyle::Fade,
            notify_ms: 160.0,
            notify_offset: 0.0,
        }
    }
}

impl Highlight {
    /// Reads a `highlight` block. Missing keys and unknown style names keep the defaults;
    /// [`validate_tokens`](crate::validate_tokens) reports them.
    pub fn from_value(v: &Value) -> Highlight {
        let d = Highlight::default();
        let num = |k: &str, def: f32| v.get(k).and_then(Value::as_f64).map_or(def, |x| x as f32);
        let st = |k: &str| v.get(k).and_then(Value::as_str);
        Highlight {
            name: st("name").unwrap_or(&d.name).into(),
            hover: st("hover").and_then(HoverStyle::parse).unwrap_or(d.hover),
            hover_ms: num("hoverMs", d.hover_ms),
            hover_color: st("hoverColor").and_then(Color::parse),
            glow_blur: num("glowBlurPx", d.glow_blur),
            focus: st("focus").and_then(FocusStyle::parse).unwrap_or(d.focus),
            focus_ms: num("focusMs", d.focus_ms),
            focus_blinks: v.get("focusBlinks").and_then(Value::as_u64).map_or(d.focus_blinks, |n| n.min(8) as u32),
            select: st("select").and_then(SelectStyle::parse).unwrap_or(d.select),
            select_ms: num("selectMs", d.select_ms),
            wait: st("wait").and_then(WaitStyle::parse).unwrap_or(d.wait),
            wait_period_ms: num("waitPeriodMs", d.wait_period_ms),
            notify: st("notify").and_then(NotifyStyle::parse).unwrap_or(d.notify),
            notify_ms: num("notifyMs", d.notify_ms),
            notify_offset: num("notifyOffsetPx", d.notify_offset),
        }
    }

    /// The same styles with every animation turned off: durations, blinks and the wait cycle are zero.
    pub fn still(mut self) -> Highlight {
        self.hover_ms = 0.0;
        self.focus_ms = 0.0;
        self.focus_blinks = 0;
        self.select_ms = 0.0;
        self.wait_period_ms = 0.0;
        self.notify_ms = 0.0;
        self
    }
}
