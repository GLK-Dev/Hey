// Copyright (c) Vitaly Golik (mjojo)

#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! `hey-materials`: physically-inspired SDF optical materials, liquid-glass smooth-union clusters,
//! perceptual 2D OKLCH mesh backdrops, and shared spatial cursor lighting (`0.3.4`–`0.3.5`).
//!
//! Provides presets built on [`hey_draw::OpticalMaterial`] (`Liquid Glass`, `Chamfered Crystal`,
//! `Brushed Metal`, `Neon Edge`), automatic `prefers-reduced-motion` / `high_contrast` / `eco_mode`
//! adaptation, [`GlassPanel`], [`GlassCluster`] + [`GlassLobe`] smooth-union droplet containers,
//! [`MeshBackdrop`] perceptual 2D OKLCH mesh surfaces, and unified [`LightRig`] neighbour border
//! illumination.

use std::cell::RefCell;

use hey_core::{Color, Insets, Key, NodeId, Point, Rect};
use hey_draw::{Border, DisplayList, DrawCmd, OpticalMaterial};
use hey_layout::{Dim, Style};
use hey_style::{Appearance, Theme, WidgetState};
use hey_widgets::{Env, Ui, View, Widget};

pub use hey_draw::{MaterialShape, MeshGradient, MeshPoint};
pub use hey_widgets::LightRig;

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

    fn discriminant_key(self) -> (u8, u32) {
        match self {
            Self::LiquidGlass => (1, 0),
            Self::ChamferedCrystal => (2, 0),
            Self::BrushedMetal => (3, 0),
            Self::NeonEdge { hdr_boost } => (4, hdr_boost.to_bits()),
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
    if appearance.reduce_motion || eco_mode {
        // Disable dynamic cursor spotlight tracking under reduced motion or low-power mode.
        mat.light_radius = 0.0;
    }
    mat
}

fn point_rect_distance(p: Point, r: Rect) -> f32 {
    let dx = (r.x - p.x).max(0.0).max(p.x - r.right());
    let dy = (r.y - p.y).max(0.0).max(p.y - r.bottom());
    (dx * dx + dy * dy).sqrt()
}

fn illuminate_with_rig(
    mut mat: OpticalMaterial,
    border: Option<Border>,
    bounds: Rect,
    rig: LightRig,
    fallback_pointer: Option<Point>,
    fallback_radius: f32,
) -> (OpticalMaterial, Option<Border>) {
    let active = if rig.radius > 0.0 && rig.intensity > 0.0 {
        rig.pointer.map(|p| (p, rig.radius, rig.intensity))
    } else {
        fallback_pointer.filter(|_| fallback_radius > 0.0).map(|p| (p, fallback_radius, 1.0))
    };

    let Some((lp, radius, intensity)) = active else {
        return (mat, border);
    };

    mat.light_pos = lp;
    mat.light_radius = radius;
    mat.fresnel *= intensity.clamp(0.25, 2.0);

    let lit_border = border.map(|mut b| {
        let dist = point_rect_distance(lp, bounds);
        if dist < radius {
            let prox = (1.0 - dist / radius).clamp(0.0, 1.0);
            let glow = (prox * prox * 0.72 * intensity).clamp(0.0, 0.92);
            let target_a = (b.color.a as f32 + (255.0 - b.color.a as f32) * glow).round().clamp(0.0, 255.0) as u8;
            let highlight = mat.specular_color.with_alpha(target_a);
            b.color = b.color.lerp_oklch(highlight, glow);
        }
        b
    });
    (mat, lit_border)
}

fn sub_key(base: &Key, suffix: &str) -> Key {
    match base {
        Key::Name(s) => Key::Name(format!("{s}:{suffix}")),
        Key::Index(i) => Key::Name(format!("idx-{i}:{suffix}")),
    }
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

/// Interactive container widget painted with [`DrawCmd::Material`], sampling the shared
/// [`Env::light_rig`] spatial light field so neighbouring borders and Fresnel rims illuminate
/// smoothly as the cursor approaches (automatically disabled in reduced-motion or low-power mode).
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
    pub fn view<Msg: 'static>(key: impl Into<Key>, style: Style, preset: MaterialPreset, children: Vec<View<Msg>>) -> View<Msg> {
        let key = key.into();
        let bg_key = sub_key(&key, "glass-bg");
        let body_key = sub_key(&key, "glass-body");
        let mut outer = Style::stack();
        outer.width = style.width;
        outer.height = style.height;
        outer.grow = style.grow;
        outer.margin = style.margin;
        let inner_pad = style.padding;
        let mut all = Vec::with_capacity(2);
        let disc = preset.discriminant_key();
        all.push(View::leaf(bg_key, disc, move |ui, p| {
            let mat = preset.resolve(&ui.env.theme);
            let border = Some(Border { width: 1.0, color: ui.env.theme.palette.line.with_alpha(140) });
            Self::add(ui, p, Style::column().grow(1.0), mat, None, border)
        }));
        all.push(View::container(body_key, Style::column().padding(inner_pad).gap(style.gap), children));
        View::container(key, outer, all)
    }
}

impl<Msg> Widget<Msg> for GlassPanel {
    fn uses_light_rig(&self) -> bool {
        true
    }

    fn pointer_move(&mut self, env: &Env, _rect: Rect, pos: Point) -> bool {
        if env.theme.fast_ms <= 0.0 || env.theme.is_reduced_motion() || env.eco_mode() {
            return false;
        }
        let changed = self.pointer != Some(pos);
        self.pointer = Some(pos);
        changed
    }

    fn paint(&self, env: &Env, rect: Rect, state: WidgetState, out: &mut DisplayList) {
        let base = adapt_material(self.material, env.theme.appearance(), env.eco_mode());
        let fallback_ptr = self.pointer.filter(|_| state.contains(WidgetState::HOVERED) && env.theme.fast_ms > 0.0);
        let (mat, border) = illuminate_with_rig(base, self.border, rect, env.light_rig(), fallback_ptr, self.spotlight_radius);
        out.push(DrawCmd::Material { rect, chamfer: self.chamfer, border, material: mat });
    }
}
struct ActiveClusterFrame {
    cmd_idx: usize,
    base_border: Option<Border>,
    specular_color: Color,
    lobe_cmd_indices: Vec<usize>,
}

thread_local! {
    static ACTIVE_CLUSTERS: RefCell<Vec<ActiveClusterFrame>> = const { RefCell::new(Vec::new()) };
}

struct ClusterBegin {
    material: OpticalMaterial,
    smooth_px: f32,
    border: Option<Border>,
}

impl<Msg> Widget<Msg> for ClusterBegin {
    fn uses_light_rig(&self) -> bool {
        true
    }

    fn paint(&self, env: &Env, rect: Rect, _state: WidgetState, out: &mut DisplayList) {
        let base = adapt_material(self.material, env.theme.appearance(), env.eco_mode());
        let (mat, border) = illuminate_with_rig(base, self.border, rect, env.light_rig(), None, 0.0);
        let cmd_idx = out.len();
        out.push(DrawCmd::MaterialGroup { shapes: Vec::new(), smooth_px: self.smooth_px.max(0.0), border, material: mat });
        ACTIVE_CLUSTERS.with(|stack| {
            stack.borrow_mut().push(ActiveClusterFrame {
                cmd_idx,
                base_border: self.border,
                specular_color: mat.specular_color,
                lobe_cmd_indices: Vec::new(),
            });
        });
    }
}

struct ClusterEnd {
    smooth_px: f32,
}

impl<Msg> Widget<Msg> for ClusterEnd {
    fn paint(&self, env: &Env, _rect: Rect, _state: WidgetState, out: &mut DisplayList) {
        let frame = ACTIVE_CLUSTERS.with(|stack| stack.borrow_mut().pop());
        let Some(frame) = frame else {
            return;
        };
        let mut shapes = Vec::with_capacity(frame.lobe_cmd_indices.len());
        for idx in frame.lobe_cmd_indices {
            if let Some(shape) = out.take_lobe_marker(idx) {
                if shape.rect.w > 0.0 && shape.rect.h > 0.0 {
                    shapes.push(shape);
                }
            }
        }
        let rig = env.light_rig();
        let border_override = if rig.radius > 0.0 && rig.intensity > 0.0 {
            if let (Some(_), Some(bounds)) = (rig.pointer, MaterialShape::group_bounds(&shapes, self.smooth_px, 0.0)) {
                let probe = OpticalMaterial { specular_color: frame.specular_color, ..OpticalMaterial::default() };
                let (_, lit_border) = illuminate_with_rig(probe, frame.base_border, bounds, rig, None, 0.0);
                Some(lit_border)
            } else {
                None
            }
        } else {
            None
        };
        out.set_material_group_shapes(frame.cmd_idx, shapes, border_override);
    }
}

struct LobeMarker {
    chamfer: f32,
}

impl<Msg> Widget<Msg> for LobeMarker {
    fn paint(&self, _env: &Env, rect: Rect, _state: WidgetState, out: &mut DisplayList) {
        let idx = out.len();
        out.push(DrawCmd::Rect { rect, chamfer: self.chamfer.max(0.0), fill: Color::TRANSPARENT, border: None, shadow: None });
        ACTIVE_CLUSTERS.with(|stack| {
            if let Some(top) = stack.borrow_mut().last_mut() {
                top.lobe_cmd_indices.push(idx);
            }
        });
    }
}

struct StaticCluster {
    shapes: Vec<MaterialShape>,
    smooth_px: f32,
    border: Option<Border>,
    material: OpticalMaterial,
}

impl<Msg> Widget<Msg> for StaticCluster {
    fn uses_light_rig(&self) -> bool {
        true
    }

    fn paint(&self, env: &Env, rect: Rect, _state: WidgetState, out: &mut DisplayList) {
        let local_shapes: Vec<MaterialShape> =
            self.shapes.iter().map(|s| MaterialShape::new(s.rect.translate(rect.x, rect.y), s.chamfer)).collect();
        let bounds = MaterialShape::group_bounds(&local_shapes, self.smooth_px, 0.0).unwrap_or(rect);
        let base = adapt_material(self.material, env.theme.appearance(), env.eco_mode());
        let (mat, border) = illuminate_with_rig(base, self.border, bounds, env.light_rig(), None, 0.0);
        out.push(DrawCmd::MaterialGroup { shapes: local_shapes, smooth_px: self.smooth_px.max(0.0), border, material: mat });
    }
}

/// One individual droplet/pill lobe inside a [`GlassCluster`].
///
/// Chain [`.morph()`](hey_widgets::View::morph) on [`GlassLobe::view`] so spring-driven layout
/// changes smoothly stretch, fuse, and split its optical meniscus inside the enclosing [`GlassCluster`].
pub struct GlassLobe;

impl GlassLobe {
    /// Wraps `children` in a droplet lobe whose live (or spring-morphed) rectangle and `chamfer`
    /// fuse into the nearest enclosing [`GlassCluster`].
    pub fn view<Msg: 'static>(key: impl Into<Key>, style: Style, chamfer: Option<f32>, children: Vec<View<Msg>>) -> View<Msg> {
        let key = key.into();
        let marker_key = sub_key(&key, "lobe-marker");
        let body_key = sub_key(&key, "lobe-body");
        let mut outer = Style::stack();
        outer.width = style.width;
        outer.height = style.height;
        outer.grow = style.grow;
        outer.margin = style.margin;
        let mut body_style = style;
        body_style.width = Dim::Auto;
        body_style.height = Dim::Auto;
        body_style.grow = 1.0;
        body_style.margin = Insets::default();
        let ch_bits = chamfer.map(f32::to_bits);
        let marker = View::leaf(marker_key, ch_bits, move |ui, p| {
            let ch = chamfer.unwrap_or(ui.env.theme.chamfer[1]);
            ui.add_container_widget(p, Style::column().grow(1.0), LobeMarker { chamfer: ch })
        });
        let body = View::container(body_key, body_style, children);
        View::container(key, outer, vec![marker, body])
    }
}

/// Liquid-glass SDF smooth-union container (`DrawCmd::MaterialGroup`).
///
/// Evaluates polynomial smooth-minimum union (`smin(d1, d2, smooth_px)`) across descendant
/// [`GlassLobe`] children (or explicit [`MaterialShape`] droplets via [`GlassCluster::from_shapes`])
/// so approaching pills, floating action buttons, dock badges, and split toolbars bridge their
/// Fresnel rims, lens refraction normals, and meniscus borders like droplets of liquid glass.
#[derive(Clone, Copy, Debug)]
pub struct GlassCluster {
    preset: MaterialPreset,
    custom_material: Option<OpticalMaterial>,
    smooth_px: f32,
    border: Option<Option<Border>>,
}

impl GlassCluster {
    /// Creates a [`GlassCluster`] builder using `preset` and smooth-union blend radius `smooth_px`.
    pub const fn new(preset: MaterialPreset, smooth_px: f32) -> Self {
        Self { preset, custom_material: None, smooth_px, border: None }
    }

    /// Overrides the resolved preset with an explicit [`OpticalMaterial`].
    pub const fn material(mut self, material: OpticalMaterial) -> Self {
        self.custom_material = Some(material);
        self
    }

    /// Overrides the fused meniscus contour border (`None` disables the default 1px line border).
    pub const fn border(mut self, border: Option<Border>) -> Self {
        self.border = Some(border);
        self
    }

    /// Builds a declarative [`View`] fusing all descendant [`GlassLobe`] children under `style`.
    pub fn into_view<Msg: 'static>(self, key: impl Into<Key>, style: Style, children: Vec<View<Msg>>) -> View<Msg> {
        let key = key.into();
        let begin_key = sub_key(&key, "cluster-begin");
        let body_key = sub_key(&key, "cluster-body");
        let end_key = sub_key(&key, "cluster-end");

        let mut outer = Style::stack();
        outer.width = style.width;
        outer.height = style.height;
        outer.grow = style.grow;
        outer.margin = style.margin;

        let mut body_style = style;
        body_style.width = Dim::Auto;
        body_style.height = Dim::Auto;
        body_style.grow = 1.0;
        body_style.margin = Insets::default();

        let smooth = if self.smooth_px.is_finite() { self.smooth_px.max(0.0) } else { 0.0 };
        let props = (
            self.preset.discriminant_key(),
            smooth.to_bits(),
            self.custom_material.is_some(),
            self.border.map(|b| b.map(|x| (x.width.to_bits(), x.color.r, x.color.g, x.color.b, x.color.a))),
        );
        let preset = self.preset;
        let custom_mat = self.custom_material;
        let border_cfg = self.border;

        let begin = View::leaf(begin_key, props, move |ui, p| {
            let mat = custom_mat.unwrap_or_else(|| preset.resolve(&ui.env.theme));
            let border = border_cfg.unwrap_or_else(|| Some(Border { width: 1.0, color: ui.env.theme.palette.line.with_alpha(155) }));
            ui.add_container_widget(p, Style::column().grow(1.0), ClusterBegin { material: mat, smooth_px: smooth, border })
        });
        let body = View::container(body_key, body_style, children);
        let end = View::leaf(end_key, smooth.to_bits(), move |ui, p| {
            ui.add_container_widget(p, Style::column().size(0.0, 0.0), ClusterEnd { smooth_px: smooth })
        });
        View::container(key, outer, vec![begin, body, end])
    }

    /// Shorthand declarative [`View`] for a [`GlassCluster`] over descendant [`GlassLobe`]s.
    pub fn view<Msg: 'static>(
        key: impl Into<Key>,
        style: Style,
        preset: MaterialPreset,
        smooth_px: f32,
        children: Vec<View<Msg>>,
    ) -> View<Msg> {
        Self::new(preset, smooth_px).into_view(key, style, children)
    }

    /// Declarative [`View`] rendering explicit local [`MaterialShape`] droplets (offset by this
    /// widget's layout origin) inside `style`.
    pub fn from_shapes<Msg: 'static>(
        key: impl Into<Key>,
        style: Style,
        preset: MaterialPreset,
        smooth_px: f32,
        shapes: Vec<MaterialShape>,
    ) -> View<Msg> {
        let smooth = if smooth_px.is_finite() { smooth_px.max(0.0) } else { 0.0 };
        let shape_hash: Vec<(u32, u32, u32, u32, u32)> = shapes
            .iter()
            .map(|s| (s.rect.x.to_bits(), s.rect.y.to_bits(), s.rect.w.to_bits(), s.rect.h.to_bits(), s.chamfer.to_bits()))
            .collect();
        let props = (preset.discriminant_key(), smooth.to_bits(), shape_hash);
        View::leaf(key, props, move |ui, p| {
            let mat = preset.resolve(&ui.env.theme);
            let border = Some(Border { width: 1.0, color: ui.env.theme.palette.line.with_alpha(155) });
            ui.add_container_widget(p, style, StaticCluster { shapes, smooth_px: smooth, border, material: mat })
        })
    }
}

struct MeshWidget {
    mesh: MeshGradient,
    chamfer: f32,
    border: Option<Border>,
    speed_rad_per_s: f32,
    drift: f32,
    animating: bool,
}

impl<Msg> Widget<Msg> for MeshWidget {
    fn ticking(&self) -> bool {
        self.animating
    }

    fn paint(&self, env: &Env, rect: Rect, _state: WidgetState, out: &mut DisplayList) {
        let mut mesh = self.mesh.clone();
        if self.animating && env.theme.fast_ms > 0.0 && !env.theme.is_reduced_motion() && !env.eco_mode() {
            let t_sec = (env.clock_ms() / 1000.0) as f32;
            mesh.phase = self.mesh.phase + t_sec * self.speed_rad_per_s;
            mesh.drift = self.drift;
        } else if env.theme.fast_ms <= 0.0 || env.theme.is_reduced_motion() || env.eco_mode() {
            mesh.drift = 0.0;
        }
        out.push(DrawCmd::MeshGradient { rect, chamfer: self.chamfer, border: self.border, mesh });
    }
}

/// Declarative perceptual 2D OKLCH [`MeshGradient`] surface / backdrop container.
///
/// Evaluates analytically in `Oklab` without raster textures, participates in 64×64 tile damage
/// caching on CPU when static, and supports optional deterministic [`Env::clock_ms`] organic phase
/// drift that freezes automatically under `prefers-reduced-motion` or [`Env::eco_mode`].
#[derive(Clone, Debug)]
pub struct MeshBackdrop {
    mesh: MeshGradient,
    chamfer: Option<f32>,
    border: Option<Border>,
    speed_rad_per_s: f32,
    drift: f32,
}

impl MeshBackdrop {
    /// Creates a [`MeshBackdrop`] from a [`MeshGradient`] lattice.
    pub fn new(mesh: MeshGradient) -> Self {
        let drift = mesh.drift;
        Self { mesh, chamfer: None, border: None, speed_rad_per_s: 0.0, drift }
    }

    /// Curated 3×3 aurora OKLCH mesh tuned to `theme` (deep atmospheric darks or luminous pastels
    /// in light mode) ideal behind [`GlassPanel`] and [`GlassCluster`] surfaces.
    pub fn aurora(theme: &Theme) -> Self {
        let p = &theme.palette;
        let mesh = if theme.is_dark() {
            MeshGradient::grid(
                3,
                3,
                &[
                    p.desktop_deep,
                    p.accent.lerp_oklch(p.desktop_deep, 0.45),
                    Color::hex(0x161B33),
                    Color::hex(0x3B1D5E),
                    p.accent.lerp_oklch(Color::hex(0x00E5FF), 0.45),
                    Color::hex(0x0B3B49),
                    p.desktop_deep,
                    Color::hex(0x4A1D3F),
                    p.panel,
                ],
            )
            .displace(1, 1, 0.06, -0.05)
        } else {
            MeshGradient::grid(
                3,
                3,
                &[
                    p.desktop_deep,
                    p.accent.lerp_oklch(Color::hex(0xFFFFFF), 0.62),
                    Color::hex(0xE0E7FF),
                    Color::hex(0xFCE7F3),
                    Color::hex(0xCFFAFE),
                    p.accent.lerp_oklch(Color::hex(0xFFFFFF), 0.55),
                    p.desktop_deep,
                    Color::hex(0xFEF3C7),
                    p.panel,
                ],
            )
            .displace(1, 1, 0.05, -0.04)
        };
        Self::new(mesh)
    }

    /// Sets corner `chamfer` in logical pixels (`0.0` by default when omitted).
    pub fn chamfer(mut self, chamfer: f32) -> Self {
        self.chamfer = Some(chamfer.max(0.0));
        self
    }

    /// Attaches an optional chamfered `border`.
    pub fn border(mut self, border: Border) -> Self {
        self.border = Some(border);
        self
    }

    /// Enables organic [`Env::clock_ms`]-driven interior UV drift (`speed_rad_per_s` in radians/sec,
    /// `drift` amplitude in `0.0..=0.25`), frozen automatically under `prefers-reduced-motion`.
    pub fn animate(mut self, speed_rad_per_s: f32, drift: f32) -> Self {
        self.speed_rad_per_s = if speed_rad_per_s.is_finite() { speed_rad_per_s.max(0.0) } else { 0.0 };
        self.drift = if drift.is_finite() { drift.clamp(0.0, 0.25) } else { 0.0 };
        self
    }

    /// Wraps `children` above this 2D perceptual mesh backdrop under `style`.
    pub fn view<Msg: 'static>(self, key: impl Into<Key>, style: Style, children: Vec<View<Msg>>) -> View<Msg> {
        let key = key.into();
        let bg_key = sub_key(&key, "mesh-bg");
        let body_key = sub_key(&key, "mesh-body");

        let mut outer = Style::stack();
        outer.width = style.width;
        outer.height = style.height;
        outer.grow = style.grow;
        outer.margin = style.margin;

        let mut body_style = style;
        body_style.width = Dim::Auto;
        body_style.height = Dim::Auto;
        body_style.grow = 1.0;
        body_style.margin = Insets::default();

        let ch_opt = self.chamfer;
        let border = self.border;
        let speed = self.speed_rad_per_s;
        let drift = self.drift;
        let mesh = self.mesh;

        let node_sig: Vec<(u32, u32, [u8; 4], u32)> = mesh
            .points
            .iter()
            .map(|pt| (pt.uv.x.to_bits(), pt.uv.y.to_bits(), [pt.color.r, pt.color.g, pt.color.b, pt.color.a], pt.hdr_boost.to_bits()))
            .collect();
        let props = (
            mesh.cols,
            mesh.rows,
            node_sig,
            ch_opt.map(f32::to_bits),
            border.map(|b| (b.width.to_bits(), b.color.r, b.color.g, b.color.b, b.color.a)),
            speed.to_bits(),
            drift.to_bits(),
        );

        let bg = View::leaf(bg_key, props, move |ui, p| {
            let animating =
                speed > 0.0 && drift > 0.0 && ui.env.theme.fast_ms > 0.0 && !ui.env.theme.is_reduced_motion() && !ui.env.eco_mode();
            let chamfer = ch_opt.unwrap_or(0.0);
            ui.add_container_widget(
                p,
                Style::column().grow(1.0),
                MeshWidget { mesh, chamfer, border, speed_rad_per_s: speed, drift, animating },
            )
        });
        let body = View::container(body_key, body_style, children);
        View::container(key, outer, vec![bg, body])
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use hey_core::{MsgSink, Size, UiEvent};
    use hey_text::Fonts;
    use std::sync::Arc;

    fn test_ui() -> Ui<()> {
        Ui::new(Theme::dark(), Arc::new(Fonts::new()), Vec::new(), MsgSink::new())
    }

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

    #[test]
    fn light_rig_illuminates_neighbour_borders_before_entry_and_respects_reduced_motion() {
        let mut ui = test_ui();
        let root = ui.root();
        let build = || {
            vec![View::container(
                "row",
                Style::row().gap(24.0).padding(Insets::all(16.0)),
                vec![
                    GlassPanel::view("left", Style::column().size(100.0, 80.0), MaterialPreset::LiquidGlass, vec![]),
                    GlassPanel::view("right", Style::column().size(100.0, 80.0), MaterialPreset::BrushedMetal, vec![]),
                ],
            )]
        };
        ui.reconcile(root, build());
        let vp = Size::new(320.0, 160.0);
        let unlit = ui.paint(vp);

        // Move pointer inside LEFT panel near its right edge (x = 110, y = 50), still outside RIGHT panel (x = 140..240).
        let redraw = ui.event(&UiEvent::PointerMove { pos: Point::new(110.0, 50.0) });
        assert!(redraw, "spatial LightRig should request redraw when optical panels are present");
        let lit = ui.paint(vp);

        let right_mat = lit
            .cmds()
            .iter()
            .filter_map(|c| match c {
                DrawCmd::Material { rect, border, material, .. } if rect.x > 130.0 => Some((*border, *material)),
                _ => None,
            })
            .next()
            .expect("right GlassPanel Material command");
        let unlit_right_border = unlit
            .cmds()
            .iter()
            .find_map(|c| match c {
                DrawCmd::Material { rect, border, .. } if rect.x > 130.0 => *border,
                _ => None,
            })
            .expect("unlit border");

        assert!(right_mat.1.light_radius > 0.0, "unhovered neighbour panel must receive shared LightRig radius");
        assert_eq!(right_mat.1.light_pos, Point::new(110.0, 50.0));
        assert!(
            right_mat.0.expect("lit border").color.a > unlit_right_border.color.a,
            "neighbour border alpha should brighten from approaching cursor light"
        );

        ui.set_eco_mode(true);
        let eco_list = ui.paint(vp);
        let eco_mat = eco_list
            .cmds()
            .iter()
            .find_map(|c| match c {
                DrawCmd::Material { rect, material, .. } if rect.x > 130.0 => Some(*material),
                _ => None,
            })
            .expect("eco material");
        assert_eq!(eco_mat.light_radius, 0.0, "eco_mode must disable LightRig illumination");
    }

    #[test]
    fn glass_cluster_fuses_spring_morphed_lobes_into_single_material_group() {
        let mut ui = test_ui();
        let root = ui.root();
        let tree_for_gap = |gap: f32| {
            vec![GlassCluster::view(
                "cluster",
                Style::row().gap(gap).padding(Insets::all(12.0)),
                MaterialPreset::LiquidGlass,
                26.0,
                vec![
                    GlassLobe::view("pill-a", Style::row().size(84.0, 36.0), Some(10.0), vec![]).morph(),
                    GlassLobe::view("pill-b", Style::row().size(84.0, 36.0), Some(10.0), vec![]).morph(),
                ],
            )]
        };

        let vp = Size::new(320.0, 100.0);
        ui.reconcile(root, tree_for_gap(48.0));
        let initial = ui.paint(vp);
        let shapes_wide = initial
            .cmds()
            .iter()
            .find_map(|c| match c {
                DrawCmd::MaterialGroup { shapes, .. } => Some(shapes.clone()),
                _ => None,
            })
            .expect("GlassCluster emits DrawCmd::MaterialGroup");
        assert_eq!(shapes_wide.len(), 2);
        let wide_dist = shapes_wide[1].rect.x - shapes_wide[0].rect.right();
        assert!((wide_dist - 48.0).abs() < 1.0);

        ui.reconcile(root, tree_for_gap(4.0));
        let _ = ui.paint(vp);
        ui.tick(32.0);
        let mid = ui.paint(vp);
        let shapes_mid = mid
            .cmds()
            .iter()
            .find_map(|c| match c {
                DrawCmd::MaterialGroup { shapes, .. } => Some(shapes.clone()),
                _ => None,
            })
            .expect("mid-flight MaterialGroup");
        let mid_dist = shapes_mid[1].rect.x - shapes_mid[0].rect.right();
        assert!(
            mid_dist > 4.5 && mid_dist < 47.5,
            "GlassCluster lobes must follow spring-morphed positions mid-flight, got gap={mid_dist}"
        );
    }

    #[test]
    fn mesh_backdrop_drifts_with_clock_and_freezes_under_reduced_motion() {
        let mut ui = test_ui();
        let root = ui.root();
        let vp = Size::new(240.0, 140.0);

        let build = |theme: &Theme| {
            vec![MeshBackdrop::aurora(theme).chamfer(12.0).animate(1.2, 0.08).view("backdrop", Style::column().size(220.0, 120.0), vec![])]
        };

        let theme = ui.env.theme.clone();
        ui.reconcile(root, build(&theme));
        assert!(ui.animating(), "animated MeshBackdrop should register ticking()");
        let f0 = ui.paint(vp);
        ui.tick(500.0);
        let f1 = ui.paint(vp);

        let phase_of = |dl: &DisplayList| {
            dl.cmds()
                .iter()
                .find_map(|c| match c {
                    DrawCmd::MeshGradient { mesh, .. } => Some((mesh.phase, mesh.drift)),
                    _ => None,
                })
                .expect("MeshGradient cmd")
        };
        let (p0, d0) = phase_of(&f0);
        let (p1, d1) = phase_of(&f1);
        assert!(d0 > 0.0 && d1 > 0.0 && (p1 - p0).abs() > 0.5);

        let rm_theme = Theme::for_appearance(Appearance { dark: true, high_contrast: false, reduce_motion: true, text_scale: 100 });
        ui.set_theme(rm_theme.clone());
        ui.reconcile(root, build(&rm_theme));
        assert!(!ui.animating(), "reduced-motion MeshBackdrop must stop continuous ticking");
        let (_, d_rm) = phase_of(&ui.paint(vp));
        assert_eq!(d_rm, 0.0);
    }
}
