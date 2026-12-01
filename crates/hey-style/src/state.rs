// Copyright (c) Vitaly Golik (mjojo)

/// Widget state bit flags; the empty set is `NORMAL`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct WidgetState(u8);

impl WidgetState {
    /// No flags: the idle state.
    pub const NORMAL: Self = Self(0);
    /// Under the pointer.
    pub const HOVERED: Self = Self(1);
    /// Being pressed.
    pub const PRESSED: Self = Self(2);
    /// Has keyboard focus.
    pub const FOCUSED: Self = Self(4);
    /// Not interactive.
    pub const DISABLED: Self = Self(8);
    /// Selected or checked.
    pub const SELECTED: Self = Self(16);

    /// `true` when every flag of `o` is set.
    pub const fn contains(self, o: Self) -> bool {
        self.0 & o.0 == o.0
    }
    /// These flags plus the flags of `o`.
    pub const fn with(self, o: Self) -> Self {
        Self(self.0 | o.0)
    }
    /// These flags minus the flags of `o`.
    pub const fn without(self, o: Self) -> Self {
        Self(self.0 & !o.0)
    }
    /// Sets or clears the flags of `o`.
    pub fn set(&mut self, o: Self, on: bool) {
        *self = if on { self.with(o) } else { self.without(o) };
    }
    /// `true` when no flag is set.
    pub const fn is_normal(self) -> bool {
        self.0 == 0
    }
    /// `HOVERED` is set.
    pub const fn hovered(self) -> bool {
        self.contains(Self::HOVERED)
    }
    /// `PRESSED` is set.
    pub const fn pressed(self) -> bool {
        self.contains(Self::PRESSED)
    }
    /// `FOCUSED` is set.
    pub const fn focused(self) -> bool {
        self.contains(Self::FOCUSED)
    }
    /// `DISABLED` is set.
    pub const fn disabled(self) -> bool {
        self.contains(Self::DISABLED)
    }
    /// `SELECTED` is set.
    pub const fn selected(self) -> bool {
        self.contains(Self::SELECTED)
    }
}

impl std::ops::BitOr for WidgetState {
    type Output = Self;
    fn bitor(self, o: Self) -> Self {
        self.with(o)
    }
}

/// Styling variant of buttons and similar elements.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Variant {
    /// Default, neutral look.
    #[default]
    Secondary,
    /// Emphasised main action.
    Primary,
    /// Destructive action.
    Danger,
}
