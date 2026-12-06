// Copyright (c) Vitaly Golik (mjojo)

#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! `hey-materials`: physically-inspired SDF optical materials and cursor-reactive glass panels (Phase 11).
//!
//! Provides presets built on [`hey_draw::OpticalMaterial`] (`Liquid Glass`, `Chamfered Crystal`,
//! `Brushed Metal`, `Neon Edge`), automatic `prefers-reduced-motion` / `high_contrast` / `eco_mode`
//! adaptation, and [`GlassPanel`] — a container widget that tracks pointer movement to drive
//! dynamic Fresnel & specular rim lighting.

use hey_core::{Color, NodeId, Point, Rect};
use hey_draw::{Border, DisplayList, DrawCmd, OpticalMaterial};
use hey_layout::Style;
use hey_style::{Appearance, Theme, WidgetState};
use hey_widgets::{Env, Ui, View, Widget};

/// Named optical material presets tuned for [`Theme`] palettes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MaterialPreset {
    /// Frosted refractive lens with chromatic dispersion and cursor-reactive Fresnel rim.
    LiquidGlass,
    /// Sharp, crystal-clear refractive prism with strong dispersion along 45° chamfers.
    ChamferedCrystal,
    /// Subtle anisotropic brushed metal surface with directional sheen.
    BrushedMetal,
    /// Glowing cybernetic edge (`hdr_boost > 1.0` shines above SDR white on HDR targets).
    NeonEdge {
        /// HDR emission multiplier (`1.0` = SDR, `2.5` = vivid HDR neon).
        hdr_boost: f32,
    },
}

impl MaterialPreset {
    /// Resolves this preset against `theme` into a concrete [`OpticalMaterial`].
    pub fn resolve(self, theme: &Theme) -> OpticalMaterial {
        let p = &theme.palette;
        match self {
            Self::LiquidGlass => OpticalMaterial {
                tint: p.panel.with_alpha(138),
                specular_color: Color::rgba(255, 255, 255, 220),
                blur_radius: 7.0,
                refraction_px: 12.0,
                bezel_width: 22.0,
                dispersion_px: 1.8,
                fresnel: 0.95,
                light_pos: Point::new(0.0, 0.0),
                light_radius: 0.0,
                hdr_boost: 1.15,
                anisotropy: 0.0,
                opacity: 0.96,
            },
            Self::ChamferedCrystal => OpticalMaterial {
                tint: p.control.with_alpha(72),
                specular_color: p.accent.lerp_oklch(Color::rgb(255, 255, 255), 0.65).with_alpha(235),
                blur_radius: 1.2,
                refraction_px: 18.0,
                bezel_width: 26.0,
                dispersion_px: 3.2,
                fresnel: 1.25,
                light_pos: Point::new(0.0, 0.0),
                light_radius: 0.0,
                hdr_boost: 1.35,
                anisotropy: 0.0,
                opacity: 0.94,
            },
            Self::BrushedMetal => OpticalMaterial {
                tint: p.control.with_alpha(225),
                specular_color: Color::rgba(240, 245, 255, 180),
                blur_radius: 3.0,
                refraction_px: 2.5,
                bezel_width: 14.0,
                dispersion_px: 0.0,
                fresnel: 0.70,
                light_pos: Point::new(0.0, 0.0),
                light_radius: 0.0,
                hdr_boost: 1.0,
                anisotropy: 0.85,
                opacity: 1.0,
            },
            Self::NeonEdge { hdr_boost } => OpticalMaterial {
                tint: p.panel.with_alpha(205),
                specular_color: p.accent.with_alpha(255),
                blur_radius: 4.5,
                refraction_px: 6.0,
                bezel_width: 16.0,
                dispersion_px: 1.0,
                fresnel: 1.35,
                light_pos: Point::new(0.0, 0.0),
                light_radius: 0.0,
                hdr_boost: hdr_boost.max(1.0),
                anisotropy: 0.0,
                opacity: 0.98,
            },
        }
    }
}

/// Adapts an [`OpticalMaterial`] to user accessibility (`high_contrast`, `reduce_motion`) and battery `eco_mode`.
pub fn adapt_material(mut mat: OpticalMaterial, appearance: Appearance, eco_mode: bool) -> OpticalMaterial {
    if appearance.high_contrast {
        // High-contrast disables translucent refraction/blur so text legibility is unconditional.
        mat.tint = mat.tint.with_alpha(255);
        mat.blur_radius = 0.0;
        mat.refraction_px = 0.0;
        mat.dispersion_px = 0.0;
        mat.opacity = 1.0;
    } else if eco_mode {
        mat.blur_radius = (mat.blur_radius * 0.5).min(2.0);
        mat.dispersion_px = 0.0;
    }
    if appearance.reduce_motion {
        // Disable dynamic cursor spotlight tracking under reduced motion.
        mat.light_radius = 0.0;
    }
    mat
}

/// Fluent builder for custom [`OpticalMaterial`] definitions.
#[derive(Clone, Copy, Debug)]
pub struct MaterialBuilder {
    inner: OpticalMaterial,
}

impl Default for MaterialBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl MaterialBuilder {
    /// Starts from [`OpticalMaterial::default`].
    pub fn new() -> Self {
        Self { inner: OpticalMaterial::default() }
    }

    /// Starts from a [`MaterialPreset`] resolved against `theme`.
    pub fn from_preset(preset: MaterialPreset, theme: &Theme) -> Self {
        Self { inner: preset.resolve(theme) }
    }

    /// Sets surface `tint`.
    pub fn tint(mut self, tint: Color) -> Self {
        self.inner.tint = tint;
        self
    }

    /// Sets rim/specular highlight colour.
    pub fn specular(mut self, color: Color) -> Self {
        self.inner.specular_color = color;
        self
    }

    /// Sets backdrop blur radius in logical/physical pixels.
    pub fn blur(mut self, radius_px: f32) -> Self {
        self.inner.blur_radius = radius_px.max(0.0);
        self
    }

    /// Sets lens refraction displacement and bezel width.
    pub fn refraction(mut self, refraction_px: f32, bezel_width: f32) -> Self {
        self.inner.refraction_px = refraction_px;
        self.inner.bezel_width = bezel_width.max(1.0);
        self
    }

    /// Sets RGB chromatic dispersion offset in pixels.
    pub fn dispersion(mut self, dispersion_px: f32) -> Self {
        self.inner.dispersion_px = dispersion_px.max(0.0);
        self
    }

    /// Sets Fresnel rim intensity.
    pub fn fresnel(mut self, fresnel: f32) -> Self {
        self.inner.fresnel = fresnel.max(0.0);
        self
    }

    /// Attaches a point/cursor light source `(pos, radius)`.
    pub fn light(mut self, pos: Point, radius: f32) -> Self {
        self.inner.light_pos = pos;
        self.inner.light_radius = radius.max(0.0);
        self
    }

    /// Sets HDR luminance boost (`1.0` = SDR, `> 1.0` = HDR).
    pub fn hdr_boost(mut self, boost: f32) -> Self {
        self.inner.hdr_boost = boost.max(0.0);
        self
    }

    /// Sets anisotropic brushed metal grain (`0.0..=1.0`).
    pub fn anisotropy(mut self, anisotropy: f32) -> Self {
        self.inner.anisotropy = anisotropy.clamp(0.0, 1.0);
        self
    }

    /// Finishes building the [`OpticalMaterial`].
    pub fn build(self) -> OpticalMaterial {
        self.inner
    }
}

/// Interactive container widget painted with [`DrawCmd::Material`], tracking pointer coordinates
/// to illuminate its chamfered Fresnel rim dynamically (unless reduced motion is active).
pub struct GlassPanel {
    material: OpticalMaterial,
    chamfer: f32,
    border: Option<Border>,
    pointer: Option<Point>,
    spotlight_radius: f32,
}

impl GlassPanel {
    /// Adds a [`GlassPanel`] container node into `ui` under `parent` and returns its [`NodeId`].
    pub fn add<Msg: 'static>(
        ui: &mut Ui<Msg>,
        parent: NodeId,
        mut style: Style,
        material: OpticalMaterial,
        chamfer: Option<f32>,
        border: Option<Border>,
    ) -> NodeId {
        let ch = chamfer.unwrap_or(ui.env.theme.chamfer[1]);
        if let Some(b) = border {
            style.padding.top += b.width;
            style.padding.right += b.width;
            style.padding.bottom += b.width;
            style.padding.left += b.width;
        }
        let spotlight = if ui.env.theme.fast_ms <= 0.0 { 0.0 } else { 180.0 };
        let panel = Self { material, chamfer: ch, border, pointer: None, spotlight_radius: spotlight };
        ui.add_container_widget(parent, style, panel)
    }

    /// Declarative [`View`] wrapper for a [`GlassPanel`] with reconciled `children`.
    pub fn view<Msg: 'static>(key: impl Into<hey_core::Key>, style: Style, preset: MaterialPreset, children: Vec<View<Msg>>) -> View<Msg> {
        let key = key.into();
        let bg_key = match &key {
            hey_core::Key::Name(s) => hey_core::Key::Name(format!("{s}:glass-bg")),
            hey_core::Key::Index(i) => hey_core::Key::Name(format!("idx-{i}:glass-bg")),
        };
        let mut outer = Style::stack();
        outer.width = style.width;
        outer.height = style.height;
        outer.grow = style.grow;
        outer.margin = style.margin;
        let inner_pad = style.padding;
        let mut all = Vec::with_capacity(1 + children.len());
        let disc = match preset {
            MaterialPreset::LiquidGlass => 1u8,
            MaterialPreset::ChamferedCrystal => 2,
            MaterialPreset::BrushedMetal => 3,
            MaterialPreset::NeonEdge { .. } => 4,
        };
        all.push(View::leaf(bg_key, disc, move |ui, p| {
            let mat = preset.resolve(&ui.env.theme);
            let border = Some(Border { width: 1.0, color: ui.env.theme.palette.line.with_alpha(140) });
            Self::add(ui, p, Style::column().grow(1.0), mat, None, border)
        }));
        all.push(View::container(hey_core::Key::Name("glass-body".into()), Style::column().padding(inner_pad).gap(style.gap), children));
        View::container(key, outer, all)
    }
}

impl<Msg> Widget<Msg> for GlassPanel {
    fn pointer_move(&mut self, env: &Env, _rect: Rect, pos: Point) -> bool {
        if env.theme.fast_ms <= 0.0 || self.spotlight_radius <= 0.0 {
            return false;
        }
        let changed = self.pointer != Some(pos);
        self.pointer = Some(pos);
        changed
    }

    fn save_state(&self) -> Option<Box<dyn std::any::Any>> {
        self.pointer.map(|p| Box::new(p) as Box<dyn std::any::Any>)
    }

    fn load_state(&mut self, state: Box<dyn std::any::Any>) {
        if let Ok(p) = state.downcast::<Point>() {
            self.pointer = Some(*p);
        }
    }

    fn paint(&self, env: &Env, rect: Rect, state: WidgetState, out: &mut DisplayList) {
        let mut mat = self.material;
        if env.theme.fast_ms > 0.0 && state.contains(WidgetState::HOVERED) {
            if let Some(p) = self.pointer {
                mat.light_pos = p;
                mat.light_radius = self.spotlight_radius;
            }
        }
        out.push(DrawCmd::Material { rect, chamfer: self.chamfer, border: self.border, material: mat });
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accessibility_and_eco_adaptation() {
        let theme = Theme::dark();
        let glass = MaterialPreset::LiquidGlass.resolve(&theme);
        assert!(glass.blur_radius > 0.0 && glass.refraction_px > 0.0);

        let hc = adapt_material(glass, Appearance { dark: true, high_contrast: true, reduce_motion: true, text_scale: 100 }, false);
        assert_eq!(hc.blur_radius, 0.0);
        assert_eq!(hc.refraction_px, 0.0);
        assert_eq!(hc.tint.a, 255);
        assert_eq!(hc.light_radius, 0.0);

        let eco = adapt_material(glass, Appearance::default(), true);
        assert!(eco.blur_radius <= 2.0);
        assert_eq!(eco.dispersion_px, 0.0);
    }
}
