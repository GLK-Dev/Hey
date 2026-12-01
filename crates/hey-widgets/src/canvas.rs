// Copyright (c) Vitaly Golik (mjojo)

//! `Canvas`: a leaf widget whose content is an app-drawn `DisplayList` (web content, charts,
//! editors, game views). It gets a layout rect, pointer/keyboard/IME input and focus like any
//! built-in widget.

use crate::a11y::A11y;
use crate::ui::{Env, Ui, Widget};
use crate::view::View;
use hey_core::{CursorIcon, Key, Modifiers, MsgSink, NodeId, Point, Rect, Size};
use hey_draw::{DisplayList, DrawCmd};
use hey_layout::Style;
use hey_style::WidgetState;
use std::cell::Cell;
use std::hash::Hash;
use std::rc::Rc;

/// Input delivered to a [`Canvas`]. Positions are local to the canvas (its top-left corner is
/// `(0, 0)`) in logical pixels.
#[derive(Clone, Debug, PartialEq)]
pub enum CanvasEvent {
    /// Pointer motion with no button held.
    Hover {
        /// Pointer position, relative to the canvas.
        pos: Point,
    },
    /// Left button press; `clicks` is 1, 2, 3… for a series of quick presses.
    Press {
        /// Pointer position, relative to the canvas.
        pos: Point,
        /// Number of presses in the series.
        clicks: u32,
    },
    /// Pointer motion with the left button held (captured: may leave the canvas bounds).
    Drag {
        /// Pointer position, relative to the canvas.
        pos: Point,
    },
    /// Press and release on the canvas.
    Click {
        /// Pointer position, relative to the canvas.
        pos: Point,
    },
    /// Mouse wheel in logical px with the winit sign (wheel down gives `dy < 0`; see
    /// `UiEvent::Wheel`). If the handler returns `None` the wheel scrolls the enclosing scroll view.
    Wheel {
        /// Horizontal scroll in px.
        dx: f32,
        /// Vertical scroll in px.
        dy: f32,
    },
    /// Key press while the canvas is focused.
    Key {
        /// Key code, as in `UiEvent::Key`.
        code: String,
        /// Held modifier keys.
        mods: Modifiers,
    },
    /// Committed text (keyboard or IME) while the canvas is focused.
    Text(String),
    /// IME composition in progress; an empty string clears it.
    Preedit(String),
}

type Painter = Rc<dyn Fn(&Env, Size, WidgetState, &mut DisplayList)>;
type Handler<Msg> = Rc<dyn Fn(&CanvasEvent, Size) -> Option<Msg>>;

/// A widget that draws a caller-provided display list and turns input into app messages.
///
/// The painter draws in local coordinates (`(0, 0)` to `size`); the canvas moves the commands to
/// its layout rect and clips them to it. The handler maps a [`CanvasEvent`] to an optional
/// message: `Some` sends it and marks the event as handled.
///
/// ```ignore
/// Canvas::new(|env, size, _state, out| out.push(DrawCmd::fill(Rect::new(0.0, 0.0, size.w, size.h), env.theme.colors.surface)))
///     .size(400.0, 300.0)
///     .grow()
///     .focusable()
///     .on_event(|ev, _size| match ev {
///         CanvasEvent::Click { pos } => Some(Msg::Clicked(*pos)),
///         _ => None,
///     })
///     .add(ui, parent);
/// ```
pub struct Canvas<Msg> {
    painter: Painter,
    handler: Option<Handler<Msg>>,
    size: Size,
    grow: bool,
    focusable: bool,
    cursor: CursorIcon,
    a11y: Option<A11y>,
    ime_area: Option<Rect>,
    sink: Option<MsgSink<Msg>>,
    last: Cell<Rect>,
}

impl<Msg: 'static> Canvas<Msg> {
    /// A canvas drawn by `painter(env, size, state, out)` in local coordinates on every paint.
    pub fn new(painter: impl Fn(&Env, Size, WidgetState, &mut DisplayList) + 'static) -> Self {
        Canvas {
            painter: Rc::new(painter),
            handler: None,
            size: Size::new(100.0, 100.0),
            grow: false,
            focusable: false,
            cursor: CursorIcon::Default,
            a11y: None,
            ime_area: None,
            sink: None,
            last: Cell::new(Rect::default()),
        }
    }

    /// A canvas showing a prepared display list (local coordinates).
    pub fn from_list(list: DisplayList) -> Self {
        let list = Rc::new(list);
        Self::new(move |_, _, _, out| out.append(&list))
    }

    /// Preferred size in logical px (default 100×100); the layout may stretch it.
    pub fn size(mut self, w: f32, h: f32) -> Self {
        self.size = Size::new(w, h);
        self
    }

    /// Takes the free space of the parent along its main axis.
    pub fn grow(mut self) -> Self {
        self.grow = true;
        self
    }

    /// Takes focus on click and with Tab; receives `Key`, `Text` and `Preedit` events.
    pub fn focusable(mut self) -> Self {
        self.focusable = true;
        self
    }

    /// Sets the mouse cursor shown over the canvas.
    pub fn cursor(mut self, c: CursorIcon) -> Self {
        self.cursor = c;
        self
    }

    /// Accessibility description (role and label) for screen readers.
    pub fn a11y(mut self, a: A11y) -> Self {
        self.a11y = Some(a);
        self
    }

    /// Caret rectangle in local coordinates: where the IME candidate window goes while focused.
    pub fn ime_area(mut self, r: Rect) -> Self {
        self.ime_area = Some(r);
        self
    }

    /// Maps input to messages; `Some(msg)` sends `msg` and marks the event handled.
    pub fn on_event(mut self, f: impl Fn(&CanvasEvent, Size) -> Option<Msg> + 'static) -> Self {
        self.handler = Some(Rc::new(f));
        self
    }

    /// Adds the canvas under `parent`.
    pub fn add(mut self, ui: &mut Ui<Msg>, parent: NodeId) -> NodeId {
        self.sink = Some(ui.sink());
        let size = self.size;
        let mut style = Style::leaf();
        if self.grow {
            style = style.grow(1.0);
        }
        ui.add_widget(parent, style, self, move |_| size)
    }

    /// A view node for declarative UIs; the canvas is rebuilt (and repainted from a new painter)
    /// only when `props` change.
    pub fn view(self, key: impl Into<Key>, props: impl Hash) -> View<Msg> {
        View::leaf(key, props, move |ui, parent| self.add(ui, parent))
    }

    fn emit(&self, ev: CanvasEvent) -> bool {
        let Some(h) = &self.handler else { return false };
        let r = self.last.get();
        match h(&ev, Size::new(r.w, r.h)) {
            Some(msg) => {
                if let Some(s) = &self.sink {
                    s.send(msg);
                }
                true
            }
            None => false,
        }
    }

    fn local(rect: Rect, pos: Point) -> Point {
        Point::new(pos.x - rect.x, pos.y - rect.y)
    }
}

impl<Msg: 'static> Widget<Msg> for Canvas<Msg> {
    fn paint(&self, env: &Env, rect: Rect, state: WidgetState, out: &mut DisplayList) {
        self.last.set(rect);
        let mut local = DisplayList::new();
        (self.painter)(env, Size::new(rect.w, rect.h), state, &mut local);
        if local.is_empty() {
            return;
        }
        local.translate(rect.x, rect.y);
        out.push(DrawCmd::ClipPush(rect));
        out.append(&local);
        out.push(DrawCmd::ClipPop);
    }

    fn focusable(&self) -> bool {
        self.focusable
    }

    fn cursor(&self) -> CursorIcon {
        self.cursor
    }

    fn click(&mut self, _env: &Env, rect: Rect, pos: Point, _sink: &MsgSink<Msg>) {
        self.last.set(rect);
        self.emit(CanvasEvent::Click { pos: Self::local(rect, pos) });
    }

    fn press(&mut self, _env: &Env, rect: Rect, pos: Point, clicks: u32, _sink: &MsgSink<Msg>) {
        self.last.set(rect);
        self.emit(CanvasEvent::Press { pos: Self::local(rect, pos), clicks });
    }

    fn drag(&mut self, _env: &Env, rect: Rect, pos: Point, _sink: &MsgSink<Msg>) {
        self.last.set(rect);
        self.emit(CanvasEvent::Drag { pos: Self::local(rect, pos) });
    }

    fn pointer_move(&mut self, _env: &Env, rect: Rect, pos: Point) -> bool {
        self.last.set(rect);
        self.emit(CanvasEvent::Hover { pos: Self::local(rect, pos) })
    }

    fn wheel(&mut self, _env: &Env, rect: Rect, dx: f32, dy: f32) -> bool {
        self.last.set(rect);
        self.emit(CanvasEvent::Wheel { dx, dy })
    }

    fn key(&mut self, code: &str, mods: Modifiers, _sink: &MsgSink<Msg>) -> bool {
        self.emit(CanvasEvent::Key { code: code.to_string(), mods })
    }

    fn text(&mut self, text: &str, _sink: &MsgSink<Msg>) -> bool {
        self.emit(CanvasEvent::Text(text.to_string()))
    }

    fn preedit(&mut self, text: &str) -> bool {
        self.emit(CanvasEvent::Preedit(text.to_string()))
    }

    fn ime_area(&self) -> Option<Rect> {
        let r = self.last.get();
        self.ime_area.map(|a| a.translate(r.x, r.y))
    }

    fn a11y(&self) -> Option<A11y> {
        self.a11y.clone()
    }
}
