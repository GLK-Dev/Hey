// Copyright (c) Vitaly Golik (mjojo)

#![forbid(unsafe_code)]

//! hey-style: themes (design tokens), widget states, transitions.

#![warn(missing_docs)]

mod audit;
mod highlight;
mod oklch_theme;
mod state;
mod studio;
mod theme;
mod tokens;
mod transition;

pub use audit::{apca_contrast, contrast_ratio, relative_luminance, ApcaIssue, ContrastIssue};
pub use highlight::{FocusStyle, Highlight, HoverStyle, NotifyStyle, SelectStyle, WaitStyle};
pub use oklch_theme::fit_oklch_contrast;
pub use state::{Variant, WidgetState};
pub use studio::{ThemeTuning, TuningKnob, TUNING_KNOBS};
pub use theme::{Appearance, Density, Palette, Theme, ThemeError};
pub use tokens::{export_css, export_figma, validate_tokens, TokenIssue};
pub use transition::{Easing, Lerp, OklchGradient, Transition};
