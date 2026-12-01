// Copyright (c) Vitaly Golik (mjojo)

//! [`TestApp`]: drives a whole MVU [`Runtime`] headlessly — events, `update`, commands,
//! background tasks, timers and animations — and snapshots the result.

use hey_core::{Modifiers, MouseButton, Point, Rect, Size, UiEvent};
use hey_draw::DisplayList;
use hey_render_cpu::Framebuffer;
use hey_shell::{Runtime, RuntimeStats, ShellApp};
use std::path::Path;
use std::time::{Duration, Instant};

/// Animation step used by [`TestApp::settle`], in milliseconds.
const ANIM_STEP_MS: f32 = 16.0;
/// Upper bound on animation steps per settle, so a looping animation cannot hang a test.
const MAX_ANIM_STEPS: usize = 1000;

/// A [`Runtime`] with a fixed viewport, driven without a window.
///
/// Events go through the same path as in the shell (`Ui::event`, then `update` for every
/// emitted message). [`settle`](Self::settle) then runs the loop until it is idle: background
/// tasks finish, their messages are applied and animations end. Timers never fire on their own;
/// [`advance`](Self::advance) moves their clock, so timer tests do not sleep.
///
/// ```ignore
/// let rt = App::new(Model::default()).update(update).view(view).build()?;
/// let mut app = TestApp::new(rt, 400.0, 300.0);
/// app.click_label("Load");
/// assert!(app.model().task.is_loading());
/// app.settle();
/// assert_eq!(app.model().task, TaskState::Success(42));
/// app.screenshot(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden"), "loaded");
/// ```
pub struct TestApp<M: 'static, Msg: Send + 'static> {
    /// The driven runtime; its `ui` field gives access to the widget tree.
    pub rt: Runtime<M, Msg>,
    /// Viewport in physical pixels (equal to logical pixels at the default scale 1).
    pub viewport: Size,
    timeout: Duration,
}

impl<M: 'static, Msg: Send + 'static> TestApp<M, Msg> {
    /// Wraps `rt` with a `width` x `height` viewport, then settles it (runs `init` commands).
    pub fn new(rt: Runtime<M, Msg>, width: f32, height: f32) -> Self {
        let mut app = Self { rt, viewport: Size::new(width, height), timeout: Duration::from_secs(10) };
        app.settle();
        app
    }

    /// How long [`settle`](Self::settle) waits for background tasks before panicking (default 10 s).
    pub fn set_timeout(&mut self, timeout: Duration) {
        self.timeout = timeout;
    }

    pub fn model(&self) -> &M {
        self.rt.model()
    }

    /// Paints a frame and returns its diagnostics (see [`Runtime::stats`]): the counts cover
    /// everything since the previous frame, e.g. the messages of the last click.
    pub fn stats(&mut self) -> RuntimeStats {
        self.frame();
        self.rt.stats()
    }

    /// Rebuilds the view if the model changed and paints a frame.
    pub fn frame(&mut self) -> DisplayList {
        self.rt.frame(self.viewport)
    }

    /// Dispatches a raw event against the current frame and runs `update` for the messages it
    /// emits. Background work started by those messages is not awaited; call [`settle`](Self::settle).
    pub fn send(&mut self, ev: UiEvent) -> bool {
        self.frame();
        self.rt.event(ev)
    }

    /// Runs the loop until it is idle: delivers messages from background tasks (waiting for
    /// running tasks to return), applies them, and steps animations to their end. Panics after
    /// the timeout (see [`set_timeout`](Self::set_timeout)), e.g. for a stream that never returns.
    pub fn settle(&mut self) {
        let deadline = Instant::now() + self.timeout;
        loop {
            // Sampled before the tick: a task that returned has already sent its messages.
            let idle = self.rt.tasks_in_flight() == 0;
            self.rt.tick();
            for _ in 0..MAX_ANIM_STEPS {
                if !self.rt.ui.animating() {
                    break;
                }
                self.rt.ui.tick(ANIM_STEP_MS);
            }
            if idle && self.rt.tasks_in_flight() == 0 {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "TestApp::settle: {} background task(s) still running after {:?}",
                self.rt.tasks_in_flight(),
                self.timeout
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        self.frame();
    }

    /// Moves the timer clock forward by `d` and settles: every [`Command::after`] and
    /// [`App::every`] timer due by then fires (an `every` timer once, skipping missed periods).
    ///
    /// [`Command::after`]: hey_shell::Command::after
    /// [`App::every`]: hey_shell::App::every
    pub fn advance(&mut self, d: Duration) {
        self.rt.advance_clock(d);
        self.settle();
    }

    /// Logical rect of the first widget whose accessible label is `label`.
    pub fn find(&mut self, label: &str) -> Option<Rect> {
        self.frame();
        self.rt.ui.a11y_tree().nodes.into_iter().find(|n| n.a11y.label == label).map(|n| n.rect)
    }

    /// Clicks the centre of the widget labelled `label`. Panics if there is none.
    pub fn click_label(&mut self, label: &str) {
        let r = self.find(label).unwrap_or_else(|| panic!("TestApp: no widget labelled {label:?}"));
        self.click_at(Point::new(r.x + r.w * 0.5, r.y + r.h * 0.5));
    }

    pub fn click_at(&mut self, pos: Point) {
        self.send(UiEvent::PointerMove { pos });
        self.send(UiEvent::PointerDown { pos, button: MouseButton::Left });
        self.send(UiEvent::PointerUp { pos, button: MouseButton::Left });
    }

    pub fn type_text(&mut self, s: &str) {
        self.send(UiEvent::Text(s.into()));
    }

    pub fn key(&mut self, code: &str, mods: Modifiers) -> bool {
        self.send(UiEvent::KeyDown { code: code.into(), mods })
    }

    pub fn press(&mut self, code: &str) -> bool {
        self.key(code, Modifiers::default())
    }

    /// The current frame rendered with the CPU reference renderer (theme desktop background).
    pub fn render(&mut self) -> Framebuffer {
        self.frame();
        self.rt.ui.render(self.viewport)
    }

    /// FNV-1a hash of [`render`](Self::render): stable across platforms.
    pub fn frame_hash(&mut self) -> u64 {
        hey_core::fnv1a(&self.render().data)
    }

    /// Compares the frame with `<dir>/<name>.png`, like [`Harness::screenshot`](crate::Harness::screenshot).
    pub fn screenshot(&mut self, dir: impl AsRef<Path>, name: &str) {
        let fb = self.render();
        crate::compare_golden(&fb, dir.as_ref(), name);
    }
}
