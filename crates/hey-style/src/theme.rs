// Copyright (c) Vitaly Golik (mjojo)

use crate::{Easing, Highlight, Variant, WidgetState};
use hey_core::Color;
use serde_json::Value;
use std::collections::HashMap;

const THEMES_JSON: &str = include_str!("../assets/themes.json");

/// Error loading or parsing a theme.
#[derive(Debug)]
#[non_exhaustive]
pub enum ThemeError {
    /// The theme file could not be read.
    Io(String),
    /// The theme JSON is malformed.
    Json(String),
    /// A required field is absent.
    Missing(String),
    /// A colour value could not be parsed.
    BadColor(String),
}

impl std::fmt::Display for ThemeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "I/O: {e}"),
            Self::Json(e) => write!(f, "JSON: {e}"),
            Self::Missing(k) => write!(f, "missing field `{k}`"),
            Self::BadColor(k) => write!(f, "invalid color `{k}`"),
        }
    }
}
impl std::error::Error for ThemeError {}

/// Spacing density of the UI.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Density {
    /// Default spacing.
    #[default]
    Normal,
    /// Tighter spacing (80 %).
    Compact,
}

impl Density {
    /// Multiplier for sizes and paddings.
    pub fn scale(self) -> f32 {
        match self {
            Density::Normal => 1.0,
            Density::Compact => 0.8,
        }
    }
}

/// Theme colors. Common tokens are fields; theme-specific ones
/// (`primaryFill`, `bevelLight`, …) live in `extra`.
#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    /// Window background behind everything.
    pub desktop: Color,
    /// Darker variant of `desktop`.
    pub desktop_deep: Color,
    /// Panel and toolbar background.
    pub panel: Color,
    /// Background of document and editing areas.
    pub document: Color,
    /// Resting control background.
    pub control: Color,
    /// Control background under the pointer.
    pub control_hover: Color,
    /// Borders and separators.
    pub line: Color,
    /// Background of inactive tabs.
    pub tab_inactive: Color,
    /// Accent colour (primary actions, highlights).
    pub accent: Color,
    /// Darker accent (pressed state).
    pub accent_dark: Color,
    /// Text and icons on the accent.
    pub on_accent: Color,
    /// Focus ring.
    pub focus: Color,
    /// Main text.
    pub text: Color,
    /// Secondary text.
    pub text_muted: Color,
    /// Text of disabled controls.
    pub text_disabled: Color,
    /// Success state.
    pub success: Color,
    /// Warning state.
    pub warning: Color,
    /// Error state.
    pub error: Color,
    /// Media and preview backgrounds.
    pub media: Color,
    /// Selection background.
    pub selection: Color,
    /// Text on the selection.
    pub on_selection: Color,
    /// Theme-specific tokens by name.
    pub extra: HashMap<String, Color>,
}

/// System appearance preferences that influence theme selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Appearance {
    /// Dark colour scheme preferred.
    pub dark: bool,
    /// High contrast preferred.
    pub high_contrast: bool,
    /// Animations should be minimised.
    pub reduce_motion: bool,
    /// System text scale in percent (100 = no scaling); clamped to 50..=400 when applied.
    pub text_scale: u16,
}

impl Default for Appearance {
    fn default() -> Self {
        Appearance { dark: true, high_contrast: false, reduce_motion: false, text_scale: 100 }
    }
}

/// A complete theme: palette, shapes, motion, fonts and density.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    /// Stable identifier.
    pub id: String,
    /// Display name.
    pub name: String,
    /// `flat` / `outline` / `bevel` — control style.
    pub control_style: String,
    /// Colours.
    pub palette: Palette,
    /// Bevel sizes (small, medium, large) in physical px at Normal density.
    pub chamfer: [f32; 3],
    /// Width of the focus ring in physical px.
    pub focus_width: f32,
    /// Gap between a control and its focus ring in physical px.
    pub focus_offset: f32,
    /// Duration of quick transitions (hover) in ms.
    pub fast_ms: f32,
    /// Duration of regular transitions in ms.
    pub base_ms: f32,
    /// Duration of window transitions in ms.
    pub window_ms: f32,
    /// Timing curve of transitions.
    pub easing: Easing,
    /// UI font families, in fallback order.
    pub font_ui: Vec<String>,
    /// Monospace font family.
    pub font_mono: String,
    /// Terminal background.
    pub terminal_bg: Color,
    /// Terminal cursor colour.
    pub terminal_cursor: Color,
    /// The 16 ANSI terminal colours.
    pub ansi: [Color; 16],
    /// Spacing density.
    pub density: Density,
    /// User text scale factor (1.0 = none); multiplies sizes and paddings together with the density.
    pub text_scale: f32,
    /// Hover, focus, selection, progress and notification animation styles.
    pub highlight: Highlight,
}

fn get<'a>(v: &'a Value, k: &str) -> Result<&'a Value, ThemeError> {
    v.get(k).ok_or_else(|| ThemeError::Missing(k.into()))
}
fn color(v: &Value, k: &str) -> Result<Color, ThemeError> {
    get(v, k)?.as_str().and_then(Color::parse).ok_or_else(|| ThemeError::BadColor(k.into()))
}
fn num(v: &Value, k: &str) -> Result<f32, ThemeError> {
    get(v, k)?.as_f64().map(|x| x as f32).ok_or_else(|| ThemeError::Missing(k.into()))
}

pub(crate) const KNOWN: [&str; 21] = [
    "desktop",
    "desktopDeep",
    "panel",
    "document",
    "control",
    "controlHover",
    "line",
    "tabInactive",
    "accent",
    "accentDark",
    "onAccent",
    "focus",
    "text",
    "textMuted",
    "textDisabled",
    "success",
    "warning",
    "error",
    "media",
    "selection",
    "onSelection",
];

impl Theme {
    /// Parses a single theme (the `themes.<id>` object from `design/tokens/themes.json`).
    pub fn from_value(id: &str, t: &Value) -> Result<Theme, ThemeError> {
        let c = get(t, "color")?;
        let mut extra = HashMap::new();
        for (k, v) in c.as_object().into_iter().flatten() {
            if !KNOWN.contains(&k.as_str()) {
                if let Some(col) = v.as_str().and_then(Color::parse) {
                    extra.insert(k.clone(), col);
                }
            }
        }
        let palette = Palette {
            desktop: color(c, "desktop")?,
            desktop_deep: color(c, "desktopDeep")?,
            panel: color(c, "panel")?,
            document: color(c, "document")?,
            control: color(c, "control")?,
            control_hover: color(c, "controlHover")?,
            line: color(c, "line")?,
            tab_inactive: color(c, "tabInactive")?,
            accent: color(c, "accent")?,
            accent_dark: color(c, "accentDark")?,
            on_accent: color(c, "onAccent")?,
            focus: color(c, "focus")?,
            text: color(c, "text")?,
            text_muted: color(c, "textMuted")?,
            text_disabled: color(c, "textDisabled")?,
            success: color(c, "success")?,
            warning: color(c, "warning")?,
            error: color(c, "error")?,
            media: color(c, "media")?,
            selection: color(c, "selection")?,
            on_selection: color(c, "onSelection")?,
            extra,
        };
        let ch = get(t, "chamfer")?;
        let fo = get(t, "focus")?;
        let mo = get(t, "motion")?;
        let fnt = get(t, "font")?;
        let term = get(t, "terminal")?;
        let arr = get(term, "ansi")?.as_array().ok_or_else(|| ThemeError::Missing("ansi".into()))?;
        if arr.len() != 16 {
            return Err(ThemeError::Missing("ansi[16]".into()));
        }
        let mut ansi = [Color::TRANSPARENT; 16];
        for (i, v) in arr.iter().enumerate() {
            ansi[i] = v.as_str().and_then(Color::parse).ok_or_else(|| ThemeError::BadColor(format!("ansi[{i}]")))?;
        }
        Ok(Theme {
            id: id.into(),
            name: t.get("name").and_then(Value::as_str).unwrap_or(id).into(),
            control_style: t.get("controlStyle").and_then(Value::as_str).unwrap_or("flat").into(),
            palette,
            chamfer: [num(ch, "small")?, num(ch, "medium")?, num(ch, "large")?],
            focus_width: num(fo, "width")?,
            focus_offset: num(fo, "offset")?,
            fast_ms: num(mo, "fastMs")?,
            base_ms: num(mo, "baseMs")?,
            window_ms: num(mo, "windowMs")?,
            easing: mo.get("curve").and_then(Value::as_str).and_then(Easing::parse).unwrap_or(Easing::THEME),
            font_ui: get(fnt, "ui")?.as_str().unwrap_or("").split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
            font_mono: get(fnt, "mono")?.as_str().unwrap_or("").into(),
            terminal_bg: color(term, "background")?,
            terminal_cursor: color(term, "cursor")?,
            ansi,
            density: Density::Normal,
            text_scale: 1.0,
            highlight: t.get("highlight").map(Highlight::from_value).unwrap_or_default(),
        })
    }

    /// Loads from JSON in the `themes.json` format (`{"themes": {id: …}}`).
    /// Basis for loading from disk and hot-reload.
    pub fn from_json(json: &str, id: &str) -> Result<Theme, ThemeError> {
        let root: Value = serde_json::from_str(json).map_err(|e| ThemeError::Json(e.to_string()))?;
        let t = root.get("themes").and_then(|t| t.get(id)).ok_or_else(|| ThemeError::Missing(id.into()))?;
        Self::from_value(id, t)
    }

    /// Loads theme `id` from a file in the `themes.json` format.
    pub fn from_file(path: impl AsRef<std::path::Path>, id: &str) -> Result<Theme, ThemeError> {
        let json = std::fs::read_to_string(path).map_err(|e| ThemeError::Io(e.to_string()))?;
        Self::from_json(&json, id)
    }

    /// Built-in theme from `design/tokens/themes.json`: `industrial-dark`, `night-ops`, `zeta-remastered`.
    pub fn builtin(id: &str) -> Option<Theme> {
        Self::from_json(THEMES_JSON, id).ok()
    }
    /// Main dark theme (Industrial Dark; desktop background #0B0C10 is `desktop_deep`).
    pub fn dark() -> Theme {
        Self::builtin("industrial-dark").expect("built-in theme is valid")
    }
    /// Light theme based on `lightBg` (#F4F1EA) from tokens.json; the accent is kept.
    pub fn light() -> Theme {
        let mut t = Self::dark();
        let p = &mut t.palette;
        p.desktop = Color::hex(0xE6E2D8);
        p.desktop_deep = Color::hex(0xD9D4C8);
        p.panel = Color::hex(0xF4F1EA);
        p.document = Color::hex(0xFFFFFF);
        p.control = Color::hex(0xE9E5DB);
        p.control_hover = Color::hex(0xDDD8CB);
        p.line = Color::hex(0xCFC9BA);
        p.tab_inactive = Color::hex(0xCFC9BA);
        p.text = Color::hex(0x14161B);
        p.text_muted = Color::hex(0x5B6270);
        p.text_disabled = Color::hex(0x9AA0AB);
        p.accent = Color::hex(0xC47400);
        p.accent_dark = Color::hex(0x8A5200);
        p.error = Color::hex(0xD81B4A);
        p.success = Color::hex(0x0B9B45);
        p.focus = Color::hex(0x007C8C);
        t.id = "light".into();
        t.name = "HeOS Light".into();
        t
    }
    /// High-contrast dark theme: pure black/white, saturated accent, thick focus ring (WCAG AAA text).
    pub fn high_contrast_dark() -> Theme {
        let mut t = Self::dark();
        let p = &mut t.palette;
        p.desktop = Color::hex(0x000000);
        p.desktop_deep = Color::hex(0x000000);
        p.panel = Color::hex(0x000000);
        p.document = Color::hex(0x000000);
        p.control = Color::hex(0x000000);
        p.control_hover = Color::hex(0x1A1A1A);
        p.line = Color::hex(0xFFFFFF);
        p.tab_inactive = Color::hex(0x1A1A1A);
        p.accent = Color::hex(0xFFE600);
        p.accent_dark = Color::hex(0xFFE600);
        p.on_accent = Color::hex(0x000000);
        p.focus = Color::hex(0x00FFFF);
        p.text = Color::hex(0xFFFFFF);
        p.text_muted = Color::hex(0xE6E6E6);
        p.text_disabled = Color::hex(0x9DFF9D);
        p.success = Color::hex(0x00FF66);
        p.warning = Color::hex(0xFFE600);
        p.error = Color::hex(0xFF6B6B);
        p.selection = Color::hex(0x1AEBFF);
        p.on_selection = Color::hex(0x000000);
        t.focus_width = t.focus_width.max(3.0);
        t.id = "high-contrast-dark".into();
        t.name = "High Contrast (dark)".into();
        t
    }

    /// High-contrast light theme: white background, black text and lines.
    pub fn high_contrast_light() -> Theme {
        let mut t = Self::high_contrast_dark();
        let p = &mut t.palette;
        p.desktop = Color::hex(0xFFFFFF);
        p.desktop_deep = Color::hex(0xFFFFFF);
        p.panel = Color::hex(0xFFFFFF);
        p.document = Color::hex(0xFFFFFF);
        p.control = Color::hex(0xFFFFFF);
        p.control_hover = Color::hex(0xE6E6E6);
        p.line = Color::hex(0x000000);
        p.tab_inactive = Color::hex(0xE6E6E6);
        p.accent = Color::hex(0x0000C8);
        p.accent_dark = Color::hex(0x0000C8);
        p.on_accent = Color::hex(0xFFFFFF);
        p.focus = Color::hex(0x8A0048);
        p.text = Color::hex(0x000000);
        p.text_muted = Color::hex(0x1A1A1A);
        p.text_disabled = Color::hex(0x5A5A5A);
        p.success = Color::hex(0x006B2B);
        p.warning = Color::hex(0x7A4A00);
        p.error = Color::hex(0xB00020);
        p.selection = Color::hex(0x0000C8);
        p.on_selection = Color::hex(0xFFFFFF);
        t.id = "high-contrast-light".into();
        t.name = "High Contrast (light)".into();
        t
    }

    /// True when the desktop background luminance is dark (`Oklab.l < 0.5`).
    pub fn is_dark(&self) -> bool {
        self.palette.desktop.to_oklab().l < 0.5
    }

    /// True when this theme is a high-contrast accessibility theme.
    pub fn is_high_contrast(&self) -> bool {
        self.id.contains("high-contrast")
    }

    /// True when transition durations are zeroed (`prefers-reduced-motion`).
    pub fn is_reduced_motion(&self) -> bool {
        self.fast_ms <= 0.0 && self.base_ms <= 0.0
    }

    /// Reconstructs the effective [`Appearance`] flags of this theme.
    pub fn appearance(&self) -> Appearance {
        Appearance {
            dark: self.is_dark(),
            high_contrast: self.is_high_contrast(),
            reduce_motion: self.is_reduced_motion(),
            text_scale: (self.text_scale * 100.0).round().clamp(50.0, 400.0) as u16,
        }
    }

    /// Disables transitions (the `prefers-reduced-motion` equivalent): all durations become zero.
    pub fn reduced_motion(mut self) -> Theme {
        self.fast_ms = 0.0;
        self.base_ms = 0.0;
        self.window_ms = 0.0;
        self.highlight = self.highlight.still();
        self
    }

    /// Picks and adapts a theme for the given system appearance.
    pub fn for_appearance(a: Appearance) -> Theme {
        let t = match (a.high_contrast, a.dark) {
            (true, true) => Self::high_contrast_dark(),
            (true, false) => Self::high_contrast_light(),
            (false, true) => Self::dark(),
            (false, false) => Self::light(),
        };
        let t = t.with_text_scale(a.text_scale as f32 / 100.0);
        if a.reduce_motion {
            t.reduced_motion()
        } else {
            t
        }
    }

    /// Sets the text scale factor (clamped to 0.5..=4.0).
    pub fn with_text_scale(mut self, factor: f32) -> Theme {
        self.text_scale = if factor.is_finite() { factor.clamp(0.5, 4.0) } else { 1.0 };
        self
    }

    /// Combined density and text scale applied to sizes and paddings.
    pub fn scale(&self) -> f32 {
        self.density.scale() * self.text_scale
    }

    /// Base UI font size in logical px.
    pub fn font_px(&self) -> f32 {
        self.space(14.0)
    }

    /// This theme with `Density::Compact`.
    pub fn compact(mut self) -> Theme {
        self.density = Density::Compact;
        self
    }

    /// Small bevel size at the current density.
    pub fn chamfer_small(&self) -> f32 {
        self.chamfer[0] * self.density.scale()
    }
    /// Medium bevel size at the current density.
    pub fn chamfer_medium(&self) -> f32 {
        self.chamfer[1] * self.density.scale()
    }
    /// Large bevel size at the current density.
    pub fn chamfer_large(&self) -> f32 {
        self.chamfer[2] * self.density.scale()
    }
    /// Base padding/height, scaled by density and text scale.
    pub fn space(&self, px: f32) -> f32 {
        (px * self.scale()).round()
    }

    /// Button background for a variant and state.
    pub fn button_bg(&self, v: Variant, s: WidgetState) -> Color {
        let p = &self.palette;
        if s.disabled() {
            return p.control.lerp(p.panel, 0.5);
        }
        let white = Color::rgb(255, 255, 255);
        let black = Color::rgb(0, 0, 0);
        let (base, hover, pressed) = match v {
            Variant::Primary => (p.accent, p.accent.lerp(white, 0.2), p.accent_dark),
            Variant::Danger => (p.error, p.error.lerp(white, 0.2), p.error.lerp(black, 0.3)),
            Variant::Secondary => (p.control, p.control_hover, p.control.lerp(black, 0.25)),
        };
        if s.pressed() {
            pressed
        } else if s.hovered() {
            hover
        } else {
            base
        }
    }
    /// Text color on a button.
    pub fn button_fg(&self, v: Variant, s: WidgetState) -> Color {
        let p = &self.palette;
        if s.disabled() {
            return p.text_disabled;
        }
        match v {
            Variant::Primary => p.on_accent,
            Variant::Danger => Color::rgb(255, 255, 255),
            Variant::Secondary => p.text,
        }
    }
}

#[cfg(test)]
mod asset_tests {
    #[test]
    fn bundled_themes_match_design_original() {
        let orig = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../design/tokens/themes.json");
        if let Ok(text) = std::fs::read_to_string(orig) {
            assert!(text == super::THEMES_JSON, "crates/hey-style/assets/themes.json is out of sync with design/");
        }
    }
}
