// Copyright (c) Vitaly Golik (mjojo)

//! `NodeGraph`: an infinite, zoomable canvas of nodes with typed ports and wires, plus a live,
//! interactive minimap. The graph (nodes, wires) belongs to the app; the view (pan, zoom) and the
//! selection are widget state that survives rebuilds.

use crate::a11y::{A11y, Role};
use crate::overlay::{push_text, row_height, text_width};
use crate::ui::{Env, Ui, Widget};
use crate::view::View;
use hey_core::{Callback, Color, Key, Modifiers, MsgSink, NodeId, Point, Rect, Size};
use hey_draw::{Border, DisplayList, DrawCmd, Transform2D};
use hey_layout::Style;
use hey_style::WidgetState;
use std::any::Any;
use std::cell::Cell;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

/// Zoom limits of a [`NodeGraph`].
pub const GRAPH_ZOOM_RANGE: (f32, f32) = (0.2, 4.0);
/// How close (in screen px) a dragged wire must come to a compatible port to snap onto it.
pub const WIRE_SNAP_PX: f32 = 28.0;

const NODE_MIN_W: f32 = 140.0;
const HEADER_H: f32 = 26.0;
const PORT_ROW_H: f32 = 22.0;
const PORT_R: f32 = 5.0;
const GRID: f32 = 24.0;
const MINIMAP: Size = Size { w: 180.0, h: 120.0 };

/// A typed port. Wires connect an output to an input of the same type; an empty type or `"any"`
/// connects to everything.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PortSpec {
    /// Label next to the port.
    pub name: String,
    /// Type tag (`"f32"`, `"image"`, `"any"`); also picks the port colour.
    pub ty: String,
}

/// A node of a [`NodeGraph`], positioned in graph coordinates (logical px at zoom 1).
#[derive(Clone, Debug, PartialEq)]
pub struct GraphNode {
    /// Stable id, used by wires and events.
    pub id: u64,
    /// Header text.
    pub title: String,
    /// Top-left corner in graph coordinates.
    pub pos: Point,
    /// Input ports, top to bottom on the left edge.
    pub inputs: Vec<PortSpec>,
    /// Output ports, top to bottom on the right edge.
    pub outputs: Vec<PortSpec>,
}

impl GraphNode {
    /// A node without ports.
    pub fn new(id: u64, title: impl Into<String>, pos: Point) -> Self {
        GraphNode { id, title: title.into(), pos, inputs: Vec::new(), outputs: Vec::new() }
    }

    /// Adds an input port.
    pub fn input(mut self, name: impl Into<String>, ty: impl Into<String>) -> Self {
        self.inputs.push(PortSpec { name: name.into(), ty: ty.into() });
        self
    }

    /// Adds an output port.
    pub fn output(mut self, name: impl Into<String>, ty: impl Into<String>) -> Self {
        self.outputs.push(PortSpec { name: name.into(), ty: ty.into() });
        self
    }
}

/// A port address: node id and port index (into `inputs` or `outputs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PortRef {
    /// Node id.
    pub node: u64,
    /// Port index.
    pub port: usize,
}

/// A connection from an output port to an input port.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Wire {
    /// The output end.
    pub from: PortRef,
    /// The input end.
    pub to: PortRef,
}

impl Wire {
    /// Output `from_port` of `from` to input `to_port` of `to`.
    pub fn new(from: u64, from_port: usize, to: u64, to_port: usize) -> Self {
        Wire { from: PortRef { node: from, port: from_port }, to: PortRef { node: to, port: to_port } }
    }
}

/// How wires are drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WireStyle {
    /// Smooth cubic Bézier cables.
    #[default]
    Bezier,
    /// Orthogonal traces with 45° chamfered corners, like a circuit board.
    Chamfer,
}

/// Pan and zoom of a [`NodeGraph`]: a graph point `g` is drawn at `pan + g * zoom` (relative to
/// the widget's top-left corner).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GraphView {
    /// Screen offset of the graph origin.
    pub pan: Point,
    /// Scale factor, within [`GRAPH_ZOOM_RANGE`].
    pub zoom: f32,
}

impl Default for GraphView {
    fn default() -> Self {
        GraphView { pan: Point::new(0.0, 0.0), zoom: 1.0 }
    }
}

impl GraphView {
    fn to_graph(self, local: Point) -> Point {
        Point::new((local.x - self.pan.x) / self.zoom, (local.y - self.pan.y) / self.zoom)
    }

    fn to_local(self, g: Point) -> Point {
        Point::new(self.pan.x + g.x * self.zoom, self.pan.y + g.y * self.zoom)
    }

    /// Zooms by `factor` keeping the local point `anchor` fixed.
    fn zoom_at(&mut self, factor: f32, anchor: Point) {
        let g = self.to_graph(anchor);
        self.zoom = (self.zoom * factor).clamp(GRAPH_ZOOM_RANGE.0, GRAPH_ZOOM_RANGE.1);
        self.pan = Point::new(anchor.x - g.x * self.zoom, anchor.y - g.y * self.zoom);
    }
}

/// What happened in a [`NodeGraph`]. The app applies it to its model.
#[derive(Clone, Debug, PartialEq)]
pub enum GraphEvent {
    /// Nodes were dragged to new positions (sent on release).
    Moved(Vec<(u64, Point)>),
    /// A wire was drawn between compatible ports.
    Connected(Wire),
    /// A wire was detached (dragged off an input, or replaced by a new wire into that input).
    Disconnected(Wire),
    /// The selection changed.
    Selected(Vec<u64>),
    /// Delete was pressed with these nodes selected.
    Deleted(Vec<u64>),
    /// Pan or zoom changed.
    ViewChanged(GraphView),
}

/// An infinite node-graph editor with an optional minimap.
///
/// - Drag a node to move it (with the whole selection); click selects, Shift+click toggles.
/// - Drag from an output to a compatible input (or back) to wire them; the end snaps magnetically
///   within [`WIRE_SNAP_PX`]. Dragging a wired input picks the wire up; dropping it nowhere
///   disconnects it.
/// - Drag empty space to pan, Shift+drag for a marquee selection; the wheel pans and Ctrl+wheel
///   zooms around the pointer.
/// - Keys: arrows pan, `+` / `-` zoom, `0` resets, `F` fits everything, Ctrl+A selects all,
///   Delete sends [`GraphEvent::Deleted`], Escape clears the selection.
/// - The minimap (bottom-right) shows all nodes and the visible area; click or drag it to jump.
///
/// Only nodes and wires inside the visible area are drawn.
pub struct NodeGraph<Msg> {
    nodes: Vec<GraphNode>,
    wires: Vec<Wire>,
    style: WireStyle,
    minimap: bool,
    size: Option<Size>,
    view: GraphView,
    on_event: Option<Callback<Msg, GraphEvent>>,
}

impl<Msg: 'static> NodeGraph<Msg> {
    /// A graph of `nodes` and `wires`. It grows to fill its parent unless [`NodeGraph::size`] is set.
    pub fn new(nodes: Vec<GraphNode>, wires: Vec<Wire>) -> Self {
        NodeGraph { nodes, wires, style: WireStyle::default(), minimap: true, size: None, view: GraphView::default(), on_event: None }
    }

    /// Wire drawing style.
    pub fn wire_style(mut self, style: WireStyle) -> Self {
        self.style = style;
        self
    }

    /// Shows or hides the minimap (shown by default).
    pub fn minimap(mut self, on: bool) -> Self {
        self.minimap = on;
        self
    }

    /// Fixed size instead of growing.
    pub fn size(mut self, w: f32, h: f32) -> Self {
        self.size = Some(Size::new(w, h));
        self
    }

    /// Initial pan and zoom (later changes come from the user and survive rebuilds).
    pub fn initial_view(mut self, view: GraphView) -> Self {
        self.view = view;
        self
    }

    /// Receives every [`GraphEvent`].
    pub fn on_event(mut self, cb: Callback<Msg, GraphEvent>) -> Self {
        self.on_event = Some(cb);
        self
    }

    fn props(&self) -> u64 {
        let mut h = DefaultHasher::new();
        for n in &self.nodes {
            (n.id, &n.title, n.pos.x.to_bits(), n.pos.y.to_bits(), &n.inputs, &n.outputs).hash(&mut h);
        }
        (&self.wires, self.style, self.minimap, self.size.map(|s| (s.w.to_bits(), s.h.to_bits()))).hash(&mut h);
        h.finish()
    }

    /// Adds the graph under `parent`.
    pub fn add(self, ui: &mut Ui<Msg>, parent: NodeId) -> NodeId {
        let size = self.size;
        let style = if size.is_some() { Style::leaf() } else { Style::leaf().grow(1.0) };
        let widths = self.nodes.iter().map(|n| (n.id, node_w(&ui.env, n))).collect();
        let w = GraphWidget {
            nodes: self.nodes,
            widths,
            wires: self.wires,
            style: self.style,
            minimap: self.minimap,
            on_event: self.on_event,
            view: self.view,
            selected: Vec::new(),
            drag: Drag::None,
            hover: Point::new(0.0, 0.0),
            rect: Cell::new(Rect::new(0.0, 0.0, 0.0, 0.0)),
        };
        ui.add_widget(parent, style, w, move |_| size.unwrap_or(Size::new(200.0, 150.0)))
    }

    /// The graph as a view; rebuilt when nodes, wires or options change, keeping pan, zoom and
    /// selection.
    pub fn view(self, key: impl Into<Key>) -> View<Msg> {
        View::leaf(key, self.props(), move |ui, parent| self.add(ui, parent))
    }
}

enum Drag {
    None,
    Pan {
        start: Point,
        pan0: Point,
        moved: bool,
    },
    Move {
        start: Point,
        offset: Point,
    },
    /// A wire held by one end: `anchor` is the fixed port (`output` tells which side it is on).
    Wire {
        anchor: PortRef,
        output: bool,
        cursor: Point,
        snap: Option<PortRef>,
        detached: Option<Wire>,
    },
    Marquee {
        a: Point,
        b: Point,
    },
    Minimap,
}

struct GraphWidget<Msg> {
    nodes: Vec<GraphNode>,
    /// Node widths (they depend on the font, measured when the widget is built).
    widths: HashMap<u64, f32>,
    wires: Vec<Wire>,
    style: WireStyle,
    minimap: bool,
    on_event: Option<Callback<Msg, GraphEvent>>,
    view: GraphView,
    selected: Vec<u64>,
    drag: Drag,
    /// Last pointer position (local), the zoom anchor for the wheel.
    hover: Point,
    /// Rect of the last paint, for keyboard zoom and fit.
    rect: Cell<Rect>,
}

/// Persisted across rebuilds.
struct SavedGraph {
    view: GraphView,
    selected: Vec<u64>,
}

fn compatible(a: &str, b: &str) -> bool {
    a.is_empty() || b.is_empty() || a == "any" || b == "any" || a == b
}

fn port_color(env: &Env, ty: &str) -> Color {
    let p = &env.theme.palette;
    if ty.is_empty() || ty == "any" {
        return p.text_muted;
    }
    // FNV-1a (stable across runs and platforms); the high bits spread short names better.
    let h = ty.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3));
    [p.accent, p.success, p.focus, p.warning, p.media, p.error][((h >> 33) % 6) as usize]
}

/// Node width: fits the title and the widest input/output label pair.
fn node_w(env: &Env, n: &GraphNode) -> f32 {
    let lw = |ports: &[PortSpec]| ports.iter().map(|p| text_width(env, &p.name)).fold(0.0f32, f32::max);
    (text_width(env, &n.title) + 28.0).max(lw(&n.inputs) + lw(&n.outputs) + 44.0).max(NODE_MIN_W).ceil()
}

fn dist(a: Point, b: Point) -> f32 {
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt()
}

fn intersects(a: Rect, b: Rect) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}

fn norm_rect(a: Point, b: Point) -> Rect {
    Rect::new(a.x.min(b.x), a.y.min(b.y), (a.x - b.x).abs(), (a.y - b.y).abs())
}

/// Wire polyline from output point `a` to input point `b`.
fn wire_points(style: WireStyle, a: Point, b: Point) -> Vec<Point> {
    match style {
        WireStyle::Bezier => {
            let dx = ((b.x - a.x).abs() * 0.5).max(40.0);
            let (c1, c2) = (Point::new(a.x + dx, a.y), Point::new(b.x - dx, b.y));
            (0..=24)
                .map(|i| {
                    let t = i as f32 / 24.0;
                    let u = 1.0 - t;
                    let (w0, w1, w2, w3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                    Point::new(w0 * a.x + w1 * c1.x + w2 * c2.x + w3 * b.x, w0 * a.y + w1 * c1.y + w2 * c2.y + w3 * b.y)
                })
                .collect()
        }
        WireStyle::Chamfer => {
            let ym = (a.y + b.y) / 2.0;
            let ortho = if b.x - a.x >= 32.0 {
                let xm = (a.x + b.x) / 2.0;
                vec![a, Point::new(xm, a.y), Point::new(xm, b.y), b]
            } else {
                let (x1, x2) = (a.x + 16.0, b.x - 16.0);
                vec![a, Point::new(x1, a.y), Point::new(x1, ym), Point::new(x2, ym), Point::new(x2, b.y), b]
            };
            chamfer(&ortho, 12.0)
        }
    }
}

/// Cuts every corner of an orthogonal polyline with a 45° segment of up to `c` per side.
fn chamfer(pts: &[Point], c: f32) -> Vec<Point> {
    let mut out = vec![pts[0]];
    for w in pts.windows(3) {
        let (p, q, r) = (w[0], w[1], w[2]);
        let (l1, l2) = (dist(p, q), dist(q, r));
        let k = c.min(l1 / 2.0).min(l2 / 2.0);
        if k < 0.5 {
            out.push(q);
            continue;
        }
        out.push(Point::new(q.x + (p.x - q.x) / l1 * k, q.y + (p.y - q.y) / l1 * k));
        out.push(Point::new(q.x + (r.x - q.x) / l2 * k, q.y + (r.y - q.y) / l2 * k));
    }
    out.push(pts[pts.len() - 1]);
    out
}

fn push_polyline(pts: &[Point], width: f32, color: Color, out: &mut DisplayList) {
    for w in pts.windows(2) {
        out.push(DrawCmd::Line { a: w[0], b: w[1], width, color });
    }
}

impl<Msg: 'static> GraphWidget<Msg> {
    fn emit(&self, sink: &MsgSink<Msg>, ev: GraphEvent) {
        if let Some(cb) = &self.on_event {
            cb.emit(sink, ev);
        }
    }

    fn rect_of(&self, n: &GraphNode) -> Rect {
        let rows = n.inputs.len().max(n.outputs.len()) as f32;
        Rect::new(n.pos.x, n.pos.y, self.widths.get(&n.id).copied().unwrap_or(NODE_MIN_W), HEADER_H + rows * PORT_ROW_H + 8.0)
    }

    fn port_of(&self, n: &GraphNode, output: bool, i: usize) -> Point {
        let x = if output { n.pos.x + self.widths.get(&n.id).copied().unwrap_or(NODE_MIN_W) } else { n.pos.x };
        Point::new(x, n.pos.y + HEADER_H + PORT_ROW_H * (i as f32 + 0.5))
    }

    fn node(&self, id: u64) -> Option<&GraphNode> {
        self.nodes.iter().find(|n| n.id == id)
    }

    /// Position of `id` including an in-progress move.
    fn live_pos(&self, n: &GraphNode) -> Point {
        match &self.drag {
            Drag::Move { offset, .. } if self.selected.contains(&n.id) => Point::new(n.pos.x + offset.x, n.pos.y + offset.y),
            _ => n.pos,
        }
    }

    fn live_node(&self, n: &GraphNode) -> GraphNode {
        GraphNode { pos: self.live_pos(n), ..n.clone() }
    }

    fn port_type(&self, r: PortRef, output: bool) -> Option<&str> {
        let n = self.node(r.node)?;
        let ports = if output { &n.outputs } else { &n.inputs };
        ports.get(r.port).map(|p| p.ty.as_str())
    }

    /// The port under graph point `g` (within the port radius plus slack): `(port, is_output)`.
    fn port_at(&self, g: Point) -> Option<(PortRef, bool)> {
        let reach = (PORT_R + 4.0).max(8.0 / self.view.zoom);
        for n in self.nodes.iter().rev() {
            for (output, ports) in [(true, &n.outputs), (false, &n.inputs)] {
                for i in 0..ports.len() {
                    if dist(self.port_of(n, output, i), g) <= reach {
                        return Some((PortRef { node: n.id, port: i }, output));
                    }
                }
            }
        }
        None
    }

    fn node_at(&self, g: Point) -> Option<u64> {
        self.nodes.iter().rev().find(|n| self.rect_of(n).contains(g)).map(|n| n.id)
    }

    /// The nearest port compatible with a wire held at `anchor`, within [`WIRE_SNAP_PX`] of `g`.
    fn snap_target(&self, anchor: PortRef, output: bool, g: Point) -> Option<PortRef> {
        let ty = self.port_type(anchor, output)?;
        let reach = WIRE_SNAP_PX / self.view.zoom;
        let mut best: Option<(f32, PortRef)> = None;
        for n in self.nodes.iter().filter(|n| n.id != anchor.node) {
            let ports = if output { &n.inputs } else { &n.outputs };
            for (i, p) in ports.iter().enumerate() {
                let d = dist(self.port_of(n, !output, i), g);
                if d <= reach && compatible(ty, &p.ty) && best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, PortRef { node: n.id, port: i }));
                }
            }
        }
        best.map(|(_, r)| r)
    }

    fn minimap_rect(&self, rect: Rect) -> Option<Rect> {
        let m = 8.0;
        (self.minimap && rect.w > MINIMAP.w * 2.0 && rect.h > MINIMAP.h * 2.0)
            .then(|| Rect::new(rect.right() - MINIMAP.w - m, rect.bottom() - MINIMAP.h - m, MINIMAP.w, MINIMAP.h))
    }

    /// Bounds of all nodes in graph coordinates.
    fn bounds(&self) -> Option<Rect> {
        let mut it = self.nodes.iter().map(|n| self.rect_of(&self.live_node(n)));
        let first = it.next()?;
        Some(it.fold(first, |a, b| {
            let (x, y) = (a.x.min(b.x), a.y.min(b.y));
            Rect::new(x, y, a.right().max(b.right()) - x, a.bottom().max(b.bottom()) - y)
        }))
    }

    /// Minimap mapping: the world rect it shows (nodes plus the visible area) and its scale.
    fn minimap_world(&self, rect: Rect) -> (Rect, f32) {
        let vis_a = self.view.to_graph(Point::new(0.0, 0.0));
        let vis = Rect::new(vis_a.x, vis_a.y, rect.w / self.view.zoom, rect.h / self.view.zoom);
        let b = self.bounds().unwrap_or(vis);
        let (x, y) = (b.x.min(vis.x), b.y.min(vis.y));
        let world = Rect::new(x, y, b.right().max(vis.right()) - x, b.bottom().max(vis.bottom()) - y);
        let s = ((MINIMAP.w - 12.0) / world.w.max(1.0)).min((MINIMAP.h - 12.0) / world.h.max(1.0));
        (world, s)
    }

    /// Centres the visible area on the graph point under minimap position `pos` (absolute).
    fn minimap_jump(&mut self, rect: Rect, pos: Point) {
        let Some(mm) = self.minimap_rect(rect) else { return };
        let (world, s) = self.minimap_world(rect);
        let g = Point::new(world.x + (pos.x - mm.x - 6.0) / s, world.y + (pos.y - mm.y - 6.0) / s);
        self.view.pan = Point::new(rect.w / 2.0 - g.x * self.view.zoom, rect.h / 2.0 - g.y * self.view.zoom);
    }

    fn fit(&mut self, rect: Rect) {
        let Some(b) = self.bounds() else { return };
        let m = 32.0;
        let zoom = ((rect.w - 2.0 * m) / b.w.max(1.0)).min((rect.h - 2.0 * m) / b.h.max(1.0)).clamp(GRAPH_ZOOM_RANGE.0, 1.5);
        self.view.zoom = zoom;
        self.view.pan = Point::new(rect.w / 2.0 - (b.x + b.w / 2.0) * zoom, rect.h / 2.0 - (b.y + b.h / 2.0) * zoom);
    }

    fn set_selection(&mut self, ids: Vec<u64>, sink: &MsgSink<Msg>) {
        if ids != self.selected {
            self.selected = ids;
            self.emit(sink, GraphEvent::Selected(self.selected.clone()));
        }
    }

    fn paint_minimap(&self, env: &Env, rect: Rect, out: &mut DisplayList) {
        let Some(mm) = self.minimap_rect(rect) else { return };
        let p = &env.theme.palette;
        out.push(DrawCmd::Rect {
            rect: mm,
            fill: p.panel.with_alpha(230),
            border: Some(Border { width: 1.0, color: p.line }),
            chamfer: env.theme.chamfer_small(),
            shadow: None,
        });
        let (world, s) = self.minimap_world(rect);
        let map =
            |r: Rect| Rect::new(mm.x + 6.0 + (r.x - world.x) * s, mm.y + 6.0 + (r.y - world.y) * s, (r.w * s).max(2.0), (r.h * s).max(2.0));
        for n in &self.nodes {
            let c = if self.selected.contains(&n.id) { p.accent } else { p.text_muted };
            out.push(DrawCmd::fill(map(self.rect_of(&self.live_node(n))), c));
        }
        let a = self.view.to_graph(Point::new(0.0, 0.0));
        let vis = map(Rect::new(a.x, a.y, rect.w / self.view.zoom, rect.h / self.view.zoom));
        out.push(DrawCmd::Rect {
            rect: vis,
            fill: p.focus.with_alpha(40),
            border: Some(Border { width: 1.0, color: p.focus }),
            chamfer: 0.0,
            shadow: None,
        });
    }
}

impl<Msg: 'static> Widget<Msg> for GraphWidget<Msg> {
    fn paint(&self, env: &Env, rect: Rect, state: WidgetState, out: &mut DisplayList) {
        self.rect.set(rect);
        let t = &env.theme;
        let p = &t.palette;
        out.push(DrawCmd::ClipPush(rect));
        out.push(DrawCmd::fill(rect, p.document));
        // Faint grid lines (one command per line, not per cell), skipped when too dense.
        let step = GRID * self.view.zoom;
        if step >= 8.0 {
            let c = p.line.with_alpha(90);
            let mut x = rect.x + self.view.pan.x.rem_euclid(step);
            while x < rect.right() {
                out.push(DrawCmd::fill(Rect::new(x, rect.y, 1.0, rect.h), c));
                x += step;
            }
            let mut y = rect.y + self.view.pan.y.rem_euclid(step);
            while y < rect.bottom() {
                out.push(DrawCmd::fill(Rect::new(rect.x, y, rect.w, 1.0), c));
                y += step;
            }
        }

        // Visible area in graph coordinates, for culling.
        let a = self.view.to_graph(Point::new(0.0, 0.0));
        let visible = Rect::new(a.x - 16.0, a.y - 16.0, rect.w / self.view.zoom + 32.0, rect.h / self.view.zoom + 32.0);
        let z = self.view.zoom;
        out.push(DrawCmd::PushTransform(Transform2D {
            a: z,
            b: 0.0,
            c: 0.0,
            d: z,
            tx: rect.x + self.view.pan.x,
            ty: rect.y + self.view.pan.y,
        }));

        let live: Vec<GraphNode> = self.nodes.iter().map(|n| self.live_node(n)).collect();
        let find = |id: u64| live.iter().find(|n| n.id == id);
        let detached = match &self.drag {
            Drag::Wire { detached, .. } => *detached,
            _ => None,
        };
        for w in self.wires.iter().filter(|w| Some(**w) != detached) {
            let (Some(a), Some(b)) = (find(w.from.node), find(w.to.node)) else { continue };
            let (pa, pb) = (self.port_of(a, true, w.from.port), self.port_of(b, false, w.to.port));
            let b = norm_rect(pa, pb);
            if !intersects(Rect::new(b.x - 60.0, b.y, b.w + 120.0, b.h), visible) {
                continue;
            }
            let ty = a.outputs.get(w.from.port).map_or("", |p| p.ty.as_str());
            push_polyline(&wire_points(self.style, pa, pb), 2.0, port_color(env, ty), out);
        }
        // The wire being dragged, snapped onto its target when one is in reach.
        if let Drag::Wire { anchor, output, cursor, snap, .. } = &self.drag {
            if let Some(n) = find(anchor.node) {
                let pa = self.port_of(n, *output, anchor.port);
                let pb = snap.and_then(|s| find(s.node).map(|m| self.port_of(m, !*output, s.port))).unwrap_or(*cursor);
                let (from, to) = if *output { (pa, pb) } else { (pb, pa) };
                let ty = self.port_type(*anchor, *output).unwrap_or("");
                let c = if snap.is_some() { port_color(env, ty) } else { port_color(env, ty).with_alpha(160) };
                push_polyline(&wire_points(self.style, from, to), if snap.is_some() { 2.5 } else { 2.0 }, c, out);
            }
        }

        let rh = row_height(env);
        for n in live.iter().filter(|n| intersects(self.rect_of(n), visible)) {
            let r = self.rect_of(n);
            let sel = self.selected.contains(&n.id);
            out.push(DrawCmd::Rect {
                rect: r,
                fill: p.panel,
                border: Some(Border { width: if sel { 2.0 } else { 1.0 }, color: if sel { p.accent } else { p.line } }),
                chamfer: t.chamfer_small(),
                shadow: None,
            });
            out.push(DrawCmd::fill(Rect::new(r.x + 1.0, r.y + 1.0, r.w - 2.0, HEADER_H - 1.0), p.control));
            push_text(env, &n.title, Point::new(r.x + 10.0, r.y + (HEADER_H - rh) / 2.0 + 4.0), p.text, out);
            for (output, ports) in [(false, &n.inputs), (true, &n.outputs)] {
                for (i, port) in ports.iter().enumerate() {
                    let c = self.port_of(n, output, i);
                    let hot =
                        matches!(&self.drag, Drag::Wire { snap: Some(s), output: o, .. } if s.node == n.id && s.port == i && *o != output);
                    let rad = if hot { PORT_R + 2.0 } else { PORT_R };
                    out.push(DrawCmd::Rect {
                        rect: Rect::new(c.x - rad, c.y - rad, 2.0 * rad, 2.0 * rad),
                        fill: port_color(env, &port.ty),
                        border: Some(Border { width: 1.0, color: p.panel }),
                        chamfer: rad * 0.6,
                        shadow: None,
                    });
                    let tw = text_width(env, &port.name);
                    let tx = if output { c.x - 12.0 - tw } else { c.x + 12.0 };
                    push_text(env, &port.name, Point::new(tx, c.y - rh / 2.0 + 4.0), p.text_muted, out);
                }
            }
        }
        out.push(DrawCmd::PopTransform);

        if let Drag::Marquee { a, b } = &self.drag {
            let (la, lb) = (self.view.to_local(*a), self.view.to_local(*b));
            let r = norm_rect(Point::new(rect.x + la.x, rect.y + la.y), Point::new(rect.x + lb.x, rect.y + lb.y));
            out.push(DrawCmd::Rect {
                rect: r,
                fill: p.accent.with_alpha(40),
                border: Some(Border { width: 1.0, color: p.accent }),
                chamfer: 0.0,
                shadow: None,
            });
        }
        self.paint_minimap(env, rect, out);
        if state.focused() {
            out.push(DrawCmd::Rect {
                rect,
                fill: Color::rgba(0, 0, 0, 0),
                border: Some(Border { width: 1.0, color: p.focus }),
                chamfer: 0.0,
                shadow: None,
            });
        }
        out.push(DrawCmd::ClipPop);
    }

    fn focusable(&self) -> bool {
        true
    }

    fn pointer_move(&mut self, _env: &Env, rect: Rect, pos: Point) -> bool {
        self.hover = Point::new(pos.x - rect.x, pos.y - rect.y);
        false
    }

    fn press(&mut self, env: &Env, rect: Rect, pos: Point, _clicks: u32, sink: &MsgSink<Msg>) {
        let local = Point::new(pos.x - rect.x, pos.y - rect.y);
        self.hover = local;
        let g = self.view.to_graph(local);
        let shift = env.modifiers().shift;
        if self.minimap_rect(rect).is_some_and(|m| m.contains(pos)) {
            self.minimap_jump(rect, pos);
            self.drag = Drag::Minimap;
        } else if let Some((port, output)) = self.port_at(g) {
            // A wired input lifts its wire: the output end stays anchored.
            let wired = (!output).then(|| self.wires.iter().copied().find(|w| w.to == port)).flatten();
            self.drag = match wired {
                Some(w) => Drag::Wire { anchor: w.from, output: true, cursor: g, snap: Some(port), detached: Some(w) },
                None => Drag::Wire { anchor: port, output, cursor: g, snap: None, detached: None },
            };
        } else if let Some(id) = self.node_at(g) {
            let sel = match (shift, self.selected.contains(&id)) {
                (true, true) => self.selected.iter().copied().filter(|&s| s != id).collect(),
                (true, false) => self.selected.iter().copied().chain([id]).collect(),
                (false, true) => self.selected.clone(),
                (false, false) => vec![id],
            };
            self.set_selection(sel, sink);
            if self.selected.contains(&id) {
                self.drag = Drag::Move { start: g, offset: Point::new(0.0, 0.0) };
            }
        } else if shift {
            self.drag = Drag::Marquee { a: g, b: g };
        } else {
            self.drag = Drag::Pan { start: local, pan0: self.view.pan, moved: false };
        }
    }

    fn drag(&mut self, _env: &Env, rect: Rect, pos: Point, _sink: &MsgSink<Msg>) {
        let local = Point::new(pos.x - rect.x, pos.y - rect.y);
        self.hover = local;
        let g = self.view.to_graph(local);
        match &mut self.drag {
            Drag::Pan { start, pan0, moved } => {
                self.view.pan = Point::new(pan0.x + local.x - start.x, pan0.y + local.y - start.y);
                *moved |= dist(*start, local) > 2.0;
            }
            Drag::Move { start, offset } => *offset = Point::new(g.x - start.x, g.y - start.y),
            Drag::Marquee { b, .. } => *b = g,
            Drag::Wire { anchor, output, .. } => {
                let (anchor, output) = (*anchor, *output);
                let target = self.snap_target(anchor, output, g);
                if let Drag::Wire { cursor, snap, .. } = &mut self.drag {
                    *cursor = g;
                    *snap = target;
                }
            }
            Drag::Minimap => self.minimap_jump(rect, pos),
            Drag::None => {}
        }
    }

    fn release(&mut self, _env: &Env, _rect: Rect, _pos: Point, sink: &MsgSink<Msg>) {
        match std::mem::replace(&mut self.drag, Drag::None) {
            Drag::Move { offset, .. } if offset.x != 0.0 || offset.y != 0.0 => {
                let moved = self
                    .nodes
                    .iter_mut()
                    .filter(|n| self.selected.contains(&n.id))
                    .map(|n| {
                        n.pos = Point::new(n.pos.x + offset.x, n.pos.y + offset.y);
                        (n.id, n.pos)
                    })
                    .collect();
                self.emit(sink, GraphEvent::Moved(moved));
            }
            Drag::Wire { anchor, output, snap, detached, .. } => {
                let new = snap.map(|s| if output { Wire { from: anchor, to: s } } else { Wire { from: s, to: anchor } });
                if new == detached {
                    return;
                }
                if let Some(w) = detached {
                    self.wires.retain(|x| *x != w);
                    self.emit(sink, GraphEvent::Disconnected(w));
                }
                if let Some(w) = new.filter(|w| !self.wires.contains(w)) {
                    // An input takes one wire: the new one replaces any other.
                    if let Some(old) = self.wires.iter().copied().find(|x| x.to == w.to) {
                        self.wires.retain(|x| *x != old);
                        self.emit(sink, GraphEvent::Disconnected(old));
                    }
                    self.wires.push(w);
                    self.emit(sink, GraphEvent::Connected(w));
                }
            }
            Drag::Marquee { a, b } => {
                let r = norm_rect(a, b);
                let hit: Vec<u64> = self.nodes.iter().filter(|n| intersects(self.rect_of(n), r)).map(|n| n.id).collect();
                let mut sel = self.selected.clone();
                sel.extend(hit.into_iter().filter(|id| !self.selected.contains(id)));
                self.set_selection(sel, sink);
            }
            Drag::Pan { moved: false, .. } => self.set_selection(Vec::new(), sink),
            Drag::Pan { .. } | Drag::Minimap => self.emit(sink, GraphEvent::ViewChanged(self.view)),
            _ => {}
        }
    }

    fn wheel(&mut self, env: &Env, _rect: Rect, dx: f32, dy: f32) -> bool {
        if env.modifiers().ctrl {
            self.view.zoom_at((dy * 0.0025).exp(), self.hover);
        } else {
            self.view.pan = Point::new(self.view.pan.x + dx, self.view.pan.y + dy);
        }
        true
    }

    fn key(&mut self, code: &str, mods: Modifiers, sink: &MsgSink<Msg>) -> bool {
        let rect = self.rect.get();
        let center = Point::new(rect.w / 2.0, rect.h / 2.0);
        let step = 48.0;
        match code {
            "ArrowLeft" => self.view.pan.x += step,
            "ArrowRight" => self.view.pan.x -= step,
            "ArrowUp" => self.view.pan.y += step,
            "ArrowDown" => self.view.pan.y -= step,
            "+" | "=" => self.view.zoom_at(1.25, center),
            "-" => self.view.zoom_at(0.8, center),
            "0" => self.view.zoom_at(1.0 / self.view.zoom, center),
            "f" | "F" if !mods.ctrl => self.fit(rect),
            "a" | "A" if mods.ctrl => {
                let all = self.nodes.iter().map(|n| n.id).collect();
                self.set_selection(all, sink);
                return true;
            }
            "Delete" | "Backspace" if !self.selected.is_empty() => {
                self.emit(sink, GraphEvent::Deleted(self.selected.clone()));
                return true;
            }
            "Escape" if !matches!(self.drag, Drag::None) => {
                self.drag = Drag::None;
                return true;
            }
            "Escape" if !self.selected.is_empty() => {
                self.set_selection(Vec::new(), sink);
                return true;
            }
            _ => return false,
        }
        self.emit(sink, GraphEvent::ViewChanged(self.view));
        true
    }

    fn a11y(&self) -> Option<A11y> {
        Some(A11y::new(Role::Generic, "Node graph").value(format!(
            "{} nodes, {} wires, {} selected, zoom {:.0}%",
            self.nodes.len(),
            self.wires.len(),
            self.selected.len(),
            self.view.zoom * 100.0
        )))
    }

    fn save_state(&self) -> Option<Box<dyn Any>> {
        Some(Box::new(SavedGraph { view: self.view, selected: self.selected.clone() }))
    }

    fn load_state(&mut self, state: Box<dyn Any>) {
        if let Ok(s) = state.downcast::<SavedGraph>() {
            self.view = s.view;
            let live: Vec<u64> = self.nodes.iter().map(|n| n.id).collect();
            self.selected = s.selected.into_iter().filter(|id| live.contains(id)).collect();
        }
    }
}
