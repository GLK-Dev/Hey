// Copyright (c) Vitaly Golik (mjojo)

//! Compressed semantic UI tree and deterministic target selectors.
//!
//! Combines `Ui::a11y_tree()` (`Role`, accessible label, value, toggle/range state, logical `Rect`)
//! with stable reconciliation [`Key`]s (`Ui::key_of`) so AI agents can inspect and target controls
//! without fragile pixel-coordinate guessing.

use crate::error::AgentError;
use hey_core::{Key, NodeId, Point, Rect};
use hey_widgets::{A11yNode, Role, Ui};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fmt::{self, Write as _};

/// High-level interaction capability advertised for a [`SemanticNode`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentCapability {
    /// Node can be clicked / activated.
    Click,
    /// Node can receive keyboard focus.
    Focus,
    /// Node accepts text input (`TextInput`, `MultilineTextInput`).
    TypeText,
}

impl AgentCapability {
    /// Wire identifier used in JSON and compact text output.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Click => "click",
            Self::Focus => "focus",
            Self::TypeText => "type_text",
        }
    }
}

/// Canonical string name for a widget [`Role`].
pub fn role_name(role: Role) -> &'static str {
    match role {
        Role::Generic => "Generic",
        Role::Label => "Label",
        Role::Image => "Image",
        Role::Button => "Button",
        Role::CheckBox => "CheckBox",
        Role::Switch => "Switch",
        Role::RadioButton => "RadioButton",
        Role::Slider => "Slider",
        Role::ProgressBar => "ProgressBar",
        Role::TextInput => "TextInput",
        Role::MultilineTextInput => "MultilineTextInput",
        Role::List => "List",
        Role::TabList => "TabList",
        Role::Menu => "Menu",
        Role::ComboBox => "ComboBox",
        Role::Tooltip => "Tooltip",
        Role::Dialog => "Dialog",
        Role::Status => "Status",
        _ => "Unknown",
    }
}

/// Parses a role name case-insensitively.
pub fn parse_role(name: &str) -> Option<Role> {
    match name.trim().to_ascii_lowercase().as_str() {
        "generic" => Some(Role::Generic),
        "label" => Some(Role::Label),
        "image" => Some(Role::Image),
        "button" => Some(Role::Button),
        "checkbox" => Some(Role::CheckBox),
        "switch" | "toggle" => Some(Role::Switch),
        "radiobutton" | "radio" => Some(Role::RadioButton),
        "slider" => Some(Role::Slider),
        "progressbar" | "progress" => Some(Role::ProgressBar),
        "textinput" | "input" => Some(Role::TextInput),
        "multilinetextinput" | "textarea" => Some(Role::MultilineTextInput),
        "list" => Some(Role::List),
        "tablist" | "tabs" => Some(Role::TabList),
        "menu" => Some(Role::Menu),
        "combobox" | "dropdown" => Some(Role::ComboBox),
        "tooltip" => Some(Role::Tooltip),
        "dialog" | "modal" => Some(Role::Dialog),
        "status" | "toast" => Some(Role::Status),
        _ => None,
    }
}

/// Formats a reconciliation [`Key`] as a compact string (`"name"` or `#index`).
pub fn format_key(key: &Key) -> String {
    match key {
        Key::Name(s) => s.clone(),
        Key::Index(i) => format!("#{i}"),
    }
}

/// Parses a compact key string (`"#42"` -> `Key::Index(42)`, otherwise `Key::Name`).
pub fn parse_key_str(raw: &str) -> Key {
    if let Some(rest) = raw.strip_prefix('#') {
        if let Ok(idx) = rest.parse::<u64>() {
            return Key::Index(idx);
        }
    }
    Key::Name(raw.to_owned())
}

/// One node in a [`SemanticTree`].
#[derive(Clone, Debug)]
pub struct SemanticNode {
    /// Accessibility node identifier (`A11yNode::id`), stable while the arena slot lives.
    pub a11y_id: u64,
    /// Underlying layout/widget [`NodeId`] (`None` for overlay pseudo-nodes).
    pub node_id: Option<NodeId>,
    /// Optional reconciliation [`Key`] assigned via `View::leaf` / `View::container`.
    pub key: Option<Key>,
    /// Semantic accessibility role.
    pub role: Role,
    /// Accessible label.
    pub label: String,
    /// Current textual value (e.g. text inside `TextInput`).
    pub value: Option<String>,
    /// Checked / toggled state (`Checkbox`, `Toggle`, `Radio`).
    pub toggled: Option<bool>,
    /// `(min, max, current)` numeric range (`Slider`, `ProgressBar`).
    pub range: Option<(f64, f64, f64)>,
    /// Logical bounding box as of the last layout pass.
    pub rect: Rect,
    /// Whether the widget is disabled.
    pub disabled: bool,
    /// Whether the widget participates in keyboard focus.
    pub focusable: bool,
    /// Whether this node currently owns keyboard focus.
    pub focused: bool,
    /// Whether the pointer currently hovers this node.
    pub hovered: bool,
    /// Supported agent capabilities for this node.
    pub capabilities: Vec<AgentCapability>,
    /// Child `a11y_id` list in tree order.
    pub children: Vec<u64>,
}

impl SemanticNode {
    /// Centre point of `rect` in logical pixels.
    pub fn center(&self) -> Point {
        Point::new(self.rect.x + self.rect.w * 0.5, self.rect.y + self.rect.h * 0.5)
    }

    /// Serializes this node (without recursive expansion) to JSON.
    pub fn to_json(&self) -> Value {
        let caps: Vec<&str> = self.capabilities.iter().map(|c| c.as_str()).collect();
        json!({
            "a11y_id": self.a11y_id,
            "key": self.key.as_ref().map(format_key),
            "role": role_name(self.role),
            "label": self.label,
            "value": self.value,
            "toggled": self.toggled,
            "range": self.range.map(|(min, max, now)| json!({ "min": min, "max": max, "current": now })),
            "rect": { "x": self.rect.x, "y": self.rect.y, "w": self.rect.w, "h": self.rect.h },
            "disabled": self.disabled,
            "focusable": self.focusable,
            "focused": self.focused,
            "hovered": self.hovered,
            "capabilities": caps,
            "children": self.children,
        })
    }
}

fn infer_capabilities(node: &A11yNode) -> Vec<AgentCapability> {
    if node.disabled {
        return Vec::new();
    }
    let mut out = Vec::new();
    let clickable = matches!(
        node.a11y.role,
        Role::Button
            | Role::CheckBox
            | Role::Switch
            | Role::RadioButton
            | Role::Slider
            | Role::TextInput
            | Role::MultilineTextInput
            | Role::TabList
            | Role::Menu
            | Role::ComboBox
            | Role::List
    );
    if clickable {
        out.push(AgentCapability::Click);
    }
    if node.focusable {
        out.push(AgentCapability::Focus);
    }
    if matches!(node.a11y.role, Role::TextInput | Role::MultilineTextInput) {
        out.push(AgentCapability::TypeText);
    }
    out
}

/// Compressed semantic snapshot of a [`Ui`] frame.
#[derive(Clone, Debug)]
pub struct SemanticTree {
    /// Root `a11y_id`.
    pub root: u64,
    /// Focused `a11y_id`, if any.
    pub focus: Option<u64>,
    /// All semantic nodes in pre-order traversal.
    pub nodes: Vec<SemanticNode>,
}

impl SemanticTree {
    /// Extracts a [`SemanticTree`] from a laid-out [`Ui`].
    pub fn from_ui<Msg: 'static>(ui: &Ui<Msg>) -> Self {
        let a11y = ui.a11y_tree();
        let hovered_node = ui.hovered();
        let nodes = a11y
            .nodes
            .into_iter()
            .map(|n| {
                let node_id = Ui::<Msg>::a11y_to_node(n.id);
                let key = node_id.and_then(|id| ui.key_of(id).cloned());
                let capabilities = infer_capabilities(&n);
                SemanticNode {
                    a11y_id: n.id,
                    node_id,
                    key,
                    role: n.a11y.role,
                    label: n.a11y.label,
                    value: n.a11y.value,
                    toggled: n.a11y.toggled,
                    range: n.a11y.range,
                    rect: n.rect,
                    disabled: n.disabled,
                    focusable: n.focusable,
                    focused: a11y.focus == Some(n.id),
                    hovered: node_id.is_some() && node_id == hovered_node,
                    capabilities,
                    children: n.children,
                }
            })
            .collect();
        Self { root: a11y.root, focus: a11y.focus, nodes }
    }

    /// Looks up a node by its `a11y_id`.
    pub fn node_by_a11y(&self, id: u64) -> Option<&SemanticNode> {
        self.nodes.iter().find(|n| n.a11y_id == id)
    }

    /// Finds the deepest semantic node whose logical bounding box contains `pos`
    /// (preferring interactive/named nodes over generic layout containers).
    pub fn hit_semantic(&self, pos: Point) -> Option<&SemanticNode> {
        let contains = |r: Rect| pos.x >= r.x && pos.x <= r.x + r.w && pos.y >= r.y && pos.y <= r.y + r.h;
        self.nodes
            .iter()
            .rev()
            .find(|n| contains(n.rect) && (!matches!(n.role, Role::Generic) || n.key.is_some()))
            .or_else(|| self.nodes.iter().rev().find(|n| contains(n.rect)))
    }

    /// Resolves `selector` to a single [`SemanticNode`].
    pub fn resolve(&self, selector: &TargetSelector) -> Result<&SemanticNode, AgentError> {
        let matches: Vec<&SemanticNode> = match selector {
            TargetSelector::Key(k) => self.nodes.iter().filter(|n| n.key.as_ref() == Some(k)).collect(),
            TargetSelector::A11yId(id) => self.nodes.iter().filter(|n| n.a11y_id == *id).collect(),
            TargetSelector::Label(lbl) => self.nodes.iter().filter(|n| n.label == *lbl).collect(),
            TargetSelector::RoleAndLabel { role, label } => self.nodes.iter().filter(|n| n.role == *role && n.label == *label).collect(),
            TargetSelector::Auto(q) => {
                let key = parse_key_str(q);
                let by_key: Vec<&SemanticNode> = self.nodes.iter().filter(|n| n.key.as_ref() == Some(&key)).collect();
                if !by_key.is_empty() {
                    by_key
                } else {
                    let interactive_lbl: Vec<&SemanticNode> =
                        self.nodes.iter().filter(|n| n.label == *q && !matches!(n.role, Role::Generic | Role::Label)).collect();
                    if !interactive_lbl.is_empty() {
                        interactive_lbl
                    } else {
                        self.nodes.iter().filter(|n| n.label == *q).collect()
                    }
                }
            }
        };

        match matches.as_slice() {
            [] => Err(AgentError::TargetNotFound(selector.to_string())),
            [single] => Ok(*single),
            many => Err(AgentError::AmbiguousTarget { selector: selector.to_string(), count: many.len() }),
        }
    }

    /// Formats the tree as a compact, token-efficient indented text outline for LLMs.
    ///
    /// Empty generic layout containers without keys are collapsed cleanly while preserving
    /// their visible children.
    pub fn to_compact_text(&self) -> String {
        let map: HashMap<u64, &SemanticNode> = self.nodes.iter().map(|n| (n.a11y_id, n)).collect();
        let mut out = String::new();
        self.write_compact(self.root, 0, &map, &mut out);
        out
    }

    fn write_compact(&self, id: u64, depth: usize, map: &HashMap<u64, &SemanticNode>, out: &mut String) {
        let Some(node) = map.get(&id).copied() else { return };
        let trivial_container = matches!(node.role, Role::Generic) && node.key.is_none() && node.label.is_empty();
        let next_depth = if trivial_container && id != self.root {
            depth
        } else {
            let indent = "  ".repeat(depth);
            let _ = write!(out, "{indent}[a11y={} role={}", node.a11y_id, role_name(node.role));
            if let Some(k) = &node.key {
                let _ = write!(out, " key=\"{}\"", format_key(k));
            }
            let _ = write!(out, " rect={:.0},{:.0},{:.0}x{:.0}", node.rect.x, node.rect.y, node.rect.w, node.rect.h);
            if node.focused {
                out.push_str(" focused");
            }
            if node.disabled {
                out.push_str(" disabled");
            }
            if let Some(on) = node.toggled {
                let _ = write!(out, " toggled={on}");
            }
            if let Some((min, max, now)) = node.range {
                let _ = write!(out, " range={min}..{max}@{now}");
            }
            if !node.capabilities.is_empty() {
                let caps: Vec<&str> = node.capabilities.iter().map(|c| c.as_str()).collect();
                let _ = write!(out, " actions={}", caps.join(","));
            }
            out.push(']');
            if !node.label.is_empty() {
                let _ = write!(out, " {:?}", node.label);
            }
            if let Some(val) = &node.value {
                let _ = write!(out, " value={:?}", val);
            }
            out.push('\n');
            depth + 1
        };
        for &child in &node.children {
            self.write_compact(child, next_depth, map, out);
        }
    }

    /// Serializes the full semantic snapshot to JSON.
    pub fn to_json(&self) -> Value {
        let nodes: Vec<Value> = self.nodes.iter().map(SemanticNode::to_json).collect();
        json!({
            "root": self.root,
            "focus": self.focus,
            "node_count": self.nodes.len(),
            "nodes": nodes,
        })
    }
}

/// Deterministic selector for targeting a node in a [`SemanticTree`].
///
/// String syntax supported by [`TargetSelector::parse`]:
/// - `"key:submit"` or `"key:#3"` -> [`TargetSelector::Key`]
/// - `"a11y:12"` -> [`TargetSelector::A11yId`]
/// - `"label:Save"` -> [`TargetSelector::Label`]
/// - `"role:Button:Save"` -> [`TargetSelector::RoleAndLabel`]
/// - bare `"submit"` -> [`TargetSelector::Auto`] (tries `Key` first, then interactive `label`, then any `label`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TargetSelector {
    /// Match exact reconciliation [`Key`].
    Key(Key),
    /// Match exact `a11y_id`.
    A11yId(u64),
    /// Match exact accessible `label`.
    Label(String),
    /// Match both [`Role`] and accessible `label`.
    RoleAndLabel {
        /// Expected widget role.
        role: Role,
        /// Expected accessible label.
        label: String,
    },
    /// Smart resolution: checks `Key` first, then interactive control `label`, then any `label`.
    Auto(String),
}

impl TargetSelector {
    /// Parses a selector string into a [`TargetSelector`].
    pub fn parse(raw: &str) -> Result<Self, AgentError> {
        let s = raw.trim();
        if s.is_empty() {
            return Err(AgentError::TargetNotFound("<empty selector>".into()));
        }
        if let Some(rest) = s.strip_prefix("key:") {
            return Ok(Self::Key(parse_key_str(rest)));
        }
        if let Some(rest) = s.strip_prefix("a11y:") {
            let id = rest.parse::<u64>().map_err(|_| AgentError::TargetNotFound(format!("invalid a11y id `{rest}`")))?;
            return Ok(Self::A11yId(id));
        }
        if let Some(rest) = s.strip_prefix("label:") {
            return Ok(Self::Label(rest.to_owned()));
        }
        if let Some(rest) = s.strip_prefix("role:") {
            if let Some((role_s, label_s)) = rest.split_once(':') {
                if let Some(role) = parse_role(role_s) {
                    return Ok(Self::RoleAndLabel { role, label: label_s.to_owned() });
                }
            }
            return Err(AgentError::TargetNotFound(format!("invalid role selector `{s}`")));
        }
        Ok(Self::Auto(s.to_owned()))
    }
}

impl fmt::Display for TargetSelector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Key(k) => write!(f, "key:{}", format_key(k)),
            Self::A11yId(id) => write!(f, "a11y:{id}"),
            Self::Label(l) => write!(f, "label:{l}"),
            Self::RoleAndLabel { role, label } => write!(f, "role:{}:{label}", role_name(*role)),
            Self::Auto(q) => write!(f, "{q}"),
        }
    }
}

impl From<&str> for TargetSelector {
    fn from(s: &str) -> Self {
        Self::parse(s).unwrap_or_else(|_| Self::Auto(s.to_owned()))
    }
}

impl From<Key> for TargetSelector {
    fn from(k: Key) -> Self {
        Self::Key(k)
    }
}
