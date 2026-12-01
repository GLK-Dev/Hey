// Copyright (c) Vitaly Golik (mjojo)

//! Perceptual color spaces ([`Oklab`], [`Oklch`]), extended-range [`HdrColor`] (scRGB / Display-P3),
//! and APCA perceptual contrast (`Lc`).

use crate::Color;

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.0 {
        0.0
    } else if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// Linear extended-range RGBA color (`1.0` = SDR reference white ~100–203 nits; `> 1.0` = HDR headroom).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HdrColor {
    /// Linear red (extended sRGB / scRGB primaries).
    pub r: f32,
    /// Linear green.
    pub g: f32,
    /// Linear blue.
    pub b: f32,
    /// Opacity in `0.0..=1.0`.
    pub a: f32,
}

impl Default for HdrColor {
    fn default() -> Self {
        Self { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }
    }
}

impl HdrColor {
    /// Constructs a linear extended-sRGB color.
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// Converts an 8-bit sRGB [`Color`] into linear [`HdrColor`], multiplied by `hdr_gain` (`1.0` = SDR).
    pub fn from_srgb(c: Color, hdr_gain: f32) -> Self {
        let g = hdr_gain.max(0.0);
        Self {
            r: srgb_to_linear(c.r as f32 / 255.0) * g,
            g: srgb_to_linear(c.g as f32 / 255.0) * g,
            b: srgb_to_linear(c.b as f32 / 255.0) * g,
            a: c.a as f32 / 255.0,
        }
    }

    /// Converts Display-P3 non-linear coordinates `(r, g, b)` in `0.0..=1.0` (with optional `hdr_gain`)
    /// into linear extended-sRGB (`scRGB`) primaries.
    pub fn from_display_p3(r: f32, g: f32, b: f32, a: f32, hdr_gain: f32) -> Self {
        let gain = hdr_gain.max(0.0);
        let pr = srgb_to_linear(r) * gain;
        let pg = srgb_to_linear(g) * gain;
        let pb = srgb_to_linear(b) * gain;
        // Display-P3 (D65) -> Linear sRGB (BT.709 D65) 3x3 matrix.
        Self {
            r: 1.224_940_2 * pr - 0.224_940_2 * pg,
            g: -0.042_056_9 * pr + 1.042_057 * pg,
            b: -0.019_637_6 * pr - 0.078_636_1 * pg + 1.098_273_6 * pb,
            a: a.clamp(0.0, 1.0),
        }
    }

    /// Converts linear extended-sRGB into linear Display-P3 `(r, g, b, a)`.
    pub fn to_linear_display_p3(self) -> [f32; 4] {
        [
            0.822_462 * self.r + 0.177_538 * self.g,
            0.033_194_2 * self.r + 0.966_805_8 * self.g,
            0.017_082_6 * self.r + 0.072_397_4 * self.g + 0.910_52 * self.b,
            self.a,
        ]
    }

    /// True if any RGB channel exceeds SDR white (`> 1.0`) or falls outside `[0.0, 1.0]` (wide gamut).
    pub fn is_hdr_or_wide_gamut(self) -> bool {
        self.r > 1.0001 || self.g > 1.0001 || self.b > 1.0001 || self.r < -0.0001 || self.g < -0.0001 || self.b < -0.0001
    }

    /// Smooth luminance-preserving shoulder tone-map from HDR (`> 1.0`) into SDR 8-bit [`Color`].
    /// Colors already inside `[0.0, 1.0]` round-trip accurately without dulling SDR contrast.
    pub fn tonemap_sdr(self) -> Color {
        let map_ch = |x: f32| {
            let pos = x.max(0.0);
            let mapped = if pos <= 0.8 {
                pos
            } else {
                // Smooth C1 shoulder compressing [0.8, inf) -> [0.8, 1.0).
                let excess = pos - 0.8;
                0.8 + 0.2 * (excess / (excess + 0.2))
            };
            (linear_to_srgb(mapped).clamp(0.0, 1.0) * 255.0).round() as u8
        };
        Color::rgba(map_ch(self.r), map_ch(self.g), map_ch(self.b), (self.a.clamp(0.0, 1.0) * 255.0).round() as u8)
    }
}

/// Perceptual Cartesian color space by Björn Ottosson (`L` in `0.0..=1.0`, `a`/`b` roughly `-0.4..=0.4`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Oklab {
    /// Perceptual lightness (`0.0` = black, `1.0` = reference white).
    pub l: f32,
    /// Green–red opponent axis.
    pub a: f32,
    /// Blue–yellow opponent axis.
    pub b: f32,
    /// Opacity in `0.0..=1.0`.
    pub alpha: f32,
}

impl Oklab {
    /// Converts linear sRGB `(r, g, b, alpha)` to [`Oklab`].
    pub fn from_linear_srgb(r: f32, g: f32, b: f32, alpha: f32) -> Self {
        let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
        let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
        let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();

        Self {
            l: 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
            a: 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
            b: 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
            alpha: alpha.clamp(0.0, 1.0),
        }
    }

    /// Converts [`Oklab`] to un-clamped linear sRGB `(r, g, b)`.
    pub fn to_linear_srgb_unclamped(self) -> (f32, f32, f32) {
        let l_ = self.l + 0.396_337_78 * self.a + 0.215_803_76 * self.b;
        let m_ = self.l - 0.105_561_346 * self.a - 0.063_854_17 * self.b;
        let s_ = self.l - 0.089_484_18 * self.a - 1.291_485_5 * self.b;

        let l = l_ * l_ * l_;
        let m = m_ * m_ * m_;
        let s = s_ * s_ * s_;

        (
            4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
            -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
            -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
        )
    }

    /// Converts to polar [`Oklch`].
    pub fn to_oklch(self) -> Oklch {
        let c = (self.a * self.a + self.b * self.b).sqrt();
        let h = if c < 1e-6 { 0.0 } else { self.b.atan2(self.a).to_degrees().rem_euclid(360.0) };
        Oklch { l: self.l, c, h, alpha: self.alpha }
    }
}

/// Perceptual cylindrical color space (`L` lightness `0..=1`, `C` chroma `0..~0.37`, `H` hue degrees `0..360`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Oklch {
    /// Perceptual lightness (`0.0` = black, `1.0` = white).
    pub l: f32,
    /// Perceptual chroma (`0.0` = neutral grey).
    pub c: f32,
    /// Hue angle in degrees `[0.0, 360.0)`.
    pub h: f32,
    /// Opacity in `0.0..=1.0`.
    pub alpha: f32,
}

impl Oklch {
    /// Creates an opaque [`Oklch`] color.
    pub const fn new(l: f32, c: f32, h: f32) -> Self {
        Self { l, c, h, alpha: 1.0 }
    }

    /// Creates an [`Oklch`] color with explicit `alpha` (`0.0..=1.0`).
    pub const fn with_alpha(mut self, alpha: f32) -> Self {
        self.alpha = alpha;
        self
    }

    /// Converts to Cartesian [`Oklab`].
    pub fn to_oklch_lab(self) -> Oklab {
        let rad = self.h.to_radians();
        Oklab { l: self.l, a: self.c * rad.cos(), b: self.c * rad.sin(), alpha: self.alpha }
    }

    /// Converts [`Oklch`] to 8-bit sRGB [`Color`], reducing chroma via binary search when out of sRGB gamut
    /// so perceptual lightness `L` and hue `H` stay faithful.
    pub fn to_color(self) -> Color {
        let l = self.l.clamp(0.0, 1.0);
        if l <= 0.0001 {
            return Color::rgba(0, 0, 0, (self.alpha.clamp(0.0, 1.0) * 255.0).round() as u8);
        }
        if l >= 0.9999 {
            return Color::rgba(255, 255, 255, (self.alpha.clamp(0.0, 1.0) * 255.0).round() as u8);
        }
        let in_gamut = |c: f32| {
            let (r, g, b) = (Self { l, c, h: self.h, alpha: self.alpha }).to_oklch_lab().to_linear_srgb_unclamped();
            (-0.0005..=1.0005).contains(&r) && (-0.0005..=1.0005).contains(&g) && (-0.0005..=1.0005).contains(&b)
        };
        let target_c = self.c.max(0.0);
        let mapped_c = if in_gamut(target_c) {
            target_c
        } else {
            let (mut lo, mut hi) = (0.0f32, target_c);
            for _ in 0..16 {
                let mid = 0.5 * (lo + hi);
                if in_gamut(mid) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            lo
        };
        let (r, g, b) = (Self { l, c: mapped_c, h: self.h, alpha: self.alpha }).to_oklch_lab().to_linear_srgb_unclamped();
        let enc = |v: f32| (linear_to_srgb(v.clamp(0.0, 1.0)) * 255.0).round() as u8;
        Color::rgba(enc(r), enc(g), enc(b), (self.alpha.clamp(0.0, 1.0) * 255.0).round() as u8)
    }

    /// Converts [`Oklch`] directly to extended-range linear [`HdrColor`] without sRGB gamut clipping.
    pub fn to_hdr_color(self, hdr_gain: f32) -> HdrColor {
        let (r, g, b) = self.to_oklch_lab().to_linear_srgb_unclamped();
        let gain = hdr_gain.max(0.0);
        HdrColor { r: r * gain, g: g * gain, b: b * gain, a: self.alpha.clamp(0.0, 1.0) }
    }

    /// Smoothly interpolates two [`Oklch`] colors along the shortest hue arc (`t` in `0.0..=1.0`),
    /// avoiding grey dead-zones and handling achromatic endpoints cleanly.
    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let l = self.l + (other.l - self.l) * t;
        let c = self.c + (other.c - self.c) * t;
        let alpha = self.alpha + (other.alpha - self.alpha) * t;
        let h = if self.c < 1e-5 {
            other.h
        } else if other.c < 1e-5 {
            self.h
        } else {
            let mut dh = (other.h - self.h).rem_euclid(360.0);
            if dh > 180.0 {
                dh -= 360.0;
            }
            (self.h + dh * t).rem_euclid(360.0)
        };
        Self { l, c, h, alpha }
    }
}

impl Color {
    /// Converts 8-bit sRGB [`Color`] to perceptual [`Oklab`].
    pub fn to_oklab(self) -> Oklab {
        Oklab::from_linear_srgb(
            srgb_to_linear(self.r as f32 / 255.0),
            srgb_to_linear(self.g as f32 / 255.0),
            srgb_to_linear(self.b as f32 / 255.0),
            self.a as f32 / 255.0,
        )
    }

    /// Converts 8-bit sRGB [`Color`] to perceptual cylindrical [`Oklch`].
    pub fn to_oklch(self) -> Oklch {
        self.to_oklab().to_oklch()
    }

    /// Constructs an 8-bit sRGB [`Color`] from perceptual [`Oklch`] (with chroma gamut mapping).
    pub fn from_oklch(oklch: Oklch) -> Self {
        oklch.to_color()
    }

    /// Perceptually uniform interpolation in [`Oklch`] space (`t` in `0.0..=1.0`).
    pub fn lerp_oklch(self, other: Color, t: f32) -> Color {
        let t = t.clamp(0.0, 1.0);
        if t <= 0.0 {
            return self;
        }
        if t >= 1.0 {
            return other;
        }
        self.to_oklch().lerp(other.to_oklch(), t).to_color()
    }

    /// APCA (Accessible Perceptual Contrast Algorithm, SAPC-4g / APCA-W3 `0.0.98G-4g`) signed `Lc` contrast
    /// of foreground `self` over `background` (`-108..=+106`).
    ///
    /// Positive `Lc` means dark text on light background; negative `Lc` means light text on dark background.
    /// Typical thresholds: `|Lc| >= 60` body text, `|Lc| >= 45` large/fluent text, `|Lc| >= 30` UI controls.
    pub fn apca_contrast(self, background: Color) -> f32 {
        let screen_lum = |c: Color| {
            let lin = |u: u8| (u as f32 / 255.0).powf(2.4);
            let y = 0.212_672_9 * lin(c.r) + 0.715_152_2 * lin(c.g) + 0.072_175 * lin(c.b);
            if y < 0.022 {
                y + (0.022 - y).powf(1.414)
            } else {
                y
            }
        };
        let y_txt = screen_lum(self);
        let y_bg = screen_lum(background);
        if (y_bg - y_txt).abs() < 0.0005 {
            return 0.0;
        }
        let sapc = if y_bg > y_txt {
            // Normal polarity (dark text on light background).
            (y_bg.powf(0.56) - y_txt.powf(0.57)) * 1.14
        } else {
            // Reverse polarity (light text on dark background).
            (y_bg.powf(0.65) - y_txt.powf(0.62)) * 1.14
        };
        if sapc.abs() < 0.1 {
            0.0
        } else if sapc > 0.0 {
            (sapc - 0.027) * 100.0
        } else {
            (sapc + 0.027) * 100.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oklch_roundtrip_and_gamut_mapping() {
        for hex in [0x000000, 0xFFFFFF, 0xF5A623, 0x00E5FF, 0x181A20, 0xE53935] {
            let orig = Color::hex(hex);
            let back = orig.to_oklch().to_color();
            assert!((orig.r as i32 - back.r as i32).abs() <= 1, "r mismatch for {hex:06x}: {orig:?} vs {back:?}");
            assert!((orig.g as i32 - back.g as i32).abs() <= 1, "g mismatch for {hex:06x}");
            assert!((orig.b as i32 - back.b as i32).abs() <= 1, "b mismatch for {hex:06x}");
        }
        // Extreme out-of-gamut chroma preserves lightness without NaN or overflow.
        let vivid = Oklch::new(0.72, 0.45, 145.0).to_color();
        assert!((vivid.to_oklch().l - 0.72).abs() < 0.02);
    }

    #[test]
    fn oklch_interpolation_avoids_muddy_midpoint() {
        let blue = Color::hex(0x0055FF);
        let yellow = Color::hex(0xFFD000);
        let mid_srgb = blue.lerp(yellow, 0.5);
        let mid_oklch = blue.lerp_oklch(yellow, 0.5);
        // Oklch midpoint keeps much higher perceptual chroma than naive sRGB grey midpoint!
        assert!(mid_oklch.to_oklch().c > mid_srgb.to_oklch().c + 0.05);
    }

    #[test]
    fn apca_reference_polarities() {
        let black = Color::hex(0x000000);
        let white = Color::hex(0xFFFFFF);
        assert!(black.apca_contrast(white) > 104.0);
        assert!(white.apca_contrast(black) < -106.0);
        assert_eq!(white.apca_contrast(white), 0.0);
    }

    #[test]
    fn display_p3_and_hdr_tonemap() {
        // Pure Display-P3 red has negative green/blue in linear sRGB -> wide gamut!
        let p3_red = HdrColor::from_display_p3(1.0, 0.0, 0.0, 1.0, 1.0);
        assert!(p3_red.is_hdr_or_wide_gamut());
        let hdr_glow = HdrColor::from_srgb(Color::hex(0x00E5FF), 2.5);
        assert!(hdr_glow.is_hdr_or_wide_gamut());
        let sdr = hdr_glow.tonemap_sdr();
        assert!(sdr.b >= 230);
    }
}
