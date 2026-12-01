// Copyright (c) Vitaly Golik (mjojo)

//! Right-to-left layout: the main axis of rows starts at the right edge, start padding and margins
//! become right insets, cross-axis `Start` means right in columns, and `Style::direction` overrides the
//! tree direction for a subtree.

use hey_core::{Insets, Rect, Size};
use hey_layout::{Align, Direction, LayoutTree, Style};

fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x, y, w, h)
}

#[test]
fn rtl_row_starts_at_the_right_edge() {
    let mut t = LayoutTree::new(Style::row().gap(10.0));
    let a = t.add(t.root(), Style::leaf().size(40.0, 20.0)).unwrap();
    let b = t.add(t.root(), Style::leaf().size(60.0, 20.0)).unwrap();
    t.set_direction(Direction::Rtl);
    t.compute(Size::new(300.0, 100.0));
    assert_eq!(t.rect(a), r(260.0, 0.0, 40.0, 20.0));
    assert_eq!(t.rect(b), r(190.0, 0.0, 60.0, 20.0));
}

#[test]
fn start_padding_and_margin_become_right_insets() {
    let pad = Insets { left: 12.0, top: 4.0, right: 0.0, bottom: 0.0 };
    let mut t = LayoutTree::new(Style::row().padding(pad));
    let m = Insets { left: 5.0, top: 0.0, right: 0.0, bottom: 0.0 };
    let a = t.add(t.root(), Style::leaf().size(30.0, 10.0).margin(m)).unwrap();
    t.compute(Size::new(200.0, 50.0));
    assert_eq!(t.rect(a), r(17.0, 4.0, 30.0, 10.0));
    t.set_direction(Direction::Rtl);
    t.compute(Size::new(200.0, 50.0));
    assert_eq!(t.rect(a), r(153.0, 4.0, 30.0, 10.0));
}

#[test]
fn column_cross_start_is_the_right_side() {
    let mut t = LayoutTree::new(Style::column().align_items(Align::Start));
    let a = t.add(t.root(), Style::leaf().size(50.0, 20.0)).unwrap();
    let b = t.add(t.root(), Style::leaf().size(80.0, 20.0).align_self(Align::End)).unwrap();
    t.set_direction(Direction::Rtl);
    t.compute(Size::new(200.0, 100.0));
    assert_eq!(t.rect(a), r(150.0, 0.0, 50.0, 20.0));
    assert_eq!(t.rect(b), r(0.0, 20.0, 80.0, 20.0));
}

#[test]
fn ltr_subtree_inside_an_rtl_tree() {
    let mut t = LayoutTree::new(Style::row());
    let first = t.add(t.root(), Style::leaf().size(40.0, 20.0)).unwrap();
    let ltr = t.add(t.root(), Style::row().size(100.0, 20.0).direction(Direction::Ltr)).unwrap();
    let x = t.add(ltr, Style::leaf().size(30.0, 20.0)).unwrap();
    let y = t.add(ltr, Style::leaf().size(30.0, 20.0)).unwrap();
    t.set_direction(Direction::Rtl);
    t.compute(Size::new(300.0, 50.0));
    // The subtree box itself is placed by its RTL parent ...
    assert_eq!(t.rect(first), r(260.0, 0.0, 40.0, 20.0));
    assert_eq!(t.rect(ltr), r(160.0, 0.0, 100.0, 20.0));
    // ... while its children run left to right inside it.
    assert_eq!(t.rect(x), r(160.0, 0.0, 30.0, 20.0));
    assert_eq!(t.rect(y), r(190.0, 0.0, 30.0, 20.0));
    assert_eq!(t.direction_of(x), Direction::Ltr);
    assert_eq!(t.direction_of(first), Direction::Rtl);
}

#[test]
fn rtl_subtree_inside_an_ltr_tree() {
    let mut t = LayoutTree::new(Style::column());
    let bar = t.add(t.root(), Style::row().height(20.0).direction(Direction::Rtl)).unwrap();
    let a = t.add(bar, Style::leaf().size(30.0, 20.0)).unwrap();
    let below = t.add(t.root(), Style::leaf().size(30.0, 20.0)).unwrap();
    t.compute(Size::new(120.0, 100.0));
    assert_eq!(t.rect(a), r(90.0, 0.0, 30.0, 20.0));
    assert_eq!(t.rect(below), r(0.0, 20.0, 30.0, 20.0));
    assert_eq!(t.direction(), Direction::Ltr);
    assert_eq!(t.direction_of(a), Direction::Rtl);
}

#[test]
fn switching_back_to_ltr_restores_the_layout() {
    let mut t = LayoutTree::new(Style::row().padding(Insets::symmetric(8.0, 4.0)).gap(6.0));
    let ids: Vec<_> = (0..3).map(|i| t.add(t.root(), Style::leaf().size(20.0 + i as f32 * 7.0, 15.0)).unwrap()).collect();
    t.compute(Size::new(250.0, 60.0));
    let before: Vec<_> = ids.iter().map(|&i| t.rect(i)).collect();
    t.set_direction(Direction::Rtl);
    t.compute(Size::new(250.0, 60.0));
    for (i, b) in ids.iter().zip(&before) {
        let m = t.rect(*i);
        assert_eq!((m.x + m.w, m.y, m.w, m.h), (250.0 - b.x, b.y, b.w, b.h), "mirror of {b:?}");
    }
    t.set_direction(Direction::Ltr);
    t.compute(Size::new(250.0, 60.0));
    let after: Vec<_> = ids.iter().map(|&i| t.rect(i)).collect();
    assert_eq!(before, after);
}
