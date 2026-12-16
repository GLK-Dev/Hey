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
mod devtools;
mod diff;
mod dock;
mod keychord;
mod list;
mod magnetic;
mod menu;
mod node_graph;
mod number;
mod omnibar;
mod overlay;
mod palette;
mod scrollbar;
mod scrubber;
mod select_fx;
mod sound;
mod splitter;
mod table;
mod textarea;
mod timeline;
mod tree;
mod ui;
mod variable_text;
mod vector_machine;
mod view;
mod widgets;

pub use a11y::{A11y, A11yAction, A11yNode, A11yTree, Role};
pub use anchor::{Anchor, AnchorPlacement, AnchorSide, AnchorTarget, ArrowTether, ResolvedAnchor};
pub use canvas::{Canvas, CanvasEvent};
pub use clipboard::{set_clipboard, SharedClipboard};
pub use controls::{Checkbox, ProgressBar, Radio, RadioGroup, Slider, Toggle};
pub use date::{Date, DatePicker};
pub use devtools::{rust_event, TestCodegen, CODEGEN_MAX_EVENTS};
pub use diff::{DiffHunk, DiffLine, DiffMode, DiffOp, DiffView, TextDiff, DIFF_MAX_EDITS};
pub use dock::{dock_view, dock_view_interactive, Dock, DockEvent, DockNode, DropZone, PanelId};
/// Parametric stroke geometry re-exported from `hey-icons` for [`VectorMachine`] states.
pub use hey_icons::vector::{Outline, TrimPath, VectorIcon, VectorPath};
pub use hey_layout::ContainerSize;
pub use keychord::{KeyBinding, KeyMap, Keychord, CHORD_HINT_DELAY_MS};
pub use list::List;
pub use magnetic::MagneticReticle;
pub use menu::{ContextMenu, MenuBar, MenuItem, Shortcut};
pub use node_graph::{GraphEvent, GraphNode, GraphView, NodeGraph, PortRef, PortSpec, Wire, WireStyle, GRAPH_ZOOM_RANGE, WIRE_SNAP_PX};
pub use number::NumberInput;
pub use omnibar::{OmniArg, OmniArgKind, OmniArgs, OmniBar, OmniCommand};
pub use overlay::{Dropdown, Menu, Modal, Toast, Tooltip};
pub use palette::{fuzzy_score, CommandPalette};
pub use scrubber::{TimeSpan, TimeUnit, TimelineScrubber, TimelineTrack, TrackData, RULER_H, SCRUB_SNAP_PX, TRACK_H};
#[cfg(feature = "sound")]
pub use sound::SoundSynth;
pub use sound::{SoundCue, SoundKind};
pub use splitter::Splitter;
pub use table::{Column, SortOrder, Table, TableEvent, TableRow};
pub use textarea::TextArea;
pub use timeline::{ScrollTimeline, TimelineEffects, ViewTimeline, ViewTimelinePhase};
pub use tree::{TreeEvent, TreeItem, TreeView};
pub use ui::{Env, FrameStats, LightRig, OverlayId, OverlayKind, Overlays, Roving, StudioAction, StudioLayout, Ui, Widget, HEAT_TILE};
pub use variable_text::{VariableAxis, VariableLabel};
pub use vector_machine::{VectorBinding, VectorMachine};
pub use view::{Stagger, View};
pub use widgets::{Button, Icon, Label, Panel, PanelKind, Tabs, TextInput};
