// Copyright (c) Vitaly Golik (mjojo)

//! Draw commands and their parameters: rectangles, borders, shadows, materials, text and images.

use hey_core::{Color, Point, Rect};

/// Border; centered on the rectangle edge (ADR rule).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Border {
    /// Stroke width in physical pixels.
    pub width: f32,
    /// Stroke colour.
    pub color: Color,
}

/// Shadow: offset, blur radius, color.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    /// Shadow offset in physical pixels.
    pub offset: Point,
    /// Blur radius in physical pixels.
    pub blur: f32,
    /// Shadow colour.
    pub color: Color,
}

/// Identifier of an image stored in [`crate::ImageStore`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ImageId(pub u32);

/// A single glyph: font-local identifier and baseline position (physical pixels).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph {
    /// Font-specific glyph index.
    pub id: u32,
    /// Baseline X in physical pixels.
    pub x: f32,
    /// Baseline Y in physical pixels.
    pub y: f32,
}

/// Positioned glyph run emitted by `hey-text`.
#[derive(Clone, Debug, PartialEq)]
pub struct GlyphRun {
    /// Font identifier in `hey_text::Fonts`.
    pub font: u32,
    /// Font size in physical pixels.
    pub size_px: f32,
    /// Text colour.
    pub color: Color,
    /// Positioned glyphs.
    pub glyphs: Vec<Glyph>,
}

/// CPU quality tier for [`DrawCmd::Material`] (ADR-6 golden parity vs interactive fallback).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MaterialQuality {
    /// Fast interactive software fallback (downsampled backdrop tint + analytical SDF rim, <= 16 ms budget).
    #[default]
    Fast,
    /// Exact software reference matching the GPU `material.wgsl` SDF refraction, Kawase blur,
    /// and chromatic dispersion math within `<= 2/255`.
    Exact,
}

/// Physically-inspired SDF optical material (`Liquid Glass`, `Chamfered Crystal`, `Brushed Metal`, `Neon Edge`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OpticalMaterial {
    /// Surface tint (`a` controls tint blend weight over refracted backdrop).
    pub tint: Color,
    /// Rim / specular / neon highlight colour (`a` scales rim intensity).
    pub specular_color: Color,
    /// Backdrop blur radius in physical pixels (`0.0` = clear crystal).
    pub blur_radius: f32,
    /// Inward lens refraction displacement in physical pixels (`0.0..=48.0`).
    pub refraction_px: f32,
    /// Bezel width in physical pixels over which lens curvature and Fresnel decay (`>= 1.0`).
    pub bezel_width: f32,
    /// Chromatic dispersion RGB split in physical pixels along the SDF normal (`0.0..=8.0`).
    pub dispersion_px: f32,
    /// Fresnel / rim highlight strength (`0.0..=2.0`).
    pub fresnel: f32,
    /// Optional interactive cursor / point-light position in physical pixels.
    pub light_pos: Point,
    /// Falloff radius of `light_pos` in physical pixels (`0.0` = directional top-left sheen only).
    pub light_radius: f32,
    /// HDR emission / specular multiplier (`1.0` = SDR, `> 1.0` = HDR luminance above SDR white).
    pub hdr_boost: f32,
    /// Horizontal brushed metal grain (`0.0` = isotropic glass, `0.0..=1.0` = brushed metal).
    pub anisotropy: f32,
    /// Overall surface opacity (`0.0..=1.0`).
    pub opacity: f32,
}

impl Default for OpticalMaterial {
    fn default() -> Self {
        Self {
            tint: Color::rgba(220, 235, 255, 42),
            specular_color: Color::rgba(255, 255, 255, 210),
            blur_radius: 6.0,
            refraction_px: 10.0,
            bezel_width: 18.0,
            dispersion_px: 1.5,
            fresnel: 0.85,
            light_pos: Point::new(0.0, 0.0),
            light_radius: 0.0,
            hdr_boost: 1.0,
            anisotropy: 0.0,
            opacity: 1.0,
        }
    }
}

impl OpticalMaterial {
    /// Smoothly interpolates two optical materials (colours in perceptual OKLCH space).
    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let f = |a: f32, b: f32| a + (b - a) * t;
        Self {
            tint: self.tint.lerp_oklch(other.tint, t),
            specular_color: self.specular_color.lerp_oklch(other.specular_color, t),
            blur_radius: f(self.blur_radius, other.blur_radius),
            refraction_px: f(self.refraction_px, other.refraction_px),
            bezel_width: f(self.bezel_width, other.bezel_width),
            dispersion_px: f(self.dispersion_px, other.dispersion_px),
            fresnel: f(self.fresnel, other.fresnel),
            light_pos: Point::new(f(self.light_pos.x, other.light_pos.x), f(self.light_pos.y, other.light_pos.y)),
            light_radius: f(self.light_radius, other.light_radius),
            hdr_boost: f(self.hdr_boost, other.hdr_boost),
            anisotropy: f(self.anisotropy, other.anisotropy),
            opacity: f(self.opacity, other.opacity),
        }
    }
}

/// Backend-neutral drawing primitive in physical pixel coordinates.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum DrawCmd {
    /// `chamfer` is a 45° cut (px) on the top-left and bottom-right corners only (design from design/).
    Rect {
        /// Bounding rectangle.
        rect: Rect,
        /// Solid fill colour.
        fill: Color,
        /// Optional centered border.
        border: Option<Border>,
        /// 45° corner chamfer size in physical pixels.
        chamfer: f32,
        /// Optional drop shadow.
        shadow: Option<Shadow>,
    },
    /// Optical SDF material surface (refraction, backdrop blur, dispersion, Fresnel/HDR specular).
    Material {
        /// Bounding rectangle.
        rect: Rect,
        /// 45° corner chamfer size in physical pixels.
        chamfer: f32,
        /// Optional crisp centered border over the optical surface.
        border: Option<Border>,
        /// Optical shader parameters.
        material: OpticalMaterial,
    },
    /// Anti-aliased capsule line segment.
    Line {
        /// Start point.
        a: Point,
        /// End point.
        b: Point,
        /// Stroke width in physical pixels.
        width: f32,
        /// Line colour.
        color: Color,
    },
    /// Positioned glyph run.
    Text(GlyphRun),
    /// Raster image stretched nearest-neighbour to `rect`.
    Image {
        /// Destination rectangle.
        rect: Rect,
        /// Image handle.
        image: ImageId,
    },
    /// Pushes a scissor/clip rectangle intersected with the active clip stack.
    ClipPush(Rect),
    /// Pops the top clip rectangle from the stack.
    ClipPop,
}

impl DrawCmd {
    /// A plain filled rectangle without border, chamfer or shadow.
    pub fn fill(rect: Rect, color: Color) -> Self {
        DrawCmd::Rect { rect, fill: color, border: None, chamfer: 0.0, shadow: None }
    }
}
