use hey_core::{Insets, Size};

/// Main axis of a flex container.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    /// Children left to right.
    Row,
    /// Children top to bottom.
    Column,
}

/// Placement of children on the cross axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Align {
    /// At the start edge.
    Start,
    /// Centred.
    Center,
    /// At the end edge.
    End,
    /// Stretch along the cross axis (if the size is `Auto`).
    #[default]
    Stretch,
}

/// Distribution of free space along the main axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Justify {
    /// Packed at the start.
    #[default]
    Start,
    /// Packed in the centre.
    Center,
    /// Packed at the end.
    End,
    /// First and last child at the edges, equal gaps between.
    SpaceBetween,
    /// Equal space around each child (half-size gaps at the edges).
    SpaceAround,
    /// Equal gaps between children and at the edges.
    SpaceEvenly,
}

/// Horizontal layout direction.
///
/// In `Rtl` a node is laid out as in `Ltr` and then mirrored inside its parent: rows run right to left,
/// `Align::Start` in a column or stack means the right edge, and the left/right insets of `padding`
/// and `margin` act as start/end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Direction {
    /// Left to right.
    #[default]
    Ltr,
    /// Right to left.
    Rtl,
}

impl Direction {
    /// `true` for `Rtl`.
    pub fn is_rtl(self) -> bool {
        self == Direction::Rtl
    }
}

/// A size along one axis.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Dim {
    /// Sized by content (or stretched by the parent).
    #[default]
    Auto,
    /// Fixed size in physical pixels.
    Px(f32),
}

/// What a node lays out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Leaf: size from `LayoutTree::set_measure` or explicit.
    Leaf,
    /// Flex container with children along the given axis.
    Flex(Axis),
    /// Children are stacked on top of each other in the content area.
    Stack,
}

/// Layout properties of a node. Built with `Style::row()` / `column()` / `stack()` / `leaf()` and the builder methods.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    /// Node kind (leaf, flex or stack).
    pub kind: Kind,
    /// Width; `Auto` sizes by content.
    pub width: Dim,
    /// Height; `Auto` sizes by content.
    pub height: Dim,
    /// Minimum size.
    pub min: Size,
    /// Maximum size.
    pub max: Size,
    /// Space between the border box and the content.
    pub padding: Insets,
    /// Space around the node, outside its rectangle.
    pub margin: Insets,
    /// Gap between children along the main axis.
    pub gap: f32,
    /// Cross-axis alignment of the children.
    pub align_items: Align,
    /// Overrides the parent's `align_items` for this node.
    pub align_self: Option<Align>,
    /// Main-axis distribution of the children.
    pub justify: Justify,
    /// Share of the free main-axis space this node takes.
    pub grow: f32,
    /// Share of the overflow this node gives up.
    pub shrink: f32,
    /// Excluded from layout, hit-test and rendering.
    pub hidden: bool,
    /// Clip children to the node rectangle (for hit-test and rendering).
    pub clip: bool,
    /// Stacking order among siblings (higher is on top).
    pub z: i32,
    /// Takes part in hit-test (otherwise the event passes through).
    pub hit: bool,
    /// Popup layer: above everything, not clipped by ancestors.
    pub popup: bool,
    /// Scrollable horizontally.
    pub scroll_x: bool,
    /// Scrollable vertically.
    pub scroll_y: bool,
    /// Direction of this subtree; `None` inherits from the parent (the root inherits the tree direction).
    pub direction: Option<Direction>,
}

impl Style {
    /// Default style of the given kind: auto size, no padding, stretch, shrink 1.
    pub fn new(kind: Kind) -> Self {
        Self {
            kind,
            width: Dim::Auto,
            height: Dim::Auto,
            min: Size::new(0.0, 0.0),
            max: Size::new(f32::INFINITY, f32::INFINITY),
            padding: Insets::default(),
            margin: Insets::default(),
            gap: 0.0,
            align_items: Align::Stretch,
            align_self: None,
            justify: Justify::Start,
            grow: 0.0,
            shrink: 1.0,
            hidden: false,
            clip: false,
            z: 0,
            hit: true,
            popup: false,
            scroll_x: false,
            scroll_y: false,
            direction: None,
        }
    }
    /// Flex row (children left to right).
    pub fn row() -> Self {
        Self::new(Kind::Flex(Axis::Row))
    }
    /// Flex column (children top to bottom).
    pub fn column() -> Self {
        Self::new(Kind::Flex(Axis::Column))
    }
    /// Stack (children on top of each other).
    pub fn stack() -> Self {
        Self::new(Kind::Stack)
    }
    /// Leaf node.
    pub fn leaf() -> Self {
        Self::new(Kind::Leaf)
    }
    /// Empty leaf that absorbs the free space.
    pub fn spacer() -> Self {
        Self::leaf().grow(1.0)
    }
    /// Fixed width in pixels.
    pub fn width(mut self, px: f32) -> Self {
        self.width = Dim::Px(px);
        self
    }
    /// Fixed height in pixels.
    pub fn height(mut self, px: f32) -> Self {
        self.height = Dim::Px(px);
        self
    }
    /// Fixed width and height in pixels.
    pub fn size(self, w: f32, h: f32) -> Self {
        self.width(w).height(h)
    }
    /// Minimum size.
    pub fn min_size(mut self, w: f32, h: f32) -> Self {
        self.min = Size::new(w, h);
        self
    }
    /// Maximum size.
    pub fn max_size(mut self, w: f32, h: f32) -> Self {
        self.max = Size::new(w, h);
        self
    }
    /// Sets the padding.
    pub fn padding(mut self, i: Insets) -> Self {
        self.padding = i;
        self
    }
    /// Sets the margin.
    pub fn margin(mut self, i: Insets) -> Self {
        self.margin = i;
        self
    }
    /// Sets the gap between children.
    pub fn gap(mut self, g: f32) -> Self {
        self.gap = g;
        self
    }
    /// Sets the cross-axis alignment of the children.
    pub fn align_items(mut self, a: Align) -> Self {
        self.align_items = a;
        self
    }
    /// Overrides the parent's cross-axis alignment for this node.
    pub fn align_self(mut self, a: Align) -> Self {
        self.align_self = Some(a);
        self
    }
    /// Sets the main-axis distribution of the children.
    pub fn justify(mut self, j: Justify) -> Self {
        self.justify = j;
        self
    }
    /// Sets the grow factor.
    pub fn grow(mut self, g: f32) -> Self {
        self.grow = g;
        self
    }
    /// Sets the shrink factor.
    pub fn shrink(mut self, s: f32) -> Self {
        self.shrink = s;
        self
    }
}

impl Style {
    /// Excludes the node from layout, hit-test and rendering.
    pub fn hidden(mut self) -> Self {
        self.hidden = true;
        self
    }
}

impl Style {
    /// Clips children to the node rectangle.
    pub fn clip(mut self) -> Self {
        self.clip = true;
        self
    }
    /// Sets the stacking order among siblings.
    pub fn z(mut self, z: i32) -> Self {
        self.z = z;
        self
    }
    /// Lets events pass through to nodes below.
    pub fn pass_through(mut self) -> Self {
        self.hit = false;
        self
    }
    /// Puts the node on the popup layer.
    pub fn popup(mut self) -> Self {
        self.popup = true;
        self
    }
    /// Scroll on the given axes (enables clip).
    pub fn scroll(mut self, x: bool, y: bool) -> Self {
        self.scroll_x = x;
        self.scroll_y = y;
        self.clip = true;
        self
    }
    /// Fixes the direction of this subtree regardless of the tree direction (e.g. a media control bar
    /// or a phone number field that stays left-to-right in an RTL locale).
    pub fn direction(mut self, d: Direction) -> Self {
        self.direction = Some(d);
        self
    }
}

/// Measured inner logical dimensions of a [`LayoutTree`](crate::LayoutTree) container pane passed
/// to component-level container queries (`View::container_query`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ContainerSize {
    /// Available inner width in logical pixels.
    pub width: f32,
    /// Available inner height in logical pixels.
    pub height: f32,
}

impl ContainerSize {
    /// Creates a [`ContainerSize`] from `(width, height)`.
    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }

    /// Converts to [`hey_core::Size`].
    pub const fn size(self) -> Size {
        Size::new(self.width, self.height)
    }

    /// True when `self.width < max_width_px`.
    pub fn is_narrow(self, max_width_px: f32) -> bool {
        self.width < max_width_px
    }

    /// True when `self.width >= min_width_px`.
    pub fn is_wide(self, min_width_px: f32) -> bool {
        self.width >= min_width_px
    }

    /// True when `self.height < max_height_px`.
    pub fn is_short(self, max_height_px: f32) -> bool {
        self.height < max_height_px
    }

    /// Aspect ratio `width / height` (`0.0` when `height <= 0.0`).
    pub fn aspect_ratio(self) -> f32 {
        if self.height > 0.0 {
            self.width / self.height
        } else {
            0.0
        }
    }
}
