// Copyright (c) Vitaly Golik (mjojo)

//! Streaming `A2UI` / `AG-UI` generative protocol: an agent streams native Hey surfaces as JSONL
//! deltas, token by token, into an [`A2uiSession`].
//!
//! # Wire format
//!
//! One JSON object per line. Chunks may split lines anywhere (even inside a UTF-8 sequence's
//! surrounding JSON); [`JsonlDecoder`] reassembles them. Message types:
//!
//! | `type`   | fields                                              | effect                                     |
//! |----------|-----------------------------------------------------|--------------------------------------------|
//! | `begin`  | `card`, `title`, optional `trust`                   | opens a card (empty, marked as streaming)   |
//! | `block`  | `card`, `block` (a [`GenBlock`] object)             | appends a block                            |
//! | `text`   | `card`, `block` (index), `delta`                    | appends text to a paragraph block          |
//! | `row`    | `card`, `block` (index), `cells`                    | appends a row to a table block             |
//! | `data`   | `card`, `field`, `value`                            | sets a bound form field (agent → user)     |
//! | `gate`   | `card`, `action`, `summary`, `before`, `after`      | Human-in-the-Loop approval gate            |
//! | `end`    | `card`                                              | marks the card complete                    |
//! | `remove` | `card`                                              | removes the card                           |
//!
//! While a gate is pending, later deltas are held back and the session shows a [`DiffView`]
//! preview of `before` → `after` with Approve and Reject buttons. Approving releases the held
//! deltas; rejecting drops the held deltas of the gated card (its follow-up depended on the
//! action) and releases the rest.
//!
//! The session talks back through [`A2uiSession::drain_outbox`]: JSONL lines for user edits of
//! bound fields (`data`), action buttons (`action`) and gate decisions (`gate_result`).

use crate::error::AgentError;
use crate::generative::{
    bounded_str, non_empty_id, GenBlock, GenEvent, GenerativeCard, GenerativeDeck, TrustMeta, UiPatch, MAX_BLOCKS_PER_CARD,
    MAX_TABLE_CELLS, MAX_TEXT_BYTES,
};
use hey_core::{Callback, Insets, Key};
use hey_layout::Style;
use hey_style::Variant;
use hey_widgets::{Button, DiffView, Label, View};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::Arc;

/// Action name an app registers (via `ActionRegistry::register_with_payload`) to receive
/// `A2UI` JSONL chunks from the MCP `a2ui_stream` tool; the payload is `{"jsonl": "..."}`.
pub const A2UI_ACTION: &str = "a2ui.stream";
/// Maximum byte length of one JSONL line; longer lines are dropped with an error.
pub const MAX_LINE_BYTES: usize = 64 * 1024;
/// Maximum deltas held back behind a pending approval gate.
pub const MAX_HELD_DELTAS: usize = 4096;
/// Number of most recent decode / validation errors a session keeps.
pub const MAX_ERRORS: usize = 32;

/// Incremental JSONL line splitter for chunked (token-by-token) transports.
#[derive(Clone, Debug, Default)]
pub struct JsonlDecoder {
    buf: String,
    /// Inside an over-long line: skip until the next newline.
    skipping: bool,
}

impl JsonlDecoder {
    /// Creates an empty decoder.
    pub fn new() -> Self {
        Self::default()
    }

    /// Feeds a chunk and returns every line it completed (blank lines skipped, `\r\n` accepted).
    /// A line longer than [`MAX_LINE_BYTES`] yields an error and is discarded.
    pub fn push(&mut self, chunk: &str) -> Vec<Result<String, AgentError>> {
        let mut out = Vec::new();
        let mut rest = chunk;
        while let Some(nl) = rest.find('\n') {
            let (head, tail) = rest.split_at(nl);
            rest = &tail[1..];
            if self.skipping {
                self.skipping = false;
                self.buf.clear();
                continue;
            }
            if self.buf.len() + head.len() > MAX_LINE_BYTES {
                self.buf.clear();
                out.push(Err(too_long()));
                continue;
            }
            self.buf.push_str(head);
            let line = std::mem::take(&mut self.buf);
            let line = line.trim();
            if !line.is_empty() {
                out.push(Ok(line.to_owned()));
            }
        }
        if !self.skipping {
            if self.buf.len() + rest.len() > MAX_LINE_BYTES {
                self.buf.clear();
                self.skipping = true;
                out.push(Err(too_long()));
            } else {
                self.buf.push_str(rest);
            }
        }
        out
    }

    /// Flushes a final line that had no trailing newline.
    pub fn finish(&mut self) -> Option<String> {
        let skipping = std::mem::take(&mut self.skipping);
        let line = std::mem::take(&mut self.buf);
        let line = line.trim();
        (!skipping && !line.is_empty()).then(|| line.to_owned())
    }

    /// Bytes of the incomplete line buffered so far.
    pub fn pending(&self) -> &str {
        &self.buf
    }
}

fn too_long() -> AgentError {
    AgentError::Protocol(format!("A2UI line exceeds {MAX_LINE_BYTES} bytes"))
}

/// A Human-in-the-Loop approval gate: the agent wants to perform `action` on `card`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovalGate {
    /// Card the gated action belongs to.
    pub card: String,
    /// Agent-side action identifier echoed back in the decision.
    pub action: String,
    /// One-line human description of the effect.
    pub summary: String,
    /// State before the action (shown on the left of the diff preview).
    pub before: String,
    /// State after the action (shown on the right of the diff preview).
    pub after: String,
}

/// The user's decision on an [`ApprovalGate`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GateDecision {
    /// Card of the gate.
    pub card: String,
    /// Gated action identifier.
    pub action: String,
    /// `true` when approved.
    pub approved: bool,
}

/// One decoded `A2UI` stream message (see the [module docs](self) for the wire format).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum A2uiDelta {
    /// Opens (or restarts) a card.
    Begin {
        /// Card identifier.
        card: String,
        /// Card title.
        title: String,
        /// Provenance and confidence metadata.
        trust: TrustMeta,
    },
    /// Appends a block to a card.
    Block {
        /// Card identifier.
        card: String,
        /// The block.
        block: GenBlock,
    },
    /// Appends streamed text to a paragraph block.
    Text {
        /// Card identifier.
        card: String,
        /// Block index inside the card.
        block: usize,
        /// Text to append.
        delta: String,
    },
    /// Appends a row to a table block.
    Row {
        /// Card identifier.
        card: String,
        /// Block index inside the card.
        block: usize,
        /// Row cells.
        cells: Vec<String>,
    },
    /// Sets a bound form field from the agent side.
    Data {
        /// Card identifier.
        card: String,
        /// Field identifier.
        field: String,
        /// New value (`"true"` / `"false"` for checkboxes).
        value: String,
    },
    /// Pauses the stream until the user decides.
    Gate(ApprovalGate),
    /// Marks a card complete.
    End {
        /// Card identifier.
        card: String,
    },
    /// Removes a card.
    Remove {
        /// Card identifier.
        card: String,
    },
}

impl A2uiDelta {
    /// Parses one JSONL line.
    pub fn from_json(line: &str) -> Result<Self, AgentError> {
        let v: Value = serde_json::from_str(line).map_err(|e| AgentError::InvalidPatch(format!("JSON syntax error: {e}")))?;
        Self::from_value(&v)
    }

    /// Parses and validates one message object.
    pub fn from_value(v: &Value) -> Result<Self, AgentError> {
        let get = |k: &str| v.get(k).unwrap_or(&Value::Null);
        let card = || non_empty_id(get("card"), "card");
        let index = || {
            get("block")
                .as_u64()
                .map(|i| i as usize)
                .filter(|&i| i < MAX_BLOCKS_PER_CARD)
                .ok_or_else(|| AgentError::InvalidPatch("`block` must be a block index".into()))
        };
        let kind = bounded_str(get("type"), "type")?;
        Ok(match kind.as_str() {
            "begin" => {
                Self::Begin { card: card()?, title: bounded_str(get("title"), "title")?, trust: TrustMeta::from_value(get("trust"))? }
            }
            "block" => Self::Block { card: card()?, block: GenBlock::from_value(get("block"))? },
            "text" => Self::Text { card: card()?, block: index()?, delta: bounded_str(get("delta"), "delta")? },
            "row" => {
                let cells = get("cells").as_array().ok_or_else(|| AgentError::InvalidPatch("`cells` must be an array".into()))?;
                let cells = cells.iter().map(|c| bounded_str(c, "cell")).collect::<Result<Vec<_>, _>>()?;
                Self::Row { card: card()?, block: index()?, cells }
            }
            "data" => Self::Data {
                card: card()?,
                field: non_empty_id(get("field"), "field")?,
                value: match get("value") {
                    Value::Bool(b) => b.to_string(),
                    other => bounded_str(other, "value")?,
                },
            },
            "gate" => Self::Gate(ApprovalGate {
                card: card()?,
                action: non_empty_id(get("action"), "action")?,
                summary: bounded_str(get("summary"), "summary")?,
                before: opt_str(get("before"))?,
                after: opt_str(get("after"))?,
            }),
            "end" => Self::End { card: card()? },
            "remove" => Self::Remove { card: card()? },
            other => return Err(AgentError::InvalidPatch(format!("unknown A2UI message type `{other}`"))),
        })
    }

    /// The card this delta targets.
    pub fn card(&self) -> &str {
        match self {
            Self::Begin { card, .. }
            | Self::Block { card, .. }
            | Self::Text { card, .. }
            | Self::Row { card, .. }
            | Self::Data { card, .. }
            | Self::End { card }
            | Self::Remove { card } => card,
            Self::Gate(g) => &g.card,
        }
    }
}

/// Diff previews may be large; allow 16 text bounds before rejecting.
fn opt_str(v: &Value) -> Result<String, AgentError> {
    match v {
        Value::Null => Ok(String::new()),
        Value::String(s) if s.len() <= MAX_TEXT_BYTES * 16 => Ok(s.clone()),
        Value::String(_) => Err(AgentError::InvalidPatch("gate preview exceeds the size limit".into())),
        _ => Err(AgentError::InvalidPatch("gate `before` / `after` must be strings".into())),
    }
}

/// A live `A2UI` surface: decodes a chunked JSONL stream into a [`GenerativeDeck`], pauses at
/// approval gates and records outbound events for the agent.
#[derive(Debug, Default)]
pub struct A2uiSession {
    deck: GenerativeDeck,
    decoder: JsonlDecoder,
    held: VecDeque<A2uiDelta>,
    gate: Option<ApprovalGate>,
    streaming: Vec<String>,
    errors: VecDeque<AgentError>,
    outbox: Vec<String>,
    applied: usize,
}

impl A2uiSession {
    /// Creates an empty session.
    pub fn new() -> Self {
        Self::default()
    }

    /// The deck built so far.
    pub fn deck(&self) -> &GenerativeDeck {
        &self.deck
    }

    /// Feeds a raw chunk (any split, e.g. one model token) and returns how many deltas it applied.
    /// Malformed lines are skipped and recorded in [`errors`](Self::errors).
    pub fn feed(&mut self, chunk: &str) -> usize {
        let before = self.applied;
        for line in self.decoder.push(chunk) {
            match line.and_then(|l| A2uiDelta::from_json(&l)) {
                Ok(d) => self.push_delta(d),
                Err(e) => self.error(e),
            }
        }
        self.applied - before
    }

    /// Ends the stream: flushes a last line without a newline. Returns the deltas applied.
    pub fn finish(&mut self) -> usize {
        let before = self.applied;
        if let Some(line) = self.decoder.finish() {
            match A2uiDelta::from_json(&line) {
                Ok(d) => self.push_delta(d),
                Err(e) => self.error(e),
            }
        }
        self.applied - before
    }

    /// Applies a delta now, or holds it back while a gate is pending.
    pub fn push_delta(&mut self, delta: A2uiDelta) {
        if self.gate.is_some() {
            if self.held.len() >= MAX_HELD_DELTAS {
                self.error(AgentError::Protocol(format!("more than {MAX_HELD_DELTAS} deltas held behind an approval gate")));
                return;
            }
            self.held.push_back(delta);
            return;
        }
        self.apply(delta);
    }

    /// The approval gate the stream is paused on.
    pub fn pending_gate(&self) -> Option<&ApprovalGate> {
        self.gate.as_ref()
    }

    /// Number of deltas held back behind the pending gate.
    pub fn held(&self) -> usize {
        self.held.len()
    }

    /// Cards still receiving deltas (opened by `begin`, not yet `end`ed).
    pub fn streaming(&self) -> &[String] {
        &self.streaming
    }

    /// Whether `card` is still streaming.
    pub fn is_streaming(&self, card: &str) -> bool {
        self.streaming.iter().any(|c| c == card)
    }

    /// Total deltas applied so far.
    pub fn applied(&self) -> usize {
        self.applied
    }

    /// Recent decode and validation errors (oldest first, at most [`MAX_ERRORS`]).
    pub fn errors(&self) -> impl Iterator<Item = &AgentError> {
        self.errors.iter()
    }

    /// JSONL lines queued for the agent, oldest first.
    pub fn outbox(&self) -> &[String] {
        &self.outbox
    }

    /// Takes the JSONL lines queued for the agent.
    pub fn drain_outbox(&mut self) -> Vec<String> {
        std::mem::take(&mut self.outbox)
    }

    /// Decides the pending gate. Approving releases every held delta (up to the next gate);
    /// rejecting drops the held deltas of the gated card and releases the rest. Returns the
    /// decision so the app can run (or skip) the gated action.
    pub fn resolve_gate(&mut self, approved: bool) -> Option<GateDecision> {
        let gate = self.gate.take()?;
        self.outbox.push(json!({ "type": "gate_result", "card": gate.card, "action": gate.action, "approved": approved }).to_string());
        if !approved {
            self.held.retain(|d| d.card() != gate.card);
        }
        while self.gate.is_none() {
            let Some(d) = self.held.pop_front() else { break };
            self.apply(d);
        }
        Some(GateDecision { card: gate.card, action: gate.action, approved })
    }

    /// Routes a user interaction from [`views`](Self::views): field edits update the bound value
    /// and notify the agent (two-way binding), gate buttons resolve the gate, action buttons are
    /// forwarded. Returns the gate decision when one was made.
    pub fn handle_event(&mut self, event: &GenEvent) -> Option<GateDecision> {
        match event {
            GenEvent::FieldEdited { card_id, field_id, value } => {
                self.deck.handle_event(event);
                self.outbox.push(json!({ "type": "data", "card": card_id, "field": field_id, "value": value }).to_string());
                None
            }
            GenEvent::FieldToggled { card_id, field_id, checked } => {
                self.deck.handle_event(event);
                self.outbox.push(json!({ "type": "data", "card": card_id, "field": field_id, "value": checked }).to_string());
                None
            }
            GenEvent::Approval { card_id, approved } if self.gate.as_ref().is_some_and(|g| &g.card == card_id) => {
                self.resolve_gate(*approved)
            }
            GenEvent::Action { card_id, action_id } => {
                self.outbox.push(json!({ "type": "action", "card": card_id, "action": action_id }).to_string());
                None
            }
            _ => None,
        }
    }

    fn error(&mut self, e: AgentError) {
        if self.errors.len() == MAX_ERRORS {
            self.errors.pop_front();
        }
        self.errors.push_back(e);
    }

    fn apply(&mut self, delta: A2uiDelta) {
        match self.apply_inner(delta) {
            Ok(()) => self.applied += 1,
            Err(e) => self.error(e),
        }
    }

    fn apply_inner(&mut self, delta: A2uiDelta) -> Result<(), AgentError> {
        let missing = |c: &str| AgentError::InvalidPatch(format!("unknown card `{c}`"));
        match delta {
            A2uiDelta::Begin { card, title, trust } => {
                // A restart replaces the card, including its bound values.
                self.deck.apply_patch(UiPatch::RemoveCard { card_id: card.clone() });
                self.deck.apply_patch(UiPatch::UpsertCard(GenerativeCard { id: card.clone(), title, blocks: Vec::new(), trust }));
                if !self.is_streaming(&card) {
                    self.streaming.push(card);
                }
            }
            A2uiDelta::Block { card, block } => {
                let c = self.deck.card_mut(&card).ok_or_else(|| missing(&card))?;
                if c.blocks.len() >= MAX_BLOCKS_PER_CARD {
                    return Err(AgentError::InvalidPatch(format!("card `{card}` exceeds {MAX_BLOCKS_PER_CARD} blocks")));
                }
                c.blocks.push(block.clone());
                self.deck.register_field(&card, &block);
            }
            A2uiDelta::Text { card, block, delta } => {
                let c = self.deck.card_mut(&card).ok_or_else(|| missing(&card))?;
                match c.blocks.get_mut(block) {
                    Some(GenBlock::Paragraph { text }) => {
                        if text.len() + delta.len() > MAX_TEXT_BYTES {
                            return Err(AgentError::InvalidPatch(format!("paragraph exceeds {MAX_TEXT_BYTES} bytes")));
                        }
                        text.push_str(&delta);
                    }
                    _ => return Err(AgentError::InvalidPatch(format!("block {block} of `{card}` is not a paragraph"))),
                }
            }
            A2uiDelta::Row { card, block, cells } => {
                let c = self.deck.card_mut(&card).ok_or_else(|| missing(&card))?;
                match c.blocks.get_mut(block) {
                    Some(GenBlock::Table { headers, rows }) => {
                        let used = headers.len() + rows.iter().map(Vec::len).sum::<usize>();
                        if used + cells.len() > MAX_TABLE_CELLS {
                            return Err(AgentError::InvalidPatch(format!("table exceeds {MAX_TABLE_CELLS} cells")));
                        }
                        rows.push(cells);
                    }
                    _ => return Err(AgentError::InvalidPatch(format!("block {block} of `{card}` is not a table"))),
                }
            }
            A2uiDelta::Data { card, field, value } => {
                if self.deck.card_mut(&card).is_none() {
                    return Err(missing(&card));
                }
                self.deck.apply_patch(UiPatch::UpdateField { card_id: card, field_id: field, value });
            }
            A2uiDelta::Gate(gate) => {
                if self.deck.card_mut(&gate.card).is_none() {
                    return Err(missing(&gate.card));
                }
                self.gate = Some(gate);
            }
            A2uiDelta::End { card } => {
                self.streaming.retain(|c| c != &card);
            }
            A2uiDelta::Remove { card } => {
                self.streaming.retain(|c| c != &card);
                self.deck.apply_patch(UiPatch::RemoveCard { card_id: card });
            }
        }
        Ok(())
    }

    /// Renders the surface: cards spring in as they mount and grow as blocks stream; streaming
    /// cards carry a status line; a pending gate adds an approval panel with a diff preview.
    /// Route the mapped events back through [`handle_event`](Self::handle_event).
    pub fn views<Msg: 'static>(&self, map_msg: impl Fn(GenEvent) -> Msg + Send + Sync + 'static) -> Vec<View<Msg>> {
        let map_msg = Arc::new(map_msg);
        let mut out: Vec<View<Msg>> = Vec::new();
        for card in self.deck.cards() {
            let v = self.deck.card_view(card, &map_msg, true);
            if self.is_streaming(&card.id) {
                let key = format!("a2ui:{}:streaming", card.id);
                out.push(View::container(
                    Key::Name(format!("a2ui:{}", card.id)),
                    Style::column().gap(2.0),
                    vec![v, View::leaf(Key::Name(key), (), |ui, p| Label::add(ui, p, "Streaming..."))],
                ));
            } else {
                out.push(View::container(Key::Name(format!("a2ui:{}", card.id)), Style::column().gap(2.0), vec![v]));
            }
        }
        if let Some(g) = &self.gate {
            out.push(gate_view(g, &map_msg));
        }
        out
    }
}

fn gate_view<Msg: 'static>(g: &ApprovalGate, map_msg: &Arc<impl Fn(GenEvent) -> Msg + Send + Sync + 'static>) -> View<Msg> {
    let title = format!("Approval required: {}", g.action);
    let summary = g.summary.clone();
    let mut kids = vec![
        View::leaf(Key::Name("a2ui:gate:title".into()), title.clone(), move |ui, p| Label::add(ui, p, &title)),
        View::leaf(Key::Name("a2ui:gate:summary".into()), summary.clone(), move |ui, p| Label::add(ui, p, &summary)),
    ];
    if !(g.before.is_empty() && g.after.is_empty()) {
        kids.push(DiffView::new(g.before.clone(), g.after.clone()).height(220.0).view("a2ui:gate:diff"));
    }
    let button = |label: &'static str, variant: Variant, approved: bool| {
        let m = Arc::clone(map_msg);
        let card = g.card.clone();
        View::leaf(Key::Name(format!("a2ui:gate:{}", label.to_ascii_lowercase())), label, move |ui, p| {
            let card = card.clone();
            let m = Arc::clone(&m);
            Button::add(ui, p, label, variant, Callback::new(move |()| m(GenEvent::Approval { card_id: card.clone(), approved })))
        })
    };
    kids.push(View::container(
        Key::Name("a2ui:gate:buttons".into()),
        Style::row().gap(8.0),
        vec![button("Approve", Variant::Primary, true), button("Reject", Variant::Danger, false)],
    ));
    View::container(Key::Name("a2ui:gate".into()), Style::column().padding(Insets::all(12.0)).gap(8.0), kids).morph_from_opacity(0.0)
}
