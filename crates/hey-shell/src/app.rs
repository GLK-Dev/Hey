// Copyright (c) Vitaly Golik (mjojo)

//! Public application API (MVU): `App::new(model).update(f).view(f).theme(t).run()`.
//!
//! Loop: event → `Ui` puts `Msg` into `MsgSink` → `update(&mut model, msg) -> Command` →
//! `view(&model)` → `Ui::reconcile`. Background tasks (`Command::perform`, `Command::stream`) and
//! any thread holding a [`MsgSender`] send messages over `mpsc` and wake the loop, which collects
//! them in `tick()`. Timers (`Command::after`, `App::every`) set the loop's next wake deadline.

use crate::{Error, ShellApp, Waker, WindowConfig, WindowKey, MAIN_WINDOW};
use hey_core::{MsgSink, Size, UiEvent};
use hey_draw::{DisplayList, Viewport};
use hey_style::Theme;
use hey_text::{FontId, Fonts};
use hey_widgets::{FrameStats, SoundCue, StudioAction, Ui, View};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, OnceLock};
use std::time::{Duration, Instant};

/// Sends messages into the app from any thread and wakes the event loop (`Send + Sync`, cheap to clone).
///
/// Get one from [`Command::stream`] or [`Runtime::sender`]. Messages are delivered in order on the
/// UI thread, through `update`, on the next `tick`.
pub struct MsgSender<Msg> {
    tx: mpsc::Sender<Msg>,
    waker: Arc<OnceLock<Waker>>,
    redraw: Arc<AtomicBool>,
}

impl<Msg> Clone for MsgSender<Msg> {
    fn clone(&self) -> Self {
        MsgSender { tx: self.tx.clone(), waker: self.waker.clone(), redraw: self.redraw.clone() }
    }
}

impl<Msg> std::fmt::Debug for MsgSender<Msg> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MsgSender")
    }
}

impl<Msg> MsgSender<Msg> {
    /// Queues `msg` and wakes the loop. `false` means the app has exited (the message is dropped),
    /// so a producer thread can stop.
    pub fn send(&self, msg: Msg) -> bool {
        let ok = self.tx.send(msg).is_ok();
        if ok {
            self.wake();
        }
        ok
    }

    /// Asks for a repaint without a message (e.g. external state the view reads changed).
    pub fn request_redraw(&self) {
        self.redraw.store(true, Ordering::SeqCst);
        self.wake();
    }

    fn wake(&self) {
        if let Some(w) = self.waker.get() {
            w.wake();
        }
    }
}

/// State of a background operation for displaying idle/loading/success/error.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum TaskState<T> {
    /// Not started.
    #[default]
    Idle,
    /// Running.
    Loading,
    /// Finished with a value.
    Success(T),
    /// Failed with a message.
    Error(String),
}

impl<T> TaskState<T> {
    /// `Success` for `Ok`, `Error` with the error text for `Err`.
    pub fn from_result<E: std::fmt::Display>(r: Result<T, E>) -> Self {
        match r {
            Ok(v) => TaskState::Success(v),
            Err(e) => TaskState::Error(e.to_string()),
        }
    }

    /// `true` while the operation runs.
    pub fn is_loading(&self) -> bool {
        matches!(self, TaskState::Loading)
    }
}

/// Default font (Onest, SIL OFL 1.1).
const DEFAULT_FONT: &[u8] = hey_text::DEFAULT_FONT;

type Job<Msg> = Box<dyn FnOnce() -> Msg + Send>;
type StreamJob<Msg> = Box<dyn FnOnce(MsgSender<Msg>) + Send>;

/// Side effect returned from `update`.
pub enum Command<Msg> {
    /// No effect.
    None,
    /// Send a message right away (after the current pass).
    Msg(Msg),
    /// Run work on a background thread; the result is turned into a `Msg`.
    Task(Job<Msg>),
    /// Run work on a background thread that sends any number of messages (progress, chunks).
    Stream(StreamJob<Msg>),
    /// Deliver the message once the duration has passed (a one-shot timer on the UI thread).
    After(Duration, Msg),
    /// Run several commands.
    Batch(Vec<Command<Msg>>),
    /// Open an extra window; its content comes from `App::window_view`. Ignored for
    /// `MAIN_WINDOW`, a key that is already open, or when no window view is set.
    OpenWindow(WindowKey, WindowConfig),
    /// Close an extra window by key (`MAIN_WINDOW` cannot be closed this way).
    CloseWindow(WindowKey),
}

impl<Msg: Send + 'static> Command<Msg> {
    /// No effect.
    pub fn none() -> Self {
        Command::None
    }

    /// Send `m` right away.
    pub fn msg(m: Msg) -> Self {
        Command::Msg(m)
    }

    /// `work` runs on a separate thread, `map` turns the result into a `Msg`.
    pub fn perform<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, map: impl FnOnce(T) -> Msg + Send + 'static) -> Self {
        Command::Task(Box::new(move || map(work())))
    }

    /// `work` runs on a separate thread and sends messages through the [`MsgSender`] as it goes;
    /// each one wakes the loop. The thread may keep the sender (or clones) as long as it likes.
    pub fn stream(work: impl FnOnce(MsgSender<Msg>) + Send + 'static) -> Self {
        Command::Stream(Box::new(work))
    }

    /// Deliver `msg` after `delay` (no thread; the loop sleeps until the deadline).
    pub fn after(delay: Duration, msg: Msg) -> Self {
        Command::After(delay, msg)
    }

    /// Open the extra window `key` (see `App::window_view`).
    pub fn open_window(key: WindowKey, cfg: WindowConfig) -> Self {
        Command::OpenWindow(key, cfg)
    }

    /// Close the extra window `key`.
    pub fn close_window(key: WindowKey) -> Self {
        Command::CloseWindow(key)
    }

    /// Run all `cmds`.
    pub fn batch(cmds: impl IntoIterator<Item = Command<Msg>>) -> Self {
        Command::Batch(cmds.into_iter().collect())
    }
}

type UpdateFn<M, Msg> = Box<dyn FnMut(&mut M, Msg) -> Command<Msg>>;
type ViewFn<M, Msg> = Box<dyn Fn(&M) -> Vec<View<Msg>>>;
type WindowViewFn<M, Msg> = Box<dyn Fn(WindowKey, &M) -> Vec<View<Msg>>>;
type ClosedFn<Msg> = Box<dyn Fn(WindowKey) -> Msg>;
type SoundFn<Msg> = Box<dyn Fn(SoundCue) -> Option<Msg>>;
type EncodeFn<Msg> = Box<dyn Fn(&Msg) -> Option<String>>;
type DecodeFn<Msg> = Box<dyn Fn(&str) -> Option<Msg>>;

/// App message codec for session recordings (see [`App::record_messages`]).
struct MsgCodec<Msg> {
    encode: EncodeFn<Msg>,
    decode: DecodeFn<Msg>,
}

/// Time-travel scrubber moves (dev hotkeys Ctrl+Shift+Left / Right / Home / End).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seek {
    /// One message back.
    Back,
    /// One message forward.
    Forward,
    /// The initial model.
    Start,
    /// The live model (leaves the rewound state).
    Live,
}

/// Most snapshots kept; the oldest are dropped first.
const HISTORY_CAP: usize = 1000;

type CloneFn<M> = Box<dyn Fn(&M) -> M>;
type LabelFn<Msg> = Box<dyn Fn(&Msg) -> String>;

/// Model snapshots taken after every message. Rewinding swaps in a snapshot, so no `update` and no
/// command runs again: the log is replayed as data, not re-executed.
struct TimeTravel<M, Msg> {
    /// `(message that led here, model after it)`; entry 0 is the initial model.
    history: Vec<(String, M)>,
    /// Index of the shown entry; `history.len() - 1` is live.
    cursor: usize,
    clone: CloneFn<M>,
    label: LabelFn<Msg>,
}

impl<M, Msg> TimeTravel<M, Msg> {
    fn rewound(&self) -> bool {
        self.cursor + 1 < self.history.len()
    }

    fn note(&self) -> Option<String> {
        self.rewound().then(|| {
            let (label, _) = &self.history[self.cursor];
            format!("time travel {}/{}: {}", self.cursor, self.history.len() - 1, label)
        })
    }
}

/// Application builder.
pub struct App<M, Msg: Send + 'static> {
    model: M,
    update: Option<UpdateFn<M, Msg>>,
    view: Option<ViewFn<M, Msg>>,
    window_view: Option<WindowViewFn<M, Msg>>,
    on_window_closed: Option<ClosedFn<Msg>>,
    theme: Theme,
    auto_theme: bool,
    theme_file: Option<(PathBuf, String)>,
    fonts: Vec<PathBuf>,
    system_fonts: bool,
    window: WindowConfig,
    init: Command<Msg>,
    time_travel: Option<TtHooks<M, Msg>>,
    every: Vec<(Duration, Rc<dyn Fn() -> Msg>)>,
    codec: Option<MsgCodec<Msg>>,
    /// When [`App::new`] ran; the origin of [`RuntimeStats::first_frame`].
    started: Instant,
    /// `window` was given a non-default `clear`, which then wins over the theme background.
    clear_explicit: bool,
    on_sound: Option<SoundFn<Msg>>,
}

type TtHooks<M, Msg> = (CloneFn<M>, LabelFn<Msg>);

/// A timer on the UI thread: due time plus a one-shot message or a periodic factory.
enum Timer<Msg> {
    Once(Instant, Msg),
    Every(Instant, Duration, Rc<dyn Fn() -> Msg>),
}

impl<Msg> Timer<Msg> {
    fn due(&self) -> Instant {
        match self {
            Timer::Once(at, _) | Timer::Every(at, _, _) => *at,
        }
    }
}

impl<M: 'static, Msg: Send + 'static> App<M, Msg> {
    /// App around `model`, with the default theme and window settings.
    pub fn new(model: M) -> Self {
        App {
            model,
            update: None,
            view: None,
            window_view: None,
            on_window_closed: None,
            theme: Theme::dark(),
            auto_theme: false,
            theme_file: None,
            fonts: Vec::new(),
            system_fonts: true,
            window: WindowConfig::default(),
            init: Command::None,
            time_travel: None,
            every: Vec::new(),
            codec: None,
            started: Instant::now(),
            clear_explicit: false,
            on_sound: None,
        }
    }

    /// Send `make()` every `period` (clamped to at least 1 ms) for the app's lifetime, e.g. a clock
    /// or a status refresh. The loop sleeps until the next due time; no thread is used.
    pub fn every(mut self, period: Duration, make: impl Fn() -> Msg + 'static) -> Self {
        self.every.push((period.max(Duration::from_millis(1)), Rc::new(make)));
        self
    }

    /// Dev feature: keep a model snapshot after every message (the last 1000) so Ctrl+Shift+Left /
    /// Right / Home / End step through history and re-render any frame. Stepping back restores a
    /// snapshot; `update` and commands do not run again. While rewound, new messages are dropped.
    pub fn time_travel(mut self) -> Self
    where
        M: Clone,
        Msg: std::fmt::Debug,
    {
        self.time_travel = Some((
            Box::new(M::clone),
            Box::new(|m: &Msg| {
                let s = format!("{m:?}");
                if s.chars().count() > 60 {
                    format!("{}...", s.chars().take(57).collect::<String>())
                } else {
                    s
                }
            }),
        ));
        self
    }

    /// Record app messages in session recordings (Ctrl+Shift+F11, `HEY_RECORD=1`). Only messages
    /// from outside the UI are recorded: background task and stream results, [`MsgSender`] sends,
    /// timers ([`Command::after`], [`App::every`]) and `on_window_closed`. Messages from widgets and
    /// [`Command::Msg`] follow from the recorded input and are re-derived on replay.
    ///
    /// `encode` returns `None` for a message that should not be recorded. `decode` must invert
    /// `encode`; replay ([`Runtime::inject_msg`], `hey_test::TestApp::replay`) dispatches the
    /// decoded message at its recorded time. Any text works (one line per message is not required:
    /// the session file escapes it), e.g. a small hand-written format or `serde_json`.
    pub fn record_messages(
        mut self,
        encode: impl Fn(&Msg) -> Option<String> + 'static,
        decode: impl Fn(&str) -> Option<Msg> + 'static,
    ) -> Self {
        self.codec = Some(MsgCodec { encode: Box::new(encode), decode: Box::new(decode) });
        self
    }

    /// Sets the message handler.
    pub fn update(mut self, f: impl FnMut(&mut M, Msg) -> Command<Msg> + 'static) -> Self {
        self.update = Some(Box::new(f));
        self
    }

    /// Sets the view function.
    pub fn view(mut self, f: impl Fn(&M) -> Vec<View<Msg>> + 'static) -> Self {
        self.view = Some(Box::new(f));
        self
    }

    /// View of every extra window (opened with `Command::open_window`), chosen by its key. All
    /// windows share one model and one `update`; `view` stays the view of `MAIN_WINDOW`.
    pub fn window_view(mut self, f: impl Fn(WindowKey, &M) -> Vec<View<Msg>> + 'static) -> Self {
        self.window_view = Some(Box::new(f));
        self
    }

    /// Message sent when the user closes an extra window, so the model can forget it.
    /// Not sent for windows closed with `Command::close_window`.
    pub fn on_window_closed(mut self, f: impl Fn(WindowKey) -> Msg + 'static) -> Self {
        self.on_window_closed = Some(Box::new(f));
        self
    }

    /// Sets the theme.
    pub fn theme(mut self, theme: Theme) -> Self {
        self.theme = theme;
        self
    }

    /// Follow the system appearance (dark/light, high contrast, reduced motion) instead of the fixed theme.
    pub fn auto_theme(mut self, on: bool) -> Self {
        self.auto_theme = on;
        self
    }

    /// Load theme `id` from a `themes.json`-format file and reload it whenever the file changes (hot reload).
    /// A failed initial load keeps the `theme`; a failed reload keeps the current theme.
    /// While watching, the loop wakes every 250 ms to check the file's modification time.
    pub fn watch_theme(mut self, path: impl Into<PathBuf>, id: impl Into<String>) -> Self {
        self.theme_file = Some((path.into(), id.into()));
        self
    }

    /// Add a font file; the order defines the fallback chain. Without any, the embedded Onest
    /// font is used. The OS emoji, symbol and CJK fonts follow these unless
    /// [`system_fonts(false)`](Self::system_fonts).
    pub fn font(mut self, path: impl Into<PathBuf>) -> Self {
        self.fonts.push(path.into());
        self
    }

    /// Append the OS fallback fonts for emoji, symbols and CJK
    /// ([`hey_text::system_fallback_paths`]) to the font chain (default `true`). They load lazily,
    /// on the first character the app fonts lack. Turn off for byte-identical output across
    /// machines, e.g. in golden tests.
    pub fn system_fonts(mut self, on: bool) -> Self {
        self.system_fonts = on;
        self
    }

    /// Sets the main window settings.
    ///
    /// The window is cleared to the theme's `palette.desktop`, so it follows theme changes; a `clear`
    /// other than the [`WindowConfig::default`] one is kept instead.
    pub fn window(mut self, cfg: WindowConfig) -> Self {
        self.clear_explicit = cfg.clear != WindowConfig::default().clear;
        self.window = cfg;
        self
    }

    /// Wait for vertical sync on the GPU backend (default `true`; `HEY_VSYNC=0|1` overrides).
    pub fn vsync(mut self, on: bool) -> Self {
        self.window.vsync = on;
        self
    }

    /// Sets the main window title.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.window.title = title.into();
        self
    }

    /// Smallest logical size the user can resize the main window to.
    pub fn min_size(mut self, width: f64, height: f64) -> Self {
        self.window.min_size = Some((width, height));
        self
    }

    /// Turns procedural UI sound cues on and routes every cue through `f`; a `Some` result is
    /// sent to `update` (for example to render it with `SoundSynth` or forward it to an audio
    /// backend). Cues are still dropped under OS mute ([`Runtime::set_os_muted`]) and reduced motion.
    pub fn on_sound(mut self, f: impl Fn(SoundCue) -> Option<Msg> + 'static) -> Self {
        self.on_sound = Some(Box::new(f));
        self
    }

    /// Command run at startup (e.g. the initial load).
    pub fn init(mut self, cmd: Command<Msg>) -> Self {
        self.init = cmd;
        self
    }

    /// Build the runtime without a window (for tests and embedding).
    pub fn build(self) -> Result<Runtime<M, Msg>, Error> {
        let update = self.update.ok_or(Error::MissingCallback("update"))?;
        let view = self.view.ok_or(Error::MissingCallback("view"))?;
        let mut fonts = Fonts::new();
        let mut chain: Vec<FontId> = Vec::new();
        for p in &self.fonts {
            chain.push(fonts.add_file(p).map_err(|e| Error::Font { path: Some(p.clone()), message: format!("{e:?}") })?);
        }
        if chain.is_empty() {
            // Default font is Onest (OFL, Cyrillic), embedded into the binary.
            chain.push(fonts.add_bytes(DEFAULT_FONT).map_err(|e| Error::Font { path: None, message: format!("{e:?}") })?);
        }
        if self.system_fonts {
            chain.extend(fonts.add_system_fallbacks());
        }
        let sink = MsgSink::new();
        let watch = self.theme_file.map(|(path, id)| ThemeWatch::new(path, id));
        let theme = watch.as_ref().and_then(|w| w.load().ok()).unwrap_or(self.theme);
        let mut ui = Ui::new(theme, Arc::new(fonts), chain.clone(), sink.clone());
        ui.set_sound(self.on_sound.is_some());
        let (tx, rx) = mpsc::channel();
        let tt = self.time_travel.map(|(clone, label)| TimeTravel {
            history: vec![("init".to_string(), clone(&self.model))],
            cursor: 0,
            clone,
            label,
        });
        let mut rt = Runtime {
            tt,
            model: self.model,
            update,
            view,
            window_view: self.window_view,
            on_window_closed: self.on_window_closed,
            chain,
            parked: HashMap::new(),
            devlog: Vec::new(),
            current: MAIN_WINDOW,
            opened: Vec::new(),
            closed: Vec::new(),
            ui,
            sink,
            tx,
            rx,
            in_flight: Arc::new(AtomicUsize::new(0)),
            size: Size::new(0.0, 0.0),
            clear: self.clear_explicit.then_some(self.window.clear),
            auto_theme: self.auto_theme,
            watch,
            last_tick: std::time::Instant::now(),
            dirty: true,
            waker: Arc::new(OnceLock::new()),
            redraw: Arc::new(AtomicBool::new(false)),
            timers: self.every.into_iter().map(|(p, f)| Timer::Every(Instant::now() + p, p, f)).collect(),
            acc: RuntimeStats::default(),
            last_stats: RuntimeStats::default(),
            clock: Duration::ZERO,
            codec: self.codec,
            started: self.started,
            first_frame: None,
            captured: None,
            replaying: false,
            on_sound: self.on_sound,
        };
        rt.run_command(self.init);
        rt.rebuild();
        Ok(rt)
    }

    /// Opens the window and runs the app until it closes.
    pub fn run(self) -> Result<(), Error> {
        let cfg = WindowConfig {
            title: self.window.title.clone(),
            size: self.window.size,
            clear: if self.clear_explicit { self.window.clear } else { self.theme.palette.desktop },
            vsync: self.window.vsync,
            min_size: self.window.min_size,
        };
        let rt = self.build()?;
        crate::run(cfg, rt)
    }
}

/// Polls a theme file's modification time.
struct ThemeWatch {
    path: PathBuf,
    id: String,
    seen: Option<std::time::SystemTime>,
    checked: std::time::Instant,
}

impl ThemeWatch {
    const INTERVAL: std::time::Duration = std::time::Duration::from_millis(250);

    fn new(path: PathBuf, id: String) -> Self {
        let seen = Self::mtime(&path);
        ThemeWatch { path, id, seen, checked: std::time::Instant::now() }
    }

    fn mtime(path: &std::path::Path) -> Option<std::time::SystemTime> {
        std::fs::metadata(path).and_then(|m| m.modified()).ok()
    }

    fn next_check(&self) -> Instant {
        self.checked + Self::INTERVAL
    }

    fn load(&self) -> Result<Theme, hey_style::ThemeError> {
        Theme::from_file(&self.path, &self.id)
    }

    /// A new theme if the file changed since the last check and parses.
    fn changed(&mut self) -> Option<Theme> {
        if self.checked.elapsed() < Self::INTERVAL {
            return None;
        }
        self.checked = std::time::Instant::now();
        let m = Self::mtime(&self.path)?;
        if self.seen == Some(m) {
            return None;
        }
        self.seen = Some(m);
        self.load().ok()
    }
}

/// Per-frame diagnostics of the MVU runtime, from [`Runtime::stats`].
///
/// Covers the work done since the previous frame: messages handled by `update`, the time spent in
/// `update`, in `view` plus reconcile, and in the shell `tick`, then the [`FrameStats`] of the
/// frame itself (layout, paint, display-list command counts).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RuntimeStats {
    /// Messages run through `update`.
    pub messages: usize,
    /// Time spent in `update`.
    pub update: Duration,
    /// Time spent in `view` and `Ui::reconcile` (0 when the frame reused the previous view).
    pub view: Duration,
    /// Time spent in `tick` (timers, background results, theme watch, animations); includes the
    /// `update` calls it triggered.
    pub tick: Duration,
    /// Layout, paint and display-list counts of the frame.
    pub frame: FrameStats,
    /// Time from [`App::new`] until the shell presented the first frame (cold start).
    /// `None` until then, and in headless runs that never present a frame.
    pub first_frame: Option<Duration>,
}

/// App runtime: implements `ShellApp`.
pub struct Runtime<M, Msg: Send + 'static> {
    tt: Option<TimeTravel<M, Msg>>,
    model: M,
    update: UpdateFn<M, Msg>,
    view: ViewFn<M, Msg>,
    window_view: Option<WindowViewFn<M, Msg>>,
    on_window_closed: Option<ClosedFn<Msg>>,
    chain: Vec<FontId>,
    /// `Ui` of every window except the focused one; `focus_window` swaps it with `ui`.
    parked: HashMap<WindowKey, Ui<Msg>>,
    current: WindowKey,
    opened: Vec<(WindowKey, WindowConfig)>,
    closed: Vec<WindowKey>,
    /// `Ui` of the focused window (`MAIN_WINDOW` until the shell focuses another one).
    pub ui: Ui<Msg>,
    sink: MsgSink<Msg>,
    tx: mpsc::Sender<Msg>,
    rx: mpsc::Receiver<Msg>,
    in_flight: Arc<AtomicUsize>,
    size: Size,
    /// Background set through `App::window`; `None` follows the theme (`palette.desktop`).
    clear: Option<hey_core::Color>,
    auto_theme: bool,
    watch: Option<ThemeWatch>,
    last_tick: std::time::Instant,
    dirty: bool,
    /// Set once by the shell (`set_waker`); shared with every [`MsgSender`].
    waker: Arc<OnceLock<Waker>>,
    /// Set by [`MsgSender::request_redraw`], cleared by `tick`.
    redraw: Arc<AtomicBool>,
    timers: Vec<Timer<Msg>>,
    /// Work since the last frame; moved to `last_stats` by `frame`.
    acc: RuntimeStats,
    last_stats: RuntimeStats,
    /// Offset added to the wall clock for timers; moved forward by [`Runtime::advance_clock`].
    clock: Duration,
    codec: Option<MsgCodec<Msg>>,
    /// When the `App` was created; see [`RuntimeStats::first_frame`].
    started: Instant,
    /// Set once by the first `presented` call.
    first_frame: Option<Duration>,
    /// Encoded external messages since the last `take_recorded_msgs`, while recording.
    captured: Option<Vec<String>>,
    /// Drop external messages: a replay supplies them from the recording.
    replaying: bool,
    /// Sound cue router from [`App::on_sound`].
    on_sound: Option<SoundFn<Msg>>,
    /// DevTools Studio input log: `(history length before the event, logical event)`.
    devlog: Vec<(usize, UiEvent)>,
}

impl<M: 'static, Msg: Send + 'static> Runtime<M, Msg> {
    /// The current model.
    pub fn model(&self) -> &M {
        &self.model
    }

    fn views_for(&self, key: WindowKey) -> Vec<View<Msg>> {
        match (key, &self.window_view) {
            (MAIN_WINDOW, _) => (self.view)(&self.model),
            (key, Some(f)) => f(key, &self.model),
            (_, None) => Vec::new(),
        }
    }

    fn rebuild(&mut self) {
        let start = Instant::now();
        let views = self.views_for(self.current);
        let root = self.ui.root();
        self.ui.reconcile(root, views);
        let keys: Vec<WindowKey> = self.parked.keys().copied().collect();
        for key in keys {
            let views = self.views_for(key);
            if let Some(ui) = self.parked.get_mut(&key) {
                let root = ui.root();
                ui.reconcile(root, views);
            }
        }
        self.dirty = false;
        self.acc.view += start.elapsed();
    }

    /// Makes `key` the window that `ui` and the `ShellApp` methods refer to. Unknown keys are ignored.
    fn focus(&mut self, key: WindowKey) {
        if key == self.current {
            return;
        }
        if let Some(next) = self.parked.remove(&key) {
            let prev = std::mem::replace(&mut self.ui, next);
            self.parked.insert(self.current, prev);
            self.current = key;
        }
    }

    fn open_window(&mut self, key: WindowKey, cfg: WindowConfig) {
        if key == MAIN_WINDOW || key == self.current || self.parked.contains_key(&key) || self.window_view.is_none() {
            return;
        }
        let mut ui = Ui::new(self.ui.env.theme.clone(), self.ui.env.fonts.clone(), self.chain.clone(), self.sink.clone());
        ui.set_scale(self.ui.scale());
        ui.set_sound(self.on_sound.is_some());
        self.parked.insert(key, ui);
        self.opened.push((key, cfg));
        self.dirty = true;
    }

    fn close_window(&mut self, key: WindowKey) {
        if key == MAIN_WINDOW {
            return;
        }
        self.focus(MAIN_WINDOW);
        if self.parked.remove(&key).is_some() {
            self.closed.push(key);
        }
    }

    /// Number of open windows, the main one included.
    pub fn window_count(&self) -> usize {
        1 + self.parked.len()
    }

    fn run_command(&mut self, cmd: Command<Msg>) {
        match cmd {
            Command::None => {}
            Command::Msg(m) => self.sink.send(m),
            Command::Batch(v) => v.into_iter().for_each(|c| self.run_command(c)),
            Command::OpenWindow(key, cfg) => self.open_window(key, cfg),
            Command::CloseWindow(key) => self.close_window(key),
            Command::Task(job) => self.spawn(move |tx| {
                tx.send(job());
            }),
            Command::Stream(job) => self.spawn(job),
            Command::After(delay, msg) => self.timers.push(Timer::Once(self.now() + delay, msg)),
        }
    }

    /// Runs `job` on a new thread with a sender; counted in `in_flight` until it returns.
    fn spawn(&mut self, job: impl FnOnce(MsgSender<Msg>) + Send + 'static) {
        let tx = self.sender();
        let n = self.in_flight.clone();
        n.fetch_add(1, Ordering::SeqCst);
        std::thread::spawn(move || {
            job(tx.clone());
            n.fetch_sub(1, Ordering::SeqCst);
            tx.wake(); // let the loop notice the task is done (`pending` may change)
        });
    }

    /// A thread-safe handle that sends messages into this app and wakes the event loop.
    /// Messages sent before the window exists are delivered on the first `tick`/`poll`.
    pub fn sender(&self) -> MsgSender<Msg> {
        MsgSender { tx: self.tx.clone(), waker: self.waker.clone(), redraw: self.redraw.clone() }
    }

    /// Fires every timer that is due at `now`; `true` if any fired.
    fn fire_timers(&mut self, now: Instant) -> bool {
        if !self.timers.iter().any(|t| t.due() <= now) {
            return false;
        }
        let mut keep = Vec::with_capacity(self.timers.len());
        for t in std::mem::take(&mut self.timers) {
            match t {
                Timer::Once(at, msg) if at <= now => self.external(msg),
                Timer::Every(at, p, f) if at <= now => {
                    self.external(f());
                    // Skip missed periods instead of firing a burst after a stall.
                    let mut next = at + p;
                    if next <= now {
                        next = now + p;
                    }
                    keep.push(Timer::Every(next, p, f));
                }
                t => keep.push(t),
            }
        }
        // Timers added by commands while firing (none here: sink only queues) are kept too.
        keep.append(&mut self.timers);
        self.timers = keep;
        true
    }

    /// Run all pending messages through `update`; `true` if anything was processed.
    pub fn pump(&mut self) -> bool {
        let mut any = false;
        loop {
            let msgs = self.sink.drain();
            if msgs.is_empty() {
                break;
            }
            any = true;
            for m in msgs {
                if self.tt.as_ref().is_some_and(TimeTravel::rewound) {
                    continue; // history is read-only while rewound
                }
                let label = self.tt.as_ref().map(|t| (t.label)(&m));
                let start = Instant::now();
                let cmd = (self.update)(&mut self.model, m);
                self.acc.update += start.elapsed();
                self.acc.messages += 1;
                if let (Some(t), Some(label)) = (&mut self.tt, label) {
                    t.history.push((label, (t.clone)(&self.model)));
                    if t.history.len() > HISTORY_CAP {
                        t.history.remove(0);
                    }
                    t.cursor = t.history.len() - 1;
                }
                self.run_command(cmd);
            }
        }
        if any {
            self.dirty = true;
        }
        any
    }

    /// Tells every window's UI whether the OS output is muted; muted UIs post no sound cues.
    pub fn set_os_muted(&mut self, muted: bool) {
        self.ui.set_os_muted(muted);
        for ui in self.parked.values_mut() {
            ui.set_os_muted(muted);
        }
    }

    /// Sends the focused window's pending sound cues through the [`App::on_sound`] router.
    fn route_sound(&mut self) {
        let Some(f) = &self.on_sound else { return };
        let cues = self.ui.drain_sound_cues();
        for cue in cues {
            if let Some(m) = f(cue) {
                self.sink.send(m);
                self.dirty = true;
            }
        }
    }

    /// Number of recorded messages (0 without `App::time_travel`).
    pub fn history_len(&self) -> usize {
        self.tt.as_ref().map_or(0, |t| t.history.len() - 1)
    }

    /// Shown position: `0` is the initial model, `history_len()` is live.
    pub fn history_cursor(&self) -> usize {
        self.tt.as_ref().map_or(0, |t| t.cursor)
    }

    /// Jumps to snapshot `index` (clamped) and marks the view for rebuild. No `update` runs and no
    /// command is started. `false` without time travel or when nothing changed.
    pub fn seek(&mut self, index: usize) -> bool {
        let Some(t) = &mut self.tt else { return false };
        let index = index.min(t.history.len() - 1);
        if index == t.cursor {
            return false;
        }
        t.cursor = index;
        self.model = (t.clone)(&t.history[index].1);
        let note = t.note();
        for ui in self.parked.values_mut() {
            ui.set_note(note.clone());
        }
        self.ui.set_note(note);
        self.dirty = true;
        true
    }

    /// Hotkey-style move; see [`Seek`].
    pub fn time_travel_seek(&mut self, to: Seek) -> bool {
        let Some(t) = &self.tt else { return false };
        let target = match to {
            Seek::Back => t.cursor.saturating_sub(1),
            Seek::Forward => t.cursor + 1,
            Seek::Start => 0,
            Seek::Live => usize::MAX,
        };
        self.seek(target)
    }

    /// Build a frame for the `size` area (physical pixels).
    pub fn frame(&mut self, size: Size) -> DisplayList {
        self.size = size;
        if self.dirty {
            self.rebuild();
        }
        if self.ui.studio_enabled() {
            self.ui.set_studio_history(self.history_len(), self.history_cursor());
        }
        let list = self.ui.paint(size);
        // Morph snaps are posted while painting; they reach `update` on the next pump.
        self.route_sound();
        self.last_stats = RuntimeStats { frame: self.ui.stats(), ..std::mem::take(&mut self.acc) };
        list
    }

    /// Diagnostics of the last [`frame`](Self::frame): the MVU work since the frame before it and
    /// the frame's own layout/paint timings and command counts. All zero before the first frame.
    pub fn stats(&self) -> RuntimeStats {
        RuntimeStats { first_frame: self.first_frame, ..self.last_stats }
    }

    /// Collect the results of background tasks.
    pub fn poll(&mut self) -> bool {
        let mut got = false;
        while let Ok(m) = self.rx.try_recv() {
            self.external(m);
            got = true;
        }
        got | self.pump()
    }

    /// Queue a message from outside the UI (task, timer, other thread, window close): recorded
    /// while a session recording runs, dropped while a replay runs.
    fn external(&mut self, m: Msg) {
        if self.replaying {
            return;
        }
        if let (Some(buf), Some(c)) = (&mut self.captured, &self.codec) {
            if let Some(s) = (c.encode)(&m) {
                buf.push(s);
            }
        }
        self.sink.send(m);
    }

    /// Replay mode: while on, results of background tasks, [`MsgSender`] sends, timers and
    /// `on_window_closed` are dropped, because the recording replays them through
    /// [`inject_msg`](Self::inject_msg). Tasks still run; only their messages are discarded.
    pub fn set_replaying(&mut self, on: bool) {
        self.replaying = on;
    }

    /// Decode a recorded message with the [`App::record_messages`] codec and run it through
    /// `update`. `false` if there is no codec or `decode` rejects the text.
    pub fn inject_msg(&mut self, encoded: &str) -> bool {
        let Some(m) = self.codec.as_ref().and_then(|c| (c.decode)(encoded)) else {
            return false;
        };
        self.sink.send(m);
        self.pump();
        true
    }

    /// Timer time: the wall clock plus the [`advance_clock`](Self::advance_clock) offset.
    fn now(&self) -> Instant {
        Instant::now() + self.clock
    }

    /// Moves the timer clock forward by `d` without waiting, so [`Command::after`] and
    /// [`App::every`] timers fire deterministically in tests: the next `tick` fires every timer
    /// due by then (an `every` timer fires once, skipping missed periods). Animations keep real time.
    pub fn advance_clock(&mut self, d: Duration) {
        self.clock += d;
    }

    /// Background tasks ([`Command::perform`], [`Command::stream`]) that have not returned yet.
    pub fn tasks_in_flight(&self) -> usize {
        self.in_flight.load(Ordering::SeqCst)
    }

    fn tick_inner(&mut self) -> bool {
        let fired = self.fire_timers(self.now());
        let mut redraw = self.poll() | fired | self.redraw.swap(false, Ordering::SeqCst);
        if let Some(t) = self.watch.as_mut().and_then(ThemeWatch::changed) {
            for ui in self.parked.values_mut() {
                ui.set_theme(t.clone());
            }
            self.ui.set_theme(t);
            self.dirty = true;
            redraw = true;
        }
        // Frame-independent animation time; capped so a long idle gap does not skip a transition.
        let now = std::time::Instant::now();
        let dt = now.duration_since(self.last_tick).as_secs_f32() * 1000.0;
        self.last_tick = now;
        if self.ui.animating() {
            self.ui.tick(dt.min(50.0));
            redraw = true;
        }
        for ui in self.parked.values_mut().filter(|u| u.animating()) {
            ui.tick(dt.min(50.0));
            redraw = true;
        }
        redraw
    }
}

/// Whether the DevTools Studio is compiled in: debug builds, or release builds with the
/// `devtools` feature.
pub const DEVTOOLS: bool = cfg!(debug_assertions) || cfg!(feature = "devtools");

/// Most input events the DevTools log keeps for test generation.
const DEVLOG_CAP: usize = 10_000;

/// Most labels a generated test asserts.
const CODEGEN_LABELS: usize = 6;

impl<M: 'static, Msg: Send + 'static> Runtime<M, Msg> {
    /// Opens or closes the DevTools Studio (and the inspector under it), as `Ctrl+Shift+F10`
    /// does. `false` when the studio is not compiled in (see [`DEVTOOLS`]).
    pub fn set_devtools(&mut self, on: bool) -> bool {
        if !DEVTOOLS {
            return false;
        }
        self.ui.set_inspector(on);
        self.ui.set_studio(on);
        self.dirty = true;
        true
    }

    fn log_event(&mut self, ev: &UiEvent) {
        let scale = self.ui.scale() as f32;
        let s = |p: hey_core::Point| hey_core::Point::new(p.x / scale, p.y / scale);
        let logical = match ev {
            UiEvent::PointerMove { pos } => UiEvent::PointerMove { pos: s(*pos) },
            UiEvent::PointerDown { pos, button } => UiEvent::PointerDown { pos: s(*pos), button: *button },
            UiEvent::PointerUp { pos, button } => UiEvent::PointerUp { pos: s(*pos), button: *button },
            UiEvent::Wheel { pos, dx, dy } => UiEvent::Wheel { pos: s(*pos), dx: dx / scale, dy: dy / scale },
            UiEvent::KeyDown { .. } | UiEvent::KeyUp { .. } | UiEvent::Text(_) | UiEvent::PointerLeave => ev.clone(),
            _ => return,
        };
        // Input aimed at the studio panel is not part of the app's interaction.
        let pos = match &logical {
            UiEvent::PointerMove { pos }
            | UiEvent::PointerDown { pos, .. }
            | UiEvent::PointerUp { pos, .. }
            | UiEvent::Wheel { pos, .. } => Some(*pos),
            _ => None,
        };
        if let (Some(p), Some(l)) = (pos, self.ui.studio_layout()) {
            if l.panel.contains(p) {
                return;
            }
        }
        self.devlog.push((self.history_len(), logical));
        if self.devlog.len() > DEVLOG_CAP {
            self.devlog.drain(..DEVLOG_CAP / 10);
        }
    }

    /// A `hey-test` `#[test]` named `name` that replays the input recorded up to the shown
    /// time-travel snapshot through the runtime built by `app_expr` (e.g. `build_app()`) and
    /// asserts up to six accessibility labels that are unique and visible now.
    pub fn devtools_test(&self, name: &str, app_expr: &str) -> String {
        let scale = self.ui.scale() as f32;
        let size = (self.size.w / scale, self.size.h / scale);
        let mut g = hey_widgets::TestCodegen::new(name, app_expr, size);
        let (len, cursor) = (self.history_len(), self.history_cursor());
        for (at, ev) in &self.devlog {
            if cursor == len || *at < cursor {
                g.event(ev);
            }
        }
        let view = hey_core::Rect::new(0.0, 0.0, size.0, size.1);
        let tree = self.ui.a11y_tree();
        let mut n = 0;
        for node in &tree.nodes {
            let (r, label) = (node.rect, node.a11y.label.as_str());
            let visible = r.w > 0.0 && r.h > 0.0 && view.contains(hey_core::Point::new(r.x + r.w * 0.5, r.y + r.h * 0.5));
            let unique = tree.nodes.iter().filter(|o| o.a11y.label == label).count() == 1;
            if n < CODEGEN_LABELS && !label.trim().is_empty() && visible && unique {
                g.expect_label(label);
                n += 1;
            }
        }
        g.render()
    }

    /// Directory DevTools exports go to: `$HEY_DEVTOOLS_DIR`, else `target/hey-devtools`.
    pub fn devtools_dir() -> std::path::PathBuf {
        std::env::var_os("HEY_DEVTOOLS_DIR")
            .map_or_else(|| std::path::PathBuf::from("target").join("hey-devtools"), std::path::PathBuf::from)
    }

    fn devtools_write(name: &str, text: &str) -> String {
        let dir = Self::devtools_dir();
        let path = dir.join(name);
        match std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, text)) {
            Ok(()) => format!("Wrote {}", path.display()),
            Err(e) => format!("{}: {e}", path.display()),
        }
    }

    /// Performs the studio panel's requests. `true` when something changed.
    fn studio_actions(&mut self) -> bool {
        let actions = self.ui.take_studio_actions();
        let any = !actions.is_empty();
        for a in actions {
            match a {
                StudioAction::ThemeChanged => {
                    let t = self.ui.env.theme.clone();
                    for ui in self.parked.values_mut() {
                        ui.set_theme(t.clone());
                    }
                    self.dirty = true;
                }
                StudioAction::Seek(i) => {
                    self.seek(i);
                }
                StudioAction::ExportTheme => {
                    let status = match self.ui.export_studio_theme("studio") {
                        Some(json) => Self::devtools_write("themes.json", &json),
                        None => "Studio is closed".into(),
                    };
                    self.ui.set_studio_status(status);
                }
                StudioAction::GenerateTest => {
                    let code = self.devtools_test("recorded_interaction", "build_app()");
                    let status = Self::devtools_write("recorded_test.rs", &code);
                    self.ui.set_studio_status(status);
                }
                _ => {}
            }
        }
        any
    }
}

impl<M: 'static, Msg: Send + 'static> ShellApp for Runtime<M, Msg> {
    fn focus_window(&mut self, key: WindowKey) {
        self.focus(key);
    }

    fn take_new_windows(&mut self) -> Vec<(WindowKey, WindowConfig)> {
        std::mem::take(&mut self.opened)
    }

    fn take_closed_windows(&mut self) -> Vec<WindowKey> {
        std::mem::take(&mut self.closed)
    }

    fn record_messages(&mut self, on: bool) -> bool {
        self.captured = (on && self.codec.is_some()).then(Vec::new);
        self.captured.is_some()
    }

    fn take_recorded_msgs(&mut self) -> Vec<String> {
        self.captured.as_mut().map(std::mem::take).unwrap_or_default()
    }

    fn window_closed(&mut self, key: WindowKey) {
        self.focus(MAIN_WINDOW);
        if self.parked.remove(&key).is_some() {
            if let Some(msg) = self.on_window_closed.as_ref().map(|f| f(key)) {
                self.external(msg);
            }
        }
    }

    fn presented(&mut self) {
        if self.first_frame.is_none() {
            let t = self.started.elapsed();
            self.first_frame = Some(t);
            tracing::info!(first_frame_ms = t.as_secs_f64() * 1000.0, "first frame presented");
        }
    }

    fn draw(&mut self, viewport: Viewport, list: &mut DisplayList) {
        self.ui.set_scale(viewport.scale);
        let was = self.ui.animating();
        *list = self.frame(Size::new(viewport.width as f32, viewport.height as f32));
        if !was {
            // A crossfade that starts in this frame is timed from now.
            self.last_tick = std::time::Instant::now();
        }
    }

    fn event(&mut self, ev: UiEvent) -> bool {
        if DEVTOOLS {
            self.log_event(&ev);
        }
        let handled = self.ui.event(&ev);
        let studio = self.ui.studio_enabled() && self.studio_actions();
        self.route_sound();
        handled | studio | self.pump()
    }

    fn appearance_changed(&mut self, a: hey_style::Appearance) -> bool {
        if !self.auto_theme {
            // The theme is fixed by the app, but the user's text scale still applies.
            let factor = a.text_scale as f32 / 100.0;
            let scaled = self.ui.env.theme.clone().with_text_scale(factor);
            if scaled.text_scale == self.ui.env.theme.text_scale {
                return false;
            }
            for ui in self.parked.values_mut() {
                ui.set_theme(scaled.clone());
            }
            self.ui.set_theme(scaled);
            self.dirty = true;
            return true;
        }
        let t = Theme::for_appearance(a);
        for ui in self.parked.values_mut() {
            ui.set_theme(t.clone());
        }
        self.ui.set_theme(t);
        self.dirty = true;
        true
    }

    fn inspector_key(&mut self, snapshot: bool) -> bool {
        if snapshot {
            self.ui.inspector_snapshot()
        } else {
            let on = !self.ui.inspector_enabled();
            self.ui.set_inspector(on);
            if DEVTOOLS {
                self.ui.set_studio(on);
            }
            true
        }
    }

    fn time_travel_key(&mut self, to: Seek) -> bool {
        self.time_travel_seek(to)
    }

    fn clear_color(&self) -> Option<hey_core::Color> {
        Some(self.clear.unwrap_or(self.ui.env.theme.palette.desktop))
    }

    fn titlebar_dark(&self) -> Option<bool> {
        let bg = self.ui.env.theme.palette.desktop;
        // Rec. 601 luma of the desktop color.
        let luma = 0.299 * bg.r as f32 + 0.587 * bg.g as f32 + 0.114 * bg.b as f32;
        Some(luma < 128.0)
    }

    fn fonts(&self) -> Option<Arc<Fonts>> {
        Some(self.ui.env.fonts.clone())
    }

    fn images(&self) -> Option<Arc<hey_draw::ImageStore>> {
        Some(self.ui.env.icons.borrow().images())
    }

    fn ime_cursor_area(&self) -> Option<hey_core::Rect> {
        self.ui.ime_area()
    }

    fn a11y_tree(&mut self) -> Option<hey_widgets::A11yTree> {
        let mut t = self.ui.a11y_tree();
        let s = self.ui.scale() as f32;
        for n in &mut t.nodes {
            n.rect = hey_core::Rect::new(n.rect.x * s, n.rect.y * s, n.rect.w * s, n.rect.h * s);
        }
        Some(t)
    }

    fn a11y_action(&mut self, action: hey_widgets::A11yAction) -> bool {
        let handled = self.ui.a11y_action(action);
        handled | self.pump()
    }

    fn tick(&mut self) -> bool {
        let start = Instant::now();
        let redraw = self.tick_inner();
        self.acc.tick += start.elapsed();
        redraw
    }

    fn pending(&self) -> bool {
        // With a waker installed, background threads wake the loop themselves; without one
        // (a custom host), fall back to polling while tasks run.
        let unwakeable = self.waker.get().is_none() && self.in_flight.load(Ordering::SeqCst) > 0;
        // Sound cues routed during paint leave messages in the sink for the next tick.
        self.ui.animating() || self.parked.values().any(Ui::animating) || unwakeable || !self.sink.is_empty()
    }

    fn set_waker(&mut self, waker: Waker) {
        let _ = self.waker.set(waker);
    }

    fn next_wake(&self) -> Option<Instant> {
        // Timers run on the shifted clock; the event loop waits on the wall clock.
        let timers = self.timers.iter().map(|t| t.due().checked_sub(self.clock).unwrap_or(t.due()));
        timers.chain(self.watch.as_ref().map(ThemeWatch::next_check)).min()
    }

    fn cursor(&self) -> hey_core::CursorIcon {
        self.ui.cursor()
    }
}
