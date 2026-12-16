// Copyright (c) Vitaly Golik (mjojo)

//! Headless verification of the `0.3.8` `TextDiff` / `DiffView`: minimal edit scripts and hunks,
//! intra-line change ranges, folding and expanding unchanged runs, change navigation, state
//! diffs via `Debug`, virtualization of huge inputs and the bounded fallback.

use hey_core::Point;
use hey_layout::Style;
use hey_test::Harness;
use hey_widgets::{DiffMode, DiffOp, DiffView, TextDiff, View};

type H = Harness<()>;

fn numbered(n: usize) -> String {
    (1..=n).map(|i| format!("line {i}\n")).collect()
}

#[test]
fn minimal_script_and_unified_hunks() {
    let old = "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\n";
    let new = "a\nb\nC\nd\ne\nf\ng\nh\ni\nj\nk\n";
    let d = TextDiff::new(old, new);
    assert_eq!((d.added(), d.removed()), (2, 1));
    assert_eq!(d.unified(2), "@@ -1,5 +1,5 @@\n a\n b\n-c\n+C\n d\n e\n@@ -9,2 +9,3 @@\n i\n j\n+k\n");
    // Close changes merge into one hunk.
    assert_eq!(d.hunks(4).len(), 1);
    // Every line of both sides appears exactly once, in order.
    let olds: Vec<usize> = d.lines.iter().filter_map(|l| l.old_no).collect();
    let news: Vec<usize> = d.lines.iter().filter_map(|l| l.new_no).collect();
    assert_eq!(olds, (1..=10).collect::<Vec<_>>());
    assert_eq!(news, (1..=11).collect::<Vec<_>>());
    assert!(TextDiff::new(old, old).is_identical());
    assert_eq!(TextDiff::new("", "x\n").unified(3), "@@ -0,0 +1,1 @@\n+x\n");
}

#[test]
fn myers_finds_the_shortest_script() {
    // The classic example: ABCABBA -> CBABAC has edit distance 5.
    let a: String = "ABCABBA".chars().map(|c| format!("{c}\n")).collect();
    let b: String = "CBABAC".chars().map(|c| format!("{c}\n")).collect();
    let d = TextDiff::new(&a, &b);
    assert_eq!(d.added() + d.removed(), 5);
    let equal: String = d.lines.iter().filter(|l| l.op == DiffOp::Equal).map(|l| l.text.as_str()).collect();
    assert_eq!(equal.len(), 4, "LCS of length 4: {equal}");
}

#[test]
fn paired_lines_mark_the_changed_span() {
    let d = TextDiff::new("let speed = 10; // fast\n", "let speed = 25; // fast\n");
    let del = d.lines.iter().find(|l| l.op == DiffOp::Delete).unwrap();
    let ins = d.lines.iter().find(|l| l.op == DiffOp::Insert).unwrap();
    assert_eq!(&del.text[del.emph.unwrap().0..del.emph.unwrap().1], "10");
    assert_eq!(&ins.text[ins.emph.unwrap().0..ins.emph.unwrap().1], "25");
    // Unicode stays on char boundaries.
    let d = TextDiff::new("привет мир\n", "привет миры\n");
    let ins = d.lines.iter().find(|l| l.op == DiffOp::Insert).unwrap();
    assert_eq!(&ins.text[ins.emph.unwrap().0..ins.emph.unwrap().1], "ы");
}

fn mount(h: &mut H, v: View<()>) -> hey_core::Rect {
    let root = h.ui.root();
    h.ui.reconcile(root, vec![View::container("page", Style::column(), vec![v])]);
    h.frame();
    let page = h.ui.tree.children(root)[0];
    h.ui.tree.rect(h.ui.tree.children(page)[0])
}

fn value(h: &H) -> String {
    h.ui.a11y_tree().nodes.iter().find(|n| n.a11y.label == "Diff").and_then(|n| n.a11y.value.clone()).unwrap()
}

fn edited() -> (String, String) {
    let old = numbered(200);
    let new = old.replace("line 20\n", "line twenty\n").replace("line 150\n", "").replace("line 199\n", "line 199\nextra\n");
    (old, new)
}

#[test]
fn unchanged_runs_fold_and_expand() {
    let (old, new) = edited();
    let mut h = H::new(900.0, 400.0);
    let r = mount(&mut h, DiffView::new(old.clone(), new.clone()).mode(DiffMode::Unified).height(400.0).view("diff"));
    // 3 changes; rows = folds + 3 context lines around each change + changed lines.
    let v = value(&h);
    assert!(v.starts_with("+2 -2, 3 changes"), "{v}");
    let rows: usize = v.rsplit(" of ").next().unwrap().parse().unwrap();
    assert!(rows < 40, "folded: {v}");
    // The first row is the leading fold (lines 1..=16); clicking it expands.
    h.click_at(Point::new(r.x + 100.0, r.y + 5.0));
    let rows2: usize = value(&h).rsplit(" of ").next().unwrap().parse().unwrap();
    assert_eq!(rows2, rows - 1 + 16);
    // `e` expands everything, `c` folds again.
    h.press("e");
    let all: usize = value(&h).rsplit(" of ").next().unwrap().parse().unwrap();
    assert_eq!(all, 202);
    h.press("c");
    let again: usize = value(&h).rsplit(" of ").next().unwrap().parse().unwrap();
    assert_eq!(again, rows);
}

#[test]
fn navigation_moves_between_changes_and_survives_rebuilds() {
    let (old, new) = edited();
    let mut h = H::new(900.0, 300.0);
    let r = mount(&mut h, DiffView::new(old.clone(), new.clone()).height(300.0).view("diff"));
    h.click_at(Point::new(r.x + 100.0, r.y + r.h - 5.0)); // focus
    h.press("n");
    assert!(value(&h).contains("at change 1 of 3"), "{}", value(&h));
    h.press("n");
    h.press("n");
    h.press("n");
    assert!(value(&h).contains("at change 3 of 3"));
    h.press("p");
    assert!(value(&h).contains("at change 2 of 3"));
    let before = value(&h);
    // Switching mode rebuilds the leaf; folds and the current change survive.
    mount(&mut h, DiffView::new(old, new).mode(DiffMode::SideBySide).height(300.0).view("diff"));
    assert!(value(&h).contains("at change 2 of 3"), "{before} -> {}", value(&h));
}

#[derive(Debug)]
#[allow(dead_code)]
struct Model {
    name: &'static str,
    count: u32,
    tags: Vec<&'static str>,
}

#[test]
fn debug_diffs_structured_state() {
    let a = Model { name: "demo", count: 1, tags: vec!["x"] };
    let b = Model { name: "demo", count: 2, tags: vec!["x", "y"] };
    let mut h = H::new(900.0, 300.0);
    mount(&mut h, DiffView::debug(&a, &b).view("diff"));
    let v = value(&h);
    assert!(v.starts_with("+2 -1, 2 changes"), "{v}");
}

#[test]
fn huge_inputs_paint_only_visible_rows() {
    let old = numbered(100_000);
    let new = old.replace("line 50000\n", "line fifty thousand\n");
    let mut h = H::new(900.0, 600.0);
    mount(&mut h, DiffView::new(old, new).context(100_000).height(600.0).view("diff"));
    let v = value(&h);
    assert!(v.ends_with("of 100000"), "nothing folds with a huge context (replaced pair = one row): {v}");
    let cmds = h.ui.paint(h.viewport).len();
    assert!(cmds < 1500, "{cmds} draw commands");
}

#[test]
fn unrelated_inputs_fall_back_to_one_block() {
    let old: String = (0..3000).map(|i| format!("a{i}\n")).collect();
    let new: String = (0..3000).map(|i| format!("b{i}\n")).collect();
    let t = std::time::Instant::now();
    let d = TextDiff::new(&old, &new);
    assert_eq!((d.removed(), d.added()), (3000, 3000));
    assert!(t.elapsed().as_secs_f32() < 5.0, "bounded: {:?}", t.elapsed());
}
