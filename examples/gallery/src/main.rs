// Copyright (c) Vitaly Golik (mjojo)

//! Widget showcase: tabs, buttons, input, selection, progress, data, commands and values.
//! State lives in `Model`.

use hey_core::{Callback, Insets};
use hey_layout::{Axis, Style};
use hey_materials::{GlassPanel, MaterialPreset};
use hey_shell::{App, Command};
use hey_style::Variant;
use hey_widgets::{
    Button, Checkbox, Column, CommandPalette, ContextMenu, Date, DatePicker, Dropdown, Label, List, MenuBar, MenuItem, NumberInput,
    ProgressBar, Radio, RadioGroup, Slider, SortOrder, Splitter, Table, TableEvent, TableRow, Tabs, TextArea, TextInput, Toggle, TreeEvent,
    TreeItem, TreeView, View,
};
use std::{cell::Cell, rc::Rc};

const TABS: [&str; 8] = ["Buttons", "Input", "Selection", "Progress", "Data", "Commands", "Values", "Optics"];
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
    Number(f64),
    Date(Date),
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
}

fn update(m: &mut Model, msg: Msg) -> Command<Msg> {
    match msg {
        Msg::Tab(i) => m.tab = i,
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
        Msg::Number(v) => m.number = v,
        Msg::Date(d) => m.date = d,
    }
    Command::none()
}

fn label(key: &'static str, text: String) -> View<Msg> {
    View::leaf(key, text.clone(), move |ui, p| Label::add(ui, p, &text))
}

fn button(label: &'static str, variant: Variant) -> View<Msg> {
    View::leaf(label, variant as u8, move |ui, p| Button::add(ui, p, label, variant, Callback::new(move |_| Msg::Clicked(label))))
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
            ContextMenu::view(
                "region",
                Style::column().padding(Insets::all(16.0)),
                vec![command("&Copy", "copy"), command("&Paste", "paste")],
                vec![label("hint", "Right-click here, press Alt or F10 for the menu, Ctrl+Shift+P or F1 for the palette".into())],
            ),
            label("command", m.command.clone()),
        ],
        6 => vec![
            NumberInput::new(m.number).range(0.0, 1000.0).step(0.5).decimals(1).label("Amount").view("number", Callback::new(Msg::Number)),
            DatePicker::new(m.date).label("Date").view("date", Callback::new(Msg::Date)),
            label("values", format!("Amount: {}, date: {}", m.number, m.date)),
        ],
        _ => vec![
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
                        vec![label("bm-title", "Brushed Metal".into()), label("bm-desc", "Anisotropic grain + directional bevel".into())],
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
    }
}

fn view(m: &Model) -> Vec<View<Msg>> {
    let tab = m.tab;
    vec![View::container(
        "root",
        Style::column().padding(Insets::all(24.0)).gap(12.0),
        vec![
            View::leaf("title", (), |ui, p| Label::add(ui, p, "Hey widget gallery")),
            View::leaf("tabs", tab, move |ui, p| Tabs::add(ui, p, &TABS, tab, Callback::new(Msg::Tab))),
            View::container("page", Style::column().padding(Insets::all(16.0)).gap(10.0), page(m)),
        ],
    )]
}

fn main() {
    let font = concat!(env!("CARGO_MANIFEST_DIR"), "/../../design/fonts/onest/Onest[wght].ttf");
    let model = Model {
        tab: 0,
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
    };
    if let Err(e) = App::new(model).update(update).view(view).font(font).title("Hey — gallery").run() {
        eprintln!("error: {e}");
    }
}
