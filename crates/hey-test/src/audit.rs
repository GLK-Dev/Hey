// Copyright (c) Vitaly Golik (mjojo)

//! Accessibility lints over an [`A11yTree`]: structural checks that need no screen reader.

use hey_core::Rect;
use hey_layout::Direction;
use hey_widgets::{A11yNode, A11yTree, Role};
use std::collections::HashMap;
use std::fmt;

/// Minimum interactive target size in logical pixels (WCAG 2.2 AA, 2.5.8).
pub const MIN_TARGET: f32 = 24.0;

/// What a lint found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum IssueKind {
    /// An interactive control has no accessible name.
    Unnamed,
    /// An interactive control is smaller than [`MIN_TARGET`] in either direction.
    SmallTarget,
    /// An interactive control cannot be reached by keyboard focus.
    NotFocusable,
    /// A focusable control that neither Tab nor the arrow keys of a roving group ever reach.
    KeyboardUnreachable,
    /// Tab reaches this control's group after a sibling group that reads later: the sibling
    /// sits below it, or on the same line to its right (left-to-right reading order).
    FocusOrder,
}

/// One finding, tied to a node.
#[derive(Clone, Debug, PartialEq)]
pub struct Issue {
    /// What is wrong.
    pub kind: IssueKind,
    /// `A11yNode::id` of the offending node.
    pub node: u64,
    /// Role of the offending node.
    pub role: Role,
    /// Label of the offending node (may be empty).
    pub label: String,
}

impl fmt::Display for Issue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self.kind {
            IssueKind::Unnamed => "has no accessible name",
            IssueKind::SmallTarget => "is smaller than 24x24 logical px",
            IssueKind::NotFocusable => "cannot be reached by keyboard",
            IssueKind::KeyboardUnreachable => "is focusable but no key sequence reaches it",
            IssueKind::FocusOrder => "is reached by Tab out of reading order",
        };
        write!(f, "{:?} \"{}\" (node {}) {what}", self.role, self.label, self.node)
    }
}

fn interactive(role: Role) -> bool {
    matches!(
        role,
        Role::Button
            | Role::CheckBox
            | Role::Switch
            | Role::RadioButton
            | Role::Slider
            | Role::TextInput
            | Role::MultilineTextInput
            | Role::ComboBox
            | Role::Table
            | Role::Tree
            | Role::Splitter
            | Role::SpinButton
            | Role::DateInput
    )
}

/// Runs every lint on a tree in logical pixels (layout units). Disabled controls are skipped: they take no input.
///
/// The focus-order lint compares siblings, not the whole page: within each container, the
/// children that hold a Tab stop must read top to bottom, then left to right, in tree order
/// (the order `Tab` follows). So a two-column form whose columns are filled one after the other
/// passes, while a row whose second child is laid out to the left of the first does not. The
/// issue names the first Tab stop of the child that comes too late. Lines read left to right;
/// use [`audit_tree_in`] for right-to-left UIs.
pub fn audit_tree(tree: &A11yTree) -> Vec<Issue> {
    audit_tree_in(tree, Direction::Ltr)
}

/// [`audit_tree`] with the reading direction of the UI: in [`Direction::Rtl`] siblings on the same
/// line must read right to left in tree order, which is what a mirrored layout produces.
pub fn audit_tree_in(tree: &A11yTree, dir: Direction) -> Vec<Issue> {
    let mut out = Vec::new();
    for n in tree.nodes.iter().filter(|n| interactive(n.a11y.role) && !n.disabled) {
        let mut push = |kind| out.push(issue(kind, n));
        if n.a11y.label.trim().is_empty() {
            push(IssueKind::Unnamed);
        }
        if n.rect.w < MIN_TARGET || n.rect.h < MIN_TARGET {
            push(IssueKind::SmallTarget);
        }
        if !n.focusable {
            push(IssueKind::NotFocusable);
        }
    }
    focus_order(tree, dir == Direction::Rtl, &mut out);
    out
}

/// Interactive, enabled, focusable controls that are not in `reachable` (see `Ui::keyboard_reachable`).
/// Skip this when a focus trap is active: the page behind a modal is unreachable on purpose.
pub fn audit_keyboard(tree: &A11yTree, reachable: &std::collections::HashSet<u64>) -> Vec<Issue> {
    tree.nodes
        .iter()
        .filter(|n| interactive(n.a11y.role) && !n.disabled && n.focusable && !reachable.contains(&n.id))
        .map(|n| issue(IssueKind::KeyboardUnreachable, n))
        .collect()
}

/// A widget that `Tab` stops on.
fn tab_stop(n: &A11yNode) -> bool {
    n.focusable && !n.disabled
}

fn focus_order(tree: &A11yTree, rtl: bool, out: &mut Vec<Issue>) {
    let index: HashMap<u64, usize> = tree.nodes.iter().enumerate().map(|(i, n)| (n.id, i)).collect();
    // First Tab stop of every subtree. Nodes are in preorder, so a reverse pass sees children before their parent.
    let mut first: Vec<Option<usize>> = vec![None; tree.nodes.len()];
    for i in (0..tree.nodes.len()).rev() {
        let n = &tree.nodes[i];
        first[i] = if tab_stop(n) { Some(i) } else { n.children.iter().filter_map(|c| index.get(c)).find_map(|&c| first[c]) };
    }
    for n in &tree.nodes {
        let mut prev: Option<Rect> = None;
        for &c in n.children.iter().filter_map(|c| index.get(c)) {
            let (Some(stop), r) = (first[c], tree.nodes[c].rect) else { continue };
            if r.w <= 0.0 || r.h <= 0.0 {
                continue;
            }
            if prev.is_some_and(|p| reads_before(r, p, rtl)) {
                out.push(issue(IssueKind::FocusOrder, &tree.nodes[stop]));
            }
            prev = Some(r);
        }
    }
}

/// Whether `b` reads before `a`: entirely above it, or on the same line and entirely to its left
/// (to its right when `rtl`).
fn reads_before(b: Rect, a: Rect, rtl: bool) -> bool {
    const EPS: f32 = 0.5;
    let above = b.y + b.h <= a.y + EPS;
    let same_line = b.y < a.y + a.h - EPS && a.y < b.y + b.h - EPS;
    let earlier = if rtl { a.x + a.w <= b.x + EPS } else { b.x + b.w <= a.x + EPS };
    above || (same_line && earlier)
}

fn issue(kind: IssueKind, n: &A11yNode) -> Issue {
    Issue { kind, node: n.id, role: n.a11y.role, label: n.a11y.label.clone() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hey_widgets::A11y;

    fn node(id: u64, rect: (f32, f32, f32, f32), focusable: bool, children: &[u64]) -> A11yNode {
        let role = if focusable { Role::Button } else { Role::Generic };
        A11yNode {
            id,
            rect: Rect::new(rect.0, rect.1, rect.2, rect.3),
            a11y: A11y::new(role, format!("n{id}")),
            disabled: false,
            focusable,
            children: children.to_vec(),
        }
    }

    fn order_issues(nodes: Vec<A11yNode>) -> Vec<u64> {
        order_issues_in(nodes, Direction::Ltr)
    }

    fn order_issues_in(nodes: Vec<A11yNode>, dir: Direction) -> Vec<u64> {
        let tree = A11yTree { root: nodes[0].id, nodes, focus: None };
        audit_tree_in(&tree, dir).into_iter().filter(|i| i.kind == IssueKind::FocusOrder).map(|i| i.node).collect()
    }

    #[test]
    fn focusable_controls_outside_the_reachable_set_are_flagged() {
        let nodes = vec![
            node(1, (0.0, 0.0, 400.0, 100.0), false, &[2, 3]),
            node(2, (0.0, 0.0, 100.0, 40.0), true, &[]),
            node(3, (0.0, 50.0, 100.0, 40.0), true, &[]),
        ];
        let tree = A11yTree { root: 1, nodes, focus: None };
        let reachable: std::collections::HashSet<u64> = [2].into();
        let issues = audit_keyboard(&tree, &reachable);
        assert_eq!(issues.iter().map(|i| (i.kind, i.node)).collect::<Vec<_>>(), [(IssueKind::KeyboardUnreachable, 3)]);
    }

    #[test]
    fn rtl_rows_read_right_to_left() {
        // 2 is right of 3 on the same line: correct in RTL, out of order in LTR.
        let row = || {
            vec![
                node(1, (0.0, 0.0, 400.0, 40.0), false, &[2, 3]),
                node(2, (200.0, 0.0, 100.0, 40.0), true, &[]),
                node(3, (0.0, 0.0, 100.0, 40.0), true, &[]),
            ]
        };
        assert!(order_issues_in(row(), Direction::Rtl).is_empty());
        assert_eq!(order_issues_in(row(), Direction::Ltr), [3]);
        let mut ltr_row = row();
        ltr_row[1].rect.x = 0.0;
        ltr_row[2].rect.x = 200.0;
        assert_eq!(order_issues_in(ltr_row, Direction::Rtl), [3]);
    }

    #[test]
    fn two_columns_filled_one_after_another_pass() {
        // Column 1 (x 0) holds 3 and 4, column 2 (x 200) holds 6 and 7: Tab goes down column 1, then column 2.
        let nodes = vec![
            node(1, (0.0, 0.0, 400.0, 100.0), false, &[2, 5]),
            node(2, (0.0, 0.0, 180.0, 100.0), false, &[3, 4]),
            node(3, (0.0, 0.0, 180.0, 40.0), true, &[]),
            node(4, (0.0, 50.0, 180.0, 40.0), true, &[]),
            node(5, (200.0, 0.0, 180.0, 100.0), false, &[6, 7]),
            node(6, (200.0, 0.0, 180.0, 40.0), true, &[]),
            node(7, (200.0, 50.0, 180.0, 40.0), true, &[]),
        ];
        assert!(order_issues(nodes).is_empty());
    }

    #[test]
    fn later_sibling_above_or_left_is_flagged_on_its_first_tab_stop() {
        let nodes = vec![
            node(1, (0.0, 0.0, 400.0, 200.0), false, &[2, 3, 5]),
            node(2, (200.0, 0.0, 100.0, 40.0), true, &[]),
            // Left of 2 on the same line; its first Tab stop is 4.
            node(3, (0.0, 0.0, 100.0, 40.0), false, &[4]),
            node(4, (0.0, 0.0, 100.0, 40.0), true, &[]),
            // Below 3: fine.
            node(5, (0.0, 100.0, 100.0, 40.0), true, &[]),
        ];
        assert_eq!(order_issues(nodes), [4]);
    }

    #[test]
    fn disabled_overlapping_and_empty_siblings_are_ignored() {
        let mut nodes = vec![
            node(1, (0.0, 0.0, 400.0, 200.0), false, &[2, 3, 4, 5]),
            node(2, (200.0, 100.0, 100.0, 40.0), true, &[]),
            // Disabled, above 2: not a Tab stop.
            node(3, (0.0, 0.0, 100.0, 40.0), true, &[]),
            // Overlaps 2 (stacked controls): no defined reading order.
            node(4, (220.0, 110.0, 100.0, 40.0), true, &[]),
            // Zero-sized (hidden).
            node(5, (0.0, 0.0, 0.0, 0.0), true, &[]),
        ];
        nodes[2].disabled = true;
        assert!(order_issues(nodes).is_empty());
    }
}
