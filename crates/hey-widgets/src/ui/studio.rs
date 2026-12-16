// Copyright (c) Vitaly Golik (mjojo)

//! Live DevTools Studio on top of the inspector (`Ctrl+Shift+F10`): click-to-pick with a
//! box-model overlay and an APCA `Lc` badge, a 64 px dirty-tile heatmap, and a docked panel
//! with Theme & Spring knobs, a time-travel filmstrip and export buttons.
//!
//! The panel is painted by `Ui` and handles its own pointer input, so it works over any app
//! without the app's `Msg` type. Effects outside `Ui` (seeking history, writing files) are
//! reported as [`StudioAction`]s for the host to perform.

use super::Ui;
use crate::overlay::{panel, push_text, text_width};
use hey_core::{fnv1a, Color, NodeId, Point, Rect, Size, UiEvent};
use hey_draw::{Border, DisplayList, DrawCmd};
use hey_style::{Theme, ThemeTuning, TUNING_KNOBS};

/// Side of a heatmap tile in logical pixels (matches the CPU renderer's damage tiles).
pub const HEAT_TILE: f32 = 64.0;

/// Something the host should do in response to the studio panel.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum StudioAction {
    /// The live theme changed (already applied to this `Ui`); rebuild views and sync other windows.
    ThemeChanged,
    /// Export the tuned theme ([`Ui::export_studio_theme`]) to `themes.json`.
    ExportTheme,
    /// Generate a `#[test]` from the interactions recorded up to the shown snapshot.
    GenerateTest,
    /// Show time-travel snapshot `index`.
    Seek(usize),
}

/// Geometry of the studio panel in logical pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct StudioLayout {
    /// The whole panel.
    pub panel: Rect,
    /// Slider track of every knob of [`TUNING_KNOBS`].
    pub knobs: Vec<Rect>,
    /// The time-travel filmstrip.
    pub film: Rect,
    /// Export theme, Generate test, Reset.
    pub buttons: [Rect; 3],
}

const BUTTONS: [&str; 3] = ["Export theme", "Generate test", "Reset"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Drag {
    Knob(usize),
    Film,
}

pub(crate) struct Studio {
    base: Theme,
    tuning: ThemeTuning,
    drag: Option<Drag>,
    history: (usize, usize),
    actions: Vec<StudioAction>,
    status: String,
    viewport: Size,
}

/// Per-tile fingerprints of the last frame and their decaying change heat.
#[derive(Default)]
pub(crate) struct Heat {
    cols: usize,
    rows: usize,
    prints: Vec<u64>,
    heat: Vec<f32>,
}

impl Heat {
    fn update(&mut self, list: &DisplayList, viewport: Size) {
        let cols = (viewport.w / HEAT_TILE).ceil().max(0.0) as usize;
        let rows = (viewport.h / HEAT_TILE).ceil().max(0.0) as usize;
        let mut prints = vec![0xcbf2_9ce4_8422_2325_u64; cols * rows];
        for cmd in list.cmds() {
            let Some(r) = cmd_bounds(cmd) else { continue };
            let h = fnv1a(format!("{cmd:?}").as_bytes());
            let x0 = (r.x / HEAT_TILE).floor().max(0.0) as usize;
            let y0 = (r.y / HEAT_TILE).floor().max(0.0) as usize;
            let x1 = ((r.right() / HEAT_TILE).ceil().max(0.0) as usize).min(cols);
            let y1 = ((r.bottom() / HEAT_TILE).ceil().max(0.0) as usize).min(rows);
            for ty in y0..y1 {
                for tx in x0..x1 {
                    let p = &mut prints[ty * cols + tx];
                    *p = (*p ^ h).wrapping_mul(0x0100_0000_01b3);
                }
            }
        }
        if (cols, rows) != (self.cols, self.rows) {
            *self = Self { cols, rows, heat: vec![0.0; prints.len()], prints };
            return;
        }
        for (i, h) in self.heat.iter_mut().enumerate() {
            *h = if prints[i] != self.prints[i] { 1.0 } else { *h * 0.85 };
        }
        self.prints = prints;
    }

    fn paint(&self, out: &mut DisplayList) {
        for (i, &h) in self.heat.iter().enumerate() {
            if h < 0.05 {
                continue;
            }
            let (tx, ty) = ((i % self.cols) as f32, (i / self.cols) as f32);
            out.push(DrawCmd::Rect {
                rect: Rect::new(tx * HEAT_TILE, ty * HEAT_TILE, HEAT_TILE, HEAT_TILE),
                fill: Color::rgba(255, 51, 102, (h * 70.0) as u8),
                border: Some(Border { width: 1.0, color: Color::rgba(255, 51, 102, (h * 140.0) as u8) }),
                chamfer: 0.0,
                shadow: None,
            });
        }
    }
}

/// Area a command paints, roughly; `None` for state commands and materials.
fn cmd_bounds(cmd: &DrawCmd) -> Option<Rect> {
    let r = match cmd {
        DrawCmd::Rect { rect, .. } | DrawCmd::MeshGradient { rect, .. } | DrawCmd::Image { rect, .. } => *rect,
        DrawCmd::Line { a, b, width, .. } => {
            let h = width.max(0.0) / 2.0 + 1.0;
            Rect::new(a.x.min(b.x) - h, a.y.min(b.y) - h, (a.x - b.x).abs() + 2.0 * h, (a.y - b.y).abs() + 2.0 * h)
        }
        DrawCmd::Text(run) => {
            let s = run.size_px.max(1.0);
            let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for g in &run.glyphs {
                x0 = x0.min(g.x);
                x1 = x1.max(g.x);
                y0 = y0.min(g.y);
                y1 = y1.max(g.y);
            }
            if x0 > x1 {
                return None;
            }
            Rect::new(x0, y0 - s, x1 - x0 + s, s * 1.4)
        }
        _ => return None,
    };
    (r.x.is_finite() && r.y.is_finite() && r.w.is_finite() && r.h.is_finite()).then_some(r)
}

/// APCA readability tier for `|Lc|` (Bronze simple mode).
pub(crate) fn apca_tier(lc: f32) -> &'static str {
    match lc.abs() {
        l if l >= 75.0 => "body text",
        l if l >= 60.0 => "content text",
        l if l >= 45.0 => "large text",
        l if l >= 30.0 => "spot text",
        _ => "fails",
    }
}

impl<Msg: 'static> Ui<Msg> {
    /// Opens or closes the DevTools Studio panel. Opening also turns the inspector on and takes
    /// the current theme as the base the knobs are applied to.
    pub fn set_studio(&mut self, on: bool) {
        if on {
            self.set_inspector(true);
        }
        let theme = self.env.theme.clone();
        if let Some(i) = &mut self.inspector {
            match (on, i.studio.is_some()) {
                (true, false) => {
                    i.studio = Some(Studio {
                        tuning: ThemeTuning::from_theme(&theme),
                        base: theme,
                        drag: None,
                        history: (0, 0),
                        actions: Vec::new(),
                        status: String::new(),
                        viewport: Size::new(800.0, 600.0),
                    })
                }
                (false, true) => i.studio = None,
                _ => {}
            }
        }
    }

    /// `true` while the studio panel is open.
    pub fn studio_enabled(&self) -> bool {
        self.inspector.as_ref().is_some_and(|i| i.studio.is_some())
    }

    /// The current knob values.
    pub fn studio_tuning(&self) -> Option<ThemeTuning> {
        self.studio().map(|s| s.tuning)
    }

    /// Replaces the knob values and applies them to the base theme.
    pub fn set_studio_tuning(&mut self, tuning: ThemeTuning) {
        let Some(s) = self.studio_mut() else { return };
        s.tuning = tuning;
        self.apply_studio_theme();
    }

    /// Tells the filmstrip how many time-travel snapshots exist and which one is shown.
    pub fn set_studio_history(&mut self, len: usize, cursor: usize) {
        if let Some(s) = self.studio_mut() {
            s.history = (len, cursor.min(len));
        }
    }

    /// One-line status shown at the bottom of the panel (e.g. where an export went).
    pub fn set_studio_status(&mut self, status: impl Into<String>) {
        if let Some(s) = self.studio_mut() {
            s.status = status.into();
        }
    }

    /// Takes the actions the panel requested since the last call.
    pub fn take_studio_actions(&mut self) -> Vec<StudioAction> {
        self.studio_mut().map(|s| std::mem::take(&mut s.actions)).unwrap_or_default()
    }

    /// The live (tuned) theme as a `themes.json` document with theme `id`.
    pub fn export_studio_theme(&self, id: &str) -> Option<String> {
        self.studio().map(|s| s.tuning.export_themes_json(&self.env.theme, id))
    }

    /// Panel geometry for the last painted viewport.
    pub fn studio_layout(&self) -> Option<StudioLayout> {
        self.studio().map(|s| self.layout_for(s.viewport))
    }

    /// Pins the inspected widget (`None` follows the pointer again). Alt+click does this too.
    pub fn inspector_pick(&mut self, id: Option<NodeId>) {
        if let Some(i) = &mut self.inspector {
            i.picked = id;
        }
    }

    /// The pinned widget, if it still exists.
    pub fn inspector_picked(&self) -> Option<NodeId> {
        self.inspector.as_ref().and_then(|i| i.picked).filter(|id| self.nodes.contains_key(id) || *id == self.tree.root())
    }

    /// Heatmap tiles that changed in the last few frames (heat above one half).
    pub fn inspector_hot_tiles(&self) -> usize {
        self.inspector.as_ref().map_or(0, |i| i.heat.heat.iter().filter(|&&h| h > 0.5).count())
    }

    /// APCA `Lc` of the last text painted inside `id` against the fill beneath it, from the last
    /// frame the inspector recorded. `None` when the inspector is off or `id` paints no text.
    pub fn apca_badge(&self, id: NodeId) -> Option<f32> {
        let last = &self.inspector.as_ref()?.last;
        let r = self.tree.rect(id);
        let cmds = last.cmds();
        let (ti, fg, at) = cmds.iter().enumerate().rev().find_map(|(i, c)| match c {
            DrawCmd::Text(run) => {
                let g = run.glyphs.first()?;
                let at = Point::new(g.x + run.size_px * 0.3, g.y - run.size_px * 0.3);
                r.contains(at).then_some((i, run.color, at))
            }
            _ => None,
        })?;
        let bg = cmds[..ti]
            .iter()
            .rev()
            .find_map(|c| match c {
                DrawCmd::Rect { rect, fill, .. } if fill.a >= 200 && rect.contains(at) => Some(*fill),
                _ => None,
            })
            .unwrap_or(self.env.theme.palette.desktop);
        Some(fg.apca_contrast(bg))
    }

    fn studio(&self) -> Option<&Studio> {
        self.inspector.as_ref().and_then(|i| i.studio.as_ref())
    }

    fn studio_mut(&mut self) -> Option<&mut Studio> {
        self.inspector.as_mut().and_then(|i| i.studio.as_mut())
    }

    fn apply_studio_theme(&mut self) {
        let Some(s) = self.studio_mut() else { return };
        let theme = s.tuning.apply(&s.base);
        s.actions.push(StudioAction::ThemeChanged);
        self.set_theme(theme);
    }

    fn layout_for(&self, viewport: Size) -> StudioLayout {
        let env = &self.env;
        let row = env.font_px * 1.4 + 8.0;
        let w = (env.font_px * 26.0).min(viewport.w - 16.0).max(120.0);
        let panel = Rect::new(8.0, 8.0, w, row * (TUNING_KNOBS.len() as f32 + 5.0) + 8.0);
        let label_w = TUNING_KNOBS.iter().map(|k| text_width(env, k.name)).fold(0.0, f32::max) + 12.0;
        let value_w = text_width(env, "000.00") + 8.0;
        let track_x = panel.x + 8.0 + label_w;
        let track_w = (panel.right() - 8.0 - value_w - track_x).max(20.0);
        let knobs = (0..TUNING_KNOBS.len())
            .map(|i| Rect::new(track_x, panel.y + 4.0 + row * (i as f32 + 1.0) + row * 0.5 - 6.0, track_w, 12.0))
            .collect();
        let film_y = panel.y + 4.0 + row * (TUNING_KNOBS.len() as f32 + 1.0);
        let film = Rect::new(track_x, film_y + row * 0.5 - 8.0, track_w, 16.0);
        let by = film_y + row + 2.0;
        let bw = (panel.w - 16.0 - 16.0) / 3.0;
        let buttons = [0.0, 1.0, 2.0].map(|i| Rect::new(panel.x + 8.0 + i * (bw + 8.0), by, bw, row - 4.0));
        StudioLayout { panel, knobs, film, buttons }
    }

    /// Pointer input for the picker and the panel. `Some(handled)` when the inspector took the event.
    pub(super) fn studio_event(&mut self, ev: &UiEvent) -> Option<bool> {
        let insp = self.inspector.as_ref()?;
        let layout = insp.studio.as_ref().map(|s| self.layout_for(s.viewport));
        let drag = insp.studio.as_ref().and_then(|s| s.drag);
        let in_panel = |p: &Point| layout.as_ref().is_some_and(|l| l.panel.contains(*p));
        match ev {
            UiEvent::PointerDown { pos, button: hey_core::MouseButton::Left } if in_panel(pos) => {
                let l = layout?;
                if let Some(i) = l.knobs.iter().position(|r| r.y - 6.0 <= pos.y && pos.y <= r.bottom() + 6.0) {
                    self.studio_mut()?.drag = Some(Drag::Knob(i));
                    self.drag_knob(i, &l, pos.x);
                } else if pos.y >= l.film.y - 6.0 && pos.y <= l.film.bottom() + 6.0 {
                    self.studio_mut()?.drag = Some(Drag::Film);
                    self.drag_film(&l, pos.x);
                } else if let Some(b) = l.buttons.iter().position(|r| r.contains(*pos)) {
                    let s = self.studio_mut()?;
                    match b {
                        0 => s.actions.push(StudioAction::ExportTheme),
                        1 => s.actions.push(StudioAction::GenerateTest),
                        _ => {
                            s.tuning = ThemeTuning::from_theme(&s.base);
                            self.apply_studio_theme();
                        }
                    }
                }
                self.track_alt(ev);
                Some(true)
            }
            UiEvent::PointerDown { pos, button: hey_core::MouseButton::Left } if self.env.mods.get().alt => {
                let hit = self.hit(*pos);
                self.track_alt(ev);
                let i = self.inspector.as_mut()?;
                i.picked = hit;
                i.swallow_up = true;
                Some(true)
            }
            UiEvent::PointerMove { pos } if drag.is_some() => {
                let l = layout?;
                match drag? {
                    Drag::Knob(i) => self.drag_knob(i, &l, pos.x),
                    Drag::Film => self.drag_film(&l, pos.x),
                }
                Some(true)
            }
            UiEvent::PointerUp { .. } if drag.is_some() => {
                self.studio_mut()?.drag = None;
                Some(true)
            }
            UiEvent::PointerUp { pos, .. } if in_panel(pos) || insp.swallow_up => {
                self.inspector.as_mut()?.swallow_up = false;
                Some(true)
            }
            UiEvent::Wheel { pos, .. } | UiEvent::PointerDown { pos, .. } if in_panel(pos) => Some(true),
            _ => None,
        }
    }

    fn drag_knob(&mut self, i: usize, l: &StudioLayout, x: f32) {
        let r = l.knobs[i];
        let k = TUNING_KNOBS[i];
        let t = ((x - r.x) / r.w).clamp(0.0, 1.0);
        let Some(s) = self.studio_mut() else { return };
        if s.tuning.set(i, k.min + t * (k.max - k.min)) {
            self.apply_studio_theme();
        }
    }

    fn drag_film(&mut self, l: &StudioLayout, x: f32) {
        let Some(s) = self.studio_mut() else { return };
        let (len, cursor) = s.history;
        let t = ((x - l.film.x) / l.film.w).clamp(0.0, 1.0);
        let idx = (t * len as f32).round() as usize;
        if idx != cursor {
            s.history.1 = idx;
            s.actions.push(StudioAction::Seek(idx));
        }
    }

    /// Records the frame, then paints the heatmap, the box model of the inspected widget, the
    /// info panel and the studio panel on top of it.
    pub(super) fn paint_studio(&mut self, viewport: Size, out: &mut DisplayList) -> Option<NodeId> {
        let insp = self.inspector.as_mut()?;
        insp.heat.update(out, viewport);
        insp.heat.paint(out);
        if let Some(s) = &mut insp.studio {
            s.viewport = viewport;
        }
        let target = self.inspector_picked().or(self.hover);
        if let Some(id) = target {
            self.paint_box_model(id, out);
        }
        target
    }

    fn paint_box_model(&self, id: NodeId, out: &mut DisplayList) {
        let r = self.tree.rect(id);
        let (pad, mar) = self.tree.style(id).map_or((Default::default(), Default::default()), |s| (s.padding, s.margin));
        let band = |out: &mut DisplayList, outer: Rect, inner: Rect, c: Color| {
            // Four strips between `outer` and `inner`.
            for s in [
                Rect::new(outer.x, outer.y, outer.w, inner.y - outer.y),
                Rect::new(outer.x, inner.bottom(), outer.w, outer.bottom() - inner.bottom()),
                Rect::new(outer.x, inner.y, inner.x - outer.x, inner.h),
                Rect::new(inner.right(), inner.y, outer.right() - inner.right(), inner.h),
            ] {
                if s.w > 0.0 && s.h > 0.0 {
                    out.push(DrawCmd::Rect { rect: s, fill: c, border: None, chamfer: 0.0, shadow: None });
                }
            }
        };
        let outer = Rect::new(r.x - mar.left, r.y - mar.top, r.w + mar.left + mar.right, r.h + mar.top + mar.bottom);
        let inner = Rect::new(r.x + pad.left, r.y + pad.top, (r.w - pad.left - pad.right).max(0.0), (r.h - pad.top - pad.bottom).max(0.0));
        band(out, outer, r, Color::rgba(245, 166, 35, 70));
        band(out, r, inner, Color::rgba(0, 255, 102, 55));
        let p = &self.env.theme.palette;
        out.push(DrawCmd::Rect {
            rect: inner,
            fill: Color::rgba(0, 229, 255, 40),
            border: Some(Border { width: 1.0, color: p.focus }),
            chamfer: 0.0,
            shadow: None,
        });
        if let Some(lc) = self.apca_badge(id) {
            let text = format!("Lc {:.0}", lc.abs());
            let env = &self.env;
            let w = text_width(env, &text) + 12.0;
            let h = env.font_px * 1.4 + 4.0;
            let b = Rect::new((r.right() - w).max(0.0), (r.y - h - 2.0).max(0.0), w, h);
            let ok = lc.abs() >= 60.0;
            out.push(DrawCmd::Rect { rect: b, fill: if ok { p.success } else { p.error }, border: None, chamfer: 0.0, shadow: None });
            push_text(env, &text, Point::new(b.x + 6.0, b.y + 2.0), Color::rgb(0x14, 0x16, 0x1B), out);
        }
    }

    /// Box-model and contrast lines for the info panel.
    pub(super) fn studio_lines(&self, id: NodeId) -> Vec<String> {
        let mut v = Vec::new();
        if let Some(s) = self.tree.style(id) {
            let ins = |i: hey_core::Insets| format!("{:.0} {:.0} {:.0} {:.0}", i.top, i.right, i.bottom, i.left);
            v.push(format!("margin {}  padding {}", ins(s.margin), ins(s.padding)));
            v.push(format!("w {:?} h {:?} min {:.0}x{:.0}", s.width, s.height, s.min.w, s.min.h));
        }
        if let Some(lc) = self.apca_badge(id) {
            v.push(format!("APCA Lc {:.1} ({})", lc, apca_tier(lc)));
        }
        if self.inspector_picked() == Some(id) {
            v.push("picked (Alt+click elsewhere to change)".into());
        }
        v
    }

    pub(super) fn paint_studio_panel(&self, out: &mut DisplayList) {
        let Some(s) = self.studio() else { return };
        let l = self.layout_for(s.viewport);
        let env = &self.env;
        let p = &env.theme.palette;
        let row = env.font_px * 1.4 + 8.0;
        panel(env, l.panel, out);
        push_text(env, "DevTools Studio", Point::new(l.panel.x + 8.0, l.panel.y + 8.0), p.text, out);
        let track = |out: &mut DisplayList, r: Rect, t: f32| {
            out.push(DrawCmd::Rect {
                rect: Rect::new(r.x, r.y + r.h * 0.5 - 2.0, r.w, 4.0),
                fill: p.line,
                border: None,
                chamfer: 0.0,
                shadow: None,
            });
            out.push(DrawCmd::Rect {
                rect: Rect::new(r.x, r.y + r.h * 0.5 - 2.0, r.w * t, 4.0),
                fill: p.accent,
                border: None,
                chamfer: 0.0,
                shadow: None,
            });
            out.push(DrawCmd::Rect {
                rect: Rect::new(r.x + r.w * t - 4.0, r.y, 8.0, r.h),
                fill: p.text,
                border: None,
                chamfer: 0.0,
                shadow: None,
            });
        };
        for (i, k) in TUNING_KNOBS.iter().enumerate() {
            let r = l.knobs[i];
            let ty = r.y + r.h * 0.5 - env.font_px * 0.7;
            push_text(env, k.name, Point::new(l.panel.x + 8.0, ty), p.text_muted, out);
            let v = s.tuning.get(i);
            track(out, r, (v - k.min) / (k.max - k.min));
            let txt = if k.max > 10.0 { format!("{v:.0}") } else { format!("{v:.2}") };
            push_text(env, &txt, Point::new(r.right() + 8.0, ty), p.text, out);
        }
        // Filmstrip: one tick per snapshot (thinned to the pixel width), the shown one highlighted.
        let (len, cursor) = s.history;
        let f = l.film;
        push_text(
            env,
            &format!("History {cursor}/{len}"),
            Point::new(l.panel.x + 8.0, f.y + f.h * 0.5 - env.font_px * 0.7),
            p.text_muted,
            out,
        );
        out.push(DrawCmd::Rect {
            rect: f,
            fill: p.control,
            border: Some(Border { width: 1.0, color: p.line }),
            chamfer: 0.0,
            shadow: None,
        });
        if len > 0 {
            let step = ((len as f32 / (f.w / 4.0)).ceil() as usize).max(1);
            for i in (0..=len).step_by(step) {
                let x = f.x + f.w * i as f32 / len as f32;
                out.push(DrawCmd::Rect {
                    rect: Rect::new(x - 0.5, f.y + 4.0, 1.0, f.h - 8.0),
                    fill: p.text_muted,
                    border: None,
                    chamfer: 0.0,
                    shadow: None,
                });
            }
            let x = f.x + f.w * cursor as f32 / len as f32;
            out.push(DrawCmd::Rect {
                rect: Rect::new(x - 2.0, f.y - 2.0, 4.0, f.h + 4.0),
                fill: p.accent,
                border: None,
                chamfer: 0.0,
                shadow: None,
            });
        }
        for (r, label) in l.buttons.iter().zip(BUTTONS) {
            out.push(DrawCmd::Rect {
                rect: *r,
                fill: p.control,
                border: Some(Border { width: 1.0, color: p.line }),
                chamfer: 4.0,
                shadow: None,
            });
            let tw = text_width(env, label);
            push_text(env, label, Point::new(r.x + (r.w - tw).max(0.0) * 0.5, r.y + (r.h - env.font_px * 1.4) * 0.5), p.text, out);
        }
        if !s.status.is_empty() {
            push_text(env, &s.status, Point::new(l.panel.x + 8.0, l.buttons[0].bottom() + row * 0.2), p.text_muted, out);
        }
    }
}
