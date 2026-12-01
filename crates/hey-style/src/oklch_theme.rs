// Copyright (c) Vitaly Golik (mjojo)

//! Automatic perceptual theme generation in [`Oklch`] space with mathematical WCAG AA + APCA contrast solving.

use crate::audit::{apca_contrast, contrast_ratio};
use crate::{Appearance, Palette, Theme};
use hey_core::{Color, Oklch};
use std::collections::HashMap;

/// Solves perceptual lightness `l` along `(c, h)` toward `brighter` (`1.0` or `0.0`) until
/// `candidate` against `bg` meets both `min_wcag` and `min_abs_lc`.
pub fn fit_oklch_contrast(seed: Oklch, bg: Color, brighter: bool, min_wcag: f32, min_abs_lc: f32) -> Color {
    let passes = |col: Color| contrast_ratio(col, bg) >= min_wcag && apca_contrast(col, bg).abs() >= min_abs_lc;
    let initial = seed.to_color();
    if passes(initial) {
        return initial;
    }
    let extreme_l = if brighter { 1.0 } else { 0.0 };
    let mut lo = seed.l.clamp(0.0, 1.0);
    let mut hi = extreme_l;
    for _ in 0..20 {
        let mid = 0.5 * (lo + hi);
        let cand = Oklch::new(mid, seed.c, seed.h).to_color();
        if passes(cand) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    let solved = Oklch::new(hi, seed.c, seed.h).to_color();
    if passes(solved) {
        solved
    } else if brighter {
        Color::rgb(255, 255, 255)
    } else {
        Color::rgb(0, 0, 0)
    }
}

fn best_on_color(bg: Color, hue: f32) -> Color {
    let dark_fg = Oklch::new(0.14, 0.015, hue).to_color();
    let light_fg = Oklch::new(0.98, 0.01, hue).to_color();
    let score = |fg: Color| contrast_ratio(fg, bg).min(apca_contrast(fg, bg).abs() / 12.0);
    if score(dark_fg) >= score(light_fg) {
        fit_oklch_contrast(Oklch::new(0.14, 0.015, hue), bg, false, 4.5, 45.0)
    } else {
        fit_oklch_contrast(Oklch::new(0.98, 0.01, hue), bg, true, 4.5, 45.0)
    }
}

impl Theme {
    /// Generates a complete, accessible [`Theme`] from 1 or 2 perceptual [`Oklch`] accent seeds.
    ///
    /// Neutral surfaces carry a subtle tint of `primary.h` (or pure black/white when
    /// `appearance.high_contrast` is set), and every foreground/accent pair is mathematically
    /// solved to pass both [`Theme::audit_contrast`] (WCAG AA) and [`Theme::audit_apca`].
    pub fn from_accent_oklch(
        id: impl Into<String>,
        name: impl Into<String>,
        primary: Oklch,
        secondary: Option<Oklch>,
        appearance: Appearance,
    ) -> Theme {
        let mut base = Self::dark();
        let h1 = primary.h.rem_euclid(360.0);
        let c1 = primary.c.clamp(0.08, 0.30);
        let sec = secondary.unwrap_or_else(|| Oklch::new(primary.l, (c1 * 0.9).max(0.10), (h1 + 150.0).rem_euclid(360.0)));
        let h2 = sec.h.rem_euclid(360.0);
        let c2 = sec.c.clamp(0.08, 0.30);

        let p = if appearance.dark {
            let nc = if appearance.high_contrast { 0.0 } else { 0.012 };
            let desktop_deep = Oklch::new(if appearance.high_contrast { 0.0 } else { 0.13 }, nc, h1).to_color();
            let desktop = Oklch::new(if appearance.high_contrast { 0.0 } else { 0.15 }, nc, h1).to_color();
            let panel = Oklch::new(if appearance.high_contrast { 0.0 } else { 0.19 }, nc, h1).to_color();
            let document = Oklch::new(if appearance.high_contrast { 0.0 } else { 0.17 }, nc, h1).to_color();
            let control = Oklch::new(if appearance.high_contrast { 0.08 } else { 0.24 }, nc * 1.2, h1).to_color();
            let control_hover = Oklch::new(if appearance.high_contrast { 0.16 } else { 0.29 }, nc * 1.4, h1).to_color();
            let line = if appearance.high_contrast { Color::rgb(255, 255, 255) } else { Oklch::new(0.36, nc * 1.5, h1).to_color() };
            let tab_inactive = Oklch::new(if appearance.high_contrast { 0.10 } else { 0.21 }, nc, h1).to_color();

            let text_seed = Oklch::new(if appearance.high_contrast { 1.0 } else { 0.95 }, nc * 0.5, h1);
            let text = fit_oklch_contrast(text_seed, control_hover, true, 4.5, 60.0);
            let text_muted = fit_oklch_contrast(Oklch::new(0.74, nc, h1), panel, true, 4.5, 48.0);
            let text_disabled = Oklch::new(0.50, nc * 0.6, h1).to_color();

            let accent_seed_l = if appearance.high_contrast { 0.86 } else { primary.l.clamp(0.68, 0.84) };
            let accent = fit_oklch_contrast(Oklch::new(accent_seed_l, c1, h1), panel, true, 3.2, 35.0);
            let accent_dark = Oklch::new((accent.to_oklch().l - 0.14).max(0.35), c1 * 0.85, h1).to_color();
            let on_accent = best_on_color(accent, h1);

            let focus = fit_oklch_contrast(Oklch::new(0.78, c2, h2), panel, true, 3.2, 35.0);
            let selection = fit_oklch_contrast(Oklch::new(0.72, c2 * 0.9, h2), panel, true, 3.0, 32.0);
            let on_selection = best_on_color(selection, h2);

            Palette {
                desktop,
                desktop_deep,
                panel,
                document,
                control,
                control_hover,
                line,
                tab_inactive,
                accent,
                accent_dark,
                on_accent,
                focus,
                text,
                text_muted,
                text_disabled,
                success: fit_oklch_contrast(Oklch::new(0.74, 0.17, 148.0), panel, true, 3.0, 35.0),
                warning: fit_oklch_contrast(Oklch::new(0.80, 0.16, 82.0), panel, true, 3.0, 35.0),
                error: fit_oklch_contrast(Oklch::new(0.66, 0.21, 25.0), panel, true, 3.0, 35.0),
                media: Oklch::new(0.72, c2, h2).to_color(),
                selection,
                on_selection,
                extra: HashMap::new(),
            }
        } else {
            let nc = if appearance.high_contrast { 0.0 } else { 0.010 };
            let document = Color::rgb(255, 255, 255);
            let panel = Oklch::new(if appearance.high_contrast { 1.0 } else { 0.965 }, nc, h1).to_color();
            let desktop = Oklch::new(if appearance.high_contrast { 1.0 } else { 0.93 }, nc * 1.2, h1).to_color();
            let desktop_deep = Oklch::new(if appearance.high_contrast { 0.95 } else { 0.89 }, nc * 1.4, h1).to_color();
            let control = Oklch::new(if appearance.high_contrast { 0.96 } else { 0.935 }, nc * 1.2, h1).to_color();
            let control_hover = Oklch::new(if appearance.high_contrast { 0.90 } else { 0.895 }, nc * 1.5, h1).to_color();
            let line = if appearance.high_contrast { Color::rgb(0, 0, 0) } else { Oklch::new(0.80, nc * 1.8, h1).to_color() };
            let tab_inactive = Oklch::new(if appearance.high_contrast { 0.92 } else { 0.90 }, nc * 1.2, h1).to_color();

            let text_seed = Oklch::new(if appearance.high_contrast { 0.0 } else { 0.17 }, nc * 0.8, h1);
            let text = fit_oklch_contrast(text_seed, control_hover, false, 4.5, 60.0);
            let text_muted = fit_oklch_contrast(Oklch::new(0.42, nc * 1.2, h1), panel, false, 4.5, 48.0);
            let text_disabled = Oklch::new(0.65, nc * 0.6, h1).to_color();

            let accent_seed_l = if appearance.high_contrast { 0.34 } else { primary.l.clamp(0.42, 0.54) };
            let accent = fit_oklch_contrast(Oklch::new(accent_seed_l, c1, h1), panel, false, 3.2, 35.0);
            let accent_dark = Oklch::new((accent.to_oklch().l - 0.10).max(0.20), c1 * 0.9, h1).to_color();
            let on_accent = best_on_color(accent, h1);

            let focus = fit_oklch_contrast(Oklch::new(0.46, c2, h2), panel, false, 3.2, 35.0);
            let selection = fit_oklch_contrast(Oklch::new(0.48, c2 * 0.9, h2), panel, false, 3.0, 32.0);
            let on_selection = best_on_color(selection, h2);

            Palette {
                desktop,
                desktop_deep,
                panel,
                document,
                control,
                control_hover,
                line,
                tab_inactive,
                accent,
                accent_dark,
                on_accent,
                focus,
                text,
                text_muted,
                text_disabled,
                success: fit_oklch_contrast(Oklch::new(0.48, 0.16, 148.0), panel, false, 3.0, 35.0),
                warning: fit_oklch_contrast(Oklch::new(0.48, 0.14, 75.0), panel, false, 3.0, 35.0),
                error: fit_oklch_contrast(Oklch::new(0.48, 0.20, 25.0), panel, false, 3.0, 35.0),
                media: Oklch::new(0.50, c2, h2).to_color(),
                selection,
                on_selection,
                extra: HashMap::new(),
            }
        };

        base.id = id.into();
        base.name = name.into();
        base.palette = p;
        if appearance.high_contrast {
            base.focus_width = base.focus_width.max(3.0);
        }
        base.text_scale = (appearance.text_scale.clamp(50, 400) as f32) / 100.0;
        if appearance.reduce_motion {
            base = base.reduced_motion();
        }
        base
    }
}
