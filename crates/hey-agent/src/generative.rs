// Copyright (c) Vitaly Golik (mjojo)

//! Safe declarative Generative UI protocol (`UiPatch`, `GenerativeCard`, `GenerativeDeck`).

use crate::error::AgentError;
use hey_core::{Callback, Insets, Key};
use hey_layout::Style;
use hey_style::Variant;
use hey_widgets::{Button, Checkbox, Label, ProgressBar, TextInput, View};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

/// Maximum blocks allowed inside a single [`GenerativeCard`].
pub const MAX_BLOCKS_PER_CARD: usize = 64;
/// Maximum total cells (`headers + rows * cols`) allowed in a declarative table.
pub const MAX_TABLE_CELLS: usize = 256;
/// Maximum UTF-8 byte length of any single text string in a patch.
pub const MAX_TEXT_BYTES: usize = 4096;

/// Categorical confidence level attached to an agent-generated card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ConfidenceLevel {
    /// High confidence (`>= 85%`).
    High,
    /// Medium confidence (`50%..85%`).
    Medium,
    /// Low confidence (`< 50%`), user verification advised.
    Low,
}

impl ConfidenceLevel {
    /// Human-readable badge text.
    pub fn badge(self) -> &'static str {
        match self {
            Self::High => "Confidence: High",
            Self::Medium => "Confidence: Medium",
            Self::Low => "Confidence: Low",
        }
    }
}

/// Citation / provenance anchor linking generated data back to a tool or document source.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SourceAnchor {
    /// Short display title (e.g. `"SQL query #4"`).
    pub title: String,
    /// Reference URI or identifier.
    pub uri: String,
}

/// Built-in trust metadata rendered at the header/footer of a [`GenerativeCard`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct TrustMeta {
    /// Optional confidence indicator.
    pub confidence: Option<ConfidenceLevel>,
    /// Data provenance citations.
    pub sources: Vec<SourceAnchor>,
    /// When `true`, renders human-in-the-loop `Approve` / `Reject` buttons.
    pub requires_approval: bool,
    /// Optional MVU `TimeTravel` snapshot index; renders an instant `Rollback` button when set.
    pub rollback_step: Option<usize>,
}

/// Interactive button definition inside [`GenBlock::Actions`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GenActionButton {
    /// Stable action identifier returned in [`GenEvent::Action`].
    pub action_id: String,
    /// Visible button label.
    pub label: String,
    /// Visual style variant (`Primary`, `Secondary`, `Danger`).
    pub variant: Variant,
}

/// Safe declarative content block inside a [`GenerativeCard`].
#[derive(Clone, Debug, PartialEq)]
pub enum GenBlock {
    /// Plain text paragraph.
    Paragraph {
        /// Text content.
        text: String,
    },
    /// Key-value summary row.
    KeyValue {
        /// Field name.
        label: String,
        /// Field value.
        value: String,
    },
    /// Determinate progress / metric bar (`0.0..=1.0`).
    Progress {
        /// Metric label.
        label: String,
        /// Clamped progress ratio in `0.0..=1.0`.
        value: f32,
    },
    /// Structured data table.
    Table {
        /// Column headers.
        headers: Vec<String>,
        /// Data rows.
        rows: Vec<Vec<String>>,
    },
    /// Editable boolean checkbox bound to `field_id`.
    CheckboxField {
        /// Field identifier inside the card.
        field_id: String,
        /// Checkbox caption.
        label: String,
        /// Initial checked value.
        checked: bool,
    },
    /// Editable single-line text input bound to `field_id`.
    TextField {
        /// Field identifier inside the card.
        field_id: String,
        /// Field caption.
        label: String,
        /// Initial text value.
        value: String,
    },
    /// Row of interactive action buttons.
    Actions {
        /// Buttons in left-to-right order.
        buttons: Vec<GenActionButton>,
    },
}

/// An agent-generated UI card validated against resource and schema bounds.
#[derive(Clone, Debug, PartialEq)]
pub struct GenerativeCard {
    /// Unique card identifier used for reconciliation keys and patches.
    pub id: String,
    /// Card header title.
    pub title: String,
    /// Ordered body blocks.
    pub blocks: Vec<GenBlock>,
    /// Provenance, confidence, approval, and rollback metadata.
    pub trust: TrustMeta,
}

/// Incremental declarative mutation sent by an AI agent to a [`GenerativeDeck`].
#[derive(Clone, Debug, PartialEq)]
pub enum UiPatch {
    /// Inserts a new card or replaces an existing card with the same `id`.
    UpsertCard(GenerativeCard),
    /// Removes a card by `id`.
    RemoveCard {
        /// Target card identifier.
        card_id: String,
    },
    /// Updates a live form field (`TextField` or `CheckboxField`) inside an existing card.
    UpdateField {
        /// Target card identifier.
        card_id: String,
        /// Target field identifier.
        field_id: String,
        /// New string or `"true"`/`"false"` representation.
        value: String,
    },
    /// Removes all generative cards.
    Clear,
}

/// Typed user interaction emitted by a rendered [`GenerativeDeck`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GenEvent {
    /// User clicked a custom action button on a card.
    Action {
        /// Card identifier.
        card_id: String,
        /// Action identifier.
        action_id: String,
    },
    /// User approved or rejected a card marked with `requires_approval: true`.
    Approval {
        /// Card identifier.
        card_id: String,
        /// `true` for Approve, `false` for Reject.
        approved: bool,
    },
    /// User clicked the built-in Time-Travel rollback button.
    Rollback {
        /// Card identifier.
        card_id: String,
        /// Target MVU history step to pass to `Runtime::seek(step)`.
        step: usize,
    },
    /// User toggled a declarative checkbox field.
    FieldToggled {
        /// Card identifier.
        card_id: String,
        /// Field identifier.
        field_id: String,
        /// New checked state.
        checked: bool,
    },
    /// User edited a declarative text field.
    FieldEdited {
        /// Card identifier.
        card_id: String,
        /// Field identifier.
        field_id: String,
        /// Updated text value.
        value: String,
    },
}

pub(crate) fn bounded_str(v: &Value, field: &str) -> Result<String, AgentError> {
    let Some(s) = v.as_str() else {
        return Err(AgentError::InvalidPatch(format!("expected string for `{field}`")));
    };
    if s.len() > MAX_TEXT_BYTES {
        return Err(AgentError::InvalidPatch(format!("field `{field}` exceeds maximum length of {MAX_TEXT_BYTES} bytes")));
    }
    Ok(s.to_owned())
}

pub(crate) fn non_empty_id(v: &Value, field: &str) -> Result<String, AgentError> {
    let s = bounded_str(v, field)?;
    if s.trim().is_empty() {
        return Err(AgentError::InvalidPatch(format!("identifier `{field}` must not be empty")));
    }
    Ok(s)
}

fn parse_variant(s: &str) -> Result<Variant, AgentError> {
    match s.to_ascii_lowercase().as_str() {
        "primary" => Ok(Variant::Primary),
        "secondary" => Ok(Variant::Secondary),
        "danger" => Ok(Variant::Danger),
        other => Err(AgentError::InvalidPatch(format!("unknown button variant `{other}`"))),
    }
}
impl TrustMeta {
    /// Parses optional `trust` JSON object.
    pub fn from_value(v: &Value) -> Result<Self, AgentError> {
        if v.is_null() {
            return Ok(Self::default());
        }
        let Some(obj) = v.as_object() else {
            return Err(AgentError::InvalidPatch("`trust` must be an object".into()));
        };
        let confidence = match obj.get("confidence") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => match s.to_ascii_lowercase().as_str() {
                "high" => Some(ConfidenceLevel::High),
                "medium" => Some(ConfidenceLevel::Medium),
                "low" => Some(ConfidenceLevel::Low),
                other => return Err(AgentError::InvalidPatch(format!("unknown confidence `{other}`"))),
            },
            Some(Value::Number(n)) => {
                let score = n.as_f64().ok_or_else(|| AgentError::InvalidPatch("invalid numeric `confidence`".into()))?;
                if !(0.0..=1.0).contains(&score) {
                    return Err(AgentError::InvalidPatch("numeric `confidence` must be within 0.0..=1.0".into()));
                }
                Some(if score >= 0.85 {
                    ConfidenceLevel::High
                } else if score >= 0.50 {
                    ConfidenceLevel::Medium
                } else {
                    ConfidenceLevel::Low
                })
            }
            _ => return Err(AgentError::InvalidPatch("`confidence` must be a string or number".into())),
        };

        let mut sources = Vec::new();
        if let Some(arr) = obj.get("sources") {
            let list = arr.as_array().ok_or_else(|| AgentError::InvalidPatch("`trust.sources` must be an array".into()))?;
            if list.len() > 16 {
                return Err(AgentError::InvalidPatch("`trust.sources` exceeds 16 items".into()));
            }
            for item in list {
                let title = bounded_str(item.get("title").unwrap_or(&Value::Null), "source.title")?;
                let uri = bounded_str(item.get("uri").unwrap_or(&Value::Null), "source.uri")?;
                sources.push(SourceAnchor { title, uri });
            }
        }

        let requires_approval = obj.get("requires_approval").and_then(Value::as_bool).unwrap_or(false);
        let rollback_step = match obj.get("rollback_step") {
            None | Some(Value::Null) => None,
            Some(n) => {
                let idx = n.as_u64().ok_or_else(|| AgentError::InvalidPatch("`rollback_step` must be a non-negative integer".into()))?;
                Some(idx as usize)
            }
        };

        Ok(Self { confidence, sources, requires_approval, rollback_step })
    }
}

impl GenBlock {
    /// Parses a single declarative block from JSON.
    pub fn from_value(v: &Value) -> Result<Self, AgentError> {
        let kind = bounded_str(v.get("type").unwrap_or(&Value::Null), "block.type")?;
        match kind.as_str() {
            "paragraph" | "text" => Ok(Self::Paragraph { text: bounded_str(v.get("text").unwrap_or(&Value::Null), "text")? }),
            "kv" | "key_value" => Ok(Self::KeyValue {
                label: bounded_str(v.get("label").unwrap_or(&Value::Null), "label")?,
                value: bounded_str(v.get("value").unwrap_or(&Value::Null), "value")?,
            }),
            "progress" => {
                let label = bounded_str(v.get("label").unwrap_or(&Value::Null), "label")?;
                let raw = v
                    .get("value")
                    .and_then(Value::as_f64)
                    .ok_or_else(|| AgentError::InvalidPatch("`progress.value` must be a number".into()))?;
                if !raw.is_finite() {
                    return Err(AgentError::InvalidPatch("`progress.value` must be finite".into()));
                }
                Ok(Self::Progress { label, value: (raw as f32).clamp(0.0, 1.0) })
            }
            "table" => {
                let headers_v = v
                    .get("headers")
                    .and_then(Value::as_array)
                    .ok_or_else(|| AgentError::InvalidPatch("`table.headers` must be an array".into()))?;
                let rows_v = v
                    .get("rows")
                    .and_then(Value::as_array)
                    .ok_or_else(|| AgentError::InvalidPatch("`table.rows` must be an array".into()))?;
                let mut total_cells = headers_v.len();
                let mut headers = Vec::with_capacity(headers_v.len());
                for h in headers_v {
                    headers.push(bounded_str(h, "table.header")?);
                }
                let mut rows = Vec::with_capacity(rows_v.len());
                for r in rows_v {
                    let cells_v = r.as_array().ok_or_else(|| AgentError::InvalidPatch("each table row must be an array".into()))?;
                    total_cells = total_cells.saturating_add(cells_v.len());
                    if total_cells > MAX_TABLE_CELLS {
                        return Err(AgentError::InvalidPatch(format!("table exceeds maximum of {MAX_TABLE_CELLS} cells")));
                    }
                    let mut row = Vec::with_capacity(cells_v.len());
                    for c in cells_v {
                        row.push(bounded_str(c, "table.cell")?);
                    }
                    rows.push(row);
                }
                Ok(Self::Table { headers, rows })
            }
            "checkbox" => Ok(Self::CheckboxField {
                field_id: non_empty_id(v.get("field_id").unwrap_or(&Value::Null), "field_id")?,
                label: bounded_str(v.get("label").unwrap_or(&Value::Null), "label")?,
                checked: v.get("checked").and_then(Value::as_bool).unwrap_or(false),
            }),
            "text_field" | "input" => Ok(Self::TextField {
                field_id: non_empty_id(v.get("field_id").unwrap_or(&Value::Null), "field_id")?,
                label: bounded_str(v.get("label").unwrap_or(&Value::Null), "label")?,
                value: match v.get("value") {
                    None | Some(Value::Null) => String::new(),
                    Some(val) => bounded_str(val, "value")?,
                },
            }),
            "actions" => {
                let btns = v
                    .get("buttons")
                    .and_then(Value::as_array)
                    .ok_or_else(|| AgentError::InvalidPatch("`actions.buttons` must be an array".into()))?;
                if btns.is_empty() || btns.len() > 12 {
                    return Err(AgentError::InvalidPatch("`actions.buttons` must contain 1..=12 buttons".into()));
                }
                let mut buttons = Vec::with_capacity(btns.len());
                for b in btns {
                    let action_id = non_empty_id(b.get("action_id").unwrap_or(&Value::Null), "action_id")?;
                    let label = bounded_str(b.get("label").unwrap_or(&Value::Null), "label")?;
                    let variant = match b.get("variant").and_then(Value::as_str) {
                        Some(vs) => parse_variant(vs)?,
                        None => Variant::Secondary,
                    };
                    buttons.push(GenActionButton { action_id, label, variant });
                }
                Ok(Self::Actions { buttons })
            }
            other => Err(AgentError::InvalidPatch(format!("unsupported block type `{other}`"))),
        }
    }
}

impl GenerativeCard {
    /// Parses and validates a [`GenerativeCard`] from a JSON string.
    pub fn from_json(raw: &str) -> Result<Self, AgentError> {
        let v: Value = serde_json::from_str(raw).map_err(|e| AgentError::InvalidPatch(format!("JSON syntax error: {e}")))?;
        Self::from_value(&v)
    }

    /// Parses and validates a [`GenerativeCard`] from a [`serde_json::Value`].
    pub fn from_value(v: &Value) -> Result<Self, AgentError> {
        let id = non_empty_id(v.get("id").unwrap_or(&Value::Null), "card.id")?;
        let title = bounded_str(v.get("title").unwrap_or(&Value::Null), "card.title")?;
        let blocks_v =
            v.get("blocks").and_then(Value::as_array).ok_or_else(|| AgentError::InvalidPatch("`card.blocks` must be an array".into()))?;
        if blocks_v.len() > MAX_BLOCKS_PER_CARD {
            return Err(AgentError::InvalidPatch(format!("`card.blocks` exceeds maximum of {MAX_BLOCKS_PER_CARD} blocks")));
        }
        let mut blocks = Vec::with_capacity(blocks_v.len());
        for b in blocks_v {
            blocks.push(GenBlock::from_value(b)?);
        }
        let trust = TrustMeta::from_value(v.get("trust").unwrap_or(&Value::Null))?;
        Ok(Self { id, title, blocks, trust })
    }
}

impl UiPatch {
    /// Parses and validates a [`UiPatch`] from a JSON string.
    pub fn from_json(raw: &str) -> Result<Self, AgentError> {
        let v: Value = serde_json::from_str(raw).map_err(|e| AgentError::InvalidPatch(format!("JSON syntax error: {e}")))?;
        Self::from_value(&v)
    }

    /// Parses and validates a [`UiPatch`] from a [`serde_json::Value`].
    pub fn from_value(v: &Value) -> Result<Self, AgentError> {
        let op = bounded_str(v.get("op").unwrap_or(&Value::Null), "op")?;
        match op.as_str() {
            "upsert_card" => {
                let card_v = v.get("card").ok_or_else(|| AgentError::InvalidPatch("`upsert_card` requires `card` object".into()))?;
                Ok(Self::UpsertCard(GenerativeCard::from_value(card_v)?))
            }
            "remove_card" => Ok(Self::RemoveCard { card_id: non_empty_id(v.get("card_id").unwrap_or(&Value::Null), "card_id")? }),
            "update_field" => Ok(Self::UpdateField {
                card_id: non_empty_id(v.get("card_id").unwrap_or(&Value::Null), "card_id")?,
                field_id: non_empty_id(v.get("field_id").unwrap_or(&Value::Null), "field_id")?,
                value: bounded_str(v.get("value").unwrap_or(&Value::Null), "value")?,
            }),
            "clear" => Ok(Self::Clear),
            other => Err(AgentError::InvalidPatch(format!("unknown patch op `{other}`"))),
        }
    }
}
/// Ordered state container of agent-generated cards stored inside an application's MVU `Model`.
#[derive(Clone, Debug, Default)]
pub struct GenerativeDeck {
    cards: Vec<GenerativeCard>,
    text_values: HashMap<(String, String), String>,
    bool_values: HashMap<(String, String), bool>,
}

impl GenerativeDeck {
    /// Creates an empty generative deck.
    pub fn new() -> Self {
        Self::default()
    }

    /// Active cards in display order.
    pub fn cards(&self) -> &[GenerativeCard] {
        &self.cards
    }

    /// Current string value of a text field `(card_id, field_id)`.
    pub fn text_value(&self, card_id: &str, field_id: &str) -> Option<&str> {
        self.text_values.get(&(card_id.to_owned(), field_id.to_owned())).map(String::as_str)
    }

    /// Current boolean state of a checkbox field `(card_id, field_id)`.
    pub fn bool_value(&self, card_id: &str, field_id: &str) -> Option<bool> {
        self.bool_values.get(&(card_id.to_owned(), field_id.to_owned())).copied()
    }

    /// Applies a validated [`UiPatch`] to the deck.
    pub fn apply_patch(&mut self, patch: UiPatch) {
        match patch {
            UiPatch::UpsertCard(card) => {
                for b in &card.blocks {
                    self.register_field(&card.id, b);
                }
                if let Some(existing) = self.cards.iter_mut().find(|c| c.id == card.id) {
                    *existing = card;
                } else {
                    self.cards.push(card);
                }
            }
            UiPatch::RemoveCard { card_id } => {
                self.cards.retain(|c| c.id != card_id);
                self.text_values.retain(|(cid, _), _| cid != &card_id);
                self.bool_values.retain(|(cid, _), _| cid != &card_id);
            }
            UiPatch::UpdateField { card_id, field_id, value } => {
                let key = (card_id, field_id);
                if let Some(slot) = self.bool_values.get_mut(&key) {
                    *slot = matches!(value.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes");
                } else {
                    self.text_values.insert(key, value);
                }
            }
            UiPatch::Clear => {
                self.cards.clear();
                self.text_values.clear();
                self.bool_values.clear();
            }
        }
    }

    /// Seeds the bound value of a form block (first writer wins, so live edits survive upserts).
    pub(crate) fn register_field(&mut self, card_id: &str, block: &GenBlock) {
        match block {
            GenBlock::CheckboxField { field_id, checked, .. } => {
                self.bool_values.entry((card_id.to_owned(), field_id.clone())).or_insert(*checked);
            }
            GenBlock::TextField { field_id, value, .. } => {
                self.text_values.entry((card_id.to_owned(), field_id.clone())).or_insert_with(|| value.clone());
            }
            _ => {}
        }
    }

    /// Mutable access to a card for in-place streaming deltas.
    pub(crate) fn card_mut(&mut self, card_id: &str) -> Option<&mut GenerativeCard> {
        self.cards.iter_mut().find(|c| c.id == card_id)
    }

    /// Applies user field edits from [`GenEvent`] (`FieldToggled` / `FieldEdited`) to local deck state.
    pub fn handle_event(&mut self, event: &GenEvent) {
        match event {
            GenEvent::FieldToggled { card_id, field_id, checked } => {
                self.bool_values.insert((card_id.clone(), field_id.clone()), *checked);
            }
            GenEvent::FieldEdited { card_id, field_id, value } => {
                self.text_values.insert((card_id.clone(), field_id.clone()), value.clone());
            }
            _ => {}
        }
    }

    /// Renders all cards in the deck into native `hey-widgets` [`View`] trees, mapping interactions via `map_msg`.
    pub fn views<Msg: 'static>(&self, map_msg: impl Fn(GenEvent) -> Msg + Send + Sync + 'static) -> Vec<View<Msg>> {
        let map_msg = Arc::new(map_msg);
        self.cards.iter().map(|card| self.render_card(card, &map_msg, false)).collect()
    }

    /// Renders one card; with `morph` every card and block springs in from transparent on mount
    /// and the card's size springs as streamed blocks append.
    pub(crate) fn card_view<Msg: 'static>(
        &self,
        card: &GenerativeCard,
        map_msg: &Arc<impl Fn(GenEvent) -> Msg + Send + Sync + 'static>,
        morph: bool,
    ) -> View<Msg> {
        self.render_card(card, map_msg, morph)
    }

    fn render_card<Msg: 'static>(
        &self,
        card: &GenerativeCard,
        map_msg: &Arc<impl Fn(GenEvent) -> Msg + Send + Sync + 'static>,
        morph: bool,
    ) -> View<Msg> {
        let cid = &card.id;
        let mut children: Vec<View<Msg>> = Vec::new();

        let mut header_items = Vec::new();
        let title = card.title.clone();
        header_items.push(View::leaf(Key::Name(format!("gen:{cid}:title")), title.clone(), move |ui, p| Label::add(ui, p, &title)));
        if let Some(conf) = card.trust.confidence {
            let badge = conf.badge();
            header_items.push(View::leaf(Key::Name(format!("gen:{cid}:confidence")), badge, move |ui, p| Label::add(ui, p, badge)));
        }
        children.push(View::container(Key::Name(format!("gen:{cid}:header")), Style::row().gap(12.0), header_items));

        for (idx, block) in card.blocks.iter().enumerate() {
            let v = self.render_block(cid, idx, block, map_msg);
            children.push(if morph { v.morph_from_opacity(0.0) } else { v });
        }

        if !card.trust.sources.is_empty() {
            let mut src_views = Vec::with_capacity(card.trust.sources.len());
            for (si, src) in card.trust.sources.iter().enumerate() {
                let cite = format!("Source: {} ({})", src.title, src.uri);
                src_views.push(View::leaf(Key::Name(format!("gen:{cid}:src:{si}")), cite.clone(), move |ui, p| Label::add(ui, p, &cite)));
            }
            children.push(View::container(Key::Name(format!("gen:{cid}:sources")), Style::column().gap(4.0), src_views));
        }

        if card.trust.requires_approval || card.trust.rollback_step.is_some() {
            let mut trust_btns = Vec::new();
            if card.trust.requires_approval {
                let cid_a = cid.clone();
                let m_a = Arc::clone(map_msg);
                trust_btns.push(View::leaf(Key::Name(format!("gen:{cid}:approve")), "Approve", move |ui, p| {
                    Button::add(
                        ui,
                        p,
                        "Approve",
                        Variant::Primary,
                        Callback::new(move |()| m_a(GenEvent::Approval { card_id: cid_a.clone(), approved: true })),
                    )
                }));

                let cid_r = cid.clone();
                let m_r = Arc::clone(map_msg);
                trust_btns.push(View::leaf(Key::Name(format!("gen:{cid}:reject")), "Reject", move |ui, p| {
                    Button::add(
                        ui,
                        p,
                        "Reject",
                        Variant::Danger,
                        Callback::new(move |()| m_r(GenEvent::Approval { card_id: cid_r.clone(), approved: false })),
                    )
                }));
            }
            if let Some(step) = card.trust.rollback_step {
                let cid_u = cid.clone();
                let m_u = Arc::clone(map_msg);
                trust_btns.push(View::leaf(Key::Name(format!("gen:{cid}:rollback")), step, move |ui, p| {
                    Button::add(
                        ui,
                        p,
                        "Rollback",
                        Variant::Secondary,
                        Callback::new(move |()| m_u(GenEvent::Rollback { card_id: cid_u.clone(), step })),
                    )
                }));
            }
            children.push(View::container(Key::Name(format!("gen:{cid}:trust_bar")), Style::row().gap(8.0), trust_btns));
        }

        let v = View::container(Key::Name(format!("gen:{cid}")), Style::column().padding(Insets::all(12.0)).gap(8.0), children);
        if morph {
            v.morph_from_opacity(0.0)
        } else {
            v
        }
    }

    fn render_block<Msg: 'static>(
        &self,
        cid: &str,
        idx: usize,
        block: &GenBlock,
        map_msg: &Arc<impl Fn(GenEvent) -> Msg + Send + Sync + 'static>,
    ) -> View<Msg> {
        match block {
            GenBlock::Paragraph { text } => {
                let t = text.clone();
                View::leaf(Key::Name(format!("gen:{cid}:b:{idx}")), t.clone(), move |ui, p| Label::add(ui, p, &t))
            }
            GenBlock::KeyValue { label, value } => {
                let line = format!("{label}: {value}");
                View::leaf(Key::Name(format!("gen:{cid}:b:{idx}")), line.clone(), move |ui, p| Label::add(ui, p, &line))
            }
            GenBlock::Progress { label, value } => {
                let lbl = format!("{label} ({:.0}%)", value * 100.0);
                let val_bits = value.to_bits();
                let v = *value;
                View::container(
                    Key::Name(format!("gen:{cid}:b:{idx}")),
                    Style::column().gap(4.0),
                    vec![
                        View::leaf(Key::Name(format!("gen:{cid}:b:{idx}:lbl")), lbl.clone(), move |ui, p| Label::add(ui, p, &lbl)),
                        View::leaf(Key::Name(format!("gen:{cid}:b:{idx}:bar")), val_bits, move |ui, p| ProgressBar::add(ui, p, v, 220.0)),
                    ],
                )
            }
            GenBlock::Table { headers, rows } => {
                let mut row_views = Vec::with_capacity(1 + rows.len());
                let hdr_line = headers.join(" | ");
                row_views.push(View::leaf(Key::Name(format!("gen:{cid}:b:{idx}:hdr")), hdr_line.clone(), move |ui, p| {
                    Label::add(ui, p, &hdr_line)
                }));
                for (ri, r) in rows.iter().enumerate() {
                    let line = r.join(" | ");
                    row_views.push(View::leaf(Key::Name(format!("gen:{cid}:b:{idx}:r:{ri}")), line.clone(), move |ui, p| {
                        Label::add(ui, p, &line)
                    }));
                }
                View::container(Key::Name(format!("gen:{cid}:b:{idx}")), Style::column().gap(4.0), row_views)
            }
            GenBlock::CheckboxField { field_id, label, checked } => {
                let state = self.bool_value(cid, field_id).unwrap_or(*checked);
                let lbl = label.clone();
                let cid_owned = cid.to_owned();
                let fid_owned = field_id.clone();
                let m = Arc::clone(map_msg);
                View::leaf(Key::Name(format!("gen:{cid}:field:{field_id}")), (lbl.clone(), state), move |ui, p| {
                    Checkbox::add(
                        ui,
                        p,
                        &lbl,
                        state,
                        Callback::new(move |next| {
                            m(GenEvent::FieldToggled { card_id: cid_owned.clone(), field_id: fid_owned.clone(), checked: next })
                        }),
                    )
                })
            }
            GenBlock::TextField { field_id, label, value } => {
                let cur = self.text_value(cid, field_id).unwrap_or(value).to_owned();
                let lbl = label.clone();
                let cid_owned = cid.to_owned();
                let fid_owned = field_id.clone();
                let m = Arc::clone(map_msg);
                View::container(
                    Key::Name(format!("gen:{cid}:field_wrap:{field_id}")),
                    Style::column().gap(4.0),
                    vec![
                        View::leaf(Key::Name(format!("gen:{cid}:field_lbl:{field_id}")), lbl.clone(), move |ui, p| Label::add(ui, p, &lbl)),
                        View::leaf(Key::Name(format!("gen:{cid}:field:{field_id}")), cur.clone(), move |ui, p| {
                            TextInput::add(
                                ui,
                                p,
                                &cur,
                                220.0,
                                Callback::new(move |next| {
                                    m(GenEvent::FieldEdited { card_id: cid_owned.clone(), field_id: fid_owned.clone(), value: next })
                                }),
                            )
                        }),
                    ],
                )
            }
            GenBlock::Actions { buttons } => {
                let mut btns = Vec::with_capacity(buttons.len());
                for b in buttons {
                    let aid = b.action_id.clone();
                    let lbl = b.label.clone();
                    let var = b.variant;
                    let cid_owned = cid.to_owned();
                    let m = Arc::clone(map_msg);
                    btns.push(View::leaf(Key::Name(format!("gen:{cid}:act:{aid}")), (lbl.clone(), var as u8), move |ui, p| {
                        Button::add(
                            ui,
                            p,
                            &lbl,
                            var,
                            Callback::new(move |()| m(GenEvent::Action { card_id: cid_owned.clone(), action_id: aid.clone() })),
                        )
                    }));
                }
                View::container(Key::Name(format!("gen:{cid}:b:{idx}")), Style::row().gap(8.0), btns)
            }
        }
    }
}
