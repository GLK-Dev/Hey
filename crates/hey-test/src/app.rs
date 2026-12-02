// Copyright (c) Vitaly Golik (mjojo)

//! [`TestApp`]: drives a whole MVU [`Runtime`] headlessly — events, `update`, commands,
//! background tasks, timers and animations — and snapshots the result.

use crate::ReplayMismatch;
use hey_core::{Entry, Modifiers, MouseButton, Point, Recording, Rect, Size, UiEvent};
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
    /// Simulated time in milliseconds, moved by [`advance`](Self::advance); timestamps recordings.
    clock_ms: u64,
    recording: Option<Recording>,
}

impl<M: 'static, Msg: Send + 'static> TestApp<M, Msg> {
    /// Wraps `rt` with a `width` x `height` viewport, then settles it (runs `init` commands).
    pub fn new(rt: Runtime<M, Msg>, width: f32, height: f32) -> Self {
        let mut app = Self { rt, viewport: Size::new(width, height), timeout: Duration::from_secs(10), clock_ms: 0, recording: None };
        app.settle();
        app
    }

    /// How long [`settle`](Self::settle) waits for background tasks before panicking (default 10 s).
    pub fn set_timeout(&mut self, timeout: Duration) {
        self.timeout = timeout;
    }

    /// The current model.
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
        if let Some(rec) = &mut self.recording {
            rec.push_event(self.clock_ms, ev.clone());
        }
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
            self.collect_msgs();
            for _ in 0..MAX_ANIM_STEPS {
                if !self.rt.ui.transitioning() {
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
        self.clock_ms += d.as_millis() as u64;
        self.rt.advance_clock(d);
        self.settle();
    }

    /// Starts recording a session: every event sent through the driver, plus the app messages
    /// that come from outside the UI (task results, timers, [`MsgSender`](hey_shell::MsgSender)
    /// sends), timestamped by [`advance`](Self::advance). Messages are only captured when the app
    /// was built with [`App::record_messages`](hey_shell::App::record_messages).
    pub fn start_recording(&mut self) {
        self.recording = Some(Recording::new());
        self.rt.record_messages(true);
    }

    /// Stops recording and returns the session (empty if recording was never started).
    pub fn stop_recording(&mut self) -> Recording {
        self.collect_msgs();
        self.rt.record_messages(false);
        self.recording.take().unwrap_or_default()
    }

    /// While recording, stores the current frame hash so a replay can verify it.
    pub fn checkpoint(&mut self) {
        if self.recording.is_some() {
            let h = self.frame_hash();
            if let Some(rec) = &mut self.recording {
                rec.push_hash(self.clock_ms, h);
            }
        }
    }

    fn collect_msgs(&mut self) {
        if let Some(rec) = &mut self.recording {
            for m in self.rt.take_recorded_msgs() {
                rec.push_msg(self.clock_ms, m);
            }
        }
    }

    /// Feeds a recording through the runtime at its original timing; every `hash` checkpoint must
    /// match the replayed frame, and the first difference is returned.
    ///
    /// While it runs, live messages from tasks, timers and other threads are dropped
    /// ([`Runtime::set_replaying`]) and the recorded `msg` entries are dispatched instead, so the
    /// result does not depend on network, disk or thread timing. Messages that arrive before the
    /// replay starts (e.g. `init` tasks settled by [`new`](Self::new)) are live; call
    /// `rt.set_replaying(true)` before [`new`](Self::new) if the recording covers them.
    ///
    /// Panics if a `msg` entry cannot be decoded (no [`App::record_messages`](hey_shell::App::record_messages)
    /// codec, or a codec that does not match the recording).
    pub fn replay(&mut self, rec: &Recording) -> Result<(), ReplayMismatch> {
        self.rt.set_replaying(true);
        let res = self.replay_entries(rec);
        self.rt.set_replaying(false);
        res
    }

    fn replay_entries(&mut self, rec: &Recording) -> Result<(), ReplayMismatch> {
        for (i, (ms, entry)) in rec.entries.iter().enumerate() {
            if *ms > self.clock_ms {
                self.advance(Duration::from_millis(*ms - self.clock_ms));
            }
            match entry {
                Entry::Event(ev) => {
                    if let UiEvent::Resize { width, height } = ev {
                        self.viewport = Size::new(*width as f32, *height as f32);
                    }
                    self.send(ev.clone());
                }
                Entry::Msg(m) => {
                    assert!(self.rt.inject_msg(m), "TestApp::replay: cannot decode message {m:?} (entry {i})");
                    self.settle();
                }
                Entry::Hash(want) => {
                    let got = self.frame_hash();
                    if got != *want {
                        return Err(ReplayMismatch { entry: i, ms: *ms, expected: *want, actual: got });
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Loads a recording file and [`replay`](Self::replay)s it.
    pub fn replay_file(&mut self, path: impl AsRef<Path>) -> Result<(), Box<dyn std::error::Error>> {
        let rec = Recording::load(path)?;
        Ok(self.replay(&rec)?)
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

    /// Moves the pointer to `pos` and clicks there.
    pub fn click_at(&mut self, pos: Point) {
        self.send(UiEvent::PointerMove { pos });
        self.send(UiEvent::PointerDown { pos, button: MouseButton::Left });
        self.send(UiEvent::PointerUp { pos, button: MouseButton::Left });
    }

    /// Types `s` into the focused widget.
    pub fn type_text(&mut self, s: &str) {
        self.send(UiEvent::Text(s.into()));
    }

    /// Presses key `code` with `mods`; `true` when the event was handled.
    pub fn key(&mut self, code: &str, mods: Modifiers) -> bool {
        self.send(UiEvent::KeyDown { code: code.into(), mods })
    }

    /// Presses key `code` without modifiers; `true` when the event was handled.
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
