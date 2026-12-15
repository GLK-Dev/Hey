use crate::style::{Align, Axis, Dim, Direction, Justify, Kind, Style};
use hey_core::{NodeId, Point, Rect, Size, Tree};
use std::cell::RefCell;
use std::collections::HashMap;

type MeasureFn = Box<dyn Fn(Option<f32>) -> Size>;

struct Node {
    style: Style,
    measure: Option<MeasureFn>,
    rect: Rect,
    scroll: Point,
    content: Size,
}

/// Layout tree. The root fills the whole window; other nodes are laid out with the flex algorithm.
pub struct LayoutTree {
    tree: Tree<Node>,
    root: NodeId,
    /// Measurement memo within a single pass: (node, available width) → size.
    cache: RefCell<HashMap<(NodeId, Option<u32>), Size>>,
    dirty: bool,
    viewport: Option<Size>,
    direction: Direction,
}

/// Upper bound keeping rounded pixel math well inside exact 24-bit `f32` integer precision.
const MAX_COORD: f32 = 16_777_216.0;

fn clean_non_neg(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 {
        v.min(MAX_COORD)
    } else {
        0.0
    }
}

fn clean_signed(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(-MAX_COORD, MAX_COORD)
    } else {
        0.0
    }
}

fn clean_style(mut s: Style) -> Style {
    if let Dim::Px(p) = &mut s.width {
        *p = clean_non_neg(*p);
    }
    if let Dim::Px(p) = &mut s.height {
        *p = clean_non_neg(*p);
    }
    s.min = Size::new(clean_non_neg(s.min.w), clean_non_neg(s.min.h));
    let clean_max = |v: f32, min_v: f32| {
        if v.is_nan() || v == f32::INFINITY {
            MAX_COORD.max(min_v)
        } else if v == f32::NEG_INFINITY || v < min_v {
            min_v
        } else {
            v.clamp(min_v, MAX_COORD)
        }
    };
    s.max = Size::new(clean_max(s.max.w, s.min.w), clean_max(s.max.h, s.min.h));
    s.padding = hey_core::Insets {
        top: clean_non_neg(s.padding.top),
        right: clean_non_neg(s.padding.right),
        bottom: clean_non_neg(s.padding.bottom),
        left: clean_non_neg(s.padding.left),
    };
    s.margin = hey_core::Insets {
        top: clean_signed(s.margin.top),
        right: clean_signed(s.margin.right),
        bottom: clean_signed(s.margin.bottom),
        left: clean_signed(s.margin.left),
    };
    s.gap = clean_non_neg(s.gap);
    s.grow = clean_non_neg(s.grow);
    s.shrink = clean_non_neg(s.shrink);
    s
}

fn clamp(v: f32, min: f32, max: f32) -> f32 {
    clean_non_neg(v).max(min).min(max)
}

fn snap(x: f32, y: f32, w: f32, h: f32) -> Rect {
    let (x, y) = (clean_signed(x), clean_signed(y));
    let (w, h) = (clean_non_neg(w), clean_non_neg(h));
    let (x0, y0) = (x.round(), y.round());
    Rect::new(x0, y0, ((x + w).round() - x0).max(0.0), ((y + h).round() - y0).max(0.0))
}

/// Mirrors `r` horizontally inside `within` when `rtl`. Both are pixel-snapped, so the result is too.
fn mirror(r: Rect, within: Rect, rtl: bool) -> Rect {
    if !rtl {
        return r;
    }
    Rect::new(within.x + within.x + within.w - r.x - r.w, r.y, r.w, r.h)
}

fn offset(a: Align, free: f32) -> f32 {
    match a {
        Align::Start | Align::Stretch => 0.0,
        Align::Center => free / 2.0,
        Align::End => free,
    }
}

impl LayoutTree {
    /// Creates a tree whose root has the given style.
    pub fn new(root: Style) -> Self {
        let mut tree = Tree::new();
        let root = tree
            .add(
                Node { style: clean_style(root), measure: None, rect: Rect::default(), scroll: Point::default(), content: Size::default() },
                None,
            )
            .unwrap_or(NodeId { index: 0, generation: 0 });
        Self { tree, root, cache: RefCell::new(HashMap::new()), dirty: true, viewport: None, direction: Direction::Ltr }
    }

    /// The root node.
    pub fn root(&self) -> NodeId {
        self.root
    }

    /// Adds a node under `parent`; `None` if `parent` does not exist.
    pub fn add(&mut self, parent: NodeId, style: Style) -> Option<NodeId> {
        self.dirty = true;
        self.tree.add(
            Node { style: clean_style(style), measure: None, rect: Rect::default(), scroll: Point::default(), content: Size::default() },
            Some(parent),
        )
    }

    /// Mark the layout stale (e.g. the text measured by a leaf closure changed).
    pub fn invalidate(&mut self) {
        self.dirty = true;
    }

    /// Removes a node and its subtree.
    pub fn remove(&mut self, id: NodeId) {
        self.dirty = true;
        self.tree.remove_subtree(id);
    }

    /// Reorders the children of `parent` (a permutation of the current children).
    pub fn reorder_children(&mut self, parent: NodeId, order: &[NodeId]) -> bool {
        self.dirty = true;
        self.tree.reorder_children(parent, order)
    }

    /// Replaces the style of a node.
    pub fn set_style(&mut self, id: NodeId, style: Style) {
        self.dirty = true;
        if let Some(n) = self.tree.get_mut(id) {
            n.style = clean_style(style);
        }
    }

    /// Style of a node.
    pub fn style(&self, id: NodeId) -> Option<&Style> {
        self.tree.get(id).map(|n| &n.style)
    }

    /// Leaf measure closure: takes the available inner width (if known).
    pub fn set_measure(&mut self, id: NodeId, f: impl Fn(Option<f32>) -> Size + 'static) {
        self.dirty = true;
        if let Some(n) = self.tree.get_mut(id) {
            n.measure = Some(Box::new(f));
        }
    }

    /// Current scroll offset.
    pub fn scroll(&self, id: NodeId) -> Point {
        self.tree.get(id).map(|n| n.scroll).unwrap_or_default()
    }

    /// Maximum scroll offset (after `compute`).
    pub fn max_scroll(&self, id: NodeId) -> Point {
        let Some(n) = self.tree.get(id) else { return Point::default() };
        let v = n.rect.deflate(n.style.padding);
        Point::new((n.content.w - v.w).max(0.0), (n.content.h - v.h).max(0.0))
    }

    /// Set the offset (clamped on the next `compute`).
    pub fn set_scroll(&mut self, id: NodeId, p: Point) {
        self.dirty = true;
        if let Some(n) = self.tree.get_mut(id) {
            n.scroll = Point::new(clean_non_neg(p.x), clean_non_neg(p.y));
        }
    }

    /// Scroll by `d`; returns `true` if the offset changed.
    pub fn scroll_by(&mut self, id: NodeId, dx: f32, dy: f32) -> bool {
        let max = self.max_scroll(id);
        let Some(n) = self.tree.get_mut(id) else { return false };
        let to = Point::new((n.scroll.x + clean_signed(dx)).clamp(0.0, max.x), (n.scroll.y + clean_signed(dy)).clamp(0.0, max.y));
        let changed = to != n.scroll;
        n.scroll = to;
        self.dirty |= changed;
        changed
    }

    /// Topmost node under the point: popup layers first, then the main tree;
    /// accounts for clip, scroll (via positions), z-order and `pass_through`.
    pub fn hit_test(&self, p: Point) -> Option<NodeId> {
        let mut popups: Vec<(i32, usize, NodeId)> = Vec::new();
        for (i, (id, n)) in self.tree.dfs(self.root).enumerate() {
            if n.style.popup && !n.style.hidden {
                popups.push((n.style.z, i, id));
            }
        }
        popups.sort_by_key(|&(z, i, _)| (std::cmp::Reverse(z), std::cmp::Reverse(i)));
        for (_, _, id) in popups {
            if let Some(h) = self.hit_node(id, p, None, true) {
                return Some(h);
            }
        }
        self.hit_node(self.root, p, None, false)
    }

    fn hit_node(&self, id: NodeId, p: Point, clip: Option<Rect>, is_popup_root: bool) -> Option<NodeId> {
        let n = self.tree.get(id)?;
        if n.style.hidden || (n.style.popup && !is_popup_root) {
            return None;
        }
        if clip.is_some_and(|c| !c.contains(p)) {
            return None;
        }
        let child_clip = if n.style.clip {
            match clip {
                Some(c) => Some(c.intersect(&n.rect)?),
                None => Some(n.rect),
            }
        } else {
            clip
        };
        let mut kids: Vec<(i32, usize, NodeId)> =
            self.tree.children(id).iter().enumerate().map(|(i, &c)| (self.tree.get(c).map_or(0, |k| k.style.z), i, c)).collect();
        kids.sort_by_key(|&(z, i, _)| (std::cmp::Reverse(z), std::cmp::Reverse(i)));
        for (_, _, c) in kids {
            if let Some(h) = self.hit_node(c, p, child_clip, false) {
                return Some(h);
            }
        }
        (n.style.hit && n.rect.contains(p)).then_some(id)
    }

    /// Absolute rectangle of a node (after `compute`).
    pub fn rect(&self, id: NodeId) -> Rect {
        self.tree.get(id).map(|n| n.rect).unwrap_or_default()
    }

    /// Inner content-box rectangle of `id` (its border-box [`rect`](Self::rect) deflated by `padding`).
    pub fn content_box(&self, id: NodeId) -> Rect {
        match self.tree.get(id) {
            Some(n) => n.rect.deflate(n.style.padding),
            None => Rect::default(),
        }
    }

    /// Measured inner [`crate::ContainerSize`] available to `id` from its enclosing parent pane
    /// (independent of `id`'s own auto-sized children so container queries never oscillate).
    pub fn enclosing_container_size(&self, id: NodeId) -> crate::ContainerSize {
        let Some(n) = self.tree.get(id) else {
            return crate::ContainerSize::default();
        };
        let own_inner = n.rect.deflate(n.style.padding);
        let parent_id = self.tree.parent(id);
        let parent_kind = parent_id.and_then(|p| self.tree.get(p)).map(|pn| pn.style.kind);
        let parent_inner = parent_id.map(|p| self.content_box(p)).unwrap_or(own_inner);

        let pad_w = n.style.padding.left + n.style.padding.right;
        let pad_h = n.style.padding.top + n.style.padding.bottom;
        let mar_w = n.style.margin.left + n.style.margin.right;
        let mar_h = n.style.margin.top + n.style.margin.bottom;

        let width = match n.style.width {
            crate::Dim::Px(px) => (px - pad_w).max(0.0),
            crate::Dim::Auto if n.style.grow > 0.0 && parent_kind == Some(crate::Kind::Flex(crate::Axis::Row)) => own_inner.w.max(0.0),
            crate::Dim::Auto => (parent_inner.w - mar_w - pad_w).max(0.0),
        };

        let height = match n.style.height {
            crate::Dim::Px(px) => (px - pad_h).max(0.0),
            crate::Dim::Auto if n.style.grow > 0.0 && parent_kind == Some(crate::Kind::Flex(crate::Axis::Column)) => own_inner.h.max(0.0),
            crate::Dim::Auto => (parent_inner.h - mar_h - pad_h).max(0.0),
        };

        crate::ContainerSize::new(width.round(), height.round())
    }

    /// Children of a node, in order.
    pub fn children(&self, id: NodeId) -> &[NodeId] {
        self.tree.children(id)
    }

    /// Parent of a node (`None` for the root).
    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.tree.parent(id)
    }

    /// Direction of the whole tree (normally from the active locale). Nodes with `Style::direction`
    /// override it for their subtree.
    pub fn set_direction(&mut self, d: Direction) {
        if self.direction != d {
            self.direction = d;
            self.dirty = true;
        }
    }

    /// Direction of the whole tree.
    pub fn direction(&self) -> Direction {
        self.direction
    }

    /// Effective direction of a node: its own `Style::direction`, else the nearest ancestor's, else the tree's.
    pub fn direction_of(&self, id: NodeId) -> Direction {
        let mut cur = Some(id);
        while let Some(c) = cur {
            if let Some(d) = self.tree.get(c).and_then(|n| n.style.direction) {
                return d;
            }
            cur = self.tree.parent(c);
        }
        self.direction
    }

    /// Lays the tree out in a `viewport` of physical pixels. Does nothing when nothing changed since the last call.
    pub fn compute(&mut self, viewport: Size) {
        let viewport = Size::new(clean_non_neg(viewport.w), clean_non_neg(viewport.h));
        if !self.dirty && self.viewport == Some(viewport) {
            return;
        }
        self.cache.borrow_mut().clear();
        let r = Rect::new(0.0, 0.0, viewport.w.round(), viewport.h.round());
        self.arrange(self.root, r, self.direction);
        self.cache.borrow_mut().clear();
        self.dirty = false;
        self.viewport = Some(viewport);
    }

    fn visible(&self, id: NodeId) -> Vec<NodeId> {
        self.tree.children(id).iter().copied().filter(|&c| !self.tree.get(c).is_some_and(|n| n.style.hidden)).collect()
    }

    /// Border-box size of a node (without outer margins). `avail` is the available border-box width.
    fn measure(&self, id: NodeId, avail: Option<f32>) -> Size {
        let key = (id, avail.map(f32::to_bits));
        if let Some(&s) = self.cache.borrow().get(&key) {
            return s;
        }
        let s = self.measure_uncached(id, avail);
        self.cache.borrow_mut().insert(key, s);
        s
    }

    fn measure_uncached(&self, id: NodeId, avail: Option<f32>) -> Size {
        let Some(n) = self.tree.get(id) else { return Size::default() };
        let st = n.style;
        if st.hidden {
            return Size::default();
        }
        let fixed_w = match st.width {
            Dim::Px(p) => Some(p),
            Dim::Auto => None,
        };
        let w_avail = fixed_w.or(avail).map(|w| clamp(w, st.min.w, st.max.w));
        let inner = w_avail.map(|w| (w - st.padding.horizontal()).max(0.0));
        let content = self.content(id, inner);
        let w = match st.width {
            Dim::Px(p) => p,
            Dim::Auto => content.w + st.padding.horizontal(),
        };
        let h = match st.height {
            Dim::Px(p) => p,
            Dim::Auto => content.h + st.padding.vertical(),
        };
        Size::new(clamp(w, st.min.w, st.max.w), clamp(h, st.min.h, st.max.h))
    }

    /// Content size (without padding); `inner` is the available inner width.
    fn content(&self, id: NodeId, inner: Option<f32>) -> Size {
        let Some(n) = self.tree.get(id) else { return Size::default() };
        let st = n.style;
        let kids = self.visible(id);
        match st.kind {
            Kind::Leaf => {
                let raw = n.measure.as_ref().map_or(Size::default(), |f| f(inner));
                Size::new(clean_non_neg(raw.w), clean_non_neg(raw.h))
            }
            Kind::Stack => kids.iter().fold(Size::default(), |a, &c| {
                let Some(cn) = self.tree.get(c) else { return a };
                let m = cn.style.margin;
                let s = self.measure(c, inner.map(|w| (w - m.horizontal()).max(0.0)));
                Size::new(a.w.max((s.w + m.horizontal()).max(0.0)), a.h.max((s.h + m.vertical()).max(0.0)))
            }),
            Kind::Flex(axis) => {
                let gaps = st.gap * kids.len().saturating_sub(1) as f32;
                let (mut main, mut cross) = (gaps, 0.0f32);
                for &c in &kids {
                    let Some(cn) = self.tree.get(c) else { continue };
                    let m = cn.style.margin;
                    let (sm, sc, mm, mc) = match axis {
                        Axis::Row => {
                            let s = self.measure(c, None);
                            (s.w, s.h, m.horizontal(), m.vertical())
                        }
                        Axis::Column => {
                            let s = self.measure(c, inner.map(|w| (w - m.horizontal()).max(0.0)));
                            (s.h, s.w, m.vertical(), m.horizontal())
                        }
                    };
                    main += sm + mm;
                    cross = cross.max(sc + mc);
                }
                if axis == Axis::Row {
                    Size::new(main, cross)
                } else {
                    Size::new(cross, main)
                }
            }
        }
    }

    fn set_rect(&mut self, id: NodeId, r: Rect) {
        if let Some(n) = self.tree.get_mut(id) {
            n.rect = r;
        }
    }

    /// Lays out the children of `id` inside `rect`. `dir` is the inherited direction; children are
    /// placed left to right and, in RTL, mirrored inside `rect` before their own subtrees are arranged.
    fn arrange(&mut self, id: NodeId, rect: Rect, dir: Direction) {
        self.set_rect(id, rect);
        let Some(st) = self.tree.get(id).map(|n| n.style) else { return };
        let dir = st.direction.unwrap_or(dir);
        let rtl = dir.is_rtl();
        for c in self.tree.children(id).to_vec() {
            if self.tree.get(c).is_some_and(|n| n.style.hidden) {
                self.set_rect(c, Rect::default());
            }
        }
        let viewport = rect.deflate(st.padding);
        let mut inner = viewport;
        if st.scroll_x || st.scroll_y {
            let c = self.content(id, Some(viewport.w));
            if st.scroll_x {
                inner.w = inner.w.max(c.w);
            }
            if st.scroll_y {
                inner.h = inner.h.max(c.h);
            }
            let max = Point::new((inner.w - viewport.w).max(0.0), (inner.h - viewport.h).max(0.0));
            if let Some(n) = self.tree.get_mut(id) {
                n.content = Size::new(inner.w, inner.h);
                n.scroll = Point::new(clean_non_neg(n.scroll.x).clamp(0.0, max.x), clean_non_neg(n.scroll.y).clamp(0.0, max.y));
                inner.x -= n.scroll.x.round();
                inner.y -= n.scroll.y.round();
            }
        }
        let kids = self.visible(id);
        match st.kind {
            Kind::Leaf => {}
            Kind::Stack => {
                for c in kids {
                    let Some(cs) = self.tree.get(c).map(|n| n.style) else { continue };
                    let al = cs.align_self.unwrap_or(st.align_items);
                    let m = cs.margin;
                    let (aw, ah) = ((inner.w - m.horizontal()).max(0.0), (inner.h - m.vertical()).max(0.0));
                    let w = match cs.width {
                        Dim::Px(p) => p,
                        Dim::Auto if al == Align::Stretch => aw,
                        Dim::Auto => self.measure(c, Some(aw)).w,
                    };
                    let w = clamp(w, cs.min.w, cs.max.w);
                    let h = match cs.height {
                        Dim::Px(p) => p,
                        Dim::Auto if al == Align::Stretch => ah,
                        Dim::Auto => self.measure(c, Some(w)).h,
                    };
                    let h = clamp(h, cs.min.h, cs.max.h);
                    let (dx, dy) = (offset(al, aw - w), offset(al, ah - h));
                    self.arrange(c, mirror(snap(inner.x + m.left + dx, inner.y + m.top + dy, w, h), rect, rtl), dir);
                }
            }
            Kind::Flex(axis) => self.arrange_flex(&st, axis, inner, kids, rect, dir),
        }
    }

    fn arrange_flex(&mut self, st: &Style, axis: Axis, inner: Rect, kids: Vec<NodeId>, outer: Rect, dir: Direction) {
        struct K {
            id: NodeId,
            st: Style,
            base: f32,
            size: f32,
        }
        let row = axis == Axis::Row;
        let (inner_main, inner_cross) = if row { (inner.w, inner.h) } else { (inner.h, inner.w) };
        let mm = |s: &Style| if row { s.margin.horizontal() } else { s.margin.vertical() };
        let mc = |s: &Style| if row { s.margin.vertical() } else { s.margin.horizontal() };
        let bounds = |s: &Style| if row { (s.min.w, s.max.w) } else { (s.min.h, s.max.h) };

        let mut ks: Vec<K> = kids
            .iter()
            .filter_map(|&id| {
                let cs = self.tree.get(id)?.style;
                let base = if row { self.measure(id, None).w } else { self.measure(id, Some((inner_cross - mc(&cs)).max(0.0))).h };
                Some(K { id, st: cs, base, size: base })
            })
            .collect();
        let n = ks.len();
        let gaps = st.gap * n.saturating_sub(1) as f32;
        let total: f32 = ks.iter().map(|k| k.base + mm(&k.st)).sum::<f32>() + gaps;
        let free = inner_main - total;
        let grow: f32 = ks.iter().map(|k| k.st.grow).sum();
        let shrink: f32 = ks.iter().map(|k| k.st.shrink * k.base).sum();
        for k in &mut ks {
            let (lo, hi) = bounds(&k.st);
            if free > 0.0 && grow > 0.0 {
                k.size = clamp(k.base + free * k.st.grow / grow, lo, hi);
            } else if free < 0.0 && shrink > 0.0 {
                k.size = clamp((k.base + free * k.st.shrink * k.base / shrink).max(0.0), lo, hi);
            }
        }
        let used: f32 = ks.iter().map(|k| k.size + mm(&k.st)).sum::<f32>() + gaps;
        let rem = (inner_main - used).max(0.0);
        let nf = n as f32;
        let (lead, between) = match st.justify {
            Justify::Start => (0.0, st.gap),
            Justify::Center => (rem / 2.0, st.gap),
            Justify::End => (rem, st.gap),
            Justify::SpaceBetween if n > 1 => (0.0, st.gap + rem / (nf - 1.0)),
            Justify::SpaceAround if n > 0 => (rem / nf / 2.0, st.gap + rem / nf),
            Justify::SpaceEvenly if n > 0 => (rem / (nf + 1.0), st.gap + rem / (nf + 1.0)),
            _ => (0.0, st.gap),
        };
        let mut pos = lead;
        for k in ks {
            let cs = k.st;
            let m = cs.margin;
            let (m_start, m_end, c_start) = if row { (m.left, m.right, m.top) } else { (m.top, m.bottom, m.left) };
            let avail = (inner_cross - mc(&cs)).max(0.0);
            let al = cs.align_self.unwrap_or(st.align_items);
            let (clo, chi) = if row { (cs.min.h, cs.max.h) } else { (cs.min.w, cs.max.w) };
            let cross_dim = if row { cs.height } else { cs.width };
            let cross = match cross_dim {
                Dim::Px(p) => p,
                Dim::Auto if al == Align::Stretch => avail,
                Dim::Auto if row => self.measure(k.id, Some(k.size)).h,
                Dim::Auto => self.measure(k.id, Some(avail)).w,
            };
            let cross = clamp(cross, clo, chi);
            let coff = c_start + offset(al, avail - cross);
            pos += m_start;
            let r =
                if row { snap(inner.x + pos, inner.y + coff, k.size, cross) } else { snap(inner.x + coff, inner.y + pos, cross, k.size) };
            self.arrange(k.id, mirror(r, outer, dir.is_rtl()), dir);
            pos += k.size + m_end + between;
        }
    }
}

#[cfg(test)]
mod sanitization_tests {
    use super::*;
    use hey_core::Insets;

    #[test]
    fn nan_infinity_and_extreme_values_produce_finite_rects() {
        let mut bad_root = Style::column().padding(Insets::all(f32::NAN)).gap(f32::INFINITY);
        bad_root.width = Dim::Px(f32::NAN);
        let mut t = LayoutTree::new(bad_root);
        let root = t.root();
        let mut bad_child = Style::leaf();
        bad_child.grow = f32::NAN;
        bad_child.shrink = f32::NEG_INFINITY;
        bad_child.min = Size::new(-500.0, f32::NAN);
        bad_child.max = Size::new(f32::NEG_INFINITY, 1e38);
        let c = t.add(root, bad_child).unwrap();
        t.set_measure(c, |_| Size::new(f32::NAN, f32::INFINITY));
        t.set_scroll(root, Point::new(f32::NAN, -99.0));

        t.compute(Size::new(f32::NAN, f32::INFINITY));
        for id in [root, c] {
            let r = t.rect(id);
            assert!(r.x.is_finite() && r.y.is_finite() && r.w.is_finite() && r.h.is_finite(), "{r:?}");
            assert!(r.w >= 0.0 && r.h >= 0.0, "{r:?}");
        }
    }
}
