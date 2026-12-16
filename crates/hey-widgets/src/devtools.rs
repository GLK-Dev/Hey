// Copyright (c) Vitaly Golik (mjojo)

//! `#[test]` code generation for the DevTools Studio: turns recorded input into a `hey-test`
//! snippet that replays it and asserts what ended up on screen.

use hey_core::{Modifiers, MouseButton, Point, UiEvent};
use std::fmt::Write as _;

/// Most events a generated test replays; older ones are dropped from the front.
pub const CODEGEN_MAX_EVENTS: usize = 2000;

/// Builds a `#[test]` that replays recorded events through `hey_test::TestApp` and asserts the
/// accessibility labels that were visible.
///
/// Events are expected in logical pixels (the harness runs at scale 1). Events that do not
/// change the UI (focus, IME preedit, file hover) are skipped.
#[derive(Clone, Debug, PartialEq)]
pub struct TestCodegen {
    /// Name of the generated test function.
    pub name: String,
    /// Expression that builds the app's runtime, e.g. `build_app()`.
    pub app: String,
    /// Window size in logical pixels.
    pub size: (f32, f32),
    events: Vec<UiEvent>,
    labels: Vec<String>,
}

impl TestCodegen {
    /// A generator for test `name` over the runtime built by the expression `app`.
    pub fn new(name: impl Into<String>, app: impl Into<String>, size: (f32, f32)) -> Self {
        Self { name: sanitize_ident(&name.into()), app: app.into(), size, events: Vec::new(), labels: Vec::new() }
    }

    /// Appends a recorded event (ignored when [`rust_event`] has no code for it).
    pub fn event(&mut self, ev: &UiEvent) -> &mut Self {
        if rust_event(ev).is_some() {
            self.events.push(ev.clone());
            if self.events.len() > CODEGEN_MAX_EVENTS {
                self.events.remove(0);
            }
        }
        self
    }

    /// Asserts that a widget with accessibility label `label` exists after the replay.
    pub fn expect_label(&mut self, label: impl Into<String>) -> &mut Self {
        let l = label.into();
        if !l.is_empty() && !self.labels.contains(&l) {
            self.labels.push(l);
        }
        self
    }

    /// Number of events that will be replayed.
    pub fn len(&self) -> usize {
        self.events.len()
    }

    /// `true` when no event was recorded.
    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// The Rust source of the test.
    pub fn render(&self) -> String {
        let mut s = String::new();
        let _ = writeln!(s, "#[test]");
        let _ = writeln!(s, "fn {}() {{", self.name);
        let _ = writeln!(s, "    #[allow(unused_imports)]");
        let _ = writeln!(s, "    use hey_core::{{Modifiers, MouseButton, Point, UiEvent}};");
        let _ = writeln!(s, "    let mut app = hey_test::TestApp::new({}, {}, {});", self.app, num(self.size.0), num(self.size.1));
        if self.events.is_empty() {
            let _ = writeln!(s, "    let events: [UiEvent; 0] = [];");
        } else {
            let _ = writeln!(s, "    let events = [");
            for ev in &self.events {
                if let Some(code) = rust_event(ev) {
                    let _ = writeln!(s, "        {code},");
                }
            }
            let _ = writeln!(s, "    ];");
        }
        let _ = writeln!(s, "    for ev in events {{");
        let _ = writeln!(s, "        app.send(ev);");
        let _ = writeln!(s, "    }}");
        for l in &self.labels {
            let _ = writeln!(s, "    assert!(app.find({l:?}).is_some(), \"missing {{:?}}\", {l:?});");
        }
        let _ = writeln!(s, "}}");
        s
    }
}

/// Rust expression constructing `ev`, or `None` for events a replay should not send.
pub fn rust_event(ev: &UiEvent) -> Option<String> {
    Some(match ev {
        UiEvent::PointerMove { pos } => format!("UiEvent::PointerMove {{ pos: {} }}", point(*pos)),
        UiEvent::PointerDown { pos, button } => {
            format!("UiEvent::PointerDown {{ pos: {}, button: {} }}", point(*pos), button_code(*button)?)
        }
        UiEvent::PointerUp { pos, button } => format!("UiEvent::PointerUp {{ pos: {}, button: {} }}", point(*pos), button_code(*button)?),
        UiEvent::PointerLeave => "UiEvent::PointerLeave".into(),
        UiEvent::Wheel { pos, dx, dy } => format!("UiEvent::Wheel {{ pos: {}, dx: {}, dy: {} }}", point(*pos), num(*dx), num(*dy)),
        UiEvent::KeyDown { code, mods } => format!("UiEvent::KeyDown {{ code: {code:?}.into(), mods: {} }}", mods_code(*mods)),
        UiEvent::KeyUp { code, mods } => format!("UiEvent::KeyUp {{ code: {code:?}.into(), mods: {} }}", mods_code(*mods)),
        UiEvent::Text(t) => format!("UiEvent::Text({t:?}.into())"),
        _ => return None,
    })
}

fn button_code(b: MouseButton) -> Option<&'static str> {
    match b {
        MouseButton::Left => Some("MouseButton::Left"),
        MouseButton::Right => Some("MouseButton::Right"),
        MouseButton::Middle => Some("MouseButton::Middle"),
        _ => None,
    }
}

fn point(p: Point) -> String {
    format!("Point::new({}, {})", num(p.x), num(p.y))
}

/// An `f32` literal rounded to 0.01 that always has a decimal point.
fn num(v: f32) -> String {
    let v = if v.is_finite() { (v * 100.0).round() / 100.0 } else { 0.0 };
    let v = if v == 0.0 { 0.0 } else { v };
    let s = format!("{v}");
    if s.contains('.') {
        s
    } else {
        format!("{s}.0")
    }
}

fn mods_code(m: Modifiers) -> String {
    if m == Modifiers::default() {
        return "Modifiers::default()".into();
    }
    let mut parts = Vec::new();
    for (on, name) in [(m.shift, "shift"), (m.ctrl, "ctrl"), (m.alt, "alt"), (m.logo, "logo")] {
        if on {
            parts.push(format!("{name}: true"));
        }
    }
    format!("Modifiers {{ {}, ..Modifiers::default() }}", parts.join(", "))
}

fn sanitize_ident(s: &str) -> String {
    let mut out: String = s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c.to_ascii_lowercase() } else { '_' }).collect();
    if out.is_empty() || out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert_str(0, "t_");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_a_replay_test() {
        let mut g = TestCodegen::new("Recorded flow", "build_app()", (320.0, 200.0));
        g.event(&UiEvent::PointerDown { pos: Point::new(10.004, 20.5), button: MouseButton::Left })
            .event(&UiEvent::FocusChanged(true))
            .event(&UiEvent::KeyDown { code: "a".into(), mods: Modifiers { ctrl: true, ..Default::default() } })
            .event(&UiEvent::Text("hi \"x\"".into()))
            .expect_label("Save")
            .expect_label("Save");
        assert_eq!(g.len(), 3);
        let src = g.render();
        assert!(src.contains("fn recorded_flow()"), "{src}");
        assert!(src.contains("TestApp::new(build_app(), 320.0, 200.0)"), "{src}");
        assert!(src.contains("Point::new(10.0, 20.5)"), "{src}");
        assert!(src.contains("Modifiers { ctrl: true, ..Modifiers::default() }"), "{src}");
        assert!(src.contains(r#"UiEvent::Text("hi \"x\"".into())"#), "{src}");
        assert_eq!(src.matches("app.find(").count(), 1);
        assert_eq!(sanitize_ident("1st"), "t_1st");
    }
}
