// Copyright (c) Vitaly Golik (mjojo)

//! A file browser built only from library widgets: a menu bar, a command palette, a toolbar
//! with number and date filters, a lazy folder tree and a sortable file table in a splitter,
//! a context menu and a status line. The model, `update` and `view` live here so that tests
//! can drive them without a window; `main.rs` runs them on the real disk.

pub mod fs;

use fs::{Entry, Fs};
use hey_core::{Callback, Insets};
use hey_i18n::format_number;
use hey_layout::{Align, Axis, Style};
use hey_shell::Command;
use hey_style::Variant;
use hey_text::Clipboard;
use hey_widgets::{
    Button, Checkbox, Column, CommandPalette, ContextMenu, Date, DatePicker, Label, MenuBar, MenuItem, NumberInput, SharedClipboard,
    SortOrder, Splitter, Table, TableEvent, TableRow, TreeEvent, TreeItem, TreeView, View,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Everything the explorer shows.
pub struct Model {
    fs: Arc<dyn Fs>,
    /// Top of the folder tree.
    pub root: PathBuf,
    /// The folder shown in the table.
    pub cwd: PathBuf,
    listing: Vec<Entry>,
    /// Why the folder could not be read.
    pub error: Option<String>,
    /// Subfolders of the folders expanded so far, for the tree.
    subdirs: HashMap<PathBuf, Vec<String>>,
    sort: (usize, SortOrder),
    /// Selected rows of the table.
    pub selected: Vec<usize>,
    /// Hidden files are listed.
    pub show_hidden: bool,
    /// Smallest file listed, in KB.
    pub min_kb: f64,
    /// Only files changed on or after `since` are listed.
    pub since_on: bool,
    /// See `since_on`.
    pub since: Date,
    split: f32,
    /// The last thing that happened, for the status line.
    pub note: String,
    /// Locale for sizes.
    pub locale: String,
}

/// What the user did.
#[derive(Clone, Debug)]
pub enum Msg {
    /// Something in the folder tree.
    Tree(TreeEvent),
    /// Something in the file table.
    Table(TableEvent),
    /// The splitter moved.
    Split(f32),
    /// Go to the parent folder.
    Up,
    /// Go to the top folder.
    Home,
    /// Read the folder again.
    Refresh,
    /// Open the selected item.
    Open,
    /// Copy the selected item's path.
    CopyPath,
    /// Show or hide hidden files.
    ToggleHidden,
    /// New smallest size, in KB.
    MinSize(f64),
    /// Turn the date filter on or off.
    SinceOn(bool),
    /// New date for the date filter.
    Since(Date),
}

impl Model {
    /// The explorer over `fs`, showing `root`.
    pub fn new(fs: Arc<dyn Fs>, root: impl Into<PathBuf>, today: Date) -> Self {
        let root = root.into();
        let mut m = Model {
            fs,
            cwd: root.clone(),
            root: root.clone(),
            listing: Vec::new(),
            error: None,
            subdirs: HashMap::new(),
            sort: (0, SortOrder::Ascending),
            selected: Vec::new(),
            show_hidden: false,
            min_kb: 0.0,
            since_on: false,
            since: today.add_months(-1),
            split: 0.3,
            note: String::new(),
            locale: "en-US".into(),
        };
        m.load_subdirs(&root);
        m.go(root);
        m
    }

    fn go(&mut self, dir: PathBuf) {
        match self.fs.list(&dir) {
            Ok(list) => {
                self.listing = list;
                self.error = None;
                self.cwd = dir;
            }
            Err(e) => self.error = Some(e),
        }
        self.selected.clear();
        // The tree can show the way down to the folder.
        let mut chain: Vec<PathBuf> = self.cwd.ancestors().take_while(|p| p.starts_with(&self.root)).map(Path::to_path_buf).collect();
        chain.reverse();
        for p in chain {
            self.load_subdirs(&p);
        }
    }

    /// Reads the current folder and every folder the tree has loaded again.
    fn reload(&mut self) {
        let loaded: Vec<PathBuf> = self.subdirs.drain().map(|(dir, _)| dir).collect();
        for dir in loaded {
            self.load_subdirs(&dir);
        }
        let dir = self.cwd.clone();
        self.go(dir);
    }

    fn load_subdirs(&mut self, dir: &Path) {
        if let Ok(list) = self.fs.list(dir) {
            let mut names: Vec<String> = list.into_iter().filter(|e| e.dir && (self.show_hidden || !e.hidden())).map(|e| e.name).collect();
            names.sort_by_key(|n| n.to_lowercase());
            self.subdirs.insert(dir.to_path_buf(), names);
        }
    }

    /// The table's rows: folders first, then files, filtered and sorted.
    pub fn rows(&self) -> Vec<&Entry> {
        let min = (self.min_kb * 1024.0) as u64;
        let mut rows: Vec<&Entry> = self
            .listing
            .iter()
            .filter(|e| self.show_hidden || !e.hidden())
            .filter(|e| e.dir || e.size >= min)
            .filter(|e| e.dir || !self.since_on || e.modified.is_some_and(|d| d >= self.since))
            .collect();
        let (col, order) = self.sort;
        rows.sort_by(|a, b| {
            let by = match col {
                1 => a.size.cmp(&b.size),
                2 => a.modified.cmp(&b.modified),
                3 => kind(a).cmp(&kind(b)),
                _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            };
            let by = if order == SortOrder::Descending { by.reverse() } else { by };
            b.dir.cmp(&a.dir).then(by)
        });
        rows
    }

    fn picked(&self) -> Option<&Entry> {
        self.selected.first().and_then(|&i| self.rows().get(i).copied())
    }

    fn open(&mut self, i: usize) {
        if let Some(e) = self.rows().get(i).filter(|e| e.dir) {
            let dir = self.cwd.join(&e.name);
            self.go(dir);
        }
    }
}

fn kind(e: &Entry) -> String {
    if e.dir {
        return "Folder".into();
    }
    match Path::new(&e.name).extension() {
        Some(x) => format!("{} file", x.to_string_lossy().to_uppercase()),
        None => "File".into(),
    }
}

fn id(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// Applies a message.
pub fn update(m: &mut Model, msg: Msg) -> Command<Msg> {
    match msg {
        Msg::Tree(TreeEvent::Select(dir)) => m.go(PathBuf::from(dir)),
        Msg::Tree(TreeEvent::Expand(dir)) => m.load_subdirs(Path::new(&dir)),
        Msg::Tree(_) => {}
        Msg::Table(TableEvent::Selection(rows)) => m.selected = rows,
        Msg::Table(TableEvent::Activate(i)) => m.open(i),
        Msg::Table(TableEvent::Sort(col, order)) => {
            m.sort = (col, order);
            m.selected.clear();
        }
        Msg::Table(_) => {}
        Msg::Split(r) => m.split = r,
        Msg::Up => {
            if m.cwd != m.root {
                if let Some(p) = m.cwd.parent().map(Path::to_path_buf) {
                    m.go(p);
                }
            }
        }
        Msg::Home => m.go(m.root.clone()),
        Msg::Refresh => {
            m.reload();
            m.note = "Refreshed".into();
        }
        Msg::Open => {
            if let Some(&i) = m.selected.first() {
                m.open(i);
            }
        }
        Msg::CopyPath => {
            if let Some(path) = m.picked().map(|e| m.cwd.join(&e.name)) {
                SharedClipboard.set(id(&path));
                m.note = format!("Copied {}", path.display());
            }
        }
        Msg::ToggleHidden => {
            m.show_hidden = !m.show_hidden;
            m.reload();
        }
        Msg::MinSize(kb) => m.min_kb = kb,
        Msg::SinceOn(on) => m.since_on = on,
        Msg::Since(d) => m.since = d,
    }
    Command::none()
}

fn tree_item(m: &Model, dir: &Path, name: &str) -> TreeItem {
    let item = TreeItem::new(id(dir), name);
    match m.subdirs.get(dir) {
        Some(subs) => item.children(subs.iter().map(|s| tree_item(m, &dir.join(s), s)).collect()),
        None => item.lazy(),
    }
}

type Menu = Vec<MenuItem<Msg>>;

/// The File, View and Go menus.
fn commands(m: &Model) -> (Menu, Menu, Menu) {
    let has_pick = m.picked().is_some();
    let can_open = m.picked().is_some_and(|e| e.dir);
    let file = vec![
        MenuItem::new("&Open", Msg::Open).shortcut("Ctrl+O").enabled(can_open),
        MenuItem::new("&Copy path", Msg::CopyPath).shortcut("Ctrl+Shift+C").enabled(has_pick),
        MenuItem::separator(),
        MenuItem::new("&Refresh", Msg::Refresh).shortcut("F5"),
    ];
    let view = vec![MenuItem::new("Show &hidden files", Msg::ToggleHidden).shortcut("Ctrl+H").checked(m.show_hidden)];
    let go = vec![
        MenuItem::new("&Up", Msg::Up).shortcut("Alt+Up").enabled(m.cwd != m.root),
        MenuItem::new("&Home", Msg::Home).shortcut("Alt+Home"),
    ];
    (file, view, go)
}

fn label(key: &'static str, text: String) -> View<Msg> {
    View::leaf(key, text.clone(), move |ui, p| Label::add(ui, p, &text))
}

/// Builds the window's content.
pub fn view(m: &Model) -> Vec<View<Msg>> {
    let (file, view_menu, go) = commands(m);
    let palette = CommandPalette::new(file.iter().chain(&view_menu).chain(&go).cloned().collect()).view("palette");
    let menubar =
        MenuBar::new().menu("&File", file.clone()).menu("&View", view_menu).menu("&Go", go).label("Explorer menu").view("menubar");

    let up = m.cwd != m.root;
    let toolbar = View::container(
        "toolbar",
        Style::row().gap(8.0).align_items(Align::Center).padding(Insets::all(6.0)),
        vec![
            View::leaf("up", up, move |ui, p| {
                let b = Button::add(ui, p, "Up", Variant::Secondary, Callback::new(|_| Msg::Up));
                ui.set_disabled(b, !up);
                b
            }),
            NumberInput::new(m.min_kb)
                .range(0.0, 1e9)
                .step(10.0)
                .label("Smallest file, KB")
                .width(110.0)
                .view("min", Callback::new(Msg::MinSize)),
            View::leaf("since-on", m.since_on, {
                let on = m.since_on;
                move |ui, p| Checkbox::add(ui, p, "Changed since", on, Callback::new(Msg::SinceOn))
            }),
            DatePicker::new(m.since).label("Changed since date").view("since", Callback::new(Msg::Since)),
        ],
    );

    let root_name = m.root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| id(&m.root));
    let tree = TreeView::new(vec![tree_item(m, &m.root, &root_name).open()])
        .label("Folders")
        .selected(id(&m.cwd))
        .rows_visible(14)
        .style(Style::leaf().grow(1.0))
        .view("tree", Callback::new(Msg::Tree));

    let rows = m.rows();
    let table_rows = rows
        .iter()
        .map(|e| {
            let size = if e.dir { String::new() } else { format!("{} KB", format_number(&m.locale, (e.size as f64 / 1024.0).ceil(), 0)) };
            let date = e.modified.map(|d| hey_i18n::format_date(&m.locale, d.year(), d.month(), d.day())).unwrap_or_default();
            TableRow::new(&e.name, vec![e.name.clone(), size, date, kind(e)])
        })
        .collect();
    let columns = vec![
        Column::new("Name", 200.0).min_width(80.0),
        Column::new("Size", 90.0).numeric(),
        Column::new("Modified", 100.0),
        Column::new("Kind", 90.0),
    ];
    let table = Table::new(columns, table_rows)
        .label(format!("Files in {}", m.cwd.display()))
        .sort(m.sort.0, m.sort.1)
        .rows_visible(14)
        .style(Style::leaf().grow(1.0))
        .view("files", Callback::new(Msg::Table));
    let files = ContextMenu::view("files-menu", Style::column().grow(1.0), file, vec![table]);
    let split =
        Splitter::new(Axis::Row, m.split).label("Folders and files").view("split", vec![tree], vec![files], Callback::new(Msg::Split));

    let status = match &m.error {
        Some(e) => e.clone(),
        None => {
            let mut s = format!("{} — {} items, {} selected", m.cwd.display(), rows.len(), m.selected.len());
            if !m.note.is_empty() {
                s = format!("{s}. {}", m.note);
            }
            s
        }
    };
    vec![View::container(
        "window",
        Style::column().grow(1.0),
        vec![
            menubar,
            toolbar,
            split,
            View::container("status-bar", Style::row().padding(Insets::all(6.0)), vec![label("status", status)]),
            palette,
        ],
    )]
}
