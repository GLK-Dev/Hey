// Copyright (c) Vitaly Golik (mjojo)

//! The display list: an ordered sequence of draw commands with validation and statistics.

use crate::cmd::DrawCmd;
use hey_core::Rect;

/// Structural error found by [`DisplayList::validate`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ListError {
    /// `ClipPop` without a matching `ClipPush` at position `index`.
    UnmatchedPop {
        /// Index of the offending `ClipPop`.
        index: usize,
    },
    /// Unclosed `ClipPush` left at the end of the list.
    UnclosedPush {
        /// Number of pushes left open.
        count: usize,
    },
    /// `PopLayer` without a matching `PushLayer` at position `index`.
    UnmatchedLayerPop {
        /// Index of the offending `PopLayer`.
        index: usize,
    },
    /// Unclosed `PushLayer` left at the end of the list.
    UnclosedLayerPush {
        /// Number of layer pushes left open.
        count: usize,
    },
    /// `PopTransform` without a matching `PushTransform` at position `index`.
    UnmatchedTransformPop {
        /// Index of the offending `PopTransform`.
        index: usize,
    },
    /// Unclosed `PushTransform` left at the end of the list.
    UnclosedTransformPush {
        /// Number of transform pushes left open.
        count: usize,
    },
}

/// Per-kind command counts of a [`DisplayList`] (see [`DisplayList::counts`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CmdCounts {
    /// `Rect` commands (fills, borders, shadows).
    pub rects: usize,
    /// `Material` optical SDF commands.
    pub materials: usize,
    /// `Line` commands.
    pub lines: usize,
    /// `Text` glyph runs.
    pub texts: usize,
    /// Glyphs across all text runs.
    pub glyphs: usize,
    /// `Image` commands.
    pub images: usize,
    /// `ClipPush` commands (each has a matching `ClipPop`).
    pub clips: usize,
    /// `PushLayer` commands (each has a matching `PopLayer`).
    pub layers: usize,
    /// `PushTransform` commands (each has a matching `PopTransform`).
    pub transforms: usize,
}

impl CmdCounts {
    /// Number of commands, counting each push/pop pair as two.
    pub fn total(&self) -> usize {
        self.rects + self.materials + self.lines + self.texts + self.images + (self.clips + self.layers + self.transforms) * 2
    }
}

/// Ordered draw commands for one frame, painted back to front.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DisplayList {
    cmds: Vec<DrawCmd>,
}

impl DisplayList {
    /// Creates an empty list.
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends a command.
    pub fn push(&mut self, cmd: DrawCmd) {
        self.cmds.push(cmd);
    }

    /// Removes all commands, keeping the allocation.
    pub fn clear(&mut self) {
        self.cmds.clear();
    }

    /// Borrowed slice of draw commands starting at `start` (empty if `start >= len()`).
    pub fn slice_from(&self, start: usize) -> &[DrawCmd] {
        self.cmds.get(start..).unwrap_or(&[])
    }

    /// Overrides optical `blur_radius` and/or `refraction_px` on all [`DrawCmd::Material`] and
    /// [`DrawCmd::MaterialGroup`] commands emitted from index `start` onward (used by scroll-driven timelines).
    pub fn modulate_materials_from(&mut self, start: usize, blur_px: Option<f32>, refraction_px: Option<f32>) {
        if (blur_px.is_none() && refraction_px.is_none()) || start >= self.cmds.len() {
            return;
        }
        for cmd in &mut self.cmds[start..] {
            if let DrawCmd::Material { material, .. } | DrawCmd::MaterialGroup { material, .. } = cmd {
                if let Some(b) = blur_px {
                    material.blur_radius = b.max(0.0);
                }
                if let Some(r) = refraction_px {
                    material.refraction_px = r;
                }
            }
        }
    }

    /// Reads and zeroes a temporary [`DrawCmd::Rect`] lobe marker at `idx` (after any layout morph
    /// spring has transformed it), returning its live [`crate::MaterialShape`].
    pub fn take_lobe_marker(&mut self, idx: usize) -> Option<crate::MaterialShape> {
        let Some(DrawCmd::Rect { rect, chamfer, fill, border, shadow }) = self.cmds.get_mut(idx) else {
            return None;
        };
        let shape = crate::MaterialShape::new(*rect, *chamfer);
        *rect = Rect::new(0.0, 0.0, 0.0, 0.0);
        *chamfer = 0.0;
        *fill = hey_core::Color::TRANSPARENT;
        *border = None;
        *shadow = None;
        Some(shape)
    }

    /// Updates the lobe `shapes` (and optional `border_override`) of an existing
    /// [`DrawCmd::MaterialGroup`] at `idx`.
    pub fn set_material_group_shapes(
        &mut self,
        idx: usize,
        new_shapes: Vec<crate::MaterialShape>,
        border_override: Option<Option<crate::Border>>,
    ) {
        if let Some(DrawCmd::MaterialGroup { shapes, border, .. }) = self.cmds.get_mut(idx) {
            *shapes = new_shapes;
            if let Some(b) = border_override {
                *border = b;
            }
        }
    }

    /// Moves every command by `(dx, dy)`: places a list drawn in local coordinates at its origin.
    pub fn translate(&mut self, dx: f32, dy: f32) {
        self.translate_from(0, dx, dy);
    }

    /// Moves the commands from index `start` to the end by `(dx, dy)`, leaving earlier ones in place.
    ///
    /// Record `len()` before drawing a subtree, then call this to offset only that subtree
    /// (used for layout morphing). A `start` past the end does nothing.
    pub fn translate_from(&mut self, start: usize, dx: f32, dy: f32) {
        if (dx == 0.0 && dy == 0.0) || start >= self.cmds.len() {
            return;
        }
        let pt = |p: &mut hey_core::Point| *p = hey_core::Point::new(p.x + dx, p.y + dy);
        for c in &mut self.cmds[start..] {
            match c {
                DrawCmd::Rect { rect: r, .. } | DrawCmd::Image { rect: r, .. } | DrawCmd::ClipPush(r) => *r = r.translate(dx, dy),
                DrawCmd::Material { rect: r, material, .. } => {
                    *r = r.translate(dx, dy);
                    if material.light_radius > 0.0 {
                        pt(&mut material.light_pos);
                    }
                }
                DrawCmd::MaterialGroup { shapes, material, .. } => {
                    for s in shapes {
                        s.rect = s.rect.translate(dx, dy);
                    }
                    if material.light_radius > 0.0 {
                        pt(&mut material.light_pos);
                    }
                }
                DrawCmd::MeshGradient { rect: r, .. } => {
                    *r = r.translate(dx, dy);
                }
                DrawCmd::Line { a, b, .. } => {
                    pt(a);
                    pt(b);
                }
                DrawCmd::Text(run) => {
                    for g in &mut run.glyphs {
                        g.x += dx;
                        g.y += dy;
                    }
                }
                DrawCmd::PushTransform(xf) => {
                    // Conjugate T by Trans(dx, dy) so shifted children still rotate/scale around their shifted pivot.
                    xf.tx = dx + xf.tx - (xf.a * dx + xf.c * dy);
                    xf.ty = dy + xf.ty - (xf.b * dx + xf.d * dy);
                }
                _ => {}
            }
        }
    }

    /// Remaps commands in `start..` from `layout_rect` into `morphed_rect`, optionally overriding the
    /// primary surface chamfer and fill/tint colour (used for layout morphing of position, size, chamfer, and colour).
    pub fn morph_from(
        &mut self,
        start: usize,
        layout_rect: Rect,
        morphed_rect: Rect,
        chamfer_override: Option<f32>,
        color_override: Option<hey_core::Color>,
    ) {
        if start >= self.cmds.len() {
            return;
        }
        let sx = if layout_rect.w > 0.5 { morphed_rect.w / layout_rect.w } else { 1.0 };
        let sy = if layout_rect.h > 0.5 { morphed_rect.h / layout_rect.h } else { 1.0 };
        let map_pt = |p: hey_core::Point| {
            hey_core::Point::new(morphed_rect.x + (p.x - layout_rect.x) * sx, morphed_rect.y + (p.y - layout_rect.y) * sy)
        };
        let map_rect = |r: Rect| {
            let p0 = map_pt(hey_core::Point::new(r.x, r.y));
            Rect::new(p0.x, p0.y, (r.w * sx).max(0.0), (r.h * sy).max(0.0))
        };
        let mut root_painted = false;
        for c in &mut self.cmds[start..] {
            match c {
                DrawCmd::Rect { rect: r, fill, chamfer, .. } => {
                    let is_root =
                        !root_painted && (*r == layout_rect || (r.x - layout_rect.x).abs() <= 1.0 && (r.w - layout_rect.w).abs() <= 2.0);
                    *r = map_rect(*r);
                    if is_root {
                        root_painted = true;
                        if let Some(ch) = chamfer_override {
                            *chamfer = ch.max(0.0);
                        }
                        if let Some(col) = color_override {
                            *fill = col;
                        }
                    } else {
                        *chamfer *= sx.min(sy);
                    }
                }
                DrawCmd::Material { rect: r, chamfer, material, .. } => {
                    let is_root =
                        !root_painted && (*r == layout_rect || (r.x - layout_rect.x).abs() <= 1.0 && (r.w - layout_rect.w).abs() <= 2.0);
                    *r = map_rect(*r);
                    if is_root {
                        root_painted = true;
                        if let Some(ch) = chamfer_override {
                            *chamfer = ch.max(0.0);
                        }
                        if let Some(col) = color_override {
                            material.tint = col;
                        }
                    } else {
                        *chamfer *= sx.min(sy);
                    }
                    if material.light_radius > 0.0 {
                        material.light_pos = map_pt(material.light_pos);
                    }
                }
                DrawCmd::MaterialGroup { shapes, smooth_px, material, .. } => {
                    let scale_min = sx.min(sy);
                    for s in shapes {
                        s.rect = map_rect(s.rect);
                        s.chamfer *= scale_min;
                    }
                    *smooth_px *= scale_min;
                    if let Some(col) = color_override {
                        if !root_painted {
                            root_painted = true;
                            material.tint = col;
                        }
                    }
                    if material.light_radius > 0.0 {
                        material.light_pos = map_pt(material.light_pos);
                    }
                }
                DrawCmd::MeshGradient { rect: r, chamfer, .. } => {
                    let is_root =
                        !root_painted && (*r == layout_rect || (r.x - layout_rect.x).abs() <= 1.0 && (r.w - layout_rect.w).abs() <= 2.0);
                    *r = map_rect(*r);
                    if is_root {
                        root_painted = true;
                        if let Some(ch) = chamfer_override {
                            *chamfer = ch.max(0.0);
                        }
                    } else {
                        *chamfer *= sx.min(sy);
                    }
                }
                DrawCmd::Image { rect: r, .. } | DrawCmd::ClipPush(r) => *r = map_rect(*r),
                DrawCmd::Line { a, b, .. } => {
                    *a = map_pt(*a);
                    *b = map_pt(*b);
                }
                DrawCmd::Text(run) => {
                    for g in &mut run.glyphs {
                        let p = map_pt(hey_core::Point::new(g.x, g.y));
                        g.x = p.x;
                        g.y = p.y;
                    }
                }
                _ => {}
            }
        }
    }

    /// Captures the `(chamfer, primary_color)` of the first `Rect` or `Material` at or after `start`.
    pub fn primary_surface_from(&self, start: usize) -> Option<(f32, hey_core::Color)> {
        self.cmds.get(start..)?.iter().find_map(|c| match c {
            DrawCmd::Rect { chamfer, fill, .. } => Some((*chamfer, *fill)),
            DrawCmd::Material { chamfer, material, .. } => Some((*chamfer, material.tint)),
            DrawCmd::MaterialGroup { shapes, material, .. } => Some((shapes.first().map_or(0.0, |s| s.chamfer), material.tint)),
            DrawCmd::MeshGradient { chamfer, mesh, .. } => {
                Some((*chamfer, mesh.points.first().map_or(hey_core::Color::rgb(0, 0, 0), |p| p.color)))
            }
            _ => None,
        })
    }

    /// Appends a copy of every command of `other`.
    pub fn append(&mut self, other: &DisplayList) {
        self.cmds.extend_from_slice(&other.cmds);
    }

    /// Multiplies every coordinate, size, radius and font size by `s` (logical to physical pixels).
    pub fn scale_by(&mut self, s: f32) {
        if s == 1.0 {
            return;
        }
        let rect = |r: &mut Rect| *r = Rect::new(r.x * s, r.y * s, r.w * s, r.h * s);
        for c in &mut self.cmds {
            match c {
                DrawCmd::Rect { rect: r, border, chamfer, shadow, .. } => {
                    rect(r);
                    *chamfer *= s;
                    if let Some(b) = border {
                        b.width *= s;
                    }
                    if let Some(sh) = shadow {
                        sh.offset = hey_core::Point::new(sh.offset.x * s, sh.offset.y * s);
                        sh.blur *= s;
                    }
                }
                DrawCmd::Line { a, b, width, .. } => {
                    *a = hey_core::Point::new(a.x * s, a.y * s);
                    *b = hey_core::Point::new(b.x * s, b.y * s);
                    *width *= s;
                }
                DrawCmd::Text(run) => {
                    run.size_px *= s;
                    for g in &mut run.glyphs {
                        g.x *= s;
                        g.y *= s;
                    }
                }
                DrawCmd::Material { rect: r, chamfer, border, material } => {
                    rect(r);
                    *chamfer *= s;
                    if let Some(b) = border {
                        b.width *= s;
                    }
                    material.blur_radius *= s;
                    material.refraction_px *= s;
                    material.bezel_width *= s;
                    material.dispersion_px *= s;
                    material.light_pos = hey_core::Point::new(material.light_pos.x * s, material.light_pos.y * s);
                    material.light_radius *= s;
                }
                DrawCmd::MaterialGroup { shapes, smooth_px, border, material } => {
                    for sh in shapes {
                        rect(&mut sh.rect);
                        sh.chamfer *= s;
                    }
                    *smooth_px *= s;
                    if let Some(b) = border {
                        b.width *= s;
                    }
                    material.blur_radius *= s;
                    material.refraction_px *= s;
                    material.bezel_width *= s;
                    material.dispersion_px *= s;
                    material.light_pos = hey_core::Point::new(material.light_pos.x * s, material.light_pos.y * s);
                    material.light_radius *= s;
                }
                DrawCmd::MeshGradient { rect: r, chamfer, border, .. } => {
                    rect(r);
                    *chamfer *= s;
                    if let Some(b) = border {
                        b.width *= s;
                    }
                }
                DrawCmd::Image { rect: r, .. } | DrawCmd::ClipPush(r) => rect(r),
                DrawCmd::PushTransform(xf) => {
                    xf.tx *= s;
                    xf.ty *= s;
                }
                _ => {}
            }
        }
    }

    /// Interpolates two lists of the same shape (same command kinds in the same order): colors blend by `t`.
    /// If the shapes differ the target list wins.
    pub fn blend(from: &DisplayList, to: &DisplayList, t: f32) -> DisplayList {
        let t = t.clamp(0.0, 1.0);
        let same = from.cmds.len() == to.cmds.len()
            && from.cmds.iter().zip(&to.cmds).all(|(a, b)| match (a, b) {
                (DrawCmd::Rect { .. }, DrawCmd::Rect { .. })
                | (DrawCmd::Material { .. }, DrawCmd::Material { .. })
                | (DrawCmd::Line { .. }, DrawCmd::Line { .. }) => true,
                (DrawCmd::MaterialGroup { shapes: s0, .. }, DrawCmd::MaterialGroup { shapes: s1, .. }) => s0.len() == s1.len(),
                (DrawCmd::MeshGradient { mesh: m0, .. }, DrawCmd::MeshGradient { mesh: m1, .. }) => {
                    m0.cols == m1.cols && m0.rows == m1.rows && m0.points.len() == m1.points.len()
                }
                (DrawCmd::Text(x), DrawCmd::Text(y)) => x.glyphs.len() == y.glyphs.len(),
                (a, b) => std::mem::discriminant(a) == std::mem::discriminant(b) && a == b,
            });
        if !same {
            return to.clone();
        }
        let cmds = from
            .cmds
            .iter()
            .zip(&to.cmds)
            .map(|(a, b)| match (a, b) {
                (DrawCmd::Rect { fill: f0, border: b0, .. }, DrawCmd::Rect { rect, fill, border, chamfer, shadow }) => DrawCmd::Rect {
                    rect: *rect,
                    fill: f0.lerp(*fill, t),
                    border: match (b0, border) {
                        (Some(x), Some(y)) => Some(crate::cmd::Border { width: y.width, color: x.color.lerp(y.color, t) }),
                        _ => *border,
                    },
                    chamfer: *chamfer,
                    shadow: *shadow,
                },
                (DrawCmd::Material { border: b0, material: m0, .. }, DrawCmd::Material { rect, chamfer, border, material }) => {
                    DrawCmd::Material {
                        rect: *rect,
                        chamfer: *chamfer,
                        border: match (b0, border) {
                            (Some(x), Some(y)) => Some(crate::cmd::Border { width: y.width, color: x.color.lerp_oklch(y.color, t) }),
                            _ => *border,
                        },
                        material: m0.lerp(*material, t),
                    }
                }
                (
                    DrawCmd::MaterialGroup { border: b0, material: m0, .. },
                    DrawCmd::MaterialGroup { shapes, smooth_px, border, material },
                ) => DrawCmd::MaterialGroup {
                    shapes: shapes.clone(),
                    smooth_px: *smooth_px,
                    border: match (b0, border) {
                        (Some(x), Some(y)) => Some(crate::cmd::Border { width: y.width, color: x.color.lerp_oklch(y.color, t) }),
                        _ => *border,
                    },
                    material: m0.lerp(*material, t),
                },
                (DrawCmd::MeshGradient { border: b0, mesh: m0, .. }, DrawCmd::MeshGradient { rect, chamfer, border, mesh }) => {
                    DrawCmd::MeshGradient {
                        rect: *rect,
                        chamfer: *chamfer,
                        border: match (b0, border) {
                            (Some(x), Some(y)) => Some(crate::cmd::Border { width: y.width, color: x.color.lerp_oklch(y.color, t) }),
                            _ => *border,
                        },
                        mesh: m0.lerp(mesh, t),
                    }
                }
                (DrawCmd::Line { color: c0, .. }, DrawCmd::Line { a, b, width, color }) => {
                    DrawCmd::Line { a: *a, b: *b, width: *width, color: c0.lerp(*color, t) }
                }
                (DrawCmd::Text(x), DrawCmd::Text(y)) => {
                    DrawCmd::Text(crate::cmd::GlyphRun { color: x.color.lerp(y.color, t), ..y.clone() })
                }
                (_, b) => b.clone(),
            })
            .collect();
        DisplayList { cmds }
    }

    /// One line per command in a stable text form, for inspection and diffs. Not a serialization
    /// format: it is lossy for glyph runs (positions are summarized by count and first glyph).
    pub fn dump(&self) -> String {
        let mut s = String::new();
        for (i, c) in self.cmds.iter().enumerate() {
            s.push_str(&format!(
                "{i:4} {}
",
                cmd_line(c)
            ));
        }
        s
    }

    /// Line diff between two frames: `-` lines only in `self`, `+` lines only in `other`
    /// (longest common subsequence, so a shifted block shows as removed and added).
    pub fn diff(&self, other: &DisplayList) -> Vec<String> {
        let a: Vec<String> = self.cmds.iter().map(cmd_line).collect();
        let b: Vec<String> = other.cmds.iter().map(cmd_line).collect();
        let mut t = vec![vec![0u32; b.len() + 1]; a.len() + 1];
        for i in (0..a.len()).rev() {
            for j in (0..b.len()).rev() {
                t[i][j] = if a[i] == b[j] { t[i + 1][j + 1] + 1 } else { t[i + 1][j].max(t[i][j + 1]) };
            }
        }
        let (mut i, mut j, mut out) = (0, 0, Vec::new());
        while i < a.len() || j < b.len() {
            if i < a.len() && j < b.len() && a[i] == b[j] {
                i += 1;
                j += 1;
            } else if j >= b.len() || (i < a.len() && t[i + 1][j] >= t[i][j + 1]) {
                out.push(format!("- {}", a[i]));
                i += 1;
            } else {
                out.push(format!("+ {}", b[j]));
                j += 1;
            }
        }
        out
    }

    /// The commands in painting order.
    pub fn cmds(&self) -> &[DrawCmd] {
        &self.cmds
    }

    /// Number of commands.
    pub fn len(&self) -> usize {
        self.cmds.len()
    }

    /// Number of commands of each kind, for frame diagnostics.
    pub fn counts(&self) -> CmdCounts {
        let mut n = CmdCounts::default();
        for c in &self.cmds {
            match c {
                DrawCmd::Rect { .. } | DrawCmd::MeshGradient { .. } => n.rects += 1,
                DrawCmd::Material { .. } | DrawCmd::MaterialGroup { .. } => n.materials += 1,
                DrawCmd::Line { .. } => n.lines += 1,
                DrawCmd::Text(run) => {
                    n.texts += 1;
                    n.glyphs += run.glyphs.len();
                }
                DrawCmd::Image { .. } => n.images += 1,
                DrawCmd::ClipPush(_) => n.clips += 1,
                DrawCmd::ClipPop => {}
                DrawCmd::PushLayer { .. } => n.layers += 1,
                DrawCmd::PopLayer => {}
                DrawCmd::PushTransform(_) => n.transforms += 1,
                DrawCmd::PopTransform => {}
            }
        }
        n
    }

    /// `true` when the list has no commands.
    pub fn is_empty(&self) -> bool {
        self.cmds.is_empty()
    }

    /// Checks that `ClipPush`/`ClipPop`, `PushLayer`/`PopLayer`, and `PushTransform`/`PopTransform` are balanced.
    pub fn validate(&self) -> Result<(), ListError> {
        let mut clips = 0usize;
        let mut layers = 0usize;
        let mut xforms = 0usize;
        for (index, c) in self.cmds.iter().enumerate() {
            match c {
                DrawCmd::ClipPush(_) => clips += 1,
                DrawCmd::ClipPop => clips = clips.checked_sub(1).ok_or(ListError::UnmatchedPop { index })?,
                DrawCmd::PushLayer { .. } => layers += 1,
                DrawCmd::PopLayer => layers = layers.checked_sub(1).ok_or(ListError::UnmatchedLayerPop { index })?,
                DrawCmd::PushTransform(_) => xforms += 1,
                DrawCmd::PopTransform => xforms = xforms.checked_sub(1).ok_or(ListError::UnmatchedTransformPop { index })?,
                _ => {}
            }
        }
        if clips != 0 {
            return Err(ListError::UnclosedPush { count: clips });
        }
        if layers != 0 {
            return Err(ListError::UnclosedLayerPush { count: layers });
        }
        if xforms != 0 {
            return Err(ListError::UnclosedTransformPush { count: xforms });
        }
        Ok(())
    }

    /// Drawing commands with the effective clip rectangle (intersection of the whole stack).
    /// `None` means no clipping; a fully clipped area is expressed as `Some` with zero area.
    /// Non-finite commands and unmatched pops are safely dropped so release builds never panic.
    pub fn iter_clipped(&self) -> impl Iterator<Item = (&DrawCmd, Option<Rect>)> {
        let mut stack: Vec<Option<Rect>> = Vec::new();
        let mut cur: Option<Rect> = None;
        self.cmds.iter().filter_map(move |c| {
            if !c.is_finite() {
                if matches!(c, DrawCmd::ClipPush(_)) {
                    stack.push(cur);
                    cur = Some(Rect::new(0.0, 0.0, 0.0, 0.0));
                }
                return None;
            }
            match c {
                DrawCmd::ClipPush(r) => {
                    stack.push(cur);
                    let clean = Rect::new(r.x, r.y, r.w.max(0.0), r.h.max(0.0));
                    cur = Some(match cur {
                        None => clean,
                        Some(prev) => prev.intersect(&clean).unwrap_or(Rect::new(prev.x, prev.y, 0.0, 0.0)),
                    });
                    None
                }
                DrawCmd::ClipPop => {
                    if let Some(prev) = stack.pop() {
                        cur = prev;
                    }
                    None
                }
                other => Some((other, cur)),
            }
        })
    }
}

fn cmd_line(c: &DrawCmd) -> String {
    let r = |r: &Rect| format!("{:.1},{:.1} {:.1}x{:.1}", r.x, r.y, r.w, r.h);
    let col = |c: &hey_core::Color| format!("#{:02x}{:02x}{:02x}{:02x}", c.r, c.g, c.b, c.a);
    match c {
        DrawCmd::Rect { rect, fill, border, chamfer, shadow } => {
            let mut s = format!("rect {} fill {}", r(rect), col(fill));
            if let Some(b) = border {
                s.push_str(&format!(" border {:.1} {}", b.width, col(&b.color)));
            }
            if *chamfer > 0.0 {
                s.push_str(&format!(" chamfer {chamfer:.1}"));
            }
            if shadow.is_some() {
                s.push_str(" shadow");
            }
            s
        }
        DrawCmd::Line { a, b, width, color } => {
            format!("line {:.1},{:.1} -> {:.1},{:.1} w {width:.1} {}", a.x, a.y, b.x, b.y, col(color))
        }
        DrawCmd::Text(run) => {
            let first = run.glyphs.first().map_or(String::new(), |g| format!(" at {:.1},{:.1}", g.x, g.y));
            format!("text {} glyphs {:.1}px {}{first}", run.glyphs.len(), run.size_px, col(&run.color))
        }
        DrawCmd::Material { rect, chamfer, material, .. } => {
            format!(
                "material {} chamfer {chamfer:.1} blur {:.1} refr {:.1} hdr {:.2}",
                r(rect),
                material.blur_radius,
                material.refraction_px,
                material.hdr_boost
            )
        }
        DrawCmd::MaterialGroup { shapes, smooth_px, material, .. } => {
            format!(
                "material_group {} shapes smooth {smooth_px:.1} blur {:.1} refr {:.1}",
                shapes.len(),
                material.blur_radius,
                material.refraction_px
            )
        }
        DrawCmd::MeshGradient { rect, chamfer, mesh, .. } => {
            format!("mesh_gradient {} {}x{} chamfer {chamfer:.1} drift {:.3}", r(rect), mesh.cols, mesh.rows, mesh.drift)
        }
        DrawCmd::Image { rect, image } => format!("image #{} {}", image.0, r(rect)),
        DrawCmd::ClipPush(rect) => format!("clip {}", r(rect)),
        DrawCmd::ClipPop => "unclip".to_string(),
        DrawCmd::PushLayer { opacity, blend } => format!("layer alpha {opacity:.2} {blend:?}"),
        DrawCmd::PopLayer => "unlayer".to_string(),
        DrawCmd::PushTransform(xf) => format!("xform [{:.2},{:.2},{:.2},{:.2} + {:.1},{:.1}]", xf.a, xf.b, xf.c, xf.d, xf.tx, xf.ty),
        DrawCmd::PopTransform => "unxform".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hey_core::{Color, Point};

    fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::new(x, y, w, h)
    }

    #[test]
    fn translate_from_moves_only_the_tail() {
        let c = Color::hex(0xFFFFFF);
        let mut l = DisplayList::new();
        l.push(DrawCmd::fill(r(0.0, 0.0, 1.0, 1.0), c));
        l.push(DrawCmd::fill(r(5.0, 5.0, 1.0, 1.0), c));
        let head = l.cmds()[0].clone();
        l.translate_from(1, 10.0, 20.0);
        assert_eq!(l.cmds()[0], head);
        let mut expected = DisplayList::new();
        expected.push(DrawCmd::fill(r(15.0, 25.0, 1.0, 1.0), c));
        assert_eq!(l.cmds()[1], expected.cmds()[0]);
        let snapshot = l.clone();
        l.translate_from(2, 3.0, 3.0);
        assert_eq!(l.cmds(), snapshot.cmds(), "a start at the end moves nothing");
    }

    #[test]
    fn validate_detects_problems() {
        let mut l = DisplayList::new();
        l.push(DrawCmd::ClipPop);
        assert_eq!(l.validate(), Err(ListError::UnmatchedPop { index: 0 }));
        l.clear();
        l.push(DrawCmd::ClipPush(r(0.0, 0.0, 1.0, 1.0)));
        assert_eq!(l.validate(), Err(ListError::UnclosedPush { count: 1 }));
        l.push(DrawCmd::ClipPop);
        assert_eq!(l.validate(), Ok(()));
    }

    #[test]
    fn counts_by_kind() {
        use crate::cmd::{Glyph, GlyphRun};
        let mut l = DisplayList::new();
        let c = Color::hex(0xFFFFFF);
        l.push(DrawCmd::ClipPush(r(0.0, 0.0, 10.0, 10.0)));
        l.push(DrawCmd::fill(r(0.0, 0.0, 1.0, 1.0), c));
        l.push(DrawCmd::fill(r(1.0, 0.0, 1.0, 1.0), c));
        l.push(DrawCmd::Line { a: Point::new(0.0, 0.0), b: Point::new(1.0, 1.0), width: 1.0, color: c });
        let g = Glyph { id: 1, x: 0.0, y: 0.0 };
        l.push(DrawCmd::Text(GlyphRun { font: 0, size_px: 12.0, color: c, glyphs: vec![g; 3] }));
        l.push(DrawCmd::ClipPop);
        let n = l.counts();
        assert_eq!(n, CmdCounts { rects: 2, materials: 0, lines: 1, texts: 1, glyphs: 3, images: 0, clips: 1, layers: 0, transforms: 0 });
        assert_eq!(n.total(), l.len());
    }

    #[test]
    fn nested_clips_intersect_and_restore() {
        let mut l = DisplayList::new();
        let c = Color::hex(0xFFFFFF);
        l.push(DrawCmd::fill(r(0.0, 0.0, 1.0, 1.0), c));
        l.push(DrawCmd::ClipPush(r(0.0, 0.0, 10.0, 10.0)));
        l.push(DrawCmd::ClipPush(r(5.0, 5.0, 10.0, 10.0)));
        l.push(DrawCmd::fill(r(0.0, 0.0, 1.0, 1.0), c));
        l.push(DrawCmd::ClipPop);
        l.push(DrawCmd::fill(r(0.0, 0.0, 1.0, 1.0), c));
        l.push(DrawCmd::ClipPop);
        let clips: Vec<_> = l.iter_clipped().map(|(_, c)| c).collect();
        assert_eq!(clips, [None, Some(r(5.0, 5.0, 5.0, 5.0)), Some(r(0.0, 0.0, 10.0, 10.0))]);
    }

    #[test]
    fn disjoint_clip_is_empty() {
        let mut l = DisplayList::new();
        l.push(DrawCmd::ClipPush(r(0.0, 0.0, 2.0, 2.0)));
        l.push(DrawCmd::ClipPush(r(5.0, 5.0, 2.0, 2.0)));
        l.push(DrawCmd::fill(r(0.0, 0.0, 9.0, 9.0), Color::hex(0)));
        let (_, clip) = l.iter_clipped().next().unwrap();
        let clip = clip.unwrap();
        assert_eq!((clip.w, clip.h), (0.0, 0.0));
    }

    #[test]
    fn translate_moves_positions_only() {
        let c = Color::hex(0);
        let mut l = DisplayList::new();
        l.push(DrawCmd::ClipPush(r(0.0, 0.0, 10.0, 10.0)));
        l.push(DrawCmd::fill(r(1.0, 2.0, 3.0, 4.0), c));
        l.push(DrawCmd::Line { a: Point::new(0.0, 0.0), b: Point::new(5.0, 5.0), width: 2.0, color: c });
        l.push(DrawCmd::ClipPop);
        l.translate(10.0, 20.0);
        let mut other = DisplayList::new();
        other.append(&l);
        assert_eq!(other.cmds()[0], DrawCmd::ClipPush(r(10.0, 20.0, 10.0, 10.0)));
        assert_eq!(other.cmds()[1], DrawCmd::fill(r(11.0, 22.0, 3.0, 4.0), c));
        assert_eq!(other.cmds()[2], DrawCmd::Line { a: Point::new(10.0, 20.0), b: Point::new(15.0, 25.0), width: 2.0, color: c });
        assert_eq!(other.len(), 4);
    }

    #[test]
    fn material_shape_smooth_union_bridges_approaching_droplets() {
        use crate::cmd::MaterialShape;
        let left = MaterialShape::new(r(10.0, 20.0, 40.0, 40.0), 6.0);
        let right = MaterialShape::new(r(60.0, 20.0, 40.0, 40.0), 6.0);
        // Midpoint (55, 40) lies 5 px outside both boxes: outside under hard union, inside under smooth_px = 24!
        let hard = MaterialShape::group_inward(&[left, right], 0.0, 55.0, 40.0);
        let fused = MaterialShape::group_inward(&[left, right], 24.0, 55.0, 40.0);
        assert!((hard + 5.0).abs() < 1e-4, "hard union is -5 px outside: {hard}");
        assert!(fused > 0.9, "smooth union bridges the 10 px gap into positive inward SDF: {fused}");
    }

    #[test]
    fn mesh_gradient_interpolates_smoothly_in_oklab_without_grey_deadzone() {
        use crate::cmd::MeshGradient;
        let blue = Color::hex(0x0066FF);
        let yellow = Color::hex(0xFFD600);
        let mesh = MeshGradient::grid(2, 2, &[blue, yellow, blue, yellow]);
        assert!(mesh.is_valid());
        let nodes: Vec<[f32; 5]> = mesh
            .points
            .iter()
            .map(|p| {
                let lab = p.color.to_oklab();
                [lab.l, lab.a, lab.b, lab.alpha, p.hdr_boost]
            })
            .collect();
        let left = mesh.sample_from_oklab_nodes(&nodes, 0.0, 0.5);
        let mid = mesh.sample_from_oklab_nodes(&nodes, 0.5, 0.5);
        let right = mesh.sample_from_oklab_nodes(&nodes, 1.0, 0.5);
        assert!((left[0] - blue.to_oklab().l).abs() < 1e-4);
        assert!((right[0] - yellow.to_oklab().l).abs() < 1e-4);
        let srgb_mid_l = blue.lerp(yellow, 0.5).to_oklab().l;
        assert!(mid[0] > 0.70 && mid[0] > srgb_mid_l + 0.04, "Oklab midpoint stays luminous ({} vs sRGB {srgb_mid_l})", mid[0]);
    }
}
