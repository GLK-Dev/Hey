// Copyright (c) Vitaly Golik (mjojo)

//! Live theme tuning for the DevTools Studio: a small set of perceptual knobs (`OKLCH` accent,
//! chamfer radii, optical material and spring parameters) applied to a [`Theme`] and exported
//! to the `themes.json` format.

use crate::theme::{Palette, Theme};
use hey_core::{Color, Oklch};
use serde_json::{json, Map, Value};

const BUILTIN: &str = include_str!("../assets/themes.json");

/// Knobs of the Theme & Spring Studio.
///
/// The accent and chamfers change the [`Theme`] directly. The optical material (`ior`,
/// `dispersion`) and spring (`spring_response`, `spring_damping`) values are not part of
/// `Theme`; they travel in a `studio` block of the exported theme for app code to read back
/// with [`ThemeTuning::from_themes_json`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemeTuning {
    /// Accent hue in degrees (`0..360`).
    pub accent_hue: f32,
    /// Accent chroma (`0..=0.37`).
    pub accent_chroma: f32,
    /// Accent lightness (`0..=1`).
    pub accent_lightness: f32,
    /// Small, medium and large chamfer radii in logical pixels.
    pub chamfer: [f32; 3],
    /// Index of refraction of glass materials (`1.0..=2.4`).
    pub ior: f32,
    /// Chromatic dispersion of glass materials (`0..=1`).
    pub dispersion: f32,
    /// Spring response (period) in seconds.
    pub spring_response: f32,
    /// Spring damping ratio (`1.0` is critical).
    pub spring_damping: f32,
}

/// One tunable knob: name, range and step, for building sliders.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TuningKnob {
    /// Display name.
    pub name: &'static str,
    /// Minimum value.
    pub min: f32,
    /// Maximum value.
    pub max: f32,
}

/// The knobs in display order; [`ThemeTuning::get`] / [`ThemeTuning::set`] index this table.
pub const TUNING_KNOBS: [TuningKnob; 10] = [
    TuningKnob { name: "Accent hue", min: 0.0, max: 360.0 },
    TuningKnob { name: "Accent chroma", min: 0.0, max: 0.37 },
    TuningKnob { name: "Accent lightness", min: 0.2, max: 0.95 },
    TuningKnob { name: "Chamfer small", min: 0.0, max: 24.0 },
    TuningKnob { name: "Chamfer medium", min: 0.0, max: 32.0 },
    TuningKnob { name: "Chamfer large", min: 0.0, max: 40.0 },
    TuningKnob { name: "Glass IOR", min: 1.0, max: 2.4 },
    TuningKnob { name: "Dispersion", min: 0.0, max: 1.0 },
    TuningKnob { name: "Spring response", min: 0.05, max: 1.0 },
    TuningKnob { name: "Spring damping", min: 0.1, max: 1.5 },
];

impl Default for ThemeTuning {
    fn default() -> Self {
        Self::from_theme(&Theme::dark())
    }
}

impl ThemeTuning {
    /// Reads the knobs from a theme; material and spring knobs start at their defaults
    /// (`ior` 1.5, `dispersion` 0.15, response 0.35 s, damping 0.82).
    pub fn from_theme(theme: &Theme) -> Self {
        let a = theme.palette.accent.to_oklch();
        Self {
            accent_hue: a.h.rem_euclid(360.0),
            accent_chroma: a.c,
            accent_lightness: a.l,
            chamfer: theme.chamfer,
            ior: 1.5,
            dispersion: 0.15,
            spring_response: 0.35,
            spring_damping: 0.82,
        }
    }

    /// Value of knob `i` of [`TUNING_KNOBS`] (`0.0` out of range).
    pub fn get(&self, i: usize) -> f32 {
        match i {
            0 => self.accent_hue,
            1 => self.accent_chroma,
            2 => self.accent_lightness,
            3..=5 => self.chamfer[i - 3],
            6 => self.ior,
            7 => self.dispersion,
            8 => self.spring_response,
            9 => self.spring_damping,
            _ => 0.0,
        }
    }

    /// Sets knob `i`, clamped to its range. Returns whether the value changed.
    pub fn set(&mut self, i: usize, v: f32) -> bool {
        let Some(k) = TUNING_KNOBS.get(i) else { return false };
        if !v.is_finite() {
            return false;
        }
        let v = v.clamp(k.min, k.max);
        let slot = match i {
            0 => &mut self.accent_hue,
            1 => &mut self.accent_chroma,
            2 => &mut self.accent_lightness,
            3..=5 => &mut self.chamfer[i - 3],
            6 => &mut self.ior,
            7 => &mut self.dispersion,
            8 => &mut self.spring_response,
            _ => &mut self.spring_damping,
        };
        let changed = *slot != v;
        *slot = v;
        changed
    }

    /// The tuned accent colour (gamut-mapped to sRGB).
    pub fn accent(&self) -> Color {
        Color::from_oklch(Oklch::new(self.accent_lightness, self.accent_chroma, self.accent_hue))
    }

    /// `base` with the accent family and chamfers replaced. The dark accent, the selection and
    /// the text on the accent follow the new accent.
    pub fn apply(&self, base: &Theme) -> Theme {
        let mut t = base.clone();
        let accent = self.accent();
        let p = &mut t.palette;
        let follows_selection = p.selection == p.accent;
        p.accent = accent;
        p.accent_dark = Color::from_oklch(Oklch::new((self.accent_lightness - 0.18).max(0.05), self.accent_chroma, self.accent_hue));
        // Dark or light text on the accent, whichever has more APCA contrast.
        let (dark, light) = (Color::rgb(0x14, 0x16, 0x1B), Color::rgb(0xF2, 0xF4, 0xF8));
        p.on_accent = if dark.apca_contrast(accent).abs() >= light.apca_contrast(accent).abs() { dark } else { light };
        if follows_selection {
            p.selection = accent;
            p.on_selection = p.on_accent;
        }
        t.chamfer = self.chamfer;
        t
    }

    /// The theme `theme` (already tuned, see [`apply`](Self::apply)) as a complete `themes.json`
    /// document with one theme, `id`. Fonts, terminal colours and highlight effects come from the
    /// built-in theme of the same id (Industrial Dark when there is none); colours, chamfers,
    /// focus and motion come from `theme`. The knobs are stored in a `studio` block.
    pub fn export_themes_json(&self, theme: &Theme, id: &str) -> String {
        let root: Value = serde_json::from_str(BUILTIN).expect("built-in themes.json parses");
        let themes = &root["themes"];
        let mut t = themes.get(&theme.id).or_else(|| themes.get("industrial-dark")).cloned().unwrap_or_else(|| json!({}));
        let obj = t.as_object_mut().expect("theme entry is an object");
        obj.insert("name".into(), json!(format!("{} (Studio)", theme.name)));
        obj.insert("controlStyle".into(), json!(theme.control_style));
        let mut colors = Map::new();
        for (k, c) in palette_pairs(&theme.palette) {
            colors.insert(k.into(), json!(hex(c)));
        }
        let mut extra: Vec<_> = theme.palette.extra.iter().collect();
        extra.sort_by(|a, b| a.0.cmp(b.0));
        for (k, c) in extra {
            colors.insert(k.clone(), json!(hex(*c)));
        }
        obj.insert("color".into(), Value::Object(colors));
        obj.insert("chamfer".into(), json!({ "small": theme.chamfer[0], "medium": theme.chamfer[1], "large": theme.chamfer[2] }));
        let focus = obj.entry("focus").or_insert_with(|| json!({}));
        focus["width"] = json!(theme.focus_width);
        focus["offset"] = json!(theme.focus_offset);
        let motion = obj.entry("motion").or_insert_with(|| json!({}));
        motion["fastMs"] = json!(theme.fast_ms);
        motion["baseMs"] = json!(theme.base_ms);
        motion["windowMs"] = json!(theme.window_ms);
        obj.insert(
            "studio".into(),
            json!({
                "accent": { "l": self.accent_lightness, "c": self.accent_chroma, "h": self.accent_hue },
                "material": { "ior": self.ior, "dispersion": self.dispersion },
                "spring": { "response": self.spring_response, "damping": self.spring_damping },
            }),
        );
        let doc = json!({ "_note": "Exported by the Hey DevTools Studio (Ctrl+Shift+F10).", "themes": { id: t } });
        let mut s = serde_json::to_string_pretty(&doc).expect("serializes");
        s.push('\n');
        s
    }

    /// Reads the knobs back from a `studio` block written by
    /// [`export_themes_json`](Self::export_themes_json). `None` without one.
    pub fn from_themes_json(json: &str, id: &str) -> Option<Self> {
        let root: Value = serde_json::from_str(json).ok()?;
        let t = root.get("themes")?.get(id)?;
        let s = t.get("studio")?;
        let n = |v: &Value| v.as_f64().map(|x| x as f32);
        let ch = t.get("chamfer")?;
        Some(Self {
            accent_hue: n(&s["accent"]["h"])?,
            accent_chroma: n(&s["accent"]["c"])?,
            accent_lightness: n(&s["accent"]["l"])?,
            chamfer: [n(&ch["small"])?, n(&ch["medium"])?, n(&ch["large"])?],
            ior: n(&s["material"]["ior"])?,
            dispersion: n(&s["material"]["dispersion"])?,
            spring_response: n(&s["spring"]["response"])?,
            spring_damping: n(&s["spring"]["damping"])?,
        })
    }
}

fn hex(c: Color) -> String {
    if c.a == 255 {
        format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b)
    } else {
        format!("#{:02X}{:02X}{:02X}{:02X}", c.r, c.g, c.b, c.a)
    }
}

fn palette_pairs(p: &Palette) -> [(&'static str, Color); 21] {
    [
        ("desktop", p.desktop),
        ("desktopDeep", p.desktop_deep),
        ("panel", p.panel),
        ("document", p.document),
        ("control", p.control),
        ("controlHover", p.control_hover),
        ("line", p.line),
        ("tabInactive", p.tab_inactive),
        ("accent", p.accent),
        ("accentDark", p.accent_dark),
        ("onAccent", p.on_accent),
        ("focus", p.focus),
        ("text", p.text),
        ("textMuted", p.text_muted),
        ("textDisabled", p.text_disabled),
        ("success", p.success),
        ("warning", p.warning),
        ("error", p.error),
        ("media", p.media),
        ("selection", p.selection),
        ("onSelection", p.on_selection),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tuned_theme_round_trips_through_themes_json() {
        let base = Theme::dark();
        let mut k = ThemeTuning::from_theme(&base);
        assert!(k.set(0, 200.0));
        k.set(3, 2.0);
        k.set(8, 0.5);
        assert!(!k.set(42, 1.0));
        k.set(1, 9.0); // clamped
        assert_eq!(k.accent_chroma, 0.37);
        let tuned = k.apply(&base);
        let json = k.export_themes_json(&tuned, "studio");
        let back = Theme::from_json(&json, "studio").expect("valid themes.json");
        assert_eq!(back.palette.accent, tuned.palette.accent);
        assert_eq!(back.palette.on_accent, tuned.palette.on_accent);
        assert_eq!(back.palette.text, base.palette.text);
        assert_eq!(back.chamfer, [2.0, base.chamfer[1], base.chamfer[2]]);
        assert_eq!(back.font_ui, base.font_ui);
        assert_eq!(back.highlight, base.highlight);
        assert_eq!(ThemeTuning::from_themes_json(&json, "studio"), Some(k));
        // Every built-in theme exports cleanly, translucent colours included.
        for t in [Theme::light(), Theme::high_contrast_dark(), Theme::builtin("night-ops").unwrap()] {
            let j = ThemeTuning::from_theme(&t).export_themes_json(&t, "x");
            assert_eq!(Theme::from_json(&j, "x").unwrap().palette.desktop, t.palette.desktop);
        }
    }
}
