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

/// Compositing mode applied when [`DrawCmd::PopLayer`] merges an offscreen layer into its backdrop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BlendMode {
    /// Standard Porter-Duff source-over (`src + dst * (1 - src_a)`).
    #[default]
    Normal,
    /// Darkening multiply (`src * dst`).
    Multiply,
    /// Brightening screen (`src + dst - src * dst`).
    Screen,
    /// Linear additive glow (`min(src + dst, 1)` on SDR, unclamped on HDR).
    Plus,
}

/// 2D affine matrix `[[a, c, tx], [b, d, ty]]` mapping `(x, y)` to `(a*x + c*y + tx, b*x + d*y + ty)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform2D {
    /// X scale / cosine term.
    pub a: f32,
    /// Y skew / sine term.
    pub b: f32,
    /// X skew / negative-sine term.
    pub c: f32,
    /// Y scale / cosine term.
    pub d: f32,
    /// X translation in physical pixels.
    pub tx: f32,
    /// Y translation in physical pixels.
    pub ty: f32,
}

impl Default for Transform2D {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Transform2D {
    /// Identity transform (`x' = x, y' = y`).
    pub const IDENTITY: Self = Self { a: 1.0, b: 0.0, c: 0.0, d: 1.0, tx: 0.0, ty: 0.0 };

    /// Pure translation by `(tx, ty)`.
    pub const fn translate(tx: f32, ty: f32) -> Self {
        Self { a: 1.0, b: 0.0, c: 0.0, d: 1.0, tx, ty }
    }

    /// Scale around the origin `(0, 0)`.
    pub const fn scale(sx: f32, sy: f32) -> Self {
        Self { a: sx, b: 0.0, c: 0.0, d: sy, tx: 0.0, ty: 0.0 }
    }

    /// Scale by `(sx, sy)` around `origin`.
    pub fn scale_around(sx: f32, sy: f32, origin: Point) -> Self {
        Self::translate(origin.x, origin.y).then(Self::scale(sx, sy)).then(Self::translate(-origin.x, -origin.y))
    }

    /// Clockwise screen-space rotation (Y-down) by `radians` around `(0, 0)`.
    pub fn rotate(radians: f32) -> Self {
        let (s, c) = radians.sin_cos();
        Self { a: c, b: s, c: -s, d: c, tx: 0.0, ty: 0.0 }
    }

    /// Clockwise screen-space rotation by `radians` around `origin`.
    pub fn rotate_around(radians: f32, origin: Point) -> Self {
        Self::translate(origin.x, origin.y).then(Self::rotate(radians)).then(Self::translate(-origin.x, -origin.y))
    }

    /// Matrix multiplication `self * inner` (applies `inner` first, then `self`).
    pub fn then(self, inner: Self) -> Self {
        Self {
            a: self.a * inner.a + self.c * inner.b,
            b: self.b * inner.a + self.d * inner.b,
            c: self.a * inner.c + self.c * inner.d,
            d: self.b * inner.c + self.d * inner.d,
            tx: self.a * inner.tx + self.c * inner.ty + self.tx,
            ty: self.b * inner.tx + self.d * inner.ty + self.ty,
        }
    }

    /// Maps `p` through this affine transform.
    pub fn apply(self, p: Point) -> Point {
        Point::new(self.a * p.x + self.c * p.y + self.tx, self.b * p.x + self.d * p.y + self.ty)
    }

    /// Axis-aligned bounding box of `r`'s four corners after applying `self`.
    pub fn transform_rect_bounds(self, r: Rect) -> Rect {
        let corners = [
            self.apply(Point::new(r.x, r.y)),
            self.apply(Point::new(r.right(), r.y)),
            self.apply(Point::new(r.x, r.bottom())),
            self.apply(Point::new(r.right(), r.bottom())),
        ];
        let mut x0 = corners[0].x;
        let mut y0 = corners[0].y;
        let mut x1 = corners[0].x;
        let mut y1 = corners[0].y;
        for c in &corners[1..] {
            x0 = x0.min(c.x);
            y0 = y0.min(c.y);
            x1 = x1.max(c.x);
            y1 = y1.max(c.y);
        }
        Rect::new(x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0))
    }

    /// Analytic inverse, or `None` if singular / non-finite.
    pub fn invert(self) -> Option<Self> {
        if !self.is_finite() {
            return None;
        }
        let det = self.a * self.d - self.b * self.c;
        if !det.is_finite() || det.abs() < 1e-6 {
            return None;
        }
        let inv = 1.0 / det;
        let a = self.d * inv;
        let b = -self.b * inv;
        let c = -self.c * inv;
        let d = self.a * inv;
        let tx = -(a * self.tx + c * self.ty);
        let ty = -(b * self.tx + d * self.ty);
        let out = Self { a, b, c, d, tx, ty };
        out.is_finite().then_some(out)
    }

    /// Average local length of one unit step (used on an inverse matrix to convert local SDF to screen pixels).
    pub fn pixel_scale(self) -> f32 {
        let sx = (self.a * self.a + self.b * self.b).sqrt();
        let sy = (self.c * self.c + self.d * self.d).sqrt();
        ((sx + sy) * 0.5).max(1e-4)
    }

    /// `true` when within `1e-5` of [`Self::IDENTITY`].
    pub fn is_identity(self) -> bool {
        (self.a - 1.0).abs() < 1e-5
            && self.b.abs() < 1e-5
            && self.c.abs() < 1e-5
            && (self.d - 1.0).abs() < 1e-5
            && self.tx.abs() < 1e-4
            && self.ty.abs() < 1e-4
    }

    /// `true` when all six matrix components are finite numbers.
    pub fn is_finite(self) -> bool {
        self.a.is_finite() && self.b.is_finite() && self.c.is_finite() && self.d.is_finite() && self.tx.is_finite() && self.ty.is_finite()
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
    /// Redirects subsequent commands into a transparent offscreen compositing layer.
    PushLayer {
        /// Group opacity in `0.0..=1.0` applied on [`Self::PopLayer`] without internal alpha bleeding.
        opacity: f32,
        /// Compositing blend mode against the parent backdrop.
        blend: BlendMode,
    },
    /// Composites the active offscreen layer back into its parent target.
    PopLayer,
    /// Pushes a 2D affine transform multiplied onto the current transform stack.
    PushTransform(Transform2D),
    /// Pops the top 2D affine transform from the stack.
    PopTransform,
}

impl DrawCmd {
    /// A plain filled rectangle without border, chamfer or shadow.
    pub fn fill(rect: Rect, color: Color) -> Self {
        DrawCmd::Rect { rect, fill: color, border: None, chamfer: 0.0, shadow: None }
    }
    /// Returns `true` when all numeric parameters of this command are finite (not `NaN` or `±Infinity`).
    pub fn is_finite(&self) -> bool {
        let fin_pt = |p: Point| p.x.is_finite() && p.y.is_finite();
        let fin_rect = |r: Rect| r.x.is_finite() && r.y.is_finite() && r.w.is_finite() && r.h.is_finite();
        match self {
            DrawCmd::Rect { rect, border, chamfer, shadow, .. } => {
                fin_rect(*rect)
                    && chamfer.is_finite()
                    && border.is_none_or(|b| b.width.is_finite())
                    && shadow.is_none_or(|s| fin_pt(s.offset) && s.blur.is_finite())
            }
            DrawCmd::Material { rect, chamfer, border, material } => {
                fin_rect(*rect)
                    && chamfer.is_finite()
                    && border.is_none_or(|b| b.width.is_finite())
                    && material.blur_radius.is_finite()
                    && material.refraction_px.is_finite()
                    && material.bezel_width.is_finite()
                    && material.dispersion_px.is_finite()
                    && material.fresnel.is_finite()
                    && fin_pt(material.light_pos)
                    && material.light_radius.is_finite()
                    && material.hdr_boost.is_finite()
                    && material.anisotropy.is_finite()
                    && material.opacity.is_finite()
            }
            DrawCmd::Line { a, b, width, .. } => fin_pt(*a) && fin_pt(*b) && width.is_finite(),
            DrawCmd::Text(run) => run.size_px.is_finite() && run.glyphs.iter().all(|g| g.x.is_finite() && g.y.is_finite()),
            DrawCmd::Image { rect, .. } | DrawCmd::ClipPush(rect) => fin_rect(*rect),
            DrawCmd::PushLayer { opacity, .. } => opacity.is_finite(),
            DrawCmd::PushTransform(xf) => xf.is_finite(),
            DrawCmd::ClipPop | DrawCmd::PopLayer | DrawCmd::PopTransform => true,
        }
    }
}
