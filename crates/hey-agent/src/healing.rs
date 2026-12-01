// Copyright (c) Vitaly Golik (mjojo)

//! Agentic self-healing UI test runner (`SemanticRecording`, `SelfHealingRunner`).

use crate::error::AgentError;
use crate::tree::{format_key, role_name, SemanticNode, SemanticTree};
use hey_core::{fnv1a, Entry, Key, Point, Recording, UiEvent};
use hey_shell::{Runtime, ShellApp};
use hey_widgets::Role;

/// Semantic identity of the widget targeted by a pointer interaction during recording.
#[derive(Clone, Debug, PartialEq)]
pub struct SemanticAnchor {
    /// Reconciliation key if the widget had one (`View::leaf(key, ...)`).
    pub key: Option<Key>,
    /// Accessibility role at capture time.
    pub role: Role,
    /// Accessible label at capture time.
    pub label: String,
    /// Normalized `(0.0..=1.0, 0.0..=1.0)` relative offset inside the widget's bounding box.
    pub rel_offset: (f32, f32),
}

/// One step in a [`SemanticRecording`]: raw entry + optional semantic anchor for pointer events.
#[derive(Clone, Debug, PartialEq)]
pub struct SemanticStep {
    /// Millisecond timestamp from session start.
    pub ms: u64,
    /// Underlying session entry (`Event` or `Hash`).
    pub entry: Entry,
    /// Semantic target bound when the original pointer event hit a widget.
    pub anchor: Option<SemanticAnchor>,
}

/// Session recording enriched with semantic widget anchors for self-healing playback.
#[derive(Clone, Debug, Default)]
pub struct SemanticRecording {
    /// Ordered timestamped steps.
    pub steps: Vec<SemanticStep>,
}

/// Strategy used when re-binding a displaced widget during self-healing replay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HealStrategy {
    /// Original coordinates already hit the exact same widget and rect.
    Unchanged,
    /// Matched by exact reconciliation [`Key`].
    ExactKey,
    /// Matched by exact [`Role`] and accessible `label`.
    ExactRoleAndLabel,
    /// Matched by [`Role`] and normalized Levenshtein label similarity (`>= 0.65`).
    FuzzyRoleAndLabel,
    /// Matched as the sole enabled widget of that [`Role`] in the frame.
    UniqueRole,
}

impl HealStrategy {
    /// Short identifier for logs and reports.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unchanged => "unchanged",
            Self::ExactKey => "exact_key",
            Self::ExactRoleAndLabel => "exact_role_label",
            Self::FuzzyRoleAndLabel => "fuzzy_role_label",
            Self::UniqueRole => "unique_role",
        }
    }
}

/// Diagnostic log entry emitted whenever a pointer step or hash checkpoint is healed.
#[derive(Clone, Debug)]
pub struct HealEntry {
    /// Zero-based step index in [`SemanticRecording::steps`].
    pub step_index: usize,
    /// Strategy that resolved the widget.
    pub strategy: HealStrategy,
    /// Confidence score in `0.0..=1.0`.
    pub confidence: f32,
    /// Original recorded coordinate.
    pub old_pos: Point,
    /// Repaired coordinate on the evolved layout.
    pub new_pos: Point,
    /// Human-readable description of the repair.
    pub detail: String,
}

/// Result of running [`SelfHealingRunner::replay_or_heal`].
#[derive(Clone, Debug)]
pub struct HealOutcome {
    /// `true` if raw coordinates/hashes differed and had to be repaired.
    pub was_healed: bool,
    /// Updated byte-deterministic [`Recording`] whose coordinates and `Hash` checkpoints match the new UI.
    pub recording: Recording,
    /// Per-step repair diagnostics.
    pub repairs: Vec<HealEntry>,
    /// Final frame FNV-1a pixel hash after playback.
    pub final_frame_hash: u64,
}

impl SemanticRecording {
    /// Lifts a raw [`Recording`] into a [`SemanticRecording`] by replaying it once against the
    /// baseline UI (`rt` at `viewport`) and attaching a [`SemanticAnchor`] to every pointer event.
    pub fn capture<M: 'static, Msg: Send + 'static>(raw: &Recording, rt: &mut Runtime<M, Msg>, viewport: hey_core::Size) -> Self {
        let mut steps = Vec::with_capacity(raw.entries.len());
        let mut active_anchor: Option<SemanticAnchor> = None;

        for &(ms, ref entry) in &raw.entries {
            let _ = rt.frame(viewport);
            let tree = SemanticTree::from_ui(&rt.ui);
            let anchor = match entry {
                Entry::Event(UiEvent::PointerMove { pos } | UiEvent::PointerDown { pos, .. }) => {
                    let found = tree.hit_semantic(*pos).map(|n| make_anchor(n, *pos));
                    if matches!(entry, Entry::Event(UiEvent::PointerDown { .. })) {
                        active_anchor = found.clone();
                    }
                    found
                }
                Entry::Event(UiEvent::PointerUp { pos, .. }) => {
                    active_anchor.take().or_else(|| tree.hit_semantic(*pos).map(|n| make_anchor(n, *pos)))
                }
                _ => None,
            };

            if let Entry::Event(ev) = entry {
                let _ = ShellApp::event(rt, ev.clone());
                rt.poll();
            }
            steps.push(SemanticStep { ms, entry: entry.clone(), anchor });
        }
        Self { steps }
    }
}

fn make_anchor(node: &SemanticNode, pos: Point) -> SemanticAnchor {
    let rx = if node.rect.w > 0.0 { ((pos.x - node.rect.x) / node.rect.w).clamp(0.05, 0.95) } else { 0.5 };
    let ry = if node.rect.h > 0.0 { ((pos.y - node.rect.y) / node.rect.h).clamp(0.05, 0.95) } else { 0.5 };
    SemanticAnchor { key: node.key.clone(), role: node.role, label: node.label.clone(), rel_offset: (rx, ry) }
}

fn point_in_node(node: &SemanticNode, rel: (f32, f32)) -> Point {
    Point::new(node.rect.x + node.rect.w * rel.0, node.rect.y + node.rect.h * rel.1)
}

/// Normalized Levenshtein similarity in `0.0..=1.0`.
pub fn label_similarity(a: &str, b: &str) -> f32 {
    if a == b {
        return 1.0;
    }
    let ac: Vec<char> = a.to_lowercase().chars().collect();
    let bc: Vec<char> = b.to_lowercase().chars().collect();
    let max_len = ac.len().max(bc.len());
    if max_len == 0 {
        return 1.0;
    }
    let mut prev: Vec<usize> = (0..=bc.len()).collect();
    let mut curr = vec![0; bc.len() + 1];
    for (i, &ca) in ac.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &cb) in bc.iter().enumerate() {
            let cost = usize::from(ca != cb);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    1.0 - (prev[bc.len()] as f32 / max_len as f32)
}

fn locate_anchor<'a>(tree: &'a SemanticTree, anchor: &SemanticAnchor) -> Option<(&'a SemanticNode, HealStrategy, f32)> {
    if let Some(k) = &anchor.key {
        if let Some(node) = tree.nodes.iter().find(|n| !n.disabled && n.key.as_ref() == Some(k)) {
            return Some((node, HealStrategy::ExactKey, 1.0));
        }
    }
    if !anchor.label.is_empty() {
        let exact: Vec<&SemanticNode> =
            tree.nodes.iter().filter(|n| !n.disabled && n.role == anchor.role && n.label == anchor.label).collect();
        if let [single] = exact.as_slice() {
            return Some((*single, HealStrategy::ExactRoleAndLabel, 0.95));
        }
        let mut best: Option<(&SemanticNode, f32)> = None;
        for n in tree.nodes.iter().filter(|n| !n.disabled && n.role == anchor.role && !n.label.is_empty()) {
            let sim = label_similarity(&anchor.label, &n.label);
            if sim >= 0.65 && best.is_none_or(|(_, b)| sim > b) {
                best = Some((n, sim));
            }
        }
        if let Some((node, sim)) = best {
            return Some((node, HealStrategy::FuzzyRoleAndLabel, sim.min(0.94)));
        }
    }
    if !matches!(anchor.role, Role::Generic | Role::Label) {
        let by_role: Vec<&SemanticNode> = tree.nodes.iter().filter(|n| !n.disabled && n.role == anchor.role).collect();
        if let [single] = by_role.as_slice() {
            return Some((*single, HealStrategy::UniqueRole, 0.60));
        }
    }
    None
}

/// Executes [`SemanticRecording`]s and automatically repairs broken pointer coordinates and frame hashes.
#[derive(Clone, Copy, Debug, Default)]
pub struct SelfHealingRunner {
    /// Minimum confidence required to accept a semantic repair (`0.60` by default).
    pub min_confidence: f32,
}

impl SelfHealingRunner {
    /// Creates a self-healing runner with sensible default confidence threshold (`0.60`).
    pub fn new() -> Self {
        Self { min_confidence: 0.60 }
    }

    /// Customizes the minimum confidence threshold (`0.0..=1.0`).
    pub fn with_min_confidence(mut self, min_confidence: f32) -> Self {
        self.min_confidence = min_confidence.clamp(0.0, 1.0);
        self
    }

    /// Replays `sem` against `rt`, healing displaced pointer targets and updating frame-hash checkpoints.
    pub fn replay_or_heal<M: 'static, Msg: Send + 'static>(
        &self,
        sem: &SemanticRecording,
        rt: &mut Runtime<M, Msg>,
        viewport: hey_core::Size,
    ) -> Result<HealOutcome, AgentError> {
        let mut healed_rec = Recording::new();
        let mut repairs = Vec::new();
        let mut was_healed = false;

        for (idx, step) in sem.steps.iter().enumerate() {
            let _ = rt.frame(viewport);
            match &step.entry {
                Entry::Event(ev) => {
                    let patched_ev = match (ev, &step.anchor) {
                        (
                            UiEvent::PointerMove { pos } | UiEvent::PointerDown { pos, .. } | UiEvent::PointerUp { pos, .. },
                            Some(anchor),
                        ) => {
                            let tree = SemanticTree::from_ui(&rt.ui);
                            let Some((node, strat, conf)) = locate_anchor(&tree, anchor) else {
                                return Err(AgentError::TargetNotFound(format!(
                                    "step {idx}: could not heal target role={} label={:?} key={:?}",
                                    role_name(anchor.role),
                                    anchor.label,
                                    anchor.key.as_ref().map(format_key)
                                )));
                            };
                            if conf < self.min_confidence {
                                return Err(AgentError::TargetNotFound(format!(
                                    "step {idx}: best candidate confidence {conf:.2} < {:.2}",
                                    self.min_confidence
                                )));
                            }
                            let new_pos = point_in_node(node, anchor.rel_offset);
                            let dist = ((new_pos.x - pos.x).powi(2) + (new_pos.y - pos.y).powi(2)).sqrt();
                            if dist > 0.5 || !matches!(strat, HealStrategy::ExactKey | HealStrategy::ExactRoleAndLabel) {
                                was_healed = true;
                                repairs.push(HealEntry {
                                    step_index: idx,
                                    strategy: strat,
                                    confidence: conf,
                                    old_pos: *pos,
                                    new_pos,
                                    detail: format!(
                                        "rebound {} {:?} via {} ({:.1},{:.1} -> {:.1},{:.1})",
                                        role_name(node.role),
                                        node.label,
                                        strat.as_str(),
                                        pos.x,
                                        pos.y,
                                        new_pos.x,
                                        new_pos.y
                                    ),
                                });
                            }
                            replace_pointer_pos(ev, new_pos)
                        }
                        _ => ev.clone(),
                    };
                    let _ = ShellApp::event(rt, patched_ev.clone());
                    rt.poll();
                    healed_rec.push_event(step.ms, patched_ev);
                }
                Entry::Hash(expected) => {
                    let _ = rt.frame(viewport);
                    let actual = fnv1a(&rt.ui.render(viewport).data);
                    if actual != *expected {
                        was_healed = true;
                    }
                    healed_rec.push_hash(step.ms, actual);
                }
                _ => {}
            }
        }

        let _ = rt.frame(viewport);
        let final_frame_hash = fnv1a(&rt.ui.render(viewport).data);
        Ok(HealOutcome { was_healed, recording: healed_rec, repairs, final_frame_hash })
    }
}

fn replace_pointer_pos(ev: &UiEvent, pos: Point) -> UiEvent {
    match ev {
        UiEvent::PointerMove { .. } => UiEvent::PointerMove { pos },
        UiEvent::PointerDown { button, .. } => UiEvent::PointerDown { pos, button: *button },
        UiEvent::PointerUp { button, .. } => UiEvent::PointerUp { pos, button: *button },
        other => other.clone(),
    }
}
