// Copyright (c) Vitaly Golik (mjojo)

//! Deterministic agent driver (`AgentHost`), domain `ActionRegistry`, and accessibility/layout audit report.

use crate::error::AgentError;
use crate::tree::{role_name, SemanticNode, SemanticTree, TargetSelector};
use hey_core::{fnv1a, Modifiers, MouseButton, Point, Size, UiEvent};
use hey_shell::{Runtime, Seek, ShellApp};
use hey_test::{audit_layout, audit_tree, Issue, LayoutIssue, TestApp};
use hey_widgets::Ui;
use serde_json::{json, Value};
use std::collections::HashMap;

type ActionFactory<Msg> = Box<dyn Fn(&Value) -> Result<Msg, String> + Send + Sync>;

/// Named registry of application `Msg` constructors exposed to external AI agents (`dispatch_action`).
pub struct ActionRegistry<Msg> {
    entries: HashMap<String, (String, ActionFactory<Msg>)>,
}

impl<Msg> Default for ActionRegistry<Msg> {
    fn default() -> Self {
        Self { entries: HashMap::new() }
    }
}

impl<Msg> ActionRegistry<Msg> {
    /// Creates an empty action registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a zero-argument action factory with a human/agent description.
    pub fn register(&mut self, name: impl Into<String>, description: impl Into<String>, make: impl Fn() -> Msg + Send + Sync + 'static) {
        self.entries.insert(name.into(), (description.into(), Box::new(move |_| Ok(make()))));
    }

    /// Registers a parameterized JSON action factory.
    pub fn register_with_payload(
        &mut self,
        name: impl Into<String>,
        description: impl Into<String>,
        make: impl Fn(&Value) -> Result<Msg, String> + Send + Sync + 'static,
    ) {
        self.entries.insert(name.into(), (description.into(), Box::new(make)));
    }

    /// Instantiates `Msg` for `name` using `payload`.
    pub fn build(&self, name: &str, payload: &Value) -> Result<Msg, AgentError> {
        let Some((_, factory)) = self.entries.get(name) else {
            return Err(AgentError::ActionNotFound(name.to_owned()));
        };
        factory(payload).map_err(|reason| AgentError::InvalidActionPayload { action: name.to_owned(), reason })
    }

    /// Lists `(name, description)` pairs in deterministic sorted order.
    pub fn list(&self) -> Vec<(&str, &str)> {
        let mut out: Vec<(&str, &str)> = self.entries.iter().map(|(k, (d, _))| (k.as_str(), d.as_str())).collect();
        out.sort_by_key(|(k, _)| *k);
        out
    }
}

/// Combined accessibility (`audit_tree`) and layout (`audit_layout`) audit report.
#[derive(Clone, Debug)]
pub struct AuditReport {
    /// Accessibility tree findings (unnamed controls, small targets, focusability, focus order).
    pub a11y_issues: Vec<Issue>,
    /// Layout tree findings (clipping, sibling overlaps).
    pub layout_issues: Vec<LayoutIssue>,
}

impl AuditReport {
    /// `true` when both accessibility and layout checks pass with zero findings.
    pub fn passed(&self) -> bool {
        self.a11y_issues.is_empty() && self.layout_issues.is_empty()
    }

    /// Human-readable multi-line summary.
    pub fn summary(&self) -> String {
        if self.passed() {
            return "Audit passed: 0 accessibility issues, 0 layout issues.".to_owned();
        }
        let mut out =
            format!("Audit found {} accessibility issue(s) and {} layout issue(s):\n", self.a11y_issues.len(), self.layout_issues.len());
        for issue in &self.a11y_issues {
            out.push_str("- [a11y] ");
            out.push_str(&issue.to_string());
            out.push('\n');
        }
        for issue in &self.layout_issues {
            out.push_str("- [layout] ");
            out.push_str(&issue.to_string());
            out.push('\n');
        }
        out
    }

    /// Structured JSON representation of all findings.
    pub fn to_json(&self) -> Value {
        let a11y: Vec<Value> = self
            .a11y_issues
            .iter()
            .map(|i| {
                json!({
                    "node": i.node,
                    "role": role_name(i.role),
                    "label": i.label,
                    "message": i.to_string(),
                })
            })
            .collect();
        let layout: Vec<Value> = self
            .layout_issues
            .iter()
            .map(|i| {
                json!({
                    "rect": { "x": i.rect.x, "y": i.rect.y, "w": i.rect.w, "h": i.rect.h },
                    "message": i.to_string(),
                })
            })
            .collect();
        json!({
            "passed": self.passed(),
            "a11y_count": a11y.len(),
            "layout_count": layout.len(),
            "a11y_issues": a11y,
            "layout_issues": layout,
        })
    }
}

/// Time-travel navigation request for MVU runtimes configured with [`hey_shell::App::time_travel`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeTravelCmd {
    /// Jump to exact snapshot index (`0` = initial state).
    Step(usize),
    /// Step one message back.
    Back,
    /// Step one message forward.
    Forward,
    /// Rewind to initial snapshot (`0`).
    Start,
    /// Return to latest live state.
    Live,
}

/// Snapshot metadata returned by [`AgentHost::render_png`].
#[derive(Clone, Debug)]
pub struct FrameCapture {
    /// Encoded PNG image bytes rendered by the deterministic CPU backend.
    pub png: Vec<u8>,
    /// Deterministic FNV-1a hash of raw RGBA framebuffer pixels.
    pub frame_hash: u64,
    /// Frame width in physical pixels.
    pub width: u32,
    /// Frame height in physical pixels.
    pub height: u32,
}

/// Object-safe interface implemented by UI runtimes controllable by AI agents and MCP servers.
pub trait AgentHost {
    /// Recomputes layout/paint if needed and returns the current [`SemanticTree`].
    fn inspect_tree(&mut self) -> SemanticTree;

    /// Resolves `selector` and clicks the centre of the matched widget.
    fn click(&mut self, selector: &TargetSelector) -> Result<SemanticNode, AgentError>;

    /// Optionally clicks/focuses `selector`, types `text`, and optionally presses `Enter`.
    fn type_text(&mut self, selector: Option<&TargetSelector>, text: &str, submit: bool) -> Result<(), AgentError>;

    /// Sends a keyboard `KeyDown` + `KeyUp` pair.
    fn press_key(&mut self, code: &str, mods: Modifiers) -> bool;

    /// Dispatches a registered domain action by name.
    fn dispatch_action(&mut self, name: &str, payload: &Value) -> Result<(), AgentError>;

    /// Lists available domain actions `(name, description)`.
    fn list_actions(&self) -> Vec<(String, String)>;

    /// Renders the current frame via `Ui::render_png` and computes its deterministic FNV-1a pixel hash.
    fn render_png(&mut self) -> FrameCapture;

    /// Runs accessibility (`audit_tree`) and layout (`audit_layout`) checks on the current frame.
    fn audit_a11y(&mut self) -> AuditReport;

    /// Navigates MVU time-travel history, returning `(cursor, history_len)`.
    fn time_travel(&mut self, cmd: TimeTravelCmd) -> Result<(usize, usize), AgentError>;
}

/// Adapts a live [`Runtime`] + [`ActionRegistry`] to [`AgentHost`].
pub struct RuntimeAgent<'a, M: 'static, Msg: Send + 'static> {
    /// Underlying MVU runtime.
    pub rt: &'a mut Runtime<M, Msg>,
    /// Logical/physical viewport used when painting headless frames.
    pub viewport: Size,
    /// Optional domain action registry.
    pub actions: Option<&'a ActionRegistry<Msg>>,
}

impl<'a, M: 'static, Msg: Send + 'static> RuntimeAgent<'a, M, Msg> {
    /// Wraps `rt` with the given `viewport`.
    pub fn new(rt: &'a mut Runtime<M, Msg>, viewport: Size) -> Self {
        Self { rt, viewport, actions: None }
    }

    /// Attaches a domain [`ActionRegistry`] to this agent adapter.
    pub fn with_actions(mut self, actions: &'a ActionRegistry<Msg>) -> Self {
        self.actions = Some(actions);
        self
    }

    fn ensure_frame(&mut self) {
        self.rt.poll();
        let _ = self.rt.frame(self.viewport);
    }

    fn send_click_at(&mut self, pos: Point) {
        let _ = ShellApp::event(self.rt, UiEvent::PointerMove { pos });
        let _ = ShellApp::event(self.rt, UiEvent::PointerDown { pos, button: MouseButton::Left });
        let _ = ShellApp::event(self.rt, UiEvent::PointerUp { pos, button: MouseButton::Left });
        self.ensure_frame();
    }
}

impl<M: 'static, Msg: Send + 'static> AgentHost for RuntimeAgent<'_, M, Msg> {
    fn inspect_tree(&mut self) -> SemanticTree {
        self.ensure_frame();
        SemanticTree::from_ui(&self.rt.ui)
    }

    fn click(&mut self, selector: &TargetSelector) -> Result<SemanticNode, AgentError> {
        let tree = self.inspect_tree();
        let node = tree.resolve(selector)?.clone();
        if node.disabled {
            return Err(AgentError::DisabledTarget(selector.to_string()));
        }
        self.send_click_at(node.center());
        Ok(node)
    }

    fn type_text(&mut self, selector: Option<&TargetSelector>, text: &str, submit: bool) -> Result<(), AgentError> {
        if let Some(sel) = selector {
            let _ = self.click(sel)?;
        } else {
            self.ensure_frame();
        }
        if !text.is_empty() {
            let _ = ShellApp::event(self.rt, UiEvent::Text(text.to_owned()));
        }
        if submit {
            let mods = Modifiers::default();
            let _ = ShellApp::event(self.rt, UiEvent::KeyDown { code: "Enter".to_owned(), mods });
            let _ = ShellApp::event(self.rt, UiEvent::KeyUp { code: "Enter".to_owned(), mods });
        }
        self.ensure_frame();
        Ok(())
    }

    fn press_key(&mut self, code: &str, mods: Modifiers) -> bool {
        self.ensure_frame();
        let down = ShellApp::event(self.rt, UiEvent::KeyDown { code: code.to_owned(), mods });
        let up = ShellApp::event(self.rt, UiEvent::KeyUp { code: code.to_owned(), mods });
        self.ensure_frame();
        down || up
    }

    fn dispatch_action(&mut self, name: &str, payload: &Value) -> Result<(), AgentError> {
        let Some(reg) = self.actions else {
            return Err(AgentError::ActionNotFound(name.to_owned()));
        };
        let msg = reg.build(name, payload)?;
        let _ = self.rt.sender().send(msg);
        self.ensure_frame();
        Ok(())
    }

    fn list_actions(&self) -> Vec<(String, String)> {
        self.actions.map(|r| r.list().into_iter().map(|(k, d)| (k.to_owned(), d.to_owned())).collect()).unwrap_or_default()
    }

    fn render_png(&mut self) -> FrameCapture {
        self.ensure_frame();
        let fb = self.rt.ui.render(self.viewport);
        let frame_hash = fnv1a(&fb.data);
        let png = self.rt.ui.render_png(self.viewport);
        FrameCapture { png, frame_hash, width: fb.width, height: fb.height }
    }

    fn audit_a11y(&mut self) -> AuditReport {
        self.ensure_frame();
        audit_ui(&self.rt.ui)
    }

    fn time_travel(&mut self, cmd: TimeTravelCmd) -> Result<(usize, usize), AgentError> {
        let len = self.rt.history_len();
        if len == 0 && self.rt.history_cursor() == 0 {
            // Verify whether time travel is actually active by attempting a no-op seek(0).
            let moved = match cmd {
                TimeTravelCmd::Step(i) => self.rt.seek(i),
                TimeTravelCmd::Back => self.rt.time_travel_seek(Seek::Back),
                TimeTravelCmd::Forward => self.rt.time_travel_seek(Seek::Forward),
                TimeTravelCmd::Start => self.rt.time_travel_seek(Seek::Start),
                TimeTravelCmd::Live => self.rt.time_travel_seek(Seek::Live),
            };
            if !moved {
                return Err(AgentError::TimeTravelUnavailable("no recorded history or App::time_travel() is not enabled".into()));
            }
        } else {
            match cmd {
                TimeTravelCmd::Step(i) => {
                    let _ = self.rt.seek(i);
                }
                TimeTravelCmd::Back => {
                    let _ = self.rt.time_travel_seek(Seek::Back);
                }
                TimeTravelCmd::Forward => {
                    let _ = self.rt.time_travel_seek(Seek::Forward);
                }
                TimeTravelCmd::Start => {
                    let _ = self.rt.time_travel_seek(Seek::Start);
                }
                TimeTravelCmd::Live => {
                    let _ = self.rt.time_travel_seek(Seek::Live);
                }
            }
        }
        self.ensure_frame();
        Ok((self.rt.history_cursor(), self.rt.history_len()))
    }
}

impl<M: 'static, Msg: Send + 'static> AgentHost for TestApp<M, Msg> {
    fn inspect_tree(&mut self) -> SemanticTree {
        let vp = self.viewport;
        RuntimeAgent::new(&mut self.rt, vp).inspect_tree()
    }

    fn click(&mut self, selector: &TargetSelector) -> Result<SemanticNode, AgentError> {
        let vp = self.viewport;
        let node = RuntimeAgent::new(&mut self.rt, vp).click(selector)?;
        self.settle();
        Ok(node)
    }

    fn type_text(&mut self, selector: Option<&TargetSelector>, text: &str, submit: bool) -> Result<(), AgentError> {
        let vp = self.viewport;
        RuntimeAgent::new(&mut self.rt, vp).type_text(selector, text, submit)?;
        self.settle();
        Ok(())
    }

    fn press_key(&mut self, code: &str, mods: Modifiers) -> bool {
        let vp = self.viewport;
        let ok = RuntimeAgent::new(&mut self.rt, vp).press_key(code, mods);
        self.settle();
        ok
    }

    fn dispatch_action(&mut self, name: &str, _payload: &Value) -> Result<(), AgentError> {
        Err(AgentError::ActionNotFound(name.to_owned()))
    }

    fn list_actions(&self) -> Vec<(String, String)> {
        Vec::new()
    }

    fn render_png(&mut self) -> FrameCapture {
        self.settle();
        let vp = self.viewport;
        RuntimeAgent::new(&mut self.rt, vp).render_png()
    }

    fn audit_a11y(&mut self) -> AuditReport {
        self.settle();
        audit_ui(&self.rt.ui)
    }

    fn time_travel(&mut self, cmd: TimeTravelCmd) -> Result<(usize, usize), AgentError> {
        let vp = self.viewport;
        RuntimeAgent::new(&mut self.rt, vp).time_travel(cmd)
    }
}

/// Runs both accessibility and layout audits against a laid-out [`Ui`].
pub fn audit_ui<Msg: 'static>(ui: &Ui<Msg>) -> AuditReport {
    AuditReport { a11y_issues: audit_tree(&ui.a11y_tree()), layout_issues: audit_layout(&ui.tree) }
}
