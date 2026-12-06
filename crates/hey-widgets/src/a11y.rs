// Copyright (c) Vitaly Golik (mjojo)

//! Accessibility model: a toolkit-neutral description of the UI that a platform adapter
//! (accesskit in `hey-shell`) turns into the OS accessibility tree.

use hey_core::Rect;

/// Kind of a widget as assistive technology sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Role {
    /// No specific role (containers).
    Generic,
    /// Static text.
    Label,
    /// Image or icon.
    Image,
    /// Push button.
    Button,
    /// Check box.
    CheckBox,
    /// On/off switch.
    Switch,
    /// Radio button in a group.
    RadioButton,
    /// Slider.
    Slider,
    /// Progress bar.
    ProgressBar,
    /// Single-line text field.
    TextInput,
    /// Multi-line text field.
    MultilineTextInput,
    /// List of items.
    List,
    /// Tab strip.
    TabList,
    /// Menu or popup list.
    Menu,
    /// Drop-down selector.
    ComboBox,
    /// Tooltip.
    Tooltip,
    /// Modal dialog.
    Dialog,
    /// Status message announced without taking focus (a toast).
    Status,
    /// Data table with a header row (the value names the current row).
    Table,
    /// Hierarchical list (the value names the current item and its level).
    Tree,
    /// Application menu bar.
    MenuBar,
    /// Item of a menu or a menu bar.
    MenuItem,
    /// Draggable divider between two panes (range: the first pane's share in percent).
    Splitter,
    /// Number field with step buttons (range: min, max, current).
    SpinButton,
    /// Date field with a calendar.
    DateInput,
}

/// What a widget exposes to assistive technology.
#[derive(Clone, Debug, PartialEq)]
pub struct A11y {
    /// Role of the widget.
    pub role: Role,
    /// Accessible name.
    pub label: String,
    /// Current value as text (text fields, sliders).
    pub value: Option<String>,
    /// Checked / on state for checkboxes, switches and radio buttons.
    pub toggled: Option<bool>,
    /// `(min, max, current)` for sliders and progress bars.
    pub range: Option<(f64, f64, f64)>,
}

impl A11y {
    /// Description with `role` and `label` and no value, toggle or range.
    pub fn new(role: Role, label: impl Into<String>) -> Self {
        A11y { role, label: label.into(), value: None, toggled: None, range: None }
    }
    /// Sets the value text.
    pub fn value(mut self, v: impl Into<String>) -> Self {
        self.value = Some(v.into());
        self
    }
    /// Sets the checked / on state.
    pub fn toggled(mut self, on: bool) -> Self {
        self.toggled = Some(on);
        self
    }
    /// Sets the `(min, max, current)` range.
    pub fn range(mut self, min: f64, max: f64, now: f64) -> Self {
        self.range = Some((min, max, now));
        self
    }
}

/// One node of the accessibility tree. `id` is stable while the widget lives.
#[derive(Clone, Debug)]
pub struct A11yNode {
    /// Stable id while the widget lives.
    pub id: u64,
    /// Bounds in physical pixels.
    pub rect: Rect,
    /// What the widget exposes.
    pub a11y: A11y,
    /// `true` when the widget does not accept input.
    pub disabled: bool,
    /// `true` when the widget can take keyboard focus.
    pub focusable: bool,
    /// Ids of the child nodes, in order.
    pub children: Vec<u64>,
}

/// Snapshot of the accessibility tree.
#[derive(Clone, Debug)]
pub struct A11yTree {
    /// Id of the root node.
    pub root: u64,
    /// All nodes, in no particular order.
    pub nodes: Vec<A11yNode>,
    /// Id of the focused node, if any.
    pub focus: Option<u64>,
}

/// Request from assistive technology.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum A11yAction {
    /// Move keyboard focus to the node.
    Focus(u64),
    /// Default action (click / press).
    Activate(u64),
}
