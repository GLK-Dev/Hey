// Copyright (c) Vitaly Golik (mjojo)

use crate::a11y::{A11y, A11yAction, A11yNode, A11yTree};
use crate::anchor::{Anchor, AnchorTarget, ResolvedAnchor};
use crate::keychord::{ChordHints, KeyBinding, CHORD_HINT_DELAY_MS};
use crate::magnetic::{MagnetState, MagneticReticle};
use crate::menu::Shortcut;
use crate::scrollbar::{self, Bar};
use crate::sound::{SoundBus, SoundCue, MAX_QUEUED_CUES};
use crate::timeline::{TimelineBinding, TimelineEffects, ViewTimeline};
use crate::view::{Stagger, View};
use hey_core::{Callback, Key, Modifiers, MouseButton, MsgSink, NodeId, Point, Rect, Size, UiEvent};
use hey_draw::{Border, DisplayList, DrawCmd, Shadow, Transform2D};
use hey_layout::{Axis, ContainerSize, Direction, LayoutTree, Style};
use hey_motion::{Motion, Scroller};
use hey_style::{FocusStyle, Highlight, HoverStyle, Theme, Transition, WidgetState};
use hey_text::{FontId, Fonts};
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

mod inspect;
mod studio;
pub use studio::{StudioAction, StudioLayout, HEAT_TILE};

/// Paint/measure context shared by all widgets.
pub struct Env {
    /// Active theme.
    pub theme: Theme,
    /// Loaded fonts.
    pub fonts: std::sync::Arc<Fonts>,
    /// Font fallback chain for UI text.
    pub chain: Vec<FontId>,
    /// Base font size (physical px).
    pub font_px: f32,
    /// SVG icon sources and their rasterizations (see `Icon`).
    pub icons: RefCell<hey_icons::IconHost>,
    /// UI direction (see [`Ui::set_direction`]): wrapped text aligns to the right in `Rtl` and
    /// controls that draw their parts by hand (check boxes, switches, sliders) mirror them.
    pub direction: Direction,
    /// BCP 47 locale for numbers and dates in widgets (see [`Ui::set_locale`]); `"en-US"` by default.
    pub locale: String,
    /// Animation clock in ms, advanced only by [`Ui::tick`] so frames stay reproducible.
    clock: Cell<f64>,
    /// Modifier keys held as of the last key event.
    mods: Cell<Modifiers>,
    /// Active subtree direction override set while dispatching to a specific [`NodeId`].
    dir_override: Cell<Option<Direction>>,
    /// Instantaneous scroll speed (logical px/s) of the active scroll ancestor.
    scroll_speed: Cell<f32>,
    /// Shared pointer-proximity spatial light field for optical materials.
    light_rig: Cell<LightRig>,
    /// Low-power / battery-saver mode disabling ambient spatial lighting and heavy optical effects.
    eco_mode: Cell<bool>,
    /// Active normalized progress `0.0..=1.0` of an enclosing [`crate::ScrollTimeline`] or [`crate::ViewTimeline`].
    timeline_progress: Cell<Option<f32>>,
    /// Active OpenType variation axis overrides driven by an enclosing timeline.
    timeline_axes: RefCell<Vec<([u8; 4], f32)>>,
    /// Shared per-UI drag state for interactive dock tab strips (`dock_view_interactive`).
    pub(crate) dock_drag: RefCell<crate::dock::DockDragBoard>,
    /// Procedural UI sound cue queue and mute policy (shared across theme rebuilds).
    pub(crate) sound: Rc<SoundBus>,
}

/// Shared pointer-proximity virtual light source stored in [`Env`] for optical materials.
///
/// Neighbouring material surfaces sample the same cursor position in logical UI coordinates so
/// specular Fresnel rims and borders illuminate smoothly before the pointer enters a surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightRig {
    /// Current pointer coordinate in logical UI pixels (`None` when outside the window or suppressed).
    pub pointer: Option<Point>,
    /// Falloff radius in logical UI pixels (`0.0` disables spatial cursor lighting).
    pub radius: f32,
    /// Specular intensity multiplier (`1.0` = nominal, `0.0` = disabled).
    pub intensity: f32,
}

impl Default for LightRig {
    fn default() -> Self {
        Self { pointer: None, radius: 260.0, intensity: 1.0 }
    }
}

impl Env {
    /// Effective shared cursor light field, automatically suppressed under reduced motion,
    /// high contrast, or [`Env::eco_mode`].
    pub fn light_rig(&self) -> LightRig {
        if self.theme.fast_ms <= 0.0 || self.theme.is_reduced_motion() || self.theme.is_high_contrast() || self.eco_mode.get() {
            LightRig { pointer: None, radius: 0.0, intensity: 0.0 }
        } else {
            self.light_rig.get()
        }
    }

    /// True when UI sound cues are audible: enabled with [`Ui::set_sound`], not OS-muted
    /// ([`Ui::set_os_muted`]) and not under reduced motion.
    pub fn sound_enabled(&self) -> bool {
        self.sound.enabled.get() && !self.sound.os_muted.get() && self.theme.fast_ms > 0.0 && !self.theme.is_reduced_motion()
    }

    /// Posts a procedural UI sound cue (dropped while [`Env::sound_enabled`] is false). The app
    /// drains them with [`Ui::drain_sound_cues`].
    pub fn cue(&self, cue: SoundCue) {
        if self.sound_enabled() {
            let mut q = self.sound.cues.borrow_mut();
            if q.len() >= MAX_QUEUED_CUES {
                q.remove(0);
            }
            q.push(cue);
        }
    }

    /// True when low-power / battery-saver mode is active (see [`Ui::set_eco_mode`]).
    pub fn eco_mode(&self) -> bool {
        self.eco_mode.get()
    }
    /// Milliseconds of animation time [`Ui::tick`] has advanced so far. Looping animations
    /// (indeterminate progress) derive their phase from it, so a frame depends only on the ticks.
    pub fn clock_ms(&self) -> f64 {
        self.clock.get()
    }

    /// Modifier keys held as of the last key event: pointer handlers use it for Ctrl+click and
    /// Shift+click.
    pub fn modifiers(&self) -> Modifiers {
        self.mods.get()
    }

    /// Effective layout direction of the current node (honouring subtree `Style::direction` overrides).
    pub fn effective_direction(&self) -> Direction {
        self.dir_override.get().unwrap_or(self.direction)
    }

    /// Instantaneous scroll speed in logical pixels per second of the enclosing scroll container.
    pub fn scroll_speed(&self) -> f32 {
        self.scroll_speed.get()
    }

    /// Normalized progress `0.0..=1.0` of the nearest active [`crate::ScrollTimeline`] or
    /// [`crate::ViewTimeline`] enclosing the node currently being painted.
    pub fn timeline_progress(&self) -> Option<f32> {
        self.timeline_progress.get()
    }

    /// Active OpenType axis value bound to `tag` by an enclosing scroll/view timeline, if any.
    pub fn timeline_axis(&self, tag: [u8; 4]) -> Option<f32> {
        self.timeline_axes.borrow().iter().rev().find(|(t, _)| *t == tag).map(|(_, v)| *v)
    }

    pub(crate) fn timeline_axes(&self) -> Vec<([u8; 4], f32)> {
        self.timeline_axes.borrow().clone()
    }

    /// True if the current node (or root UI) runs right to left.
    pub fn rtl(&self) -> bool {
        self.effective_direction().is_rtl()
    }

    /// Mirrors `r` horizontally inside `within` when the UI is right to left; unchanged otherwise.
    /// Widgets lay out their parts left to right and pass each part through this.
    pub fn flip(&self, r: Rect, within: Rect) -> Rect {
        if self.rtl() {
            Rect::new(within.x + within.x + within.w - r.x - r.w, r.y, r.w, r.h)
        } else {
            r
        }
    }
}

/// Membership of a roving tab index group, see [`Widget::roving`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Roving {
    /// Identity of the group (members share it).
    pub group: usize,
    /// This member is the group's current one (the selected radio button).
    pub current: bool,
}

/// A node's behaviour: painting, input, focus and accessibility. State
/// (hover/pressed/focus/disabled) is kept by `Ui`.
pub trait Widget<Msg> {
    /// Paints the widget into `rect`.
    fn paint(&self, env: &Env, rect: Rect, state: WidgetState, out: &mut DisplayList);
    /// True while the widget shows a looping animation driven by [`Env::clock_ms`]
    /// (an indeterminate progress bar); [`Ui::animating`] then keeps requesting frames.
    fn ticking(&self) -> bool {
        false
    }
    /// True while the widget runs a finite animation driven by [`Env::clock_ms`] (a selection
    /// highlight moving); [`Ui::transitioning`] then keeps requesting frames.
    fn transitioning(&self, _env: &Env) -> bool {
        false
    }
    /// Whether the widget takes keyboard focus (Tab order).
    fn focusable(&self) -> bool {
        false
    }
    /// Roving tab index: widgets that return the same `group` form one Tab stop (a radio group). Tab
    /// visits only the member whose `current` is true, or the first one when none is; the arrow keys
    /// move between the members and activate the one they land on.
    fn roving(&self) -> Option<Roving> {
        None
    }
    /// Mouse cursor when hovering over the widget.
    fn cursor(&self) -> hey_core::CursorIcon {
        hey_core::CursorIcon::Default
    }
    /// Mouse click or Enter/Space on a focused widget.
    fn activate(&mut self, _sink: &MsgSink<Msg>) {}
    /// Click on the widget (position in absolute coordinates). `activate` by default.
    fn click(&mut self, _env: &Env, _rect: Rect, _pos: Point, sink: &MsgSink<Msg>) {
        self.activate(sink);
    }
    /// Left button press on the widget; `clicks` is 1, 2, 3… (a series of quick presses).
    fn press(&mut self, _env: &Env, _rect: Rect, _pos: Point, _clicks: u32, _sink: &MsgSink<Msg>) {}
    /// Pointer motion with the button held (capture: delivered to the pressed widget even outside it).
    fn drag(&mut self, _env: &Env, _rect: Rect, _pos: Point, _sink: &MsgSink<Msg>) {}
    /// Left button release after a press on this widget (delivered even if the pointer left `rect`).
    fn release(&mut self, _env: &Env, _rect: Rect, _pos: Point, _sink: &MsgSink<Msg>) {}
    /// True when the widget drives its own continuous state transition (skipping `Ui`'s `DisplayList` crossfade).
    fn own_state_transition(&self) -> bool {
        false
    }
    /// True when this widget illuminates from [`Env::light_rig`] while the pointer moves outside its bounds.
    fn uses_light_rig(&self) -> bool {
        false
    }
    /// Mouse wheel (`dy` < 0 is down, in logical px, see `UiEvent::Wheel`); `true` means handled.
    fn wheel(&mut self, _env: &Env, _rect: Rect, _dx: f32, _dy: f32) -> bool {
        false
    }
    /// Key on the focused widget; `true` means handled.
    fn key(&mut self, _code: &str, _mods: Modifiers, _sink: &MsgSink<Msg>) -> bool {
        false
    }
    /// Pointer motion over the widget while no button is held (hover effects, overlay row
    /// highlighting). `true` means a redraw is needed.
    fn pointer_move(&mut self, _env: &Env, _rect: Rect, _pos: Point) -> bool {
        false
    }
    /// Printable text (keyboard/IME) on the focused widget; `true` means handled.
    fn text(&mut self, _text: &str, _sink: &MsgSink<Msg>) -> bool {
        false
    }
    /// Accessibility description; `None` for purely visual widgets.
    fn a11y(&self) -> Option<A11y> {
        None
    }
    /// Caret rectangle (as of the last paint) for positioning the IME candidate window.
    fn ime_area(&self) -> Option<Rect> {
        None
    }
    /// IME composition text at the caret (not committed); empty clears it.
    fn preedit(&mut self, _text: &str) -> bool {
        false
    }
    /// Local state (scroll, caret) that survives rebuilding the widget.
    fn save_state(&self) -> Option<Box<dyn Any>> {
        None
    }
    /// Restores state saved by [`save_state`](Widget::save_state) after a rebuild.
    fn load_state(&mut self, _state: Box<dyn Any>) {}
    /// Part of `rect` that gets the focus ring and the hover effect (the gutter of a splitter);
    /// the whole rect by default.
    fn focus_rect(&self, rect: Rect) -> Rect {
        rect
    }
    /// Window-wide key that the focused widget did not handle (accelerators such as Ctrl+S,
    /// Alt+letter mnemonics, Ctrl+Shift+P). Every enabled widget is asked in tree order until one
    /// returns `true`. A lone tap of Alt arrives as the code `"Alt"`.
    fn shortcut(&mut self, _env: &Env, _rect: Rect, _code: &str, _mods: Modifiers, _sink: &MsgSink<Msg>) -> bool {
        false
    }
    /// Multi-stroke key chords this widget contributes window-wide (see [`crate::KeyMap`]). Like
    /// shortcuts, they only see keys the focused widget did not handle.
    fn keychords(&self) -> &[KeyBinding<Msg>] {
        &[]
    }
    /// Context menu request: a right click at `pos`, or Shift+F10 / the Menu key on the focused
    /// widget (then `pos` is near its top start corner). The widget under the pointer is asked
    /// first, then its ancestors, until one returns `true`.
    fn context_menu(&mut self, _env: &Env, _rect: Rect, _pos: Point, _sink: &MsgSink<Msg>) -> bool {
        false
    }
    /// Keyboard focus moved to (`true`) or away from (`false`) the widget.
    fn focus_changed(&mut self, _focused: bool, _sink: &MsgSink<Msg>) {}
}

/// Overlay kind: popup (closes on outside click), modal
/// (dimmed, blocks everything else) or hint (takes no input).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayKind {
    /// Anchored popup (menus, drop-down lists); closes on outside clicks.
    Popup,
    /// Modal dialog; blocks input to the UI below.
    Modal,
    /// Tooltip; does not take input.
    Tooltip,
}

/// A chord prefix waiting for its next stroke.
struct PendingChord {
    strokes: Vec<Shortcut>,
    /// [`Env::clock_ms`] when the last stroke landed.
    since_ms: f64,
    /// The leader-key hint overlay, once [`CHORD_HINT_DELAY_MS`] has passed.
    hint: Option<OverlayId>,
}

/// Handle of an open overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OverlayId(u32);

struct Overlay<Msg> {
    id: OverlayId,
    widget: Box<dyn Widget<Msg>>,
    rect: Rect,
    kind: OverlayKind,
    hover: bool,
    pressed: bool,
    anchor: Option<(Size, Anchor)>,
    resolved_anchor: Option<ResolvedAnchor>,
}

pub(crate) type BuildQuery<Msg> = Rc<dyn Fn(ContainerSize) -> Vec<View<Msg>>>;

pub(crate) struct ContainerQueryEntry<Msg> {
    pub(crate) build: BuildQuery<Msg>,
    pub(crate) stagger: Option<Stagger>,
    pub(crate) last_size: Option<ContainerSize>,
}

struct ExitingGhost {
    key: Key,
    base_rect: Rect,
    cmds: Vec<DrawCmd>,
    scale: Motion<f32>,
    opacity: Motion<f32>,
}

impl ExitingGhost {
    fn tick(&mut self, dt_ms: f32) {
        self.scale.tick(dt_ms);
        self.opacity.tick(dt_ms);
    }

    fn is_done(&self) -> bool {
        (self.scale.is_settled() && self.opacity.is_settled()) || self.opacity.value() <= 0.004
    }
}

struct Queue<Msg> {
    next: u32,
    open: Vec<Overlay<Msg>>,
    /// `None` closes the topmost interactive overlay.
    close: Vec<Option<OverlayId>>,
    viewport: Size,
}

/// Shared overlay handle: widgets open/close overlays through it,
/// `Ui` applies the requests after handling an event.
pub struct Overlays<Msg>(Rc<RefCell<Queue<Msg>>>);

impl<Msg> Clone for Overlays<Msg> {
    fn clone(&self) -> Self {
        Overlays(self.0.clone())
    }
}

impl<Msg> Overlays<Msg> {
    /// Queues an overlay of `kind` with `widget` at `rect`.
    pub fn open(&self, rect: Rect, widget: impl Widget<Msg> + 'static, kind: OverlayKind) -> OverlayId {
        let mut q = self.0.borrow_mut();
        let id = OverlayId(q.next);
        q.next += 1;
        q.open.push(Overlay {
            id,
            widget: Box::new(widget),
            rect,
            kind,
            hover: false,
            pressed: false,
            anchor: None,
            resolved_anchor: None,
        });
        id
    }

    /// Queues a collision-aware anchored overlay of `size` tethered by `anchor` (`flip -> shift -> arrow`).
    pub fn open_anchored(&self, size: Size, anchor: Anchor, widget: impl Widget<Msg> + 'static, kind: OverlayKind) -> OverlayId {
        let mut q = self.0.borrow_mut();
        let id = OverlayId(q.next);
        q.next += 1;
        q.open.push(Overlay {
            id,
            widget: Box::new(widget),
            rect: Rect::new(0.0, 0.0, size.w.max(0.0), size.h.max(0.0)),
            kind,
            hover: false,
            pressed: false,
            anchor: Some((size, anchor)),
            resolved_anchor: None,
        });
        id
    }
    /// Queues closing overlay `id`.
    pub fn close(&self, id: OverlayId) {
        self.0.borrow_mut().close.push(Some(id));
    }
    /// Queues closing the topmost overlay.
    pub fn close_top(&self) {
        self.0.borrow_mut().close.push(None);
    }
    /// Window size at the last paint.
    pub fn viewport(&self) -> Size {
        self.0.borrow().viewport
    }
}

pub(crate) struct Node<Msg> {
    pub(crate) widget: Box<dyn Widget<Msg>>,
    pub(crate) disabled: bool,
}

/// Retained widget tree: layout, painting, input routing, focus and overlays.
pub struct Ui<Msg> {
    /// Layout of the widget nodes.
    pub tree: LayoutTree,
    /// Shared theme, fonts and sizes.
    pub env: Rc<Env>,
    sink: MsgSink<Msg>,
    pub(crate) nodes: HashMap<NodeId, Node<Msg>>,
    /// Key and property hash of nodes created via `reconcile`.
    pub(crate) keys: HashMap<NodeId, (hey_core::Key, u64)>,
    hover: Option<NodeId>,
    pressed: Option<NodeId>,
    focus: Option<NodeId>,
    trap: Option<NodeId>,
    last_click: Option<(NodeId, Instant, u32)>,
    overlays: Vec<Overlay<Msg>>,
    queue: Overlays<Msg>,
    file_drop: Option<Callback<Msg, std::path::PathBuf>>,
    file_hover: bool,
    /// Scrollbar thumb drag: container, axis is vertical, pointer offset inside the thumb.
    sb_drag: Option<(NodeId, bool, f32)>,
    /// Device pixels per logical pixel. Layout and widget events are logical; `paint` returns physical pixels.
    scale: f64,
    /// Bumped when a theme change alters sizes; leaves built under an older value are rebuilt by `reconcile`.
    pub(crate) theme_gen: u64,
    /// State each node was last painted with, to detect changes.
    shown: HashMap<NodeId, WidgetState>,
    /// Running state crossfades.
    fades: HashMap<NodeId, Fade>,
    /// Animate wheel scrolling with a spring (see [`Ui::set_smooth_scroll`]).
    smooth_scroll: bool,
    /// Running smooth scrolls per container: horizontal and vertical axis.
    scrolls: HashMap<NodeId, (Scroller, Scroller)>,
    /// Component-level responsive container queries (`View::container_query`).
    pub(crate) container_queries: HashMap<NodeId, ContainerQueryEntry<Msg>>,
    /// Dependency hash of each memoized subtree (`View::memo`); a match skips its rebuild.
    pub(crate) memos: HashMap<NodeId, u64>,
    /// Memoized subtrees skipped since the UI was created (see [`Ui::memo_skips`]).
    pub(crate) memo_skips: u64,
    /// Declarative scroll-driven and viewport intersection timelines (`ScrollTimeline`, `ViewTimeline`).
    timelines: HashMap<NodeId, TimelineBinding>,
    /// Magnetic pointer reticles (`View::magnetic`): spring pull and aura per node.
    magnets: HashMap<NodeId, MagnetState>,
    /// Nodes whose subtree morphs across layout and visual changes (see [`crate::View::morph`]).
    morph_nodes: HashMap<NodeId, MorphSpec>,
    /// Spring state of every morphing key (position, size, chamfer, Oklab colour, and group opacity).
    morphs: HashMap<Key, MorphState>,
    /// Non-interactive departing subtrees animating their exit spring (`View::morph_exit`).
    exiting_ghosts: Vec<ExitingGhost>,
    /// Decaying scroll speed impulses (logical px/s) from immediate wheel / scrollbar drags per scroll container.
    scroll_impulses: HashMap<NodeId, f32>,
    /// Display-list inspector; `None` (the default) costs nothing.
    inspector: Option<inspect::Inspector>,
    /// Dev status bar drawn over the frame (time-travel scrubber); `None` costs nothing.
    note: Option<String>,
    /// Timings and counts of the last `paint`.
    stats: FrameStats,
    /// Hovered focusable node and ms since the hover began (drives the theme's hover effect).
    hover_fx: Option<(NodeId, f32)>,
    /// Focused node and ms since it gained focus (drives the focus ring entrance).
    focus_fx: Option<(NodeId, f32)>,
    /// Alt went down with no overlay open and nothing else happened since: its release is a tap.
    alt_tap: bool,
    /// Strokes of a chord typed so far, when they are a strict prefix of some [`crate::KeyMap`] chord.
    chord: Option<PendingChord>,
    /// A shortcut took the last key or it opened or closed an overlay: its text is not typed.
    eat_text: bool,
    /// A shortcut handled the current event.
    shortcut_hit: bool,
}

/// Timings and counts of the last [`Ui::paint`], for diagnostics overlays and logs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameStats {
    /// Layout pass (`LayoutTree::compute`).
    pub layout: Duration,
    /// Whole `paint`: layout, widget painting, overlays and scaling.
    pub paint: Duration,
    /// Commands in the returned display list, by kind.
    pub cmds: hey_draw::CmdCounts,
    /// Live widgets.
    pub widgets: usize,
    /// Frames painted since the `Ui` was created.
    pub frames: u64,
}

/// Configuration for a morphing node (set by [`crate::View::morph`], [`crate::View::morph_opacity`], etc.).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct MorphSpec {
    pub(crate) target_opacity: f32,
    pub(crate) enter_opacity: Option<f32>,
    pub(crate) exit_scale: Option<f32>,
    pub(crate) delay_ms: f32,
}

impl Default for MorphSpec {
    fn default() -> Self {
        Self { target_opacity: 1.0, enter_opacity: None, exit_scale: None, delay_ms: 0.0 }
    }
}

/// Spring-animated properties of a keyed morphing subtree.
struct MorphState {
    origin: Motion<Point>,
    size: Motion<Size>,
    chamfer: Option<Motion<f32>>,
    color: Option<Motion<hey_core::Oklab>>,
    opacity: Motion<f32>,
    delay_left_ms: f32,
    exit_scale: Option<f32>,
    last_rect: Rect,
    last_cmds: Vec<DrawCmd>,
}

impl MorphState {
    fn tick(&mut self, dt_ms: f32) {
        let rem = if self.delay_left_ms > 0.0 {
            if dt_ms <= self.delay_left_ms {
                self.delay_left_ms -= dt_ms;
                return;
            }
            let r = dt_ms - self.delay_left_ms;
            self.delay_left_ms = 0.0;
            r
        } else {
            dt_ms
        };
        self.origin.tick(rem);
        self.size.tick(rem);
        if let Some(c) = &mut self.chamfer {
            c.tick(rem);
        }
        if let Some(col) = &mut self.color {
            col.tick(rem);
        }
        self.opacity.tick(rem);
    }

    fn is_settled(&self) -> bool {
        self.delay_left_ms <= 0.0
            && self.origin.is_settled()
            && self.size.is_settled()
            && self.chamfer.as_ref().is_none_or(Motion::is_settled)
            && self.color.as_ref().is_none_or(Motion::is_settled)
            && self.opacity.is_settled()
    }
}

/// Crossfade from the previous visual state of a node to its current one.
struct Fade {
    from: WidgetState,
    t: Transition<f32>,
}

const MULTI_CLICK: Duration = Duration::from_millis(500);

impl<Msg: 'static> Ui<Msg> {
    /// The message queue the widgets emit into (a shared handle). Widgets that need to send
    /// messages from methods without a sink (`wheel`, `preedit`) capture it when built.
    pub fn sink(&self) -> MsgSink<Msg> {
        self.sink.clone()
    }

    /// UI with `theme` and fonts; widget callbacks send messages to `sink`.
    pub fn new(theme: Theme, fonts: std::sync::Arc<Fonts>, chain: Vec<FontId>, sink: MsgSink<Msg>) -> Self {
        let font_px = theme.font_px();
        Ui {
            tree: LayoutTree::new(Style::column()),
            env: Rc::new(Env {
                theme,
                fonts,
                chain,
                font_px,
                icons: RefCell::default(),
                direction: Direction::Ltr,
                locale: "en-US".to_string(),
                clock: Cell::new(0.0),
                mods: Cell::new(Modifiers::default()),
                dir_override: Cell::new(None),
                scroll_speed: Cell::new(0.0),
                light_rig: Cell::new(LightRig::default()),
                eco_mode: Cell::new(false),
                timeline_progress: Cell::new(None),
                timeline_axes: RefCell::new(Vec::new()),
                dock_drag: RefCell::new(crate::dock::DockDragBoard::default()),
                sound: Rc::new(SoundBus::default()),
            }),
            sink,
            nodes: HashMap::new(),
            keys: HashMap::new(),
            hover: None,
            pressed: None,
            focus: None,
            trap: None,
            last_click: None,
            overlays: Vec::new(),
            file_drop: None,
            file_hover: false,
            sb_drag: None,
            scale: 1.0,
            theme_gen: 0,
            shown: HashMap::new(),
            fades: HashMap::new(),
            smooth_scroll: false,
            scrolls: HashMap::new(),
            container_queries: HashMap::new(),
            memos: HashMap::new(),
            memo_skips: 0,
            timelines: HashMap::new(),
            magnets: HashMap::new(),
            morph_nodes: HashMap::new(),
            morphs: HashMap::new(),
            exiting_ghosts: Vec::new(),
            scroll_impulses: HashMap::new(),
            inspector: None,
            note: None,
            stats: FrameStats::default(),
            hover_fx: None,
            focus_fx: None,
            alt_tap: false,
            chord: None,
            eat_text: false,
            shortcut_hit: false,
            queue: Overlays(Rc::new(RefCell::new(Queue { next: 0, open: Vec::new(), close: Vec::new(), viewport: Size::new(0.0, 0.0) }))),
        }
    }

    /// Replaces the theme at runtime (system dark/light switch, high contrast, reduced motion).
    /// Fonts, chain and cached icon sources are kept; the next frame is painted with the new theme.
    pub fn set_theme(&mut self, theme: Theme) {
        let font_px = theme.font_px();
        if font_px != self.env.font_px || theme.scale() != self.env.theme.scale() {
            self.theme_gen += 1;
        }
        self.rebuild_env(theme, font_px, self.env.direction, self.env.locale.clone());
        // Sizes depend on the theme (density, text scale): measure again.
        self.tree.invalidate();
    }

    fn rebuild_env(&mut self, theme: Theme, font_px: f32, direction: Direction, locale: String) {
        let icons = self.env.icons.take();
        self.env = Rc::new(Env {
            theme,
            fonts: self.env.fonts.clone(),
            chain: self.env.chain.clone(),
            font_px,
            icons: RefCell::new(icons),
            direction,
            locale,
            clock: Cell::new(self.env.clock.get()),
            mods: Cell::new(self.env.mods.get()),
            dir_override: Cell::new(None),
            scroll_speed: Cell::new(0.0),
            light_rig: Cell::new(self.env.light_rig.get()),
            eco_mode: Cell::new(self.env.eco_mode.get()),
            timeline_progress: Cell::new(None),
            timeline_axes: RefCell::new(Vec::new()),
            dock_drag: RefCell::new(self.env.dock_drag.take()),
            sound: Rc::clone(&self.env.sound),
        });
    }

    /// Configures the shared pointer-proximity spatial light field (`radius` in logical pixels,
    /// `intensity >= 0.0`) sampled by optical material widgets via [`Env::light_rig`].
    pub fn set_light_rig(&mut self, radius: f32, intensity: f32) {
        let mut rig = self.env.light_rig.get();
        rig.radius = if radius.is_finite() { radius.max(0.0) } else { 0.0 };
        rig.intensity = if intensity.is_finite() { intensity.max(0.0) } else { 0.0 };
        self.env.light_rig.set(rig);
    }

    /// Enables or disables low-power / battery-saver mode, suppressing ambient cursor lighting
    /// and reducing optical blur/dispersion cost.
    pub fn set_eco_mode(&mut self, eco: bool) {
        self.env.eco_mode.set(eco);
    }

    /// Current low-power / battery-saver mode flag (see [`Ui::set_eco_mode`]).
    pub fn eco_mode(&self) -> bool {
        self.env.eco_mode()
    }

    fn has_light_rig_listeners(&self) -> bool {
        self.nodes.values().any(|n| n.widget.uses_light_rig()) || self.overlays.iter().any(|o| o.widget.uses_light_rig())
    }

    /// Sets the locale (BCP 47, such as `"de-DE"`) that widgets format numbers and dates with
    /// ([`NumberInput`](crate::NumberInput), [`DatePicker`](crate::DatePicker)). Views built by
    /// [`Ui::reconcile`] are rebuilt so they pick it up.
    pub fn set_locale(&mut self, locale: &str) {
        if locale != self.env.locale {
            self.theme_gen += 1;
            self.rebuild_env(self.env.theme.clone(), self.env.font_px, self.env.direction, locale.to_string());
            self.tree.invalidate();
        }
    }

    /// Current locale (see [`Ui::set_locale`]).
    pub fn locale(&self) -> &str {
        &self.env.locale
    }

    /// Sets the UI direction. In [`Direction::Rtl`] every container is mirrored (rows run right to
    /// left, `Align::Start` and the left padding/margin mean the right side), wrapped text aligns to
    /// the right and the built-in controls mirror their parts. A subtree can keep its own direction
    /// with [`Style::direction`]. Map the locale with `hey_i18n::Localizer::direction()`.
    pub fn set_direction(&mut self, direction: Direction) {
        if direction != self.env.direction {
            self.rebuild_env(self.env.theme.clone(), self.env.font_px, direction, self.env.locale.clone());
            self.tree.set_direction(direction);
        }
    }

    /// Current UI direction (see [`Ui::set_direction`]).
    pub fn direction(&self) -> Direction {
        self.env.direction
    }

    /// Handle for opening overlays from widgets.
    pub fn overlays(&self) -> Overlays<Msg> {
        self.queue.clone()
    }

    /// Opens an overlay of `kind` with `widget` at `rect`.
    pub fn open_overlay(&mut self, rect: Rect, widget: impl Widget<Msg> + 'static, kind: OverlayKind) -> OverlayId {
        let id = self.queue.open(rect, widget, kind);
        self.apply_queue();
        id
    }

    /// Opens a collision-aware anchored overlay of `size` tethered to `anchor` (`flip -> shift -> arrow-tether`).
    pub fn open_anchored_overlay(
        &mut self,
        size: Size,
        anchor: Anchor,
        widget: impl Widget<Msg> + 'static,
        kind: OverlayKind,
    ) -> OverlayId {
        let id = self.queue.open_anchored(size, anchor, widget, kind);
        self.apply_queue();
        let vp = self.queue.viewport();
        if vp.w > 0.0 && vp.h > 0.0 {
            self.resolve_overlay_anchors(vp);
        }
        id
    }

    /// Current logical rectangle of open overlay `id`.
    pub fn overlay_rect(&self, id: OverlayId) -> Option<Rect> {
        self.overlays.iter().find(|o| o.id == id).map(|o| o.rect)
    }

    /// Last collision-solved [`ResolvedAnchor`] state of anchored overlay `id`.
    pub fn overlay_anchor_state(&self, id: OverlayId) -> Option<ResolvedAnchor> {
        self.overlays.iter().find(|o| o.id == id).and_then(|o| o.resolved_anchor)
    }

    /// Number of non-interactive departing subtrees currently finishing their [`crate::View::morph_exit`] spring.
    pub fn exiting_ghost_count(&self) -> usize {
        self.exiting_ghosts.len()
    }

    /// Closes overlay `id`.
    pub fn close_overlay(&mut self, id: OverlayId) {
        self.queue.close(id);
        self.apply_queue();
    }

    /// Number of open overlays.
    pub fn overlay_count(&self) -> usize {
        self.overlays.len()
    }

    fn top_interactive(&self) -> Option<usize> {
        self.overlays.iter().rposition(|o| o.kind != OverlayKind::Tooltip)
    }

    /// Applies open/close requests; `true` if the set of overlays changed.
    fn apply_queue(&mut self) -> bool {
        let (closes, opens) = {
            let mut q = self.queue.0.borrow_mut();
            (std::mem::take(&mut q.close), std::mem::take(&mut q.open))
        };
        let changed = !closes.is_empty() || !opens.is_empty();
        for c in closes {
            let pos = match c {
                Some(id) => self.overlays.iter().position(|o| o.id == id),
                None => self.top_interactive(),
            };
            if let Some(i) = pos {
                self.overlays.remove(i);
            }
        }
        self.overlays.extend(opens);
        changed
    }

    /// Input for the topmost interactive overlay; `None` means the event goes to the tree.
    fn event_overlay(&mut self, ev: &UiEvent) -> Option<bool> {
        let idx = self.top_interactive()?;
        let env = self.env.clone();
        let sink = self.sink.clone();
        let o = &mut self.overlays[idx];
        let rect = o.rect;
        Some(match ev {
            UiEvent::PointerMove { pos } => {
                let inside = rect.contains(*pos);
                let mut ch = o.hover != inside;
                o.hover = inside;
                if inside {
                    ch |= o.widget.pointer_move(&env, rect, *pos);
                }
                if o.pressed {
                    o.widget.drag(&env, rect, *pos, &sink);
                    ch = true;
                }
                ch
            }
            UiEvent::PointerLeave => {
                o.hover = false;
                o.pressed = false;
                return None;
            }
            UiEvent::Wheel { pos, dx, dy } => rect.contains(*pos) && o.widget.wheel(&env, rect, *dx, *dy),
            UiEvent::PointerDown { pos, button: MouseButton::Left } => {
                if rect.contains(*pos) {
                    o.pressed = true;
                    o.widget.press(&env, rect, *pos, 1, &sink);
                } else {
                    self.overlays.remove(idx);
                }
                true
            }
            UiEvent::PointerUp { pos, button: MouseButton::Left } => {
                if std::mem::take(&mut o.pressed) && rect.contains(*pos) {
                    o.widget.click(&env, rect, *pos, &sink);
                }
                true
            }
            // Another button outside a popup closes it and still reaches the UI below (a right
            // click elsewhere opens that place's context menu); inside an overlay it does nothing.
            UiEvent::PointerDown { pos, .. } if o.kind == OverlayKind::Popup && !rect.contains(*pos) => {
                self.overlays.remove(idx);
                return None;
            }
            UiEvent::PointerDown { .. } | UiEvent::PointerUp { .. } => true,
            UiEvent::KeyDown { code, mods } => {
                if code == "Escape" {
                    self.overlays.remove(idx);
                } else if !o.widget.key(code, *mods, &sink) && (code == "Enter" || code == " ") {
                    o.widget.activate(&sink);
                }
                true
            }
            UiEvent::Text(t) => o.widget.text(t, &sink),
            _ => return None,
        })
    }

    /// The root node.
    pub fn root(&self) -> NodeId {
        self.tree.root()
    }

    /// Container without a widget (Row/Column/Stack).
    pub fn add_container(&mut self, parent: NodeId, style: Style) -> NodeId {
        self.tree.add(parent, style).expect("parent exists")
    }

    /// Leaf widget; `measure` returns the inner size for the available width.
    pub fn add_widget(
        &mut self,
        parent: NodeId,
        style: Style,
        widget: impl Widget<Msg> + 'static,
        measure: impl Fn(Option<f32>) -> Size + 'static,
    ) -> NodeId {
        let id = self.tree.add(parent, style).expect("parent exists");
        self.tree.set_measure(id, measure);
        self.nodes.insert(id, Node { widget: Box::new(widget), disabled: false });
        id
    }

    /// Container with a widget (no own measurement): size comes from the style and children.
    pub fn add_container_widget(&mut self, parent: NodeId, style: Style, widget: impl Widget<Msg> + 'static) -> NodeId {
        self.add_container_boxed(parent, style, Box::new(widget))
    }

    pub(crate) fn add_container_boxed(&mut self, parent: NodeId, style: Style, widget: Box<dyn Widget<Msg>>) -> NodeId {
        let id = self.tree.add(parent, style).expect("parent exists");
        self.nodes.insert(id, Node { widget, disabled: false });
        id
    }

    /// Enables or disables node `id` (a disabled node ignores input and paints dimmed).
    pub fn set_disabled(&mut self, id: NodeId, disabled: bool) {
        if let Some(n) = self.nodes.get_mut(&id) {
            n.disabled = disabled;
        }
        if disabled && self.focus == Some(id) {
            self.focus = None;
        }
    }

    fn a11y_id(id: NodeId) -> u64 {
        ((u64::from(id.generation) << 32) | u64::from(id.index)) + 1
    }

    fn a11y_node_id(v: u64) -> Option<NodeId> {
        let v = v.checked_sub(1)?;
        (v >> 63 == 0).then_some(NodeId { index: v as u32, generation: (v >> 32) as u32 })
    }

    /// Converts an [`A11yNode::id`] back to its tree [`NodeId`] (`None` for overlay nodes).
    pub fn a11y_to_node(id: u64) -> Option<NodeId> {
        Self::a11y_node_id(id)
    }

    /// Reconciliation [`Key`](hey_core::Key) of `id`, if it was created via [`reconcile`](Self::reconcile).
    pub fn key_of(&self, id: NodeId) -> Option<&hey_core::Key> {
        self.keys.get(&id).map(|(k, _)| k)
    }

    /// Finds a live [`NodeId`] by its reconciliation [`Key`](hey_core::Key).
    pub fn node_by_key(&self, key: &hey_core::Key) -> Option<NodeId> {
        self.keys.iter().find_map(|(&id, (k, _))| (k == key).then_some(id))
    }

    /// Snapshot of the accessibility tree (positions as of the last layout).
    /// Layout nodes without a widget description become `Role::Generic` containers; overlays hang off the root.
    pub fn a11y_tree(&self) -> A11yTree {
        let root = self.tree.root();
        let mut nodes = Vec::new();
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            let n = self.nodes.get(&id);
            let a11y = n.and_then(|n| n.widget.a11y()).unwrap_or_else(|| A11y::new(crate::a11y::Role::Generic, ""));
            let kids = self.tree.children(id);
            nodes.push(A11yNode {
                id: Self::a11y_id(id),
                rect: self.tree.rect(id),
                a11y,
                disabled: n.is_some_and(|n| n.disabled),
                focusable: n.is_some_and(|n| n.widget.focusable()),
                children: kids.iter().map(|&k| Self::a11y_id(k)).collect(),
            });
            stack.extend(kids.iter().rev().copied());
        }
        let overlay_ids: Vec<u64> = (0..self.overlays.len() as u64).map(|i| (1 << 63) | i).collect();
        for (i, o) in self.overlays.iter().enumerate() {
            if let Some(a11y) = o.widget.a11y() {
                nodes.push(A11yNode { id: overlay_ids[i], rect: o.rect, a11y, disabled: false, focusable: false, children: Vec::new() });
            }
        }
        let live: Vec<u64> = nodes.iter().map(|n| n.id).collect();
        if let Some(r) = nodes.first_mut() {
            r.children.extend(overlay_ids.into_iter().filter(|id| live.contains(id)));
        }
        A11yTree { root: Self::a11y_id(root), nodes, focus: self.focus.map(Self::a11y_id) }
    }

    /// Applies a request from assistive technology; `true` if the UI changed or reacted.
    pub fn a11y_action(&mut self, action: A11yAction) -> bool {
        match action {
            A11yAction::Focus(v) => Self::a11y_node_id(v).is_some_and(|id| self.focus(id)),
            A11yAction::Activate(v) => match Self::a11y_node_id(v) {
                Some(id) if self.nodes.get(&id).is_some_and(|n| !n.disabled) => {
                    self.activate(id);
                    true
                }
                _ => false,
            },
        }
    }

    /// Caret rectangle of the focused widget in physical pixels (for the IME candidate window).
    pub fn ime_area(&self) -> Option<Rect> {
        let s = self.scale as f32;
        let r = self.focus.and_then(|f| self.nodes.get(&f)).and_then(|n| n.widget.ime_area())?;
        Some(Rect::new(r.x * s, r.y * s, r.w * s, r.h * s))
    }

    /// The focused node, if any.
    pub fn focused(&self) -> Option<NodeId> {
        self.focus
    }
    /// Programmatically focuses a focusable, enabled widget (within the trap, if one is set).
    pub fn focus(&mut self, id: NodeId) -> bool {
        let prev = self.focus;
        let ok = self.focus_quiet(id);
        self.notify_focus(prev);
        ok
    }

    /// Whether `id` holds the pointer capture (pressed and not yet released).
    pub(crate) fn is_pressed(&self, id: NodeId) -> bool {
        self.pressed == Some(id)
    }

    /// Hands the pointer capture to `id` (a widget rebuilt mid-drag keeps receiving the drag).
    pub(crate) fn press_quiet(&mut self, id: NodeId) {
        self.pressed = Some(id);
        self.hover = Some(id);
    }

    /// Focuses `id` without telling the widgets (a rebuilt widget takes over its predecessor's focus).
    pub(crate) fn focus_quiet(&mut self, id: NodeId) -> bool {
        if self.focus_order().contains(&id) {
            self.focus = Some(id);
            true
        } else {
            false
        }
    }

    /// Removes keyboard focus.
    pub fn blur(&mut self) {
        let prev = self.focus.take();
        self.notify_focus(prev);
    }

    /// Calls [`Widget::focus_changed`] on the widgets that lost and gained focus since `prev`.
    fn notify_focus(&mut self, prev: Option<NodeId>) {
        if prev == self.focus {
            return;
        }
        for (id, focused) in [(prev, false), (self.focus, true)] {
            if let Some(n) = id.and_then(|id| self.nodes.get_mut(&id)) {
                n.widget.focus_changed(focused, &self.sink);
            }
        }
    }

    /// Focus trap: Tab/Shift+Tab and clicks focus only widgets of the `scope` subtree.
    /// Focus outside the scope moves to its first element. `None` removes the trap.
    pub fn trap_focus(&mut self, scope: Option<NodeId>) {
        self.trap = scope;
        let order = self.focus_order();
        if self.focus.is_some_and(|f| !order.contains(&f)) {
            self.focus = order.first().copied();
        }
    }

    /// The node under the pointer, if any.
    pub fn hovered(&self) -> Option<NodeId> {
        self.hover
    }

    /// Visual state of node `id`: hover, press, focus, disabled.
    pub fn state_of(&self, id: NodeId) -> WidgetState {
        let mut s = WidgetState::NORMAL;
        s.set(WidgetState::HOVERED, self.hover == Some(id));
        s.set(WidgetState::PRESSED, self.pressed == Some(id) && self.hover == Some(id));
        s.set(WidgetState::FOCUSED, self.focus == Some(id));
        s.set(WidgetState::DISABLED, self.nodes.get(&id).is_some_and(|n| n.disabled));
        s
    }

    fn enabled(&self, id: NodeId) -> bool {
        self.nodes.get(&id).is_some_and(|n| !n.disabled)
    }

    /// Focusable widgets in tree traversal order.
    fn focus_order(&self) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut stack = vec![self.trap.unwrap_or_else(|| self.tree.root())];
        while let Some(id) = stack.pop() {
            if self.nodes.get(&id).is_some_and(|n| !n.disabled && n.widget.focusable()) {
                out.push(id);
            }
            stack.extend(self.tree.children(id).iter().rev().copied());
        }
        out
    }

    /// Tab stops: [`Ui::focus_order`] with every roving group reduced to its current member (or its first).
    fn tab_order(&self) -> Vec<NodeId> {
        let order = self.focus_order();
        let roving: Vec<Option<Roving>> = order.iter().map(|id| self.nodes[id].widget.roving()).collect();
        // The one Tab stop of each group: its current member, else its first.
        let mut stop = std::collections::HashMap::new();
        for (id, r) in order.iter().zip(&roving) {
            if let Some(r) = r {
                let e = stop.entry(r.group).or_insert((*id, r.current));
                if r.current && !e.1 {
                    *e = (*id, true);
                }
            }
        }
        order
            .iter()
            .zip(&roving)
            .filter(|(id, r)| r.is_none_or(|r| stop[&r.group].0 == **id) || self.focus == Some(**id))
            .map(|(id, _)| *id)
            .collect()
    }

    /// A11y ids ([`A11yNode::id`](crate::A11yNode::id)) of the widgets the keyboard can reach: the Tab
    /// stops, and the other members of a roving group that has a Tab stop (reached with the arrow keys).
    /// Inside a focus trap only the trapped subtree counts, see [`Ui::focus_trapped`].
    pub fn keyboard_reachable(&self) -> std::collections::HashSet<u64> {
        let stops = self.tab_order();
        let groups: std::collections::HashSet<usize> =
            stops.iter().filter_map(|id| self.nodes[id].widget.roving()).map(|r| r.group).collect();
        self.focus_order()
            .into_iter()
            .filter(|id| stops.contains(id) || self.nodes[id].widget.roving().is_some_and(|r| groups.contains(&r.group)))
            .map(Self::a11y_id)
            .collect()
    }

    /// Whether a focus trap (a modal) limits Tab to a subtree.
    pub fn focus_trapped(&self) -> bool {
        self.trap.is_some()
    }

    /// An arrow key inside a roving group: focuses and activates the neighbour. `false` if the focused
    /// widget is not in a group.
    fn roving_step(&mut self, forward: bool) -> bool {
        let Some(f) = self.focus else { return false };
        let Some(group) = self.nodes.get(&f).and_then(|n| n.widget.roving()).map(|r| r.group) else { return false };
        let members: Vec<NodeId> =
            self.focus_order().into_iter().filter(|id| self.nodes[id].widget.roving().is_some_and(|r| r.group == group)).collect();
        let Some(i) = members.iter().position(|&m| m == f) else { return false };
        let n = members.len();
        let next = members[if forward { (i + 1) % n } else { (i + n - 1) % n }];
        let prev = self.focus;
        self.focus = Some(next);
        self.notify_focus(prev);
        self.activate(next);
        true
    }

    fn move_focus(&mut self, back: bool) {
        let order = self.tab_order();
        if order.is_empty() {
            self.focus = None;
            return;
        }
        let cur = self.focus.and_then(|f| order.iter().position(|&x| x == f));
        let n = order.len();
        let next = match (cur, back) {
            (None, false) => 0,
            (None, true) => n - 1,
            (Some(i), false) => (i + 1) % n,
            (Some(i), true) => (i + n - 1) % n,
        };
        self.focus = Some(order[next]);
    }

    fn activate(&mut self, id: NodeId) {
        if let Some(n) = self.nodes.get_mut(&id) {
            if !n.disabled {
                n.widget.activate(&self.sink);
            }
        }
    }

    /// Effective instantaneous scroll speed (logical px/s) affecting `id` from any scrolling ancestor.
    fn scroll_speed_of(&self, id: NodeId) -> f32 {
        let mut best = 0.0f32;
        let mut cur = Some(id);
        while let Some(c) = cur {
            if let Some((sx, sy)) = self.scrolls.get(&c) {
                best = best.max(sx.velocity().hypot(sy.velocity()));
            }
            if let Some(&imp) = self.scroll_impulses.get(&c) {
                best = best.max(imp);
            }
            cur = self.tree.parent(c);
        }
        best
    }

    fn push_node_env(&self, id: NodeId) -> (Option<Direction>, f32) {
        let prev = (self.env.dir_override.get(), self.env.scroll_speed.get());
        self.env.dir_override.set(Some(self.tree.direction_of(id)));
        self.env.scroll_speed.set(self.scroll_speed_of(id));
        prev
    }

    fn pop_node_env(&self, prev: (Option<Direction>, f32)) {
        self.env.dir_override.set(prev.0);
        self.env.scroll_speed.set(prev.1);
    }

    fn click(&mut self, id: NodeId, pos: Point) {
        let rect = self.tree.rect(id);
        let prev = self.push_node_env(id);
        let env = self.env.clone();
        if let Some(n) = self.nodes.get_mut(&id) {
            if !n.disabled {
                n.widget.click(&env, rect, pos, &self.sink);
            }
        }
        self.pop_node_env(prev);
    }

    /// Calls a widget method with context; `true` if the widget exists and is enabled.
    fn with_widget(&mut self, id: NodeId, f: impl FnOnce(&mut dyn Widget<Msg>, &Env, Rect, &MsgSink<Msg>)) -> bool {
        let rect = self.tree.rect(id);
        let prev = self.push_node_env(id);
        let env = self.env.clone();
        let res = match self.nodes.get_mut(&id) {
            Some(n) if !n.disabled => {
                f(n.widget.as_mut(), &env, rect, &self.sink);
                true
            }
            _ => false,
        };
        self.pop_node_env(prev);
        res
    }

    fn key_to(&mut self, id: NodeId, code: &str, mods: Modifiers) -> bool {
        match self.nodes.get_mut(&id) {
            Some(n) if !n.disabled => n.widget.key(code, mods, &self.sink),
            _ => false,
        }
    }

    /// Removes a node with its subtree and cleans up references to it (hover/focus/keys).
    pub(crate) fn remove_subtree(&mut self, id: NodeId) {
        let mut stack = vec![id];
        let mut all = Vec::new();
        while let Some(n) = stack.pop() {
            all.push(n);
            stack.extend_from_slice(self.tree.children(n));
        }
        for n in &all {
            self.nodes.remove(n);
            self.keys.remove(n);
            self.morph_nodes.remove(n);
            self.container_queries.remove(n);
            self.memos.remove(n);
            self.timelines.remove(n);
            self.magnets.remove(n);
            if self.hover == Some(*n) {
                self.hover = None;
            }
            if self.pressed == Some(*n) {
                self.pressed = None;
            }
            if self.focus == Some(*n) {
                self.focus = None;
            }
            if self.trap == Some(*n) {
                self.trap = None;
            }
            if self.last_click.is_some_and(|c| c.0 == *n) {
                self.last_click = None;
            }
        }
        self.tree.remove(id);
    }

    pub(crate) fn replace_widget(&mut self, id: NodeId, widget: impl Widget<Msg> + 'static) {
        self.replace_boxed(id, Box::new(widget));
    }

    /// Swaps the widget of `id`, carrying its [`Widget::save_state`] over to the new one.
    pub(crate) fn replace_boxed(&mut self, id: NodeId, mut widget: Box<dyn Widget<Msg>>) {
        if let Some(n) = self.nodes.get_mut(&id) {
            if let Some(st) = n.widget.save_state() {
                widget.load_state(st);
            }
            n.widget = widget;
        }
    }

    /// Advances state animations by `dt_ms`. Returns true while any is still running (keep redrawing).
    pub fn tick(&mut self, dt_ms: f32) -> bool {
        self.fades.retain(|_, f| {
            f.t.tick(dt_ms);
            f.t.is_running()
        });
        let tree = &mut self.tree;
        self.scrolls.retain(|&id, (x, y)| {
            let running = x.tick(dt_ms) | y.tick(dt_ms);
            tree.set_scroll(id, Point::new(x.pos(), y.pos()));
            running
        });
        for m in self.morphs.values_mut() {
            m.tick(dt_ms);
        }
        for m in self.magnets.values_mut() {
            m.tick(dt_ms);
        }
        if self.env.theme.fast_ms <= 0.0 {
            self.exiting_ghosts.clear();
            self.scroll_impulses.clear();
        } else {
            for g in &mut self.exiting_ghosts {
                g.tick(dt_ms);
            }
            self.exiting_ghosts.retain(|g| !g.is_done());
            let decay = (-dt_ms.max(0.0) / 110.0).exp();
            self.scroll_impulses.retain(|_, v| {
                *v *= decay;
                *v >= 1.0
            });
        }
        for (_, e) in self.hover_fx.iter_mut().chain(self.focus_fx.iter_mut()) {
            *e += dt_ms;
        }
        self.env.clock.set(self.env.clock.get() + dt_ms as f64);
        self.show_chord_hints();
        self.animating()
    }

    /// True while anything moves: a transition (see [`Ui::transitioning`]) or a looping
    /// animation such as an indeterminate progress bar. Keep requesting frames while true.
    pub fn animating(&self) -> bool {
        // A chord prefix keeps the clock running until its hint overlay is up.
        self.transitioning() || self.looping() || self.chord.as_ref().is_some_and(|c| c.hint.is_none())
    }

    /// True while a looping animation runs: a [`Widget::ticking`] widget is present and the
    /// theme's wait cycle is not zero (reduced motion draws a still pattern instead).
    pub fn looping(&self) -> bool {
        self.env.theme.highlight.wait_period_ms > 0.0 && self.nodes.values().any(|n| n.widget.ticking())
    }

    /// True while a finite animation runs: a hover/press/focus crossfade, a hover or focus effect,
    /// a smooth scroll, a layout morph, a moving selection highlight (List, Tabs) or a toast
    /// entering. Unlike
    /// [`Ui::animating`] it ignores looping animations,
    /// so tests can wait for it to become false before taking a screenshot.
    pub fn transitioning(&self) -> bool {
        let hl = &self.env.theme.highlight;
        let hover = self.hover_fx.is_some_and(|(_, e)| hl.hover != HoverStyle::Fill && e < hl.hover_ms);
        let focus = self.focus_fx.is_some_and(|(_, e)| e < focus_span(hl));
        hover
            || focus
            || !self.fades.is_empty()
            || !self.scrolls.is_empty()
            || !self.scroll_impulses.is_empty()
            || !self.exiting_ghosts.is_empty()
            || self.morphs.values().any(|m| !m.is_settled())
            || self.magnets.values().any(|m| !m.settled())
            || self.nodes.iter().any(|(&id, n)| {
                let prev = self.push_node_env(id);
                let tr = n.widget.transitioning(&self.env);
                self.pop_node_env(prev);
                tr
            })
            || self.overlays.iter().any(|o| o.widget.transitioning(&self.env))
    }

    /// Restarts the hover and focus effect clocks when the hovered or focused node changes.
    fn sync_fx(&mut self) {
        let hover = self.hover.filter(|h| self.nodes.get(h).is_some_and(|n| !n.disabled && n.widget.focusable()));
        if self.hover_fx.map(|(n, _)| n) != hover {
            self.hover_fx = hover.map(|h| (h, 0.0));
        }
        if self.focus_fx.map(|(n, _)| n) != self.focus {
            self.focus_fx = self.focus.map(|f| (f, 0.0));
        }
    }

    /// Turns layout morphing on or off for one node (what [`crate::View::morph`] sets during reconciliation).
    /// The node must carry a key (be built from a [`crate::View`]); see `View::morph` for details.
    pub fn set_morph(&mut self, id: NodeId, on: bool) {
        self.set_morph_spec(id, on.then(MorphSpec::default));
    }

    /// Sets the target morph group opacity (`0.0..=1.0`) for a keyed node, enabling layout morphing.
    pub fn set_morph_opacity(&mut self, id: NodeId, opacity: f32) {
        let clamped = if opacity.is_finite() { opacity.clamp(0.0, 1.0) } else { 1.0 };
        let entry = self.morph_nodes.entry(id).or_default();
        entry.target_opacity = clamped;
    }

    pub(crate) fn set_morph_spec(&mut self, id: NodeId, spec: Option<MorphSpec>) {
        match spec {
            Some(s) => {
                self.morph_nodes.insert(id, s);
            }
            None => {
                self.morph_nodes.remove(&id);
            }
        }
    }

    pub(crate) fn set_timeline_binding(&mut self, id: NodeId, binding: Option<TimelineBinding>) {
        match binding {
            Some(b) => {
                self.timelines.insert(id, b);
            }
            None => {
                self.timelines.remove(&id);
            }
        }
    }

    /// Turns the magnetic pointer reticle on (`Some`) or off for a node (what
    /// [`crate::View::magnetic`] sets during reconciliation). Spring state survives spec changes.
    pub fn set_magnetic(&mut self, id: NodeId, reticle: Option<MagneticReticle>) {
        match reticle {
            Some(spec) => match self.magnets.get_mut(&id) {
                Some(m) => m.set_spec(spec),
                None => {
                    self.magnets.insert(id, MagnetState::new(spec));
                }
            },
            None => {
                self.magnets.remove(&id);
            }
        }
    }

    /// Current painted pull of a magnetic node in logical px (`None` if the node has no reticle).
    /// Layout and hit-testing never include it.
    pub fn magnetic_offset(&self, id: NodeId) -> Option<Point> {
        self.magnets.get(&id).map(MagnetState::offset)
    }

    /// Retargets every magnetic node from the last pointer position; `true` when a target moved.
    fn aim_magnets(&mut self) -> bool {
        if self.magnets.is_empty() {
            return false;
        }
        let pointer = self.env.light_rig.get().pointer;
        let reduced = self.env.theme.fast_ms <= 0.0 || self.env.theme.is_reduced_motion();
        let tree = &self.tree;
        let nodes = &self.nodes;
        let mut changed = false;
        for (id, m) in self.magnets.iter_mut() {
            let enabled = nodes.get(id).is_none_or(|n| !n.disabled);
            changed |= m.aim(tree.rect(*id), pointer.filter(|_| enabled), reduced);
        }
        changed
    }

    /// Enables or disables procedural UI sound cues (off by default). Even when enabled, cues are
    /// dropped under OS mute ([`Ui::set_os_muted`]) and reduced motion.
    pub fn set_sound(&mut self, on: bool) {
        self.env.sound.enabled.set(on);
        if !on {
            self.env.sound.cues.borrow_mut().clear();
        }
    }

    /// Tells the UI whether the OS output is muted; muted UIs post no cues.
    pub fn set_os_muted(&mut self, muted: bool) {
        self.env.sound.os_muted.set(muted);
        if muted {
            self.env.sound.cues.borrow_mut().clear();
        }
    }

    /// See [`Env::sound_enabled`].
    pub fn sound_enabled(&self) -> bool {
        self.env.sound_enabled()
    }

    /// Posts a sound cue from app code (see [`Env::cue`]).
    pub fn cue(&self, cue: SoundCue) {
        self.env.cue(cue);
    }

    /// Number of memoized subtrees ([`crate::View::memo`]) whose rebuild was skipped because their
    /// dependencies matched, since the UI was created.
    pub fn memo_skips(&self) -> u64 {
        self.memo_skips
    }

    /// Takes the sound cues posted since the last call, oldest first (render them with
    /// `SoundSynth` from the `sound` feature or any audio backend).
    pub fn drain_sound_cues(&mut self) -> Vec<SoundCue> {
        std::mem::take(&mut *self.env.sound.cues.borrow_mut())
    }

    /// Snapshot of the node an input event targets, taken before dispatch for automatic cues.
    fn sound_probe(&self, ev: &UiEvent) -> Option<SoundProbe> {
        if !self.env.sound_enabled() {
            return None;
        }
        let id = match ev {
            UiEvent::KeyDown { .. } => self.focus?,
            UiEvent::PointerDown { .. } => self.hover?,
            UiEvent::PointerMove { .. } | UiEvent::PointerUp { .. } => self.pressed?,
            _ => return None,
        };
        let a11y = self.nodes.get(&id)?.widget.a11y()?;
        Some(SoundProbe { id, a11y, msgs: self.sink.len() })
    }

    /// Posts automatic cues by comparing the target's accessibility state after dispatch: a
    /// changed range is a detent (louder and higher with the step rate), a changed or activated
    /// toggle is a switch click, an activated button is a glass tick.
    fn sound_after(&mut self, ev: &UiEvent, probe: SoundProbe) {
        let Some(after) = self.nodes.get(&probe.id).and_then(|n| n.widget.a11y()) else {
            return;
        };
        let sent = self.sink.len() > probe.msgs;
        let activation = match ev {
            UiEvent::PointerUp { .. } => true,
            UiEvent::KeyDown { code, .. } => code == "Enter" || code == " " || code == "Space",
            _ => false,
        };
        if let (Some((lo, hi, a)), Some((_, _, b))) = (probe.a11y.range, after.range) {
            if a != b {
                let now = self.env.clock_ms();
                let rate_hz = match self.env.sound.last_detent_ms.replace(Some(now)) {
                    Some(prev) if now > prev => (1000.0 / (now - prev)).min(120.0) as f32,
                    Some(_) => 60.0,
                    None => 4.0,
                };
                let span = (hi - lo).abs().max(f64::EPSILON);
                let jump = ((b - a).abs() / span) as f32;
                let cue = SoundCue::detent().with_velocity(0.3 + 0.7 * (jump * 10.0).min(1.0)).with_pitch((rate_hz / 6.0).min(7.0));
                self.env.cue(cue);
                return;
            }
        }
        match (probe.a11y.toggled, after.toggled) {
            (Some(a), Some(b)) if a != b => return self.env.cue(SoundCue::toggle(b)),
            (Some(a), _) if sent && activation => return self.env.cue(SoundCue::toggle(!a)),
            _ => {}
        }
        if sent && activation && matches!(after.role, crate::Role::Button) {
            self.env.cue(SoundCue::tick());
        }
    }

    fn resolve_container_queries(&mut self, viewport: Size) {
        if self.container_queries.is_empty() {
            return;
        }
        for _ in 0..4 {
            let mut order = Vec::new();
            let mut stack = vec![self.tree.root()];
            while let Some(id) = stack.pop() {
                if let Some(entry) = self.container_queries.get(&id) {
                    let actual = self.tree.enclosing_container_size(id);
                    if entry.last_size != Some(actual) {
                        order.push((id, actual, entry.build.clone(), entry.stagger));
                    }
                }
                stack.extend(self.tree.children(id).iter().rev().copied());
            }
            if order.is_empty() {
                break;
            }
            for (id, actual, build, stagger) in order {
                if let Some(entry) = self.container_queries.get_mut(&id) {
                    entry.last_size = Some(actual);
                } else {
                    continue;
                }
                let raw = build(actual);
                let children = match stagger {
                    Some(s) => s.apply(raw),
                    None => raw,
                };
                self.reconcile(id, children);
            }
            self.tree.compute(viewport);
        }
    }

    fn eval_timeline(&self, id: NodeId, viewport: Size) -> Option<(f32, TimelineEffects)> {
        let binding = self.timelines.get(&id)?;
        match binding {
            TimelineBinding::Scroll(st) => {
                let src = match &st.source_key {
                    Some(k) => self.node_by_key(k),
                    None => {
                        let mut cur = self.tree.parent(id);
                        let mut found = None;
                        while let Some(a) = cur {
                            let is_scroll = self.tree.style(a).is_some_and(|s| match st.axis {
                                Axis::Column => s.scroll_y,
                                Axis::Row => s.scroll_x,
                            });
                            if is_scroll {
                                found = Some(a);
                                break;
                            }
                            cur = self.tree.parent(a);
                        }
                        found
                    }
                };
                let raw = match src {
                    Some(sid) => {
                        let sc = self.tree.scroll(sid);
                        let mx = self.tree.max_scroll(sid);
                        match st.axis {
                            Axis::Column => {
                                if mx.y > 0.0 {
                                    sc.y / mx.y
                                } else {
                                    0.0
                                }
                            }
                            Axis::Row => {
                                if mx.x > 0.0 {
                                    sc.x / mx.x
                                } else {
                                    0.0
                                }
                            }
                        }
                    }
                    None => 0.0,
                };
                Some((st.effects.map_progress(raw), st.effects.clone()))
            }
            TimelineBinding::View(vt) => {
                let mut cur = self.tree.parent(id);
                let mut scrollport = Rect::new(0.0, 0.0, viewport.w, viewport.h);
                while let Some(a) = cur {
                    if self.tree.style(a).is_some_and(|s| s.clip || s.scroll_x || s.scroll_y) {
                        scrollport = self.tree.content_box(a);
                        break;
                    }
                    cur = self.tree.parent(a);
                }
                let raw = ViewTimeline::compute_raw_progress(vt.phase, vt.axis, self.tree.rect(id), scrollport);
                Some((vt.effects.map_progress(raw), vt.effects.clone()))
            }
        }
    }

    fn resolve_overlay_anchors(&mut self, viewport: Size) {
        if self.overlays.iter().all(|o| o.anchor.is_none()) {
            return;
        }
        let vp_rect = Rect::new(0.0, 0.0, viewport.w.max(0.0), viewport.h.max(0.0));
        let key_lookup: Vec<(Key, NodeId)> = self.keys.iter().map(|(&id, (k, _))| (k.clone(), id)).collect();
        for o in &mut self.overlays {
            let Some((popup_size, ref anchor)) = o.anchor else {
                continue;
            };
            let (target_rect, target_node) = match &anchor.target {
                AnchorTarget::Key(k) => match key_lookup.iter().find(|(ck, _)| ck == k) {
                    Some(&(_, nid)) => (self.tree.rect(nid), Some(nid)),
                    None => (Rect::default(), None),
                },
                AnchorTarget::Node(nid) => (self.tree.rect(*nid), Some(*nid)),
                AnchorTarget::Rect(r) => (*r, None),
            };
            let mut boundary = vp_rect;
            let mut cur = target_node.and_then(|nid| self.tree.parent(nid));
            while let Some(a) = cur {
                if self.tree.style(a).is_some_and(|s| s.clip || s.scroll_x || s.scroll_y) {
                    let cb = self.tree.content_box(a);
                    let x0 = boundary.x.max(cb.x);
                    let y0 = boundary.y.max(cb.y);
                    let x1 = boundary.right().min(cb.right());
                    let y1 = boundary.bottom().min(cb.bottom());
                    boundary = Rect::new(x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0));
                }
                cur = self.tree.parent(a);
            }
            let rtl = target_node.map_or_else(|| self.env.rtl(), |nid| self.tree.direction_of(nid).is_rtl());
            let solved = anchor.solve(popup_size, target_rect, boundary, rtl);
            o.rect = solved.rect;
            o.resolved_anchor = Some(solved);
        }
    }

    /// Position of a node in content coordinates: its layout origin with the scroll offsets of its ancestors
    /// added back, so scrolling a container does not look like a layout move.
    fn content_origin(&self, id: NodeId) -> Point {
        let r = self.tree.rect(id);
        let (mut x, mut y) = (r.x, r.y);
        let mut p = self.tree.parent(id);
        while let Some(a) = p {
            let s = self.tree.scroll(a);
            x += if self.tree.direction_of(a).is_rtl() { -s.x } else { s.x };
            y += s.y;
            p = self.tree.parent(a);
        }
        Point::new(x, y)
    }

    /// Starts (or retargets) the full morph state (origin, size, opacity) of a keyed node.
    /// Returns `(key, layout_rect, morphed_rect, current_opacity)` when active.
    fn morph_begin(&mut self, id: NodeId, seen: &mut HashSet<Key>) -> Option<(Key, Rect, Rect, f32)> {
        let spec = *self.morph_nodes.get(&id)?;
        let key = self.keys.get(&id)?.0.clone();
        if !seen.insert(key.clone()) {
            return None;
        }
        let origin = self.content_origin(id);
        let rect = self.tree.rect(id);
        let size = rect.size();
        let reduced = self.env.theme.fast_ms <= 0.0;

        self.exiting_ghosts.retain(|g| g.key != key);
        let st = match self.morphs.entry(key.clone()) {
            std::collections::hash_map::Entry::Vacant(v) => {
                let init_op = if reduced { spec.target_opacity } else { spec.enter_opacity.unwrap_or(spec.target_opacity) };
                let mut opacity = Motion::new(init_op).with_rest(0.002, 0.02);
                let mut init_origin = origin;
                if !reduced {
                    opacity.set_target(spec.target_opacity);
                    if spec.delay_ms > 0.0 {
                        init_origin.y += 8.0;
                    }
                }
                let mut origin_m = Motion::new(init_origin);
                if !reduced && spec.delay_ms > 0.0 {
                    origin_m.set_target(origin);
                }
                v.insert(MorphState {
                    origin: origin_m,
                    size: Motion::new(size),
                    chamfer: None,
                    color: None,
                    opacity,
                    delay_left_ms: if reduced { 0.0 } else { spec.delay_ms },
                    exit_scale: spec.exit_scale,
                    last_rect: rect,
                    last_cmds: Vec::new(),
                })
            }
            std::collections::hash_map::Entry::Occupied(o) => {
                let st = o.into_mut();
                st.exit_scale = spec.exit_scale;
                if reduced {
                    st.delay_left_ms = 0.0;
                    st.origin.jump(origin);
                    st.size.jump(size);
                    st.opacity.jump(spec.target_opacity);
                } else {
                    let prev_t = st.origin.target();
                    let prev_s = st.size.target();
                    let moved = (prev_t.x - origin.x).abs() > 0.5
                        || (prev_t.y - origin.y).abs() > 0.5
                        || (prev_s.w - size.w).abs() > 0.5
                        || (prev_s.h - size.h).abs() > 0.5;
                    if moved && spec.delay_ms > 0.0 && st.is_settled() {
                        st.delay_left_ms = spec.delay_ms;
                    }
                    st.origin.set_target(origin);
                    st.size.set_target(size);
                    st.opacity.set_target(spec.target_opacity);
                }
                st
            }
        };

        let cur_origin = st.origin.value();
        let cur_size = st.size.value();
        let morphed_rect =
            Rect::new(rect.x + (cur_origin.x - origin.x), rect.y + (cur_origin.y - origin.y), cur_size.w.max(0.0), cur_size.h.max(0.0));
        let alpha = st.opacity.value().clamp(0.0, 1.0);
        Some((key, rect, morphed_rect, alpha))
    }

    fn morph_finish(&mut self, key: &Key, start: usize, layout_rect: Rect, morphed_rect: Rect, pop_layer: bool, out: &mut DisplayList) {
        let reduced = self.env.theme.fast_ms <= 0.0;
        let surface = out.primary_surface_from(start);
        let (chamfer_override, color_override) = match self.morphs.get_mut(key) {
            Some(st) => {
                if let Some((target_ch, target_fill)) = surface {
                    match &mut st.chamfer {
                        None => st.chamfer = Some(Motion::new(target_ch).with_rest(0.05, 1.0)),
                        Some(m) if reduced => m.jump(target_ch),
                        Some(m) => m.set_target(target_ch),
                    }
                    let target_lab = target_fill.to_oklab();
                    match &mut st.color {
                        None => st.color = Some(Motion::new(target_lab).with_rest(0.002, 0.02)),
                        Some(m) if reduced => m.jump(target_lab),
                        Some(m) => m.set_target(target_lab),
                    }
                }
                let ch = st.chamfer.as_ref().filter(|m| !m.is_settled()).map(|m| m.value().max(0.0));
                let col = st.color.as_ref().filter(|m| !m.is_settled()).map(|m| m.value().to_oklch().to_color());
                (ch, col)
            }
            None => (None, None),
        };
        if morphed_rect != layout_rect || chamfer_override.is_some() || color_override.is_some() {
            out.morph_from(start, layout_rect, morphed_rect, chamfer_override, color_override);
        }
        if let Some(st) = self.morphs.get_mut(key) {
            if st.exit_scale.is_some() {
                st.last_rect = morphed_rect;
                st.last_cmds = out.slice_from(start).to_vec();
            }
        }
        if pop_layer {
            out.push(DrawCmd::PopLayer);
        }
    }

    /// Animates wheel scrolling with a spring instead of jumping (off by default).
    /// Reduced motion (`Theme::fast_ms <= 0`) always scrolls immediately.
    /// Drive it with [`Ui::tick`] while [`Ui::animating`] is true.
    pub fn set_smooth_scroll(&mut self, on: bool) {
        self.smooth_scroll = on;
        if !on {
            self.finish_scrolls();
        }
    }

    /// True if wheel scrolling is animated (see [`Ui::set_smooth_scroll`]).
    pub fn smooth_scroll(&self) -> bool {
        self.smooth_scroll
    }

    /// Jumps every running smooth scroll to its target.
    fn finish_scrolls(&mut self) {
        for (id, (x, y)) in self.scrolls.drain() {
            self.tree.set_scroll(id, Point::new(x.target(), y.target()));
        }
    }

    /// Device pixels per logical pixel (1.0 by default).
    pub fn scale(&self) -> f64 {
        self.scale
    }

    /// Sets the DPI scale factor. Non-finite or non-positive values are ignored.
    pub fn set_scale(&mut self, scale: f64) {
        if scale.is_finite() && scale > 0.0 {
            self.scale = scale;
        }
    }

    /// Pointer positions arrive in physical pixels; widgets work in logical ones.
    fn to_logical(&self, ev: &UiEvent) -> Option<UiEvent> {
        if self.scale == 1.0 {
            return None;
        }
        let s = self.scale as f32;
        let p = |pos: &Point| Point::new(pos.x / s, pos.y / s);
        Some(match ev {
            UiEvent::PointerMove { pos } => UiEvent::PointerMove { pos: p(pos) },
            UiEvent::PointerDown { pos, button } => UiEvent::PointerDown { pos: p(pos), button: *button },
            UiEvent::PointerUp { pos, button } => UiEvent::PointerUp { pos: p(pos), button: *button },
            UiEvent::Wheel { pos, dx, dy } => UiEvent::Wheel { pos: p(pos), dx: *dx / s, dy: *dy / s },
            _ => return None,
        })
    }

    /// Handles an event. Pointer positions are in physical pixels. Returns `true` if a redraw is needed.
    pub fn event(&mut self, ev: &UiEvent) -> bool {
        if let UiEvent::ScaleFactor(s) = ev {
            let changed = *s != self.scale && s.is_finite() && *s > 0.0;
            self.set_scale(*s);
            return changed;
        }
        let converted = self.to_logical(ev);
        let ev = converted.as_ref().unwrap_or(ev);
        if self.inspector.is_some() {
            if let Some(handled) = self.studio_event(ev) {
                return handled;
            }
        }
        let light_dirty = match ev {
            UiEvent::PointerMove { pos } => {
                let mut rig = self.env.light_rig.get();
                let moved = rig.pointer != Some(*pos);
                rig.pointer = Some(*pos);
                self.env.light_rig.set(rig);
                moved && self.env.light_rig().radius > 0.0 && self.has_light_rig_listeners()
            }
            UiEvent::PointerLeave => {
                let mut rig = self.env.light_rig.get();
                let had = rig.pointer.take().is_some();
                self.env.light_rig.set(rig);
                had && self.env.light_rig().radius > 0.0 && self.has_light_rig_listeners()
            }
            _ => false,
        };
        let magnet_dirty = matches!(ev, UiEvent::PointerMove { .. } | UiEvent::PointerLeave) && self.aim_magnets();
        let light_dirty = light_dirty | magnet_dirty;
        let sound_probe = self.sound_probe(ev);
        let prev = self.focus;
        self.track_mods(ev);
        let tap = self.track_alt(ev);
        if matches!(ev, UiEvent::Text(_)) && std::mem::take(&mut self.eat_text) {
            return false;
        }
        if matches!(ev, UiEvent::PointerDown { .. }) {
            self.cancel_chord();
        }
        let key_down = matches!(ev, UiEvent::KeyDown { .. });
        let overlays = self.overlays.len();
        self.shortcut_hit = false;
        let r = match self.event_overlay(ev) {
            Some(r) => r,
            None => self.event_tree(ev),
        };
        let r = r | light_dirty | (tap && self.shortcut("Alt", Modifiers::default()));
        self.notify_focus(prev);
        let changed = self.apply_queue();
        if key_down {
            // Alt+F opening a menu, or a menu letter choosing an item, must not also type the
            // letter into the field below.
            self.eat_text = self.shortcut_hit || changed || overlays != self.overlays.len();
        }
        if let Some(probe) = sound_probe {
            self.sound_after(ev, probe);
        }
        changed | r
    }

    /// Keeps [`Env::modifiers`] current. The event's own flags may lag behind the modifier key
    /// itself, so a modifier key sets or clears its flag directly.
    fn track_mods(&self, ev: &UiEvent) {
        let (code, mut m, down) = match ev {
            UiEvent::KeyDown { code, mods } => (code, *mods, true),
            UiEvent::KeyUp { code, mods } => (code, *mods, false),
            _ => return,
        };
        match code.as_str() {
            "Control" => m.ctrl = down,
            "Shift" => m.shift = down,
            "Alt" => m.alt = down,
            "Super" | "Meta" => m.logo = down,
            _ => {}
        }
        self.env.mods.set(m);
    }

    /// Follows Alt: `true` when this event releases an Alt that was pressed and released alone.
    fn track_alt(&mut self, ev: &UiEvent) -> bool {
        match ev {
            UiEvent::KeyDown { code, .. } => {
                self.alt_tap = code == "Alt" && self.top_interactive().is_none();
                false
            }
            UiEvent::KeyUp { code, .. } if code == "Alt" => std::mem::take(&mut self.alt_tap),
            UiEvent::PointerDown { .. } | UiEvent::Wheel { .. } | UiEvent::Text(_) => {
                self.alt_tap = false;
                false
            }
            _ => false,
        }
    }

    /// Every enabled widget's [`Widget::keychords`], in tree order (inside a focus trap, only its subtree).
    fn keychord_bindings(&self) -> Vec<KeyBinding<Msg>> {
        let mut out = Vec::new();
        let mut stack = vec![self.trap.unwrap_or_else(|| self.tree.root())];
        while let Some(id) = stack.pop() {
            if let Some(n) = self.nodes.get(&id).filter(|n| !n.disabled) {
                out.extend(n.widget.keychords().iter().cloned());
            }
            stack.extend(self.tree.children(id).iter().rev().copied());
        }
        out
    }

    /// Runs one stroke through the chord state machine; `true` if it was consumed (a chord fired,
    /// a prefix grew, or a pending prefix was cancelled).
    fn keychord(&mut self, code: &str, mods: Modifiers) -> bool {
        let pending: Vec<Shortcut> = self.chord.as_ref().map(|c| c.strokes.clone()).unwrap_or_default();
        if !pending.is_empty() && code == "Escape" {
            self.cancel_chord();
            self.shortcut_hit = true;
            return true;
        }
        let n = pending.len();
        // Text fields take characters through `UiEvent::Text`, so their `KeyDown` goes unhandled:
        // while one is focused, a plain (or shifted) stroke must not start a chord such as `g g`.
        let editing = self.focus.and_then(|f| self.nodes.get(&f)).is_some_and(|n| n.widget.ime_area().is_some());
        if n == 0 && editing && !(mods.ctrl || mods.alt || mods.logo) {
            return false;
        }
        let bindings = self.keychord_bindings();
        let next: Vec<&KeyBinding<Msg>> = bindings
            .iter()
            .filter(|b| b.chord.len() > n && b.chord.strokes()[..n] == pending[..] && b.chord.strokes()[n].matches(code, mods))
            .collect();
        if next.is_empty() {
            if n == 0 {
                return false;
            }
            // Not a continuation of any chord: drop the prefix and swallow the stroke.
            self.cancel_chord();
            self.shortcut_hit = true;
            return true;
        }
        self.shortcut_hit = true;
        if let Some(done) = next.iter().find(|b| b.chord.len() == n + 1) {
            let cb = done.on_press.clone();
            self.cancel_chord();
            cb.emit(&self.sink, ());
            return true;
        }
        let mut strokes = pending;
        strokes.push(next[0].chord.strokes()[n].clone());
        self.cancel_chord();
        self.chord = Some(PendingChord { strokes, since_ms: self.env.clock_ms(), hint: None });
        true
    }

    /// Opens the hint overlay of a pending chord once it has waited [`CHORD_HINT_DELAY_MS`].
    fn show_chord_hints(&mut self) {
        let now = self.env.clock_ms();
        let due = self.chord.as_ref().is_some_and(|c| c.hint.is_none() && now - c.since_ms >= CHORD_HINT_DELAY_MS);
        if !due {
            return;
        }
        let (prefix, rows) = (self.pending_chord().unwrap_or_default(), self.chord_hints());
        if rows.is_empty() {
            self.cancel_chord();
            return;
        }
        let hints = ChordHints { prefix, rows };
        let size = hints.size(&self.env);
        let vp = self.queue.viewport();
        let margin = self.env.theme.space(24.0);
        let rect = Rect::new(((vp.w - size.w) / 2.0).max(0.0), (vp.h - size.h - margin).max(0.0), size.w, size.h);
        let id = self.open_overlay(rect, hints, OverlayKind::Tooltip);
        if let Some(c) = &mut self.chord {
            c.hint = Some(id);
        }
    }

    /// The strokes of the pending chord prefix (such as `"Ctrl+K"`), if any.
    pub fn pending_chord(&self) -> Option<String> {
        self.chord.as_ref().map(|c| c.strokes.iter().map(|s| s.to_string()).collect::<Vec<_>>().join(" "))
    }

    /// Continuations of the pending chord as `(remaining strokes, label)`, in binding order; empty
    /// without a pending chord. This is what the hint overlay lists.
    pub fn chord_hints(&self) -> Vec<(String, String)> {
        let Some(c) = &self.chord else { return Vec::new() };
        let n = c.strokes.len();
        self.keychord_bindings()
            .into_iter()
            .filter(|b| b.chord.len() > n && b.chord.strokes()[..n] == c.strokes[..])
            .map(|b| (b.chord.strokes()[n..].iter().map(|s| s.to_string()).collect::<Vec<_>>().join(" "), b.label))
            .collect()
    }

    /// Drops the pending chord prefix and closes its hint overlay.
    pub fn cancel_chord(&mut self) {
        if let Some(PendingChord { hint: Some(id), .. }) = self.chord.take() {
            self.close_overlay(id);
        }
    }

    /// Offers a key nobody focused handled to every enabled widget in tree order (see [`Widget::shortcut`]).
    fn shortcut(&mut self, code: &str, mods: Modifiers) -> bool {
        let env = self.env.clone();
        let mut stack = vec![self.trap.unwrap_or_else(|| self.tree.root())];
        while let Some(id) = stack.pop() {
            let rect = self.tree.rect(id);
            let prev = self.push_node_env(id);
            let hit = self.nodes.get_mut(&id).is_some_and(|n| !n.disabled && n.widget.shortcut(&env, rect, code, mods, &self.sink));
            self.pop_node_env(prev);
            if hit {
                self.shortcut_hit = true;
                return true;
            }
            stack.extend(self.tree.children(id).iter().rev().copied());
        }
        false
    }

    /// Asks `id` and then its ancestors for a context menu at `pos` (see [`Widget::context_menu`]).
    fn context_menu(&mut self, id: NodeId, pos: Point) -> bool {
        let env = self.env.clone();
        let mut cur = Some(id);
        while let Some(id) = cur {
            let rect = self.tree.rect(id);
            let prev = self.push_node_env(id);
            let hit = self.nodes.get_mut(&id).is_some_and(|n| !n.disabled && n.widget.context_menu(&env, rect, pos, &self.sink));
            self.pop_node_env(prev);
            if hit {
                return true;
            }
            cur = self.tree.parent(id);
        }
        false
    }

    /// Context menu for the focused widget from the keyboard (Shift+F10, the Menu key).
    fn context_menu_key(&mut self) -> bool {
        let Some(f) = self.focus else { return false };
        let Some(n) = self.nodes.get(&f) else { return false };
        let r = n.widget.focus_rect(self.tree.rect(f));
        let dx = r.w.min(16.0);
        let x = if self.tree.direction_of(f).is_rtl() { r.x + r.w - dx } else { r.x + dx };
        self.context_menu(f, Point::new(x, r.y + r.h.min(16.0)))
    }

    fn event_tree(&mut self, ev: &UiEvent) -> bool {
        match ev {
            UiEvent::FileHovered(_) => !std::mem::replace(&mut self.file_hover, true),
            UiEvent::FileHoverCancelled => std::mem::replace(&mut self.file_hover, false),
            UiEvent::FileDropped(p) => {
                self.file_hover = false;
                if let Some(cb) = &self.file_drop {
                    cb.emit(&self.sink, p.clone());
                }
                true
            }
            UiEvent::PointerMove { pos } => {
                if let Some((id, vertical, grab)) = self.sb_drag {
                    return self.drag_scrollbar(id, vertical, grab, *pos);
                }
                let a = self.set_hover(self.tree.hit_test(*pos));
                let b = match (self.pressed, self.hover) {
                    (Some(p), _) => self.with_widget(p, |w, env, rect, sink| w.drag(env, rect, *pos, sink)),
                    (None, Some(h)) => {
                        let mut redraw = false;
                        self.with_widget(h, |w, env, rect, _| redraw = w.pointer_move(env, rect, *pos));
                        redraw
                    }
                    (None, None) => false,
                };
                a || b
            }
            UiEvent::Wheel { pos, dx, dy } => match self.tree.hit_test(*pos) {
                Some(id) => {
                    let rect = self.tree.rect(id);
                    let prev = self.push_node_env(id);
                    let env = self.env.clone();
                    let handled = self.enabled(id) && self.nodes.get_mut(&id).is_some_and(|n| n.widget.wheel(&env, rect, *dx, *dy));
                    self.pop_node_env(prev);
                    handled || self.scroll_ancestors(id, *dx, *dy)
                }
                _ => false,
            },
            UiEvent::PointerLeave if self.sb_drag.is_some() => false,
            UiEvent::PointerLeave => {
                let a = self.set_hover(None);
                let b = self.pressed.take().is_some();
                a || b
            }
            UiEvent::PointerDown { pos, button: MouseButton::Left } => {
                let hit = self.tree.hit_test(*pos);
                if self.press_scrollbar(hit, *pos) {
                    return true;
                }
                self.set_hover(hit);
                self.pressed = hit.filter(|&i| self.enabled(i));
                if let Some(i) = self.pressed {
                    if self.nodes[&i].widget.focusable() && (self.trap.is_none() || self.focus_order().contains(&i)) {
                        self.focus = Some(i);
                    }
                    let now = Instant::now();
                    let clicks = match self.last_click {
                        Some((id, t, n)) if id == i && now.duration_since(t) < MULTI_CLICK => n + 1,
                        _ => 1,
                    };
                    self.last_click = Some((i, now, clicks));
                    self.with_widget(i, |w, env, rect, sink| w.press(env, rect, *pos, clicks, sink));
                }
                true
            }
            UiEvent::PointerUp { pos, button: MouseButton::Left } => {
                if self.sb_drag.take().is_some() {
                    return true;
                }
                let hit = self.tree.hit_test(*pos);
                self.set_hover(hit);
                let pressed = self.pressed.take();
                if let Some(p) = pressed {
                    self.with_widget(p, |w, env, rect, sink| w.release(env, rect, *pos, sink));
                    if hit == Some(p) {
                        self.click(p, *pos);
                    }
                }
                true
            }
            UiEvent::KeyDown { code, mods } => match code.as_str() {
                // A pending chord owns the next stroke; modifiers on their own do not count.
                "Alt" | "AltGraph" | "Control" | "Shift" | "Super" | "Meta" if self.chord.is_some() => false,
                c if self.chord.is_some() => self.keychord(c, *mods),
                "Tab" => {
                    self.move_focus(mods.shift);
                    true
                }
                c if self.focus.is_some_and(|f| self.key_to(f, c, *mods)) => true,
                c @ ("ArrowUp" | "ArrowDown" | "ArrowLeft" | "ArrowRight") if !mods.ctrl && !mods.alt && !mods.shift => {
                    let rtl = self.focus.map_or_else(|| self.env.rtl(), |f| self.tree.direction_of(f).is_rtl());
                    let forward = match c {
                        "ArrowDown" => true,
                        "ArrowUp" => false,
                        "ArrowRight" => !rtl,
                        _ => rtl,
                    };
                    self.roving_step(forward)
                }
                "Enter" | " " if self.focus.is_some() && !mods.ctrl && !mods.alt => {
                    if let Some(f) = self.focus {
                        self.activate(f);
                    }
                    true
                }
                "ContextMenu" if self.context_menu_key() => true,
                "F10" if mods.shift && self.context_menu_key() => true,
                // A modifier on its own is not a shortcut (a lone Alt tap is, on release).
                "Alt" | "AltGraph" | "Control" | "Shift" | "Super" | "Meta" => false,
                c => self.keychord(c, *mods) || self.shortcut(c, *mods),
            },
            UiEvent::PointerDown { pos, button: MouseButton::Right } => {
                let Some(hit) = self.tree.hit_test(*pos) else { return false };
                self.set_hover(Some(hit));
                if self.enabled(hit) && self.nodes[&hit].widget.focusable() && (self.trap.is_none() || self.focus_order().contains(&hit)) {
                    self.focus = Some(hit);
                }
                self.context_menu(hit, *pos);
                true
            }
            UiEvent::Preedit(t) => match self.focus {
                Some(f) => match self.nodes.get_mut(&f) {
                    Some(n) if !n.disabled => n.widget.preedit(t),
                    _ => false,
                },
                None => false,
            },
            UiEvent::Text(t) => match self.focus {
                Some(f) => match self.nodes.get_mut(&f) {
                    Some(n) if !n.disabled => n.widget.text(t, &self.sink),
                    _ => false,
                },
                None => false,
            },
            _ => false,
        }
    }

    /// Cursor for the current pointer position (by the widget under it).
    pub fn cursor(&self) -> hey_core::CursorIcon {
        match self.hover.and_then(|h| self.nodes.get(&h).map(|n| (n.disabled, n.widget.cursor()))) {
            Some((true, _)) => hey_core::CursorIcon::NotAllowed,
            Some((false, c)) => c,
            None => hey_core::CursorIcon::Default,
        }
    }

    /// Message when a file is dropped onto the window (drag-and-drop).
    pub fn on_file_drop(&mut self, cb: Callback<Msg, std::path::PathBuf>) {
        self.file_drop = Some(cb);
    }

    /// A file is currently hovering over the window (for highlighting the drop zone).
    pub fn file_hovering(&self) -> bool {
        self.file_hover
    }

    fn set_hover(&mut self, h: Option<NodeId>) -> bool {
        if self.hover == h {
            return false;
        }
        self.hover = h;
        true
    }

    /// Layout and paint of all widgets in tree order. `viewport` is in physical pixels; the
    /// layout runs in logical pixels (`viewport / scale`) and the list is scaled back.
    pub fn paint(&mut self, viewport: Size) -> DisplayList {
        let _span = tracing::info_span!("ui_paint").entered();
        let start = Instant::now();
        let s = self.scale as f32;
        let mut out = self.paint_logical(Size::new(viewport.w / s, viewport.h / s));
        out.scale_by(s);
        self.stats.paint = start.elapsed();
        self.stats.cmds = out.counts();
        self.stats.widgets = self.nodes.len();
        self.stats.frames += 1;
        out
    }

    /// Timings and command counts of the last [`Ui::paint`]; `frames` counts every paint.
    pub fn stats(&self) -> FrameStats {
        self.stats
    }

    /// Renders the UI with the CPU reference renderer, without a window. `viewport` is in physical
    /// pixels, so a 2x screenshot of a 400x300 layout is `set_scale(2.0)` and `Size::new(800.0, 600.0)`.
    /// The frame is cleared to the theme's desktop colour; the bytes are the same on every platform.
    pub fn render(&mut self, viewport: Size) -> hey_render_cpu::Framebuffer {
        use hey_draw::{UiRenderer, Viewport};
        let (w, h) = (viewport.w.max(1.0) as u32, viewport.h.max(1.0) as u32);
        let list = self.paint(Size::new(w as f32, h as f32));
        let mut r = hey_render_cpu::CpuRenderer::new(w, h);
        r.fonts = Some(self.env.fonts.clone());
        r.clear_color = self.env.theme.palette.desktop;
        r.render(&list, Viewport { width: w, height: h, scale: self.scale });
        r.fb
    }

    /// [`Ui::render`] encoded as a PNG: for documentation, bug reports and social cards.
    pub fn render_png(&mut self, viewport: Size) -> Vec<u8> {
        self.render(viewport).encode_png()
    }

    fn paint_logical(&mut self, viewport: Size) -> DisplayList {
        self.sync_fx();
        {
            let _span = tracing::info_span!("layout").entered();
            let start = Instant::now();
            self.tree.compute(viewport);
            self.resolve_container_queries(viewport);
            self.stats.layout = start.elapsed();
        }
        enum Step {
            Enter(NodeId),
            ClipLeave(NodeId),
            MorphLeave {
                key: Key,
                start: usize,
                layout_rect: Rect,
                morphed_rect: Rect,
                pop_layer: bool,
            },
            MagnetLeave,
            TimelineLeave {
                start: usize,
                pop_xf: bool,
                pop_layer: bool,
                blur_refract: (Option<f32>, Option<f32>),
                prev_prog: Option<f32>,
                prev_axes: Vec<([u8; 4], f32)>,
            },
        }
        let mut out = DisplayList::new();
        let mut seen = HashSet::new();
        let mut stack = vec![Step::Enter(self.tree.root())];
        while let Some(step) = stack.pop() {
            let id = match step {
                Step::Enter(id) => id,
                Step::ClipLeave(id) => {
                    self.paint_scroll_leave(id, &mut out);
                    continue;
                }
                Step::MorphLeave { key, start, layout_rect, morphed_rect, pop_layer } => {
                    self.morph_finish(&key, start, layout_rect, morphed_rect, pop_layer, &mut out);
                    continue;
                }
                Step::MagnetLeave => {
                    out.push(DrawCmd::PopTransform);
                    continue;
                }
                Step::TimelineLeave { start, pop_xf, pop_layer, blur_refract, prev_prog, prev_axes } => {
                    out.modulate_materials_from(start, blur_refract.0, blur_refract.1);
                    self.env.timeline_progress.set(prev_prog);
                    *self.env.timeline_axes.borrow_mut() = prev_axes;
                    if pop_xf {
                        out.push(DrawCmd::PopTransform);
                    }
                    if pop_layer {
                        out.push(DrawCmd::PopLayer);
                    }
                    continue;
                }
            };
            if let Some((t, fx)) = self.eval_timeline(id, viewport) {
                let alpha = fx.eval_opacity(t);
                let pop_layer = alpha < 0.999;
                if pop_layer {
                    out.push(DrawCmd::PushLayer { opacity: alpha, blend: hey_draw::BlendMode::Normal });
                }
                let xf = fx.eval_transform(t, self.tree.rect(id), self.env.theme.fast_ms <= 0.0);
                if let Some(xf) = xf {
                    out.push(DrawCmd::PushTransform(xf));
                }
                let prev_prog = self.env.timeline_progress.replace(Some(t));
                let prev_axes = self.env.timeline_axes.borrow().clone();
                self.env.timeline_axes.borrow_mut().extend(fx.eval_axes(t));
                stack.push(Step::TimelineLeave {
                    start: out.len(),
                    pop_xf: xf.is_some(),
                    pop_layer,
                    blur_refract: fx.eval_material(t),
                    prev_prog,
                    prev_axes,
                });
            }
            if let Some((key, layout_rect, morphed_rect, alpha)) = self.morph_begin(id, &mut seen) {
                let pop_layer = alpha < 0.999;
                if pop_layer {
                    out.push(DrawCmd::PushLayer { opacity: alpha, blend: hey_draw::BlendMode::Normal });
                }
                // Pushed first so it pops last: the whole subtree, scrollbars included, is morphed.
                stack.push(Step::MorphLeave { key, start: out.len(), layout_rect, morphed_rect, pop_layer });
            }
            let rect = self.tree.rect(id);
            if let Some(m) = self.magnets.get(&id).filter(|_| self.env.theme.fast_ms > 0.0 && !self.env.theme.is_reduced_motion()) {
                let off = m.paint_aura(rect, self.env.theme.palette.focus, self.env.theme.chamfer_small(), &mut out);
                if off.x != 0.0 || off.y != 0.0 {
                    out.push(DrawCmd::PushTransform(Transform2D::translate(off.x, off.y)));
                    stack.push(Step::MagnetLeave);
                }
            }
            if self.nodes.contains_key(&id) {
                let st = self.state_of(id);
                let own_tr = self.nodes[&id].widget.own_state_transition();
                if !own_tr {
                    self.track_state(id, st);
                }
                let prev_env = self.push_node_env(id);
                let n = &self.nodes[&id];
                let ring = n.widget.focus_rect(rect);
                let hover_fx = self.hover_fx.filter(|&(h, _)| h == id).map(|(_, e)| e);
                if let Some(e) = hover_fx {
                    self.paint_hover(ring, e, true, &mut out);
                }
                match self.fades.get(&id).filter(|_| !own_tr) {
                    Some(f) => {
                        let (mut a, mut b) = (DisplayList::new(), DisplayList::new());
                        n.widget.paint(&self.env, rect, f.from, &mut a);
                        n.widget.paint(&self.env, rect, st, &mut b);
                        for c in DisplayList::blend(&a, &b, f.t.value()).cmds() {
                            out.push(c.clone());
                        }
                    }
                    None => n.widget.paint(&self.env, rect, st, &mut out),
                }
                if let Some(e) = hover_fx {
                    self.paint_hover(ring, e, false, &mut out);
                }
                if st.focused() {
                    let e = self.focus_fx.filter(|&(f, _)| f == id).map_or(f32::INFINITY, |(_, e)| e);
                    self.paint_focus(ring, e, &mut out);
                }
                self.pop_node_env(prev_env);
            }
            if self.tree.style(id).is_some_and(|s| s.clip) {
                out.push(DrawCmd::ClipPush(rect));
                stack.push(Step::ClipLeave(id));
            }
            stack.extend(self.tree.children(id).iter().rev().map(|&c| Step::Enter(c)));
        }
        let reduced = self.env.theme.fast_ms <= 0.0;
        let mut departed = Vec::new();
        self.morphs.retain(|k, st| {
            if seen.contains(k) {
                true
            } else {
                if !reduced {
                    if let Some(target_scale) = st.exit_scale {
                        let cur_op = st.opacity.value().clamp(0.0, 1.0);
                        if cur_op > 0.005 && !st.last_cmds.is_empty() {
                            let mut scale = Motion::new(1.0).with_rest(0.003, 0.02);
                            scale.set_target(target_scale);
                            let mut opacity = Motion::new(cur_op).with_rest(0.003, 0.02);
                            opacity.set_target(0.0);
                            departed.push(ExitingGhost {
                                key: k.clone(),
                                base_rect: st.last_rect,
                                cmds: std::mem::take(&mut st.last_cmds),
                                scale,
                                opacity,
                            });
                        }
                    }
                }
                false
            }
        });
        self.exiting_ghosts.extend(departed);
        if reduced {
            self.exiting_ghosts.clear();
        }
        for g in &self.exiting_ghosts {
            let alpha = g.opacity.value().clamp(0.0, 1.0);
            if alpha <= 0.004 {
                continue;
            }
            let s = g.scale.value().max(0.05);
            let center = Point::new(g.base_rect.x + g.base_rect.w * 0.5, g.base_rect.y + g.base_rect.h * 0.5);
            out.push(DrawCmd::PushLayer { opacity: alpha, blend: hey_draw::BlendMode::Normal });
            out.push(DrawCmd::PushTransform(Transform2D::scale_around(s, s, center)));
            for cmd in &g.cmds {
                out.push(cmd.clone());
            }
            out.push(DrawCmd::PopTransform);
            out.push(DrawCmd::PopLayer);
        }

        self.shown.retain(|id, _| self.nodes.contains_key(id));
        self.fades.retain(|id, _| self.nodes.contains_key(id));
        let tree = &self.tree;
        self.scrolls.retain(|&id, _| tree.style(id).is_some());
        self.scroll_impulses.retain(|&id, _| tree.style(id).is_some());
        self.queue.0.borrow_mut().viewport = viewport;
        self.apply_queue();
        self.resolve_overlay_anchors(viewport);
        let top = self.top_interactive();
        for (i, o) in self.overlays.iter().enumerate() {
            if o.resolved_anchor.is_some_and(|ra| !ra.target_visible) {
                continue;
            }
            if o.kind == OverlayKind::Modal {
                out.push(DrawCmd::fill(Rect::new(0.0, 0.0, viewport.w, viewport.h), hey_core::Color::rgba(0, 0, 0, 150)));
            }
            let mut st = WidgetState::NORMAL;
            st.set(WidgetState::HOVERED, o.hover);
            st.set(WidgetState::PRESSED, o.pressed && o.hover);
            st.set(WidgetState::FOCUSED, top == Some(i));
            o.widget.paint(&self.env, o.rect, st, &mut out);
            if let Some(arrow) = o.resolved_anchor.and_then(|ra| ra.arrow) {
                let p = &self.env.theme.palette;
                arrow.paint(p.panel, p.line, &mut out);
            }
        }
        if self.inspector.is_some() {
            self.paint_inspector(viewport, &mut out);
        }
        if self.note.is_some() {
            self.paint_note(viewport, &mut out);
        }
        out
    }

    /// Records the painted state of a node and starts a crossfade when it changed (unless motion is reduced).
    fn track_state(&mut self, id: NodeId, st: WidgetState) {
        let prev = self.shown.insert(id, st);
        let ms = self.env.theme.fast_ms;
        match prev {
            Some(p) if p != st && ms > 0.0 => {
                let mut t = Transition::new(0.0, ms, self.env.theme.easing);
                t.set(1.0);
                self.fades.insert(id, Fade { from: p, t });
            }
            _ if ms <= 0.0 => {
                self.fades.remove(&id);
            }
            _ => {}
        }
    }

    /// Closes the clip of a clipping node and draws its scrollbars on top of the content.
    fn paint_scroll_leave(&self, id: NodeId, out: &mut DisplayList) {
        out.push(DrawCmd::ClipPop);
        let t = &self.env.theme;
        for bar in self.scrollbars(id) {
            let dragging = self.sb_drag.is_some_and(|(d, v, _)| d == id && v == bar.vertical);
            let color = if dragging { t.palette.text_muted } else { t.palette.text_disabled };
            let r = bar.thumb;
            out.push(DrawCmd::Rect { rect: r, fill: color, border: None, chamfer: t.chamfer_small().min(r.w / 2.0), shadow: None });
        }
    }

    /// Scrollbars of a layout scroll container (empty if nothing overflows).
    fn scrollbars(&self, id: NodeId) -> Vec<Bar> {
        let Some(st) = self.tree.style(id) else { return Vec::new() };
        let rect = self.tree.rect(id);
        let view = rect.deflate(st.padding);
        let (scroll, max) = (self.tree.scroll(id), self.tree.max_scroll(id));
        let scale = self.env.theme.density.scale();
        let rtl = self.tree.direction_of(id).is_rtl();
        [(st.scroll_y, true), (st.scroll_x, false)]
            .into_iter()
            .filter(|&(on, _)| on)
            .filter_map(|(_, vertical)| scrollbar::bar(rect, view, scroll, max, vertical, rtl, scale))
            .collect()
    }

    /// Wheel on a widget that did not handle it: scrolls the nearest scrollable ancestor.
    fn scroll_ancestors(&mut self, id: NodeId, dx: f32, dy: f32) -> bool {
        let smooth = self.smooth_scroll && self.env.theme.fast_ms > 0.0;
        let mut cur = Some(id);
        while let Some(c) = cur {
            if let Some(st) = self.tree.style(c) {
                let (sx, sy) = (st.scroll_x, st.scroll_y);
                let h_dx = if !sx {
                    0.0
                } else if self.tree.direction_of(c).is_rtl() {
                    dx
                } else {
                    -dx
                };
                if (sy || sx) && self.scroll_one(c, smooth, h_dx, if sy { -dy } else { 0.0 }) {
                    return true;
                }
            }
            cur = self.tree.parent(c);
        }
        false
    }

    /// Scrolls one container, immediately or through its spring; true if the offset (or its target) changed.
    fn record_scroll_impulse(&mut self, id: NodeId, dx: f32, dy: f32) {
        if self.env.theme.fast_ms <= 0.0 {
            return;
        }
        let speed = (dx.hypot(dy) * 16.0).min(4_000.0);
        if speed >= 1.0 {
            let entry = self.scroll_impulses.entry(id).or_insert(0.0);
            *entry = (*entry + speed).min(4_000.0);
        }
    }

    fn scroll_one(&mut self, id: NodeId, smooth: bool, dx: f32, dy: f32) -> bool {
        if !smooth {
            self.stop_scroll(id);
            let before = self.tree.scroll(id);
            let moved = self.tree.scroll_by(id, dx, dy);
            if moved {
                let after = self.tree.scroll(id);
                self.record_scroll_impulse(id, after.x - before.x, after.y - before.y);
            }
            return moved;
        }
        let (pos, max) = (self.tree.scroll(id), self.tree.max_scroll(id));
        let (x, y) = self.scrolls.entry(id).or_insert_with(|| (Scroller::new(pos.x), Scroller::new(pos.y)));
        x.set_bounds(0.0, max.x);
        y.set_bounds(0.0, max.y);
        let moved = (dx != 0.0 && x.scroll_by(dx)) | (dy != 0.0 && y.scroll_by(dy));
        if !x.is_animating() && !y.is_animating() {
            self.scrolls.remove(&id);
        }
        moved
    }

    /// Stops a smooth scroll of `id` where it is (scrollbar interaction or an immediate scroll takes over).
    fn stop_scroll(&mut self, id: NodeId) {
        if let Some((x, y)) = self.scrolls.remove(&id) {
            self.tree.set_scroll(id, Point::new(x.pos(), y.pos()));
        }
    }

    /// Press on a scrollbar of `hit` or its ancestors: starts a thumb drag or pages along the track.
    fn press_scrollbar(&mut self, hit: Option<NodeId>, pos: Point) -> bool {
        let mut cur = hit;
        while let Some(c) = cur {
            for bar in self.scrollbars(c) {
                if bar.thumb.contains(pos) {
                    self.stop_scroll(c);
                    self.sb_drag = Some((c, bar.vertical, bar.grab(pos)));
                    return true;
                }
                if bar.track.contains(pos) {
                    self.stop_scroll(c);
                    let mut dir = if bar.axis(pos) < bar.axis(Point::new(bar.thumb.x, bar.thumb.y)) { -1.0 } else { 1.0 };
                    if !bar.vertical && bar.rtl {
                        dir = -dir;
                    }
                    let d = dir * bar.view;
                    if bar.vertical {
                        self.tree.scroll_by(c, 0.0, d);
                    } else {
                        self.tree.scroll_by(c, d, 0.0);
                    }
                    return true;
                }
            }
            cur = self.tree.parent(c);
        }
        false
    }

    fn drag_scrollbar(&mut self, id: NodeId, vertical: bool, grab: f32, pos: Point) -> bool {
        let Some(bar) = self.scrollbars(id).into_iter().find(|b| b.vertical == vertical) else { return false };
        let max = self.tree.max_scroll(id);
        let cur = self.tree.scroll(id);
        let off = bar.offset_for(bar.axis(pos), grab, if vertical { max.y } else { max.x });
        let (dx, dy) = if vertical { (0.0, off - cur.y) } else { (off - cur.x, 0.0) };
        let moved = self.tree.scroll_by(id, dx, dy);
        if moved {
            self.record_scroll_impulse(id, dx, dy);
        }
        moved
    }

    /// Focus ring of `rect`, `elapsed` ms after the node gained focus, in the theme's focus style.
    fn paint_focus(&self, rect: Rect, elapsed: f32, out: &mut DisplayList) {
        let t = &self.env.theme;
        let hl = &t.highlight;
        let mut o = t.focus_offset + t.focus_width / 2.0;
        let ring = |o: f32, color: hey_core::Color| DrawCmd::Rect {
            rect: Rect::new(rect.x - o, rect.y - o, rect.w + 2.0 * o, rect.h + 2.0 * o),
            fill: hey_core::Color::TRANSPARENT,
            border: Some(Border { width: t.focus_width, color }),
            chamfer: t.chamfer_small(),
            shadow: None,
        };
        match hl.focus {
            FocusStyle::Ring => {}
            FocusStyle::Contract => {
                if hl.focus_ms > 0.0 && elapsed < hl.focus_ms {
                    o += FOCUS_CONTRACT_PX * (1.0 - t.easing.apply(elapsed / hl.focus_ms));
                }
            }
            FocusStyle::Blink => {
                // Phases of `focus_ms`: on, off, on, off, ... then on for good.
                if elapsed < focus_span(hl) && (elapsed / hl.focus_ms) as u32 % 2 == 1 {
                    return;
                }
            }
            FocusStyle::Double => out.push(ring(o + t.focus_width + 2.0, t.palette.focus.with_alpha(150))),
        }
        out.push(ring(o, t.palette.focus));
    }

    /// Hover effect of a focusable node, `elapsed` ms after the pointer entered it.
    /// `under` paints the part drawn below the widget (the glow); otherwise the part on top.
    fn paint_hover(&self, rect: Rect, elapsed: f32, under: bool, out: &mut DisplayList) {
        let t = &self.env.theme;
        let hl = &t.highlight;
        let color = hl.hover_color.unwrap_or(t.palette.accent);
        let p = if hl.hover_ms > 0.0 { (elapsed / hl.hover_ms).min(1.0) } else { 1.0 };
        let alpha = |max: f32| (max * p).round() as u8;
        match (hl.hover, under) {
            (HoverStyle::Glow, true) if hl.glow_blur > 0.0 => out.push(DrawCmd::Rect {
                rect,
                fill: hey_core::Color::TRANSPARENT,
                border: None,
                chamfer: t.chamfer_small(),
                shadow: Some(Shadow { offset: Point::new(0.0, 0.0), blur: hl.glow_blur, color: color.with_alpha(alpha(200.0)) }),
            }),
            (HoverStyle::Glow, false) => out.push(DrawCmd::Rect {
                rect,
                fill: hey_core::Color::TRANSPARENT,
                border: Some(Border { width: 1.0, color: color.with_alpha(alpha(255.0)) }),
                chamfer: t.chamfer_small(),
                shadow: None,
            }),
            (HoverStyle::Sweep, false) if p < 1.0 => {
                // A 45-degree band crosses the control once, in reading direction.
                let k = t.easing.apply(p);
                let k = if self.env.rtl() { 1.0 - k } else { k };
                let cx = rect.x - rect.h + k * (rect.w + 2.0 * rect.h);
                out.push(DrawCmd::ClipPush(rect));
                out.push(DrawCmd::Line {
                    a: Point::new(cx - rect.h / 2.0, rect.y + rect.h),
                    b: Point::new(cx + rect.h / 2.0, rect.y),
                    width: (rect.h * 0.4).max(6.0),
                    color: color.with_alpha(110),
                });
                out.push(DrawCmd::ClipPop);
            }
            (HoverStyle::Gloss, false) => out.push(DrawCmd::Rect {
                rect: Rect::new(rect.x + 1.0, rect.y + 1.0, (rect.w - 2.0).max(0.0), (rect.h / 2.0 - 1.0).max(0.0)),
                fill: hey_core::Color::rgba(255, 255, 255, alpha(46.0)),
                border: None,
                chamfer: (t.chamfer_small() - 1.0).max(0.0),
                shadow: None,
            }),
            _ => {}
        }
    }

    /// Topmost node at `p`, if any.
    pub fn hit(&self, p: Point) -> Option<NodeId> {
        self.tree.hit_test(p)
    }
}

/// Accessibility snapshot of an event's target taken before dispatch (automatic sound cues).
struct SoundProbe {
    id: NodeId,
    a11y: A11y,
    msgs: usize,
}

/// How far a contracting focus ring starts outside its resting place, in px.
const FOCUS_CONTRACT_PX: f32 = 6.0;

/// How long the focus ring entrance of `hl` runs, in ms (zero when it appears at once).
fn focus_span(hl: &Highlight) -> f32 {
    match hl.focus {
        FocusStyle::Contract => hl.focus_ms,
        FocusStyle::Blink => 2.0 * hl.focus_blinks as f32 * hl.focus_ms,
        FocusStyle::Ring | FocusStyle::Double => 0.0,
    }
}
