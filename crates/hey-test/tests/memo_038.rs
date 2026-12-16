// Copyright (c) Vitaly Golik (mjojo)

//! Headless verification of `0.3.8` `View::memo`: unchanged dependencies skip `build` and keep the
//! live subtree (node ids, widget state); changed dependencies, theme changes and re-keying rebuild.

use hey_core::{Callback, NodeId};
use hey_layout::Style;
use hey_style::Theme;
use hey_test::Harness;
use hey_widgets::{Label, TextInput, View};
use std::cell::Cell;
use std::rc::Rc;

fn rows(n: usize, label: &'static str) -> Vec<View<()>> {
    (0..n).map(|i| View::leaf(i as u64, (label, i), move |ui, p| Label::add(ui, p, &format!("{label} {i}")))).collect()
}

fn memo_view(deps: u32, calls: &Rc<Cell<u32>>) -> Vec<View<()>> {
    let calls = calls.clone();
    vec![View::memo("m", Style::column(), deps, move || {
        calls.set(calls.get() + 1);
        rows(50, if deps.is_multiple_of(2) { "even" } else { "odd" })
    })]
}

/// Every accessible label and value, joined (what a screen reader could read).
fn text(h: &Harness<()>) -> String {
    h.ui.a11y_tree()
        .nodes
        .iter()
        .flat_map(|n| [n.a11y.label.clone(), n.a11y.value.clone().unwrap_or_default()])
        .collect::<Vec<_>>()
        .join("|")
}

fn child_ids(h: &Harness<()>) -> Vec<NodeId> {
    let m = h.ui.tree.children(h.ui.root())[0];
    h.ui.tree.children(m).to_vec()
}

#[test]
fn equal_deps_skip_build_and_keep_nodes() {
    let mut h = Harness::<()>::new(400.0, 2000.0);
    let root = h.ui.root();
    let calls = Rc::new(Cell::new(0));
    h.ui.reconcile(root, memo_view(1, &calls));
    h.frame();
    let before = child_ids(&h);
    assert_eq!((calls.get(), before.len()), (1, 50));

    for _ in 0..5 {
        h.ui.reconcile(root, memo_view(1, &calls));
    }
    assert_eq!(calls.get(), 1, "build must not run while deps are equal");
    assert_eq!(h.ui.memo_skips(), 5);
    assert_eq!(child_ids(&h), before, "the memoized subtree is kept as is");
    assert!(text(&h).contains("odd 0"));

    h.ui.reconcile(root, memo_view(2, &calls));
    h.frame();
    assert_eq!(calls.get(), 2, "changed deps rebuild");
    assert!(text(&h).contains("even 49"));
    assert!(!text(&h).contains("odd 0"));
}

#[test]
fn theme_change_invalidates_memo() {
    let mut h = Harness::<()>::new(400.0, 2000.0);
    let root = h.ui.root();
    let calls = Rc::new(Cell::new(0));
    h.ui.reconcile(root, memo_view(1, &calls));
    h.ui.set_theme(Theme::dark().with_text_scale(1.5));
    h.ui.reconcile(root, memo_view(1, &calls));
    assert_eq!(calls.get(), 2, "leaves capture the theme, so a theme change must rebuild");
}

#[test]
fn skipped_memo_keeps_widget_state_and_rekey_rebuilds() {
    let mut h = Harness::<()>::new(400.0, 200.0);
    let root = h.ui.root();
    let input = |deps: u8| -> Vec<View<()>> {
        vec![View::memo("form", Style::column(), deps, || {
            vec![View::leaf("name", (), |ui, p| TextInput::add(ui, p, "", 200.0, Callback::new(|_| ())))]
        })]
    };
    h.ui.reconcile(root, input(0));
    h.frame();
    let form = h.ui.tree.children(root)[0];
    let field = h.ui.tree.children(form)[0];
    h.click(field);
    h.type_text("draft");
    h.frame();
    assert!(text(&h).contains("draft"));

    h.ui.reconcile(root, input(0));
    h.frame();
    assert!(text(&h).contains("draft"), "a skipped memo keeps the typed text");

    // A plain container under the same key replaces the memo bookkeeping: the next memo builds again.
    h.ui.reconcile(root, vec![View::container("form", Style::column(), vec![])]);
    let calls = Rc::new(Cell::new(0));
    let c = calls.clone();
    h.ui.reconcile(
        root,
        vec![View::memo("form", Style::column(), 0u8, move || {
            c.set(c.get() + 1);
            vec![]
        })],
    );
    assert_eq!(calls.get(), 1);
}
