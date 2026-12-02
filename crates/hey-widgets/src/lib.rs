// Copyright (c) Vitaly Golik (mjojo)

//! hey-widgets: widgets on top of the layout tree. Independent of window/GPU:
//! input is `UiEvent`, output is `DisplayList` and app messages (MVU).

#![warn(missing_docs)]

mod a11y;
mod canvas;
mod clipboard;
mod controls;
mod dock;
mod list;
mod overlay;
mod scrollbar;
mod select_fx;
mod textarea;
mod ui;
mod view;
mod widgets;

pub use a11y::{A11y, A11yAction, A11yNode, A11yTree, Role};
pub use canvas::{Canvas, CanvasEvent};
pub use clipboard::{set_clipboard, SharedClipboard};
pub use controls::{Checkbox, ProgressBar, Radio, RadioGroup, Slider, Toggle};
pub use dock::{dock_view, Dock, DockNode, DropZone, PanelId};
pub use list::List;
pub use overlay::{Dropdown, Menu, Modal, Toast, Tooltip};
pub use textarea::TextArea;
pub use ui::{Env, FrameStats, OverlayId, OverlayKind, Overlays, Ui, Widget};
pub use view::View;
pub use widgets::{Button, Icon, Label, Panel, PanelKind, Tabs, TextInput};
