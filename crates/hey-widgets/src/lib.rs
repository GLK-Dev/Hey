// Copyright (c) Vitaly Golik (mjojo)

#![forbid(unsafe_code)]

//! hey-widgets: widgets on top of the layout tree. Independent of window/GPU:
//! input is `UiEvent`, output is `DisplayList` and app messages (MVU).

#![warn(missing_docs)]

mod a11y;
mod anchor;
mod canvas;
mod clipboard;
mod controls;
mod date;
mod dock;
mod list;
mod menu;
mod number;
mod overlay;
mod palette;
mod scrollbar;
mod select_fx;
mod splitter;
mod table;
mod textarea;
mod timeline;
mod tree;
mod ui;
mod variable_text;
mod view;
mod widgets;

pub use a11y::{A11y, A11yAction, A11yNode, A11yTree, Role};
pub use anchor::{Anchor, AnchorPlacement, AnchorSide, AnchorTarget, ArrowTether, ResolvedAnchor};
pub use canvas::{Canvas, CanvasEvent};
pub use clipboard::{set_clipboard, SharedClipboard};
pub use controls::{Checkbox, ProgressBar, Radio, RadioGroup, Slider, Toggle};
pub use date::{Date, DatePicker};
pub use dock::{dock_view, dock_view_interactive, Dock, DockEvent, DockNode, DropZone, PanelId};
pub use hey_layout::ContainerSize;
pub use list::List;
pub use menu::{ContextMenu, MenuBar, MenuItem, Shortcut};
pub use number::NumberInput;
pub use overlay::{Dropdown, Menu, Modal, Toast, Tooltip};
pub use palette::{fuzzy_score, CommandPalette};
pub use splitter::Splitter;
pub use table::{Column, SortOrder, Table, TableEvent, TableRow};
pub use textarea::TextArea;
pub use timeline::{ScrollTimeline, TimelineEffects, ViewTimeline, ViewTimelinePhase};
pub use tree::{TreeEvent, TreeItem, TreeView};
pub use ui::{Env, FrameStats, LightRig, OverlayId, OverlayKind, Overlays, Roving, Ui, Widget};
pub use variable_text::{VariableAxis, VariableLabel};
pub use view::{Stagger, View};
pub use widgets::{Button, Icon, Label, Panel, PanelKind, Tabs, TextInput};
