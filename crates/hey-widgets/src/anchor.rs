// Copyright (c) Vitaly Golik (mjojo)

//! Collision-aware anchor positioning (`Anchor`) for floating overlays, popovers, hovercards,
//! inline completion menus, and contextual toolbars.
//!
//! Runs a deterministic three-stage solver (`flip -> shift -> arrow-tether`) bounded by the root
//! viewport intersected with any enclosing scroll/clip ancestor rectangles, and mirrors `Leading*`
//! / `Trailing*` placements + `Start` / `End` alignments automatically in RTL layouts.

use hey_core::{Color, Key, NodeId, Point, Rect, Size};
use hey_draw::{DisplayList, DrawCmd};

/// What an anchored overlay tethers to.
#[derive(Clone, Debug, PartialEq)]
pub enum AnchorTarget {
    /// A reconciled [`crate::View`] key in the live widget tree.
    Key(Key),
    /// A direct [`NodeId`] in the live widget tree.
    Node(NodeId),
    /// An explicit logical rectangle (e.g. a text caret or selection span).
    Rect(Rect),
}

/// Physical cardinal side on which the anchored overlay sits relative to its target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AnchorSide {
    /// Above the target (`overlay.bottom <= target.y`).
    Top,
    /// Below the target (`overlay.y >= target.bottom`).
    Bottom,
    /// Left of the target (`overlay.right <= target.x`).
    Left,
    /// Right of the target (`overlay.x >= target.right`).
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CrossAlign {
    Start,
    Center,
    End,
}

/// Logical placement of an anchored overlay relative to its [`AnchorTarget`].
///
/// `Start` / `End` and `Leading*` / `Trailing*` automatically mirror when the UI (or target
/// subtree) runs right-to-left (`Direction::Rtl`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AnchorPlacement {
    /// Below the target, aligned to its start edge (left in LTR, right in RTL).
    #[default]
    BottomStart,
    /// Below the target, horizontally centered.
    BottomCenter,
    /// Below the target, aligned to its end edge (right in LTR, left in RTL).
    BottomEnd,
    /// Above the target, aligned to its start edge.
    TopStart,
    /// Above the target, horizontally centered.
    TopCenter,
    /// Above the target, aligned to its end edge.
    TopEnd,
    /// On the inline-leading side of the target (left in LTR, right in RTL), top-aligned.
    LeadingStart,
    /// On the inline-leading side of the target, vertically centered.
    LeadingCenter,
    /// On the inline-leading side of the target, bottom-aligned.
    LeadingEnd,
    /// On the inline-trailing side of the target (right in LTR, left in RTL), top-aligned.
    TrailingStart,
    /// On the inline-trailing side of the target, vertically centered.
    TrailingCenter,
    /// On the inline-trailing side of the target, bottom-aligned.
    TrailingEnd,
}

impl AnchorPlacement {
    /// Opposite placement produced when the primary axis flips away from a colliding edge.
    pub const fn flipped(self) -> Self {
        match self {
            Self::BottomStart => Self::TopStart,
            Self::BottomCenter => Self::TopCenter,
            Self::BottomEnd => Self::TopEnd,
            Self::TopStart => Self::BottomStart,
            Self::TopCenter => Self::BottomCenter,
            Self::TopEnd => Self::BottomEnd,
            Self::LeadingStart => Self::TrailingStart,
            Self::LeadingCenter => Self::TrailingCenter,
            Self::LeadingEnd => Self::TrailingEnd,
            Self::TrailingStart => Self::LeadingStart,
            Self::TrailingCenter => Self::LeadingCenter,
            Self::TrailingEnd => Self::LeadingEnd,
        }
    }

    /// Physical [`AnchorSide`] for `rtl`.
    pub const fn physical_side(self, rtl: bool) -> AnchorSide {
        match self {
            Self::BottomStart | Self::BottomCenter | Self::BottomEnd => AnchorSide::Bottom,
            Self::TopStart | Self::TopCenter | Self::TopEnd => AnchorSide::Top,
            Self::LeadingStart | Self::LeadingCenter | Self::LeadingEnd => {
                if rtl {
                    AnchorSide::Right
                } else {
                    AnchorSide::Left
                }
            }
            Self::TrailingStart | Self::TrailingCenter | Self::TrailingEnd => {
                if rtl {
                    AnchorSide::Left
                } else {
                    AnchorSide::Right
                }
            }
        }
    }

    const fn cross_align(self) -> CrossAlign {
        match self {
            Self::BottomStart | Self::TopStart | Self::LeadingStart | Self::TrailingStart => CrossAlign::Start,
            Self::BottomCenter | Self::TopCenter | Self::LeadingCenter | Self::TrailingCenter => CrossAlign::Center,
            Self::BottomEnd | Self::TopEnd | Self::LeadingEnd | Self::TrailingEnd => CrossAlign::End,
        }
    }
}

/// Solved triangular pointer tether connecting an anchored overlay to its target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArrowTether {
    /// Outward apex pointing toward the target center.
    pub tip: Point,
    /// First base vertex attached to the overlay's near edge.
    pub base_a: Point,
    /// Second base vertex attached to the overlay's near edge.
    pub base_b: Point,
    /// Physical side of the target the overlay landed on.
    pub side: AnchorSide,
}

impl ArrowTether {
    pub(crate) fn paint(&self, fill: Color, border: Color, out: &mut DisplayList) {
        // Scan-fill the small triangular wedge (typically 5..10 px) with 1px lines so it renders
        // identically on CPU and GPU without introducing a triangle primitive, then stroke its two outer legs.
        let steps = 12u32;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let p = Point::new(self.base_a.x + (self.base_b.x - self.base_a.x) * t, self.base_a.y + (self.base_b.y - self.base_a.y) * t);
            out.push(DrawCmd::Line { a: self.tip, b: p, width: 1.4, color: fill });
        }
        out.push(DrawCmd::Line { a: self.base_a, b: self.tip, width: 1.2, color: border });
        out.push(DrawCmd::Line { a: self.tip, b: self.base_b, width: 1.2, color: border });
    }
}

/// Output of [`Anchor::solve`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResolvedAnchor {
    /// Final collision-solved logical rectangle of the overlay.
    pub rect: Rect,
    /// Effective placement after applying `flip`.
    pub placement: AnchorPlacement,
    /// `true` when the primary side flipped away from a boundary collision.
    pub flipped: bool,
    /// Cross-axis `(dx, dy)` shift applied to keep the overlay inside the boundary.
    pub shift_delta: Point,
    /// Solved arrow tether geometry when `Anchor::arrow` is enabled (`> 0.0`).
    pub arrow: Option<ArrowTether>,
    /// `true` when the target rectangle intersects its enclosing scroll/clip boundary.
    pub target_visible: bool,
}

/// Declarative collision-aware anchor specification for [`crate::Overlays::open_anchored`].
#[derive(Clone, Debug, PartialEq)]
pub struct Anchor {
    /// Target key, node, or explicit rectangle.
    pub target: AnchorTarget,
    /// Preferred placement before collision resolution.
    pub placement: AnchorPlacement,
    /// Gap in logical pixels between the target edge and overlay edge.
    pub offset: f32,
    /// Minimum inset margin in logical pixels inside the viewport / clip boundary.
    pub padding: f32,
    /// Whether to flip to the opposite side when overflowing the primary boundary edge.
    pub flip: bool,
    /// Whether to slide along the cross-axis (and clamp on overflow) to stay inside the boundary.
    pub shift: bool,
    /// Optional arrow tether size in logical pixels (`0.0` = no arrow).
    pub arrow_size: f32,
}

impl Anchor {
    /// Anchors to a keyed [`crate::View`] with preferred `placement`.
    pub fn to_key(key: impl Into<Key>, placement: AnchorPlacement) -> Self {
        Self::new(AnchorTarget::Key(key.into()), placement)
    }

    /// Anchors to a live [`NodeId`] with preferred `placement`.
    pub const fn to_node(id: NodeId, placement: AnchorPlacement) -> Self {
        Self::new(AnchorTarget::Node(id), placement)
    }

    /// Anchors to an explicit logical [`Rect`] with preferred `placement`.
    pub const fn to_rect(rect: Rect, placement: AnchorPlacement) -> Self {
        Self::new(AnchorTarget::Rect(rect), placement)
    }

    /// Creates an [`Anchor`] with default `offset = 6.0`, `padding = 8.0`, `flip = true`, `shift = true`.
    pub const fn new(target: AnchorTarget, placement: AnchorPlacement) -> Self {
        Self { target, placement, offset: 6.0, padding: 8.0, flip: true, shift: true, arrow_size: 0.0 }
    }

    /// Sets the primary-axis gap between target and overlay in logical pixels.
    pub const fn offset(mut self, px: f32) -> Self {
        self.offset = if px >= 0.0 { px } else { 0.0 };
        self
    }

    /// Sets the minimum viewport / clip-boundary clearance in logical pixels.
    pub const fn padding(mut self, px: f32) -> Self {
        self.padding = if px >= 0.0 { px } else { 0.0 };
        self
    }

    /// Enables or disables primary-axis `flip` on collision (`true` by default).
    pub const fn flip(mut self, enabled: bool) -> Self {
        self.flip = enabled;
        self
    }

    /// Enables or disables cross-axis `shift` clamping (`true` by default).
    pub const fn shift(mut self, enabled: bool) -> Self {
        self.shift = enabled;
        self
    }

    /// Enables an arrow tether of `size_px` logical pixels pointing at the target (`0.0` disables).
    pub const fn arrow(mut self, size_px: f32) -> Self {
        self.arrow_size = if size_px > 0.0 { size_px } else { 0.0 };
        self
    }

    /// Runs the deterministic `flip -> shift -> arrow-tether` collision solver for an overlay of
    /// `popup_size` anchored to `target` within `boundary` (viewport intersected with scroll clips).
    pub fn solve(&self, popup_size: Size, target: Rect, boundary: Rect, rtl: bool) -> ResolvedAnchor {
        let w = popup_size.w.max(0.0);
        let h = popup_size.h.max(0.0);
        let arrow_px = if self.arrow_size.is_finite() { self.arrow_size.max(0.0) } else { 0.0 };
        let gap = self.offset.max(if arrow_px > 0.0 { arrow_px + 2.0 } else { 0.0 });
        let pad = self.padding.max(0.0);

        let safe = Rect::new(boundary.x + pad, boundary.y + pad, (boundary.w - 2.0 * pad).max(0.0), (boundary.h - 2.0 * pad).max(0.0));

        let target_visible =
            target.right() > boundary.x && target.x < boundary.right() && target.bottom() > boundary.y && target.y < boundary.bottom();

        let mut placement = self.placement;
        let mut side = placement.physical_side(rtl);
        let mut flipped = false;

        if self.flip {
            let should_flip = match side {
                AnchorSide::Bottom => {
                    let avail_b = safe.bottom() - (target.bottom() + gap);
                    let avail_t = (target.y - gap) - safe.y;
                    h > avail_b && avail_t > avail_b
                }
                AnchorSide::Top => {
                    let avail_t = (target.y - gap) - safe.y;
                    let avail_b = safe.bottom() - (target.bottom() + gap);
                    h > avail_t && avail_b > avail_t
                }
                AnchorSide::Right => {
                    let avail_r = safe.right() - (target.right() + gap);
                    let avail_l = (target.x - gap) - safe.x;
                    w > avail_r && avail_l > avail_r
                }
                AnchorSide::Left => {
                    let avail_l = (target.x - gap) - safe.x;
                    let avail_r = safe.right() - (target.right() + gap);
                    w > avail_l && avail_r > avail_l
                }
            };
            if should_flip {
                placement = placement.flipped();
                side = placement.physical_side(rtl);
                flipped = true;
            }
        }

        let align = placement.cross_align();
        let (ideal_x, ideal_y) = match side {
            AnchorSide::Bottom | AnchorSide::Top => {
                let y = if side == AnchorSide::Bottom { target.bottom() + gap } else { target.y - gap - h };
                let x = match (align, rtl) {
                    (CrossAlign::Start, false) | (CrossAlign::End, true) => target.x,
                    (CrossAlign::End, false) | (CrossAlign::Start, true) => target.right() - w,
                    (CrossAlign::Center, _) => target.x + (target.w - w) * 0.5,
                };
                (x, y)
            }
            AnchorSide::Left | AnchorSide::Right => {
                let x = if side == AnchorSide::Right { target.right() + gap } else { target.x - gap - w };
                let y = match align {
                    CrossAlign::Start => target.y,
                    CrossAlign::Center => target.y + (target.h - h) * 0.5,
                    CrossAlign::End => target.bottom() - h,
                };
                (x, y)
            }
        };

        let (mut x, mut y) = (ideal_x, ideal_y);
        if self.shift {
            let max_x = (safe.right() - w).max(safe.x);
            let max_y = (safe.bottom() - h).max(safe.y);
            match side {
                AnchorSide::Bottom | AnchorSide::Top => {
                    x = x.clamp(safe.x, max_x);
                    y = y.clamp(safe.y, max_y);
                }
                AnchorSide::Left | AnchorSide::Right => {
                    y = y.clamp(safe.y, max_y);
                    x = x.clamp(safe.x, max_x);
                }
            }
        }

        let rect = Rect::new(x.round(), y.round(), w, h);
        let shift_delta = Point::new(rect.x - ideal_x.round(), rect.y - ideal_y.round());

        let arrow = (arrow_px > 0.0 && w > 0.0 && h > 0.0).then(|| {
            let tcx = target.x + target.w * 0.5;
            let tcy = target.y + target.h * 0.5;
            match side {
                AnchorSide::Bottom => {
                    let m = (arrow_px + 6.0).min(rect.w * 0.5);
                    let ax = tcx.clamp(rect.x + m, rect.right() - m);
                    ArrowTether {
                        tip: Point::new(ax, rect.y - arrow_px),
                        base_a: Point::new(ax - arrow_px, rect.y),
                        base_b: Point::new(ax + arrow_px, rect.y),
                        side,
                    }
                }
                AnchorSide::Top => {
                    let m = (arrow_px + 6.0).min(rect.w * 0.5);
                    let ax = tcx.clamp(rect.x + m, rect.right() - m);
                    let by = rect.bottom();
                    ArrowTether {
                        tip: Point::new(ax, by + arrow_px),
                        base_a: Point::new(ax - arrow_px, by),
                        base_b: Point::new(ax + arrow_px, by),
                        side,
                    }
                }
                AnchorSide::Right => {
                    let m = (arrow_px + 6.0).min(rect.h * 0.5);
                    let ay = tcy.clamp(rect.y + m, rect.bottom() - m);
                    ArrowTether {
                        tip: Point::new(rect.x - arrow_px, ay),
                        base_a: Point::new(rect.x, ay - arrow_px),
                        base_b: Point::new(rect.x, ay + arrow_px),
                        side,
                    }
                }
                AnchorSide::Left => {
                    let m = (arrow_px + 6.0).min(rect.h * 0.5);
                    let ay = tcy.clamp(rect.y + m, rect.bottom() - m);
                    let bx = rect.right();
                    ArrowTether {
                        tip: Point::new(bx + arrow_px, ay),
                        base_a: Point::new(bx, ay - arrow_px),
                        base_b: Point::new(bx, ay + arrow_px),
                        side,
                    }
                }
            }
        });

        ResolvedAnchor { rect, placement, flipped, shift_delta, arrow, target_visible }
    }
}
