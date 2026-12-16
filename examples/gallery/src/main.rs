// Copyright (c) Vitaly Golik (mjojo)

//! Widget showcase: tabs, buttons, input, selection, progress, data, commands, values, optics, 0.3.4 motion/RTL/docking, and
//! 0.3.7 vector micro-machines with a magnetic reticle and procedural sound cues.
//! State lives in `Model`.

use hey_core::{Callback, Color, Insets, Key, Point, Rect, Size};
use hey_draw::{BlendMode, Border, DisplayList, DrawCmd, Transform2D};
use hey_layout::{Axis, Direction, Style};
use hey_materials::{GlassCluster, GlassLobe, GlassPanel, MaterialPreset, MeshBackdrop, MeshGradient};
use hey_shell::{App, Command};
use hey_style::{Variant, WidgetState};
use hey_widgets::{
    dock_view_interactive, A11y, Button, Canvas, Checkbox, Column, CommandPalette, ContextMenu, Date, DatePicker, DiffMode, DiffView, Dock,
    DockEvent, DockNode, Dropdown, Env, GraphEvent, GraphNode, KeyMap, Label, List, MagneticReticle, MenuBar, MenuItem, NodeGraph,
    NumberInput, OmniArg, OmniBar, OmniCommand, Panel, PanelId, PanelKind, ProgressBar, Radio, RadioGroup, Role, Slider, SortOrder,
    SoundCue, SoundSynth, Splitter, Stagger, Table, TableEvent, TableRow, Tabs, TextArea, TextInput, TimeSpan, TimeUnit, TimelineScrubber,
    TimelineTrack, Toggle, TreeEvent, TreeItem, TreeView, VariableAxis, VariableLabel, VectorBinding, VectorIcon, VectorMachine, View,
    ViewTimeline, ViewTimelinePhase, Widget, Wire, WireStyle,
};
use std::{cell::Cell, rc::Rc};

const TABS: [&str; 13] = [
    "Buttons",
    "Input",
    "Selection",
    "Progress",
    "Data",
    "Commands",
    "Values",
    "Optics",
    "Motion & Text",
    "Dock & RTL",
    "Micro-Machines",
    "Node Graph",
    "Timeline & Diff",
];
/// Sample rate the gallery renders sound cues at (there is no audio device output yet).
const SOUND_RATE: u32 = 44_100;
/// Planets: name, mean radius in km, moons.
const PLANETS: [(&str, u32, u32); 8] = [
    ("Mercury", 2440, 0),
    ("Venus", 6052, 0),
    ("Earth", 6371, 1),
    ("Mars", 3390, 2),
    ("Jupiter", 69911, 95),
    ("Saturn", 58232, 146),
    ("Uranus", 25362, 28),
    ("Neptune", 24622, 16),
];
const FRUITS: [&str; 4] = ["Apple", "Pear", "Plum", "Cherry"];

#[derive(Debug)]
enum Msg {
    Tab(usize),
    Clicked(&'static str),
    Text(String),
    Notes(String),
    Check(bool),
    Toggle(bool),
    Radio(usize),
    Slide(f32),
    Pick(usize),
    Select(usize),
    Tree(TreeEvent),
    Table(TableEvent),
    Split(f32),
    Command(&'static str),
    Omni(String),
    Number(f64),
    Date(Date),
    ToggleMorph,
    ToggleDroplets,
    AddChip,
    PopChip,
    ReverseChips,
    RtlCheck(bool),
    RtlSlide(f32),
    Dock(DockEvent),
    Play,
    Menu,
    Copy,
    CopyReset,
    Done,
    Ring(f32),
    Sound(SoundCue),
    Graph(GraphEvent),
    WireStyle(bool),
    Seek(f64),
    Rev(f64),
    Unified(bool),
}

struct Model {
    tab: usize,
    last: String,
    text: String,
    notes: String,
    check: bool,
    toggle: bool,
    radio: usize,
    slider: f32,
    pick: usize,
    selected: usize,
    tree: String,
    sort: Option<(usize, SortOrder)>,
    planet: String,
    split: f32,
    command: String,
    number: f64,
    date: Date,
    morph_expanded: bool,
    droplets_merged: bool,
    chips: Vec<u32>,
    next_chip: u32,
    rtl_check: bool,
    rtl_slider: f32,
    dock: Dock,
    playing: bool,
    menu_open: bool,
    copied: bool,
    done: bool,
    ring: f32,
    cues: u32,
    last_cue: String,
    graph: Vec<GraphNode>,
    wires: Vec<Wire>,
    chamfer: bool,
    graph_log: String,
    playhead: f64,
    rev: usize,
    unified: bool,
}

fn update(m: &mut Model, msg: Msg) -> Command<Msg> {
    match msg {
        Msg::Tab(i) => m.tab = i,
        Msg::Graph(e) => {
            m.graph_log = format!("{e:?}");
            match e {
                GraphEvent::Moved(moved) => {
                    for (id, pos) in moved {
                        if let Some(n) = m.graph.iter_mut().find(|n| n.id == id) {
                            n.pos = pos;
                        }
                    }
                }
                GraphEvent::Connected(w) => m.wires.push(w),
                GraphEvent::Disconnected(w) => m.wires.retain(|x| *x != w),
                GraphEvent::Deleted(ids) => {
                    m.graph.retain(|n| !ids.contains(&n.id));
                    m.wires.retain(|w| !ids.contains(&w.from.node) && !ids.contains(&w.to.node));
                }
                GraphEvent::Selected(_) | GraphEvent::ViewChanged(_) => {}
            }
        }
        Msg::WireStyle(on) => m.chamfer = on,
        Msg::Seek(t) => m.playhead = t,
        Msg::Rev(r) => m.rev = (r as usize).clamp(1, REVISIONS.len() - 1),
        Msg::Unified(on) => m.unified = on,
        Msg::Clicked(s) => m.last = format!("Clicked: {s}"),
        Msg::Text(s) => m.text = s,
        Msg::Notes(s) => m.notes = s,
        Msg::Check(v) => m.check = v,
        Msg::Toggle(v) => m.toggle = v,
        Msg::Radio(i) => m.radio = i,
        Msg::Slide(v) => m.slider = v,
        Msg::Pick(i) => m.pick = i,
        Msg::Select(i) => m.selected = i,
        Msg::Tree(TreeEvent::Select(id) | TreeEvent::Activate(id)) => m.tree = id,
        Msg::Tree(_) => {}
        Msg::Table(TableEvent::Sort(col, order)) => m.sort = Some((col, order)),
        Msg::Table(TableEvent::Selection(rows)) => m.planet = rows.iter().map(|&i| planets(m.sort)[i].0).collect::<Vec<_>>().join(", "),
        Msg::Table(_) => {}
        Msg::Split(r) => m.split = r,
        Msg::Command(c) => m.command = format!("Command: {c}"),
        Msg::Omni(c) => m.command = format!("Command: {c}"),
        Msg::Number(v) => m.number = v,
        Msg::Date(d) => m.date = d,
        Msg::ToggleMorph => m.morph_expanded = !m.morph_expanded,
        Msg::ToggleDroplets => m.droplets_merged = !m.droplets_merged,
        Msg::AddChip => {
            if m.chips.len() < 8 {
                m.chips.push(m.next_chip);
                m.next_chip += 1;
            }
        }
        Msg::PopChip => {
            m.chips.pop();
        }
        Msg::ReverseChips => {
            m.chips.reverse();
        }
        Msg::RtlCheck(v) => m.rtl_check = v,
        Msg::RtlSlide(v) => m.rtl_slider = v,
        Msg::Dock(ev) => {
            m.dock.apply(ev);
        }
        Msg::Play => m.playing = !m.playing,
        Msg::Menu => m.menu_open = !m.menu_open,
        Msg::Copy => {
            m.copied = true;
            return Command::after(std::time::Duration::from_millis(1500), Msg::CopyReset);
        }
        Msg::CopyReset => m.copied = false,
        Msg::Done => m.done = !m.done,
        Msg::Ring(v) => m.ring = v,
        Msg::Sound(cue) => {
            // No audio device output before 0.6.0: render the cue and show what it would play.
            let pcm = SoundSynth::new(SOUND_RATE).render(&cue);
            let peak = pcm.iter().fold(0.0f32, |a, s| a.max(s.abs()));
            m.cues += 1;
            m.last_cue = format!(
                "Cue #{}: {:?}, velocity {:.2}, pitch {:+.1} st -> {} samples ({:.0} ms), peak {:.2}",
                m.cues,
                cue.kind,
                cue.velocity,
                cue.pitch,
                pcm.len(),
                pcm.len() as f32 * 1000.0 / SOUND_RATE as f32,
                peak
            );
        }
    }
    Command::none()
}

fn label(key: &'static str, text: String) -> View<Msg> {
    View::leaf(key, text.clone(), move |ui, p| Label::add(ui, p, &text))
}

fn button(label: &'static str, variant: Variant) -> View<Msg> {
    View::leaf(label, variant as u8, move |ui, p| Button::add(ui, p, label, variant, Callback::new(move |_| Msg::Clicked(label))))
}

/// Custom surface card used to showcase full layout morphing of size, chamfer, Oklab colour, and group opacity.
struct MorphSurface {
    fill: Color,
    chamfer: f32,
}

impl Widget<Msg> for MorphSurface {
    fn paint(&self, env: &Env, rect: Rect, _state: WidgetState, out: &mut DisplayList) {
        out.push(DrawCmd::Rect {
            rect,
            fill: self.fill,
            border: Some(Border { width: 1.5, color: env.theme.palette.line }),
            chamfer: self.chamfer,
            shadow: None,
        });
    }
}

/// Builds a `DisplayList` showcasing `PushLayer` (`Screen` blend) and `PushTransform` (rotation + scale).
fn layers_and_transforms_list() -> DisplayList {
    let mut dl = DisplayList::new();
    dl.push(DrawCmd::Rect {
        rect: Rect::new(0.0, 0.0, 220.0, 88.0),
        fill: Color::hex(0x131722),
        border: Some(Border { width: 1.0, color: Color::hex(0x2E3446) }),
        chamfer: 8.0,
        shadow: None,
    });
    dl.push(DrawCmd::Rect {
        rect: Rect::new(22.0, 16.0, 72.0, 56.0),
        fill: Color::hex(0x1E88E5),
        border: None,
        chamfer: 10.0,
        shadow: None,
    });
    dl.push(DrawCmd::PushLayer { opacity: 0.88, blend: BlendMode::Screen });
    dl.push(DrawCmd::PushTransform(Transform2D::rotate_around(0.24, Point::new(105.0, 44.0))));
    dl.push(DrawCmd::Rect {
        rect: Rect::new(66.0, 16.0, 78.0, 52.0),
        fill: Color::hex(0xFF6D00),
        border: None,
        chamfer: 12.0,
        shadow: None,
    });
    dl.push(DrawCmd::PopTransform);
    dl.push(DrawCmd::PopLayer);
    dl
}

/// The planets in the table's order.
fn planets(sort: Option<(usize, SortOrder)>) -> Vec<(&'static str, u32, u32)> {
    let mut rows = PLANETS.to_vec();
    if let Some((col, order)) = sort {
        rows.sort_by(|a, b| match col {
            0 => a.0.cmp(b.0),
            1 => a.1.cmp(&b.1),
            _ => a.2.cmp(&b.2),
        });
        if order == SortOrder::Descending {
            rows.reverse();
        }
    }
    rows
}

fn command(label: &str, name: &'static str) -> MenuItem<Msg> {
    MenuItem::callback(label, Callback::new(move |_| Msg::Command(name)))
}

fn omnibar() -> View<Msg> {
    OmniBar::new(vec![
        OmniCommand::new("Go to line", |a| Msg::Omni(format!("go to {}:{}", a.get("line").unwrap_or("1"), a.get("column").unwrap_or("1"))))
            .arg(OmniArg::number("line"))
            .arg(OmniArg::number("column").optional().placeholder("column (optional)"))
            .preview(|a| format!("Jump to line {}, column {}", a.get("line").unwrap_or("…"), a.get("column").unwrap_or("1"))),
        OmniCommand::new("Set theme", |a| Msg::Omni(format!("theme {}", a.get("theme").unwrap_or_default())))
            .arg(OmniArg::choice("theme", ["Dark", "Light", "High contrast"]))
            .preview(|a| format!("Switch to the {} theme", a.get("theme").unwrap_or("…"))),
        OmniCommand::new("Rename symbol", |a| Msg::Omni(format!("rename to {}", a.get("name").unwrap_or_default())))
            .arg(OmniArg::text("name").placeholder("new name"))
            .preview(|a| format!("Rename `model` to `{}` (3 references)", a.get("name").unwrap_or("…"))),
        OmniCommand::new("Reload window", |_| Msg::Omni("reload".into())),
    ])
    .view("omnibar")
}

fn commands() -> Vec<MenuItem<Msg>> {
    vec![
        command("&New", "new").shortcut("Ctrl+N"),
        command("&Open…", "open").shortcut("Ctrl+O"),
        command("&Save", "save").shortcut("Ctrl+S"),
        MenuItem::separator(),
        command("E&xport", "export").enabled(false),
    ]
}

fn data_page(m: &Model) -> Vec<View<Msg>> {
    let tree = TreeView::new(vec![
        TreeItem::new("inner", "Inner planets")
            .open()
            .children(["Mercury", "Venus", "Earth", "Mars"].iter().map(|p| TreeItem::new(*p, *p)).collect()),
        TreeItem::new("outer", "Outer planets").children(vec![
            TreeItem::new("giants", "Gas giants").children(vec![TreeItem::new("Jupiter", "Jupiter"), TreeItem::new("Saturn", "Saturn")]),
            TreeItem::new("ice", "Ice giants").children(vec![TreeItem::new("Uranus", "Uranus"), TreeItem::new("Neptune", "Neptune")]),
        ]),
    ])
    .label("Planets by kind")
    .selected(m.tree.clone())
    .rows_visible(8)
    .style(Style::leaf().grow(1.0))
    .view("tree", Callback::new(Msg::Tree));
    let columns = vec![Column::new("Planet", 120.0), Column::new("Radius, km", 110.0).numeric(), Column::new("Moons", 80.0).numeric()];
    let rows = planets(m.sort).into_iter().map(|(n, r, k)| TableRow::new(n, vec![n.to_string(), r.to_string(), k.to_string()])).collect();
    let mut table = Table::new(columns, rows).label("Planets").rows_visible(8).style(Style::leaf().grow(1.0));
    if let Some((col, order)) = m.sort {
        table = table.sort(col, order);
    }
    vec![
        Splitter::new(Axis::Row, m.split).label("Tree and table").style(Style::row().grow(1.0).height(260.0)).view(
            "split",
            vec![tree],
            vec![table.view("table", Callback::new(Msg::Table))],
            Callback::new(Msg::Split),
        ),
        label("data-sel", format!("Tree: {}; table: {}", m.tree, m.planet)),
    ]
}

fn motion_page(m: &Model) -> Vec<View<Msg>> {
    let (w, h, chamfer, hex, opacity, tag): (f32, f32, f32, u32, f32, &str) = if m.morph_expanded {
        (280.0, 84.0, 20.0, 0xD84315, 1.0, "Expanded • Oklab Coral • 20px chamfer")
    } else {
        (190.0, 56.0, 4.0, 0x1565C0, 0.62, "Compact • 62% PushLayer")
    };
    let fill = Color::hex(hex);

    let scroll_items: Vec<View<Msg>> = (0..10)
        .map(|i| {
            VariableLabel::new(
                format!("Scroll wheel here #{i} — ViewTimeline + scroll speed"),
                vec![VariableAxis::weight(360.0).on_hover(760.0).on_scroll(280.0).clamp(150.0, 900.0)],
            )
            .font_size(16.0)
            .view(u64::from(i as u32 + 100))
            .view_timeline(ViewTimeline::phase(ViewTimelinePhase::Cover).opacity(0.42, 1.0))
        })
        .collect();

    let stagger_chips: Vec<View<Msg>> = m
        .chips
        .iter()
        .map(|&id| {
            let txt = format!("Chip #{id}");
            View::container(
                Key::Name(format!("chip-{id}")),
                Style::row().padding(Insets::symmetric(12.0, 6.0)),
                vec![
                    View::leaf(Key::Name(format!("chip-bg-{id}")), id, |ui, p| Panel::add(ui, p, Style::row(), PanelKind::Panel)),
                    View::leaf(Key::Name(format!("chip-lbl-{id}")), txt.clone(), move |ui, p| Label::add(ui, p, &txt)),
                ],
            )
            .morph_exit()
        })
        .collect();

    vec![
        VariableLabel::new("MSDF Kinetic Headline (hover & press me)", vec![VariableAxis::weight(340.0).on_hover(820.0).on_press(900.0)])
            .font_size(48.0)
            .view("msdf-headline"),
        View::container(
            "motion-row",
            Style::row().gap(16.0),
            vec![
                Canvas::from_list(layers_and_transforms_list())
                    .size(220.0, 88.0)
                    .a11y(A11y::new(Role::Image, "PushLayer Screen + PushTransform rotate"))
                    .view("layer-canvas", ()),
                View::container(
                    "morph-col",
                    Style::column().gap(8.0),
                    vec![
                        View::leaf("morph-btn", m.morph_expanded, |ui, p| {
                            Button::add(ui, p, "Toggle Full Morph", Variant::Primary, Callback::new(|_| Msg::ToggleMorph))
                        }),
                        View::widget(
                            "morph-card",
                            Style::column().size(w, h).padding(Insets::all(12.0)),
                            (chamfer.to_bits(), hex),
                            move |_| MorphSurface { fill, chamfer },
                            vec![label("morph-lbl", tag.into())],
                        )
                        .morph_opacity(opacity),
                    ],
                ),
            ],
        ),
        View::container(
            "stagger-controls",
            Style::row().gap(8.0),
            vec![
                View::leaf("chip-add", (), |ui, p| Button::add(ui, p, "Add Chip", Variant::Primary, Callback::new(|_| Msg::AddChip))),
                View::leaf("chip-rev", (), |ui, p| {
                    Button::add(ui, p, "Reverse Cascade", Variant::Secondary, Callback::new(|_| Msg::ReverseChips))
                }),
                View::leaf("chip-pop", (), |ui, p| Button::add(ui, p, "Pop Exit Ghost", Variant::Danger, Callback::new(|_| Msg::PopChip))),
            ],
        ),
        View::container("stagger-row", Style::row().gap(8.0), stagger_chips).stagger(Stagger::ms(35.0)),
        View::container(
            "kinetic-scroll",
            Style::column().size(520.0, 96.0).padding(Insets::all(8.0)).gap(4.0).scroll(false, true),
            scroll_items,
        ),
    ]
}

fn dock_and_rtl_page(m: &Model) -> Vec<View<Msg>> {
    let dock_title = |p: PanelId| match p {
        1 => "Inspector".into(),
        2 => "Console".into(),
        _ => "Preview".into(),
    };
    let dock_content = |p: PanelId| -> Vec<View<Msg>> {
        vec![View::container_query(Key::Name(format!("dock-cq-{p}")), Style::column().padding(Insets::all(10.0)), move |cs| {
            let mode = if cs.is_narrow(240.0) { "Compact (<240px)" } else { "Wide (>=240px)" };
            let detail = match p {
                1 => format!("ContainerQuery [{mode}, {:.0}x{:.0}] — split dock tabs to switch layout!", cs.width, cs.height),
                2 => format!("Console [{mode}]: cross-whitespace shaping & MSDF active."),
                _ => format!("Preview [{mode}]: live dock tree updates via Dock::apply."),
            };
            if cs.is_narrow(240.0) {
                vec![View::leaf(Key::Name(format!("dq-n-{p}")), detail.clone(), move |ui, parent| Label::add(ui, parent, &detail))]
            } else {
                vec![View::container(
                    Key::Name(format!("dq-w-row-{p}")),
                    Style::row().gap(12.0),
                    vec![View::leaf(Key::Name(format!("dq-w1-{p}")), detail.clone(), move |ui, parent| Label::add(ui, parent, &detail))],
                )]
            }
        })]
    };

    let dock_box = match m.dock.main() {
        Some(root) => View::container(
            "dock-host",
            Style::column().size(540.0, 165.0),
            vec![dock_view_interactive(root, &dock_title, &dock_content, &Callback::new(Msg::Dock))],
        ),
        None => label("dock-empty", "No dock panels".into()),
    };

    let rtl_chk = m.rtl_check;
    let rtl_val = m.rtl_slider;
    let rtl_subtree = View::container(
        "rtl-subtree",
        Style::column().direction(Direction::Rtl).size(540.0, 110.0).padding(Insets::all(10.0)).gap(6.0),
        vec![
            label("rtl-marks", "שָׁלוֹם עוֹלָם • مَرْحَبًا بِالْعَالَمِ (RTL Subtree + GPOS Marks)".into()),
            View::container(
                "rtl-controls",
                Style::row().gap(16.0),
                vec![
                    View::leaf("rtl-cb", rtl_chk, move |ui, p| {
                        Checkbox::add(ui, p, "Mirrored Check", rtl_chk, Callback::new(Msg::RtlCheck))
                    }),
                    View::leaf("rtl-sl", (), move |ui, p| Slider::add(ui, p, 0.0, 100.0, rtl_val, 220.0, Callback::new(Msg::RtlSlide))),
                ],
            ),
        ],
    );

    vec![dock_box, rtl_subtree]
}

fn sample_graph() -> Vec<GraphNode> {
    vec![
        GraphNode::new(1, "Camera", Point::new(40.0, 60.0)).output("frame", "image").output("depth", "f32"),
        GraphNode::new(2, "Denoise", Point::new(300.0, 40.0)).input("frame", "image").input("strength", "f32").output("frame", "image"),
        GraphNode::new(3, "Depth blur", Point::new(320.0, 260.0)).input("depth", "f32").input("frame", "image").output("frame", "image"),
        GraphNode::new(4, "Composite", Point::new(600.0, 150.0)).input("a", "image").input("b", "image").output("out", "image"),
        GraphNode::new(5, "Viewer", Point::new(820.0, 380.0)).input("in", "any"),
        GraphNode::new(6, "Noise", Point::new(60.0, 360.0)).output("value", "f32"),
    ]
}

/// Successive versions of a snippet, browsed with a step scrubber.
const REVISIONS: [&str; 5] = [
    "fn main() {\n    let speed = 10;\n    run(speed);\n}\n",
    "fn main() {\n    let speed = 10;\n    let name = \"hey\";\n    run(speed);\n}\n",
    "fn main() {\n    let speed = 25;\n    let name = \"hey\";\n    println!(\"{name}\");\n    run(speed);\n}\n",
    "fn main() {\n    let speed = 25;\n    let name = \"hey\";\n    println!(\"{name}: {speed}\");\n    for i in 0..3 {\n        step(i);\n    }\n    run(speed);\n}\n",
    "fn main() {\n    let speed = 25;\n    let name = \"hey\";\n    println!(\"{name}: {speed}\");\n    for i in 0..3 {\n        step(i);\n    }\n    finish();\n}\n",
];

fn timeline_diff_page(m: &Model) -> Vec<View<Msg>> {
    let fps = (0..400).map(|i| (i as f64 * 10.0, 60.0 - (i as f32 * 0.07).sin() * 8.0 - if i % 53 == 0 { 25.0 } else { 0.0 }));
    let anim = TimelineScrubber::new(4000.0, m.playhead)
        .track(TimelineTrack::keys("Position", [0.0, 500.0, 1200.0, 1530.0, 2600.0, 3900.0]))
        .track(TimelineTrack::values("FPS", fps))
        .track(TimelineTrack::spans("Clips", [TimeSpan::new(200.0, 1400.0, "intro"), TimeSpan::new(1800.0, 3300.0, "main loop")]))
        .on_seek(Callback::new(Msg::Seek))
        .view("anim");
    let revs = TimelineScrubber::new((REVISIONS.len() - 1) as f64, m.rev as f64)
        .unit(TimeUnit::Steps)
        .track(TimelineTrack::keys("Revisions", (0..REVISIONS.len()).map(|i| i as f64)))
        .on_seek(Callback::new(Msg::Rev))
        .view("revs");
    let mode = if m.unified { DiffMode::Unified } else { DiffMode::SideBySide };
    vec![
        anim,
        revs,
        View::leaf("unified", m.unified, {
            let on = m.unified;
            move |ui, p| Toggle::add(ui, p, "Unified", on, Callback::new(Msg::Unified))
        }),
        DiffView::new(REVISIONS[m.rev - 1], REVISIONS[m.rev]).mode(mode).context(2).height(260.0).view("diff"),
        label(
            "td-hint",
            format!(
                "Revision {} vs {}. Scrub with the mouse (Alt: no snap), Ctrl+wheel zooms, , / . jump keys; n / p jump changes",
                m.rev - 1,
                m.rev
            ),
        ),
    ]
}

fn node_graph_page(m: &Model) -> Vec<View<Msg>> {
    let style = if m.chamfer { WireStyle::Chamfer } else { WireStyle::Bezier };
    vec![
        View::leaf("chamfer", m.chamfer, {
            let on = m.chamfer;
            move |ui, p| Toggle::add(ui, p, "Chamfered traces", on, Callback::new(Msg::WireStyle))
        }),
        NodeGraph::new(m.graph.clone(), m.wires.clone())
            .wire_style(style)
            .size(960.0, 520.0)
            .on_event(Callback::new(Msg::Graph))
            .view("graph"),
        label("graph-log", m.graph_log.clone()),
    ]
}

fn micro_machines_page(m: &Model) -> Vec<View<Msg>> {
    let icon = |vm: VectorMachine<Msg>, key: &'static str| vm.size(28.0).stroke(2.2).view(key).magnetic(MagneticReticle::new());
    let ring = m.ring;
    vec![
        label("mm-hint", "Hover the icons: a magnetic reticle pulls them 2-3 px toward the pointer. Click to morph.".into()),
        View::container(
            "mm-toolbar",
            Style::row().gap(18.0),
            vec![
                icon(
                    VectorMachine::toggle(VectorIcon::Play, VectorIcon::Pause, m.playing)
                        .label(if m.playing { "Pause" } else { "Play" })
                        .on_click(Callback::new(|_| Msg::Play)),
                    "mm-play",
                ),
                icon(
                    VectorMachine::toggle(VectorIcon::Menu, VectorIcon::Close, m.menu_open)
                        .label(if m.menu_open { "Close menu" } else { "Open menu" })
                        .on_click(Callback::new(|_| Msg::Menu)),
                    "mm-menu",
                ),
                icon(
                    VectorMachine::toggle(VectorIcon::Copy, VectorIcon::Check, m.copied)
                        .label(if m.copied { "Copied" } else { "Copy" })
                        .on_click(Callback::new(|_| Msg::Copy)),
                    "mm-copy",
                ),
            ],
        ),
        View::container(
            "mm-trim",
            Style::row().gap(18.0),
            vec![
                VectorMachine::spinner().size(28.0).label("Loading").view("mm-spinner"),
                VectorMachine::progress_ring(ring / 100.0).size(28.0).label("Progress").view("mm-ring"),
                VectorMachine::new([VectorIcon::ChevronRight])
                    .bind(VectorBinding::Rotate { from_deg: 0.0, to_deg: 90.0 })
                    .value(ring / 100.0)
                    .size(28.0)
                    .label("Disclosure")
                    .view("mm-chevron"),
                View::leaf("mm-done-btn", m.done, |ui, p| {
                    Button::add(ui, p, "Toggle check", Variant::Secondary, Callback::new(|_| Msg::Done))
                }),
            ]
            .into_iter()
            // The check is unmounted while hidden, so every reappearance replays the draw-on trim.
            .chain(m.done.then(|| VectorMachine::checkmark().size(28.0).stroke(2.6).label("Done").view("mm-check")))
            .collect(),
        ),
        View::leaf("mm-slider", (), move |ui, p| Slider::add(ui, p, 0.0, 100.0, ring, 300.0, Callback::new(Msg::Ring))),
        label("mm-ring-val", format!("Ring and chevron follow the slider: {ring:.0}%")),
        label("mm-cue", m.last_cue.clone()),
    ]
}

fn page(m: &Model) -> Vec<View<Msg>> {
    match m.tab {
        0 => vec![
            View::container(
                "variants",
                Style::row().gap(8.0),
                vec![button("Primary", Variant::Primary), button("Secondary", Variant::Secondary), button("Danger", Variant::Danger)],
            ),
            label("last", m.last.clone()),
        ],
        1 => vec![
            View::leaf("input", (), |ui, p| TextInput::add(ui, p, "", 360.0, Callback::new(Msg::Text))),
            label("echo", format!("Entered: {}", m.text)),
            View::leaf("area", (), |ui, p| TextArea::add(ui, p, "Multiline text", 360.0, 5, Callback::new(Msg::Notes))),
            label("len", format!("Characters in notes: {}", m.notes.chars().count())),
        ],
        2 => {
            let (c, t, r) = (m.check, m.toggle, m.radio);
            vec![
                View::leaf("check", c, move |ui, p| Checkbox::add(ui, p, "Checkbox", c, Callback::new(Msg::Check))),
                View::leaf("toggle", t, move |ui, p| Toggle::add(ui, p, "Toggle", t, Callback::new(Msg::Toggle))),
                View::leaf("radios", r, move |ui, p| {
                    let col = ui.add_container(p, Style::column().gap(4.0));
                    let group: RadioGroup = Rc::new(Cell::new(Some(r)));
                    for (i, name) in ["One", "Two", "Three"].iter().enumerate() {
                        Radio::add(ui, col, name, i, group.clone(), Callback::new(Msg::Radio));
                    }
                    col
                }),
                View::leaf("dd", m.pick, {
                    let pick = m.pick;
                    move |ui, p| Dropdown::add(ui, p, FRUITS.iter().map(|s| s.to_string()).collect(), pick, 200.0, Callback::new(Msg::Pick))
                }),
                View::leaf("list", (), |ui, p| {
                    List::add(ui, p, FRUITS.iter().map(|s| s.to_string()).collect(), 200.0, 4, Callback::new(Msg::Select))
                }),
                label("sel", format!("List: {}, dropdown: {}", FRUITS[m.selected], FRUITS[m.pick])),
            ]
        }
        3 => {
            let v = m.slider;
            vec![
                View::leaf("slider", (), move |ui, p| Slider::add(ui, p, 0.0, 100.0, v, 300.0, Callback::new(Msg::Slide))),
                View::leaf("bar", v.to_bits(), move |ui, p| ProgressBar::add(ui, p, v / 100.0, 300.0)),
                label("val", format!("Value: {v:.0}%")),
            ]
        }
        4 => data_page(m),
        5 => vec![
            MenuBar::new().menu("&File", commands()).menu("&Edit", vec![command("&Undo", "undo").shortcut("Ctrl+Z")]).view("menubar"),
            CommandPalette::new(commands()).view("palette"),
            omnibar(),
            KeyMap::new()
                .bind("Ctrl+K Ctrl+S", "Save all", Callback::new(|_| Msg::Omni("save all (chord)".into())))
                .bind("Ctrl+K Z", "Zen mode", Callback::new(|_| Msg::Omni("zen mode (chord)".into())))
                .bind("g g", "Go to top", Callback::new(|_| Msg::Omni("go to top (chord)".into())))
                .view("keys"),
            ContextMenu::view(
                "region",
                Style::column().padding(Insets::all(16.0)),
                vec![command("&Copy", "copy"), command("&Paste", "paste")],
                vec![label("hint", "Right-click here, press Alt or F10 for the menu, Ctrl+Shift+P or F1 for the palette, Ctrl+P for the omnibar, Ctrl+K for chords".into())],
            ),
            label("command", m.command.clone()),
        ],
        6 => vec![
            NumberInput::new(m.number).range(0.0, 1000.0).step(0.5).decimals(1).label("Amount").view("number", Callback::new(Msg::Number)),
            DatePicker::new(m.date).label("Date").view("date", Callback::new(Msg::Date)),
            label("values", format!("Amount: {}, date: {}", m.number, m.date)),
        ],
        7 => optics_page(m),
        8 => motion_page(m),
        9 => dock_and_rtl_page(m),
        10 => micro_machines_page(m),
        11 => node_graph_page(m),
        _ => timeline_diff_page(m),
    }
}

fn optics_page(m: &Model) -> Vec<View<Msg>> {
    let backdrop = MeshBackdrop::new(
        MeshGradient::grid(
            3,
            3,
            &[
                Color::hex(0x0D1224),
                Color::hex(0x00B4D8),
                Color::hex(0x1B1438),
                Color::hex(0x5A189A),
                Color::hex(0xFF4D8D),
                Color::hex(0x06D6A0),
                Color::hex(0x0F172A),
                Color::hex(0xFFB703),
                Color::hex(0x131A2E),
            ],
        )
        .displace(1, 1, 0.06, -0.05),
    )
    .chamfer(14.0)
    .animate(0.65, 0.065);

    let pill_gap = if m.droplets_merged { 2.0 } else { 44.0 };
    let action_label = if m.droplets_merged { "Split Droplets" } else { "Fuse Droplets" };
    let state_text = if m.droplets_merged {
        "Smooth-union fused capsule (shared LightRig border glow)"
    } else {
        "Separated liquid-glass droplets (click Fuse or move cursor near borders)"
    };

    vec![backdrop.view(
        "optics-mesh-stage",
        Style::column().padding(Insets::all(18.0)).gap(14.0),
        vec![
            View::container(
                "cluster-controls",
                Style::row().gap(12.0),
                vec![
                    View::leaf("fuse-btn", m.droplets_merged, move |ui, p| {
                        Button::add(ui, p, action_label, Variant::Primary, Callback::new(|_| Msg::ToggleDroplets))
                    }),
                    label("cluster-hint", state_text.into()),
                ],
            ),
            GlassCluster::view(
                "liquid-cluster",
                Style::row().gap(pill_gap).padding(Insets::all(6.0)),
                MaterialPreset::LiquidGlass,
                26.0,
                vec![
                    GlassLobe::view(
                        "lobe-alpha",
                        Style::row().padding(Insets::symmetric(16.0, 10.0)),
                        Some(10.0),
                        vec![label("lobe-a-txt", "Alpha Lens".into())],
                    )
                    .morph(),
                    GlassLobe::view(
                        "lobe-prism",
                        Style::row().padding(Insets::symmetric(16.0, 10.0)),
                        Some(10.0),
                        vec![label("lobe-b-txt", "Prism Meniscus".into())],
                    )
                    .morph(),
                    GlassLobe::view(
                        "lobe-hdr",
                        Style::row().padding(Insets::symmetric(16.0, 10.0)),
                        Some(10.0),
                        vec![label("lobe-c-txt", "OKLCH Droplet".into())],
                    )
                    .morph(),
                ],
            ),
            View::container(
                "optics-row-1",
                Style::row().gap(12.0),
                vec![
                    GlassPanel::view(
                        "glass-card",
                        Style::column().padding(Insets::all(14.0)).gap(6.0),
                        MaterialPreset::LiquidGlass,
                        vec![label("lg-title", "Liquid Glass".into()), label("lg-desc", "SDF refraction + Kawase blur + Fresnel".into())],
                    ),
                    GlassPanel::view(
                        "crystal-card",
                        Style::column().padding(Insets::all(14.0)).gap(6.0),
                        MaterialPreset::ChamferedCrystal,
                        vec![
                            label("cc-title", "Chamfered Crystal".into()),
                            label("cc-desc", "45 deg prism + RGB chromatic dispersion".into()),
                        ],
                    ),
                ],
            ),
            View::container(
                "optics-row-2",
                Style::row().gap(12.0),
                vec![
                    GlassPanel::view(
                        "metal-card",
                        Style::column().padding(Insets::all(14.0)).gap(6.0),
                        MaterialPreset::BrushedMetal,
                        vec![label("bm-title", "Brushed Metal".into()), label("bm-desc", "Anisotropic grain + shared LightRig".into())],
                    ),
                    GlassPanel::view(
                        "neon-card",
                        Style::column().padding(Insets::all(14.0)).gap(6.0),
                        MaterialPreset::NeonEdge { hdr_boost: 2.4 },
                        vec![label("ne-title", "HDR Neon Edge".into()), label("ne-desc", "Extended >100 nit rim (HEY_HDR=1)".into())],
                    ),
                ],
            ),
        ],
    )]
}

fn view(m: &Model) -> Vec<View<Msg>> {
    let tab = m.tab;
    vec![View::container(
        "root",
        Style::column().padding(Insets::all(24.0)).gap(12.0),
        vec![
            View::leaf("title", (), |ui, p| Label::add(ui, p, "Hey widget gallery")),
            // Eleven tabs overflow a default window: the strip scrolls horizontally.
            View::container(
                "tabs-strip",
                Style::row().scroll(true, false),
                vec![View::leaf("tabs", tab, move |ui, p| Tabs::add(ui, p, &TABS, tab, Callback::new(Msg::Tab)))],
            ),
            View::container("page", Style::column().padding(Insets::all(16.0)).gap(10.0), page(m)),
        ],
    )]
}

fn main() {
    let onest = concat!(env!("CARGO_MANIFEST_DIR"), "/../../design/fonts/onest/Onest[wght].ttf");
    let arabic = concat!(env!("CARGO_MANIFEST_DIR"), "/../../design/fonts/notosansarabic/NotoSansArabic[wdth,wght].ttf");
    let hebrew = concat!(env!("CARGO_MANIFEST_DIR"), "/../../design/fonts/notosanshebrew/NotoSansHebrew[wdth,wght].ttf");
    // `--tab <name>` opens a tab directly (handy for screenshots and QA).
    let args: Vec<String> = std::env::args().collect();
    let tab = args
        .iter()
        .position(|a| a == "--tab")
        .and_then(|i| args.get(i + 1))
        .and_then(|name| TABS.iter().position(|t| t.eq_ignore_ascii_case(name)))
        .unwrap_or(0);
    let model = Model {
        tab,
        last: "Press a button".into(),
        text: String::new(),
        notes: String::new(),
        check: false,
        toggle: false,
        radio: 0,
        slider: 40.0,
        pick: 0,
        selected: 0,
        tree: "Earth".into(),
        sort: None,
        planet: String::new(),
        split: 0.4,
        command: "Command: none yet".into(),
        number: 12.5,
        date: Date::new(2026, 12, 3).unwrap_or(Date::from_days_since_epoch(0)),
        morph_expanded: false,
        droplets_merged: false,
        chips: vec![1, 2, 3, 4],
        next_chip: 5,
        rtl_check: true,
        rtl_slider: 35.0,
        dock: Dock::new(DockNode::split(Axis::Row, 0.52, DockNode::group([1, 2]), DockNode::group([3]))),
        playing: false,
        menu_open: false,
        copied: false,
        done: false,
        ring: 35.0,
        cues: 0,
        last_cue: "Sound cues: drag the slider or click an icon".into(),
        graph: sample_graph(),
        wires: vec![Wire::new(1, 0, 2, 0), Wire::new(1, 1, 3, 0), Wire::new(2, 0, 4, 0), Wire::new(3, 0, 4, 1), Wire::new(4, 0, 5, 0)],
        chamfer: false,
        graph_log: "Drag nodes and ports; Shift+drag selects; Ctrl+wheel zooms; F fits".into(),
        playhead: 1530.0,
        rev: 3,
        unified: false,
    };
    let _ = Size::new(0.0, 0.0);
    if let Err(e) = App::new(model)
        .update(update)
        .view(view)
        .on_sound(|cue| Some(Msg::Sound(cue)))
        .font(onest)
        .font(arabic)
        .font(hebrew)
        .title("Hey — gallery")
        .run()
    {
        eprintln!("error: {e}");
    }
}
