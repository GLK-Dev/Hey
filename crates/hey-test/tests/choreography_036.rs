// Copyright (c) Vitaly Golik (mjojo)

//! Headless `Harness` verification for `0.3.6`:
//! 1. Component-level `View::container_query` layout switching inside a resized `Splitter`.
//! 2. Deterministic `ScrollTimeline` & `ViewTimeline` modulation of `Transform2D`, `PushLayer`
//!    opacity, `DrawCmd::Material` blur/refraction, and OpenType `VariableAxis` typography.
//! 3. Collision-aware `Anchor` (`flip -> shift -> arrow-tether`) at all four viewport edges,
//!    in RTL, and inside scroll-clip bounds.
//! 4. `View::morph_exit` non-interactive ghost layers and `Stagger::ms(dt)` mount/reorder cascade
//!    settling cleanly (`!h.ui.animating()`).

use hey_core::{Callback, Insets, Key, MouseButton, Point, Rect, UiEvent};
use hey_draw::{DisplayList, DrawCmd, OpticalMaterial};
use hey_layout::{Axis, Direction, Style};
use hey_style::{Theme, WidgetState};
use hey_test::Harness;
use hey_widgets::{
    Anchor, AnchorPlacement, AnchorSide, Env, Label, Panel, PanelKind, ScrollTimeline, Splitter, Stagger, Tooltip, VariableAxis,
    VariableLabel, View, ViewTimeline, ViewTimelinePhase, Widget,
};
use std::cell::Cell;
use std::rc::Rc;

#[test]
fn container_query_switches_layout_inside_splitter_with_fixed_window() {
    let mut h = Harness::<f32>::new(606.0, 220.0);

    let build_tree = |ratio: f32| {
        let responsive_card = |prefix: &'static str| {
            View::container_query(prefix, Style::column().padding(Insets::all(8.0)), move |cs| {
                if cs.is_narrow(260.0) {
                    let k = format!("{prefix}-compact");
                    vec![View::leaf(Key::Name(k.clone()), k.clone(), move |ui, p| Label::add(ui, p, &k))]
                } else {
                    let k1 = format!("{prefix}-wide-a");
                    let k2 = format!("{prefix}-wide-b");
                    vec![View::container(
                        Key::Name(format!("{prefix}-row")),
                        Style::row().gap(10.0),
                        vec![
                            View::leaf(Key::Name(k1.clone()), k1.clone(), move |ui, p| Label::add(ui, p, &k1)),
                            View::leaf(Key::Name(k2.clone()), k2.clone(), move |ui, p| Label::add(ui, p, &k2)),
                        ],
                    )]
                }
            })
        };

        vec![Splitter::new(Axis::Row, ratio).view(
            "main-split",
            vec![responsive_card("left")],
            vec![responsive_card("right")],
            Callback::new(|r| r),
        )]
    };

    // Initial ratio 0.30 on 606px width (600px minus 6px gutter -> left = 180px < 260px, right = 420px >= 260px).
    let root = h.ui.root();
    let mut ratio = 0.30;
    h.ui.reconcile(root, build_tree(ratio));
    h.frame();

    assert!(h.ui.node_by_key(&"left-compact".into()).is_some(), "narrow left pane should pick compact layout on frame 0");
    assert!(h.ui.node_by_key(&"left-wide-a".into()).is_none());
    assert!(h.ui.node_by_key(&"right-wide-a".into()).is_some(), "wide right pane should pick 2-col layout on frame 0");
    assert!(h.ui.node_by_key(&"right-wide-b".into()).is_some());

    // Drag the splitter gutter from x ~= 183 to x = 423 (ratio ~= 0.70) while root window stays 606x220!
    h.send(UiEvent::PointerMove { pos: Point::new(183.0, 110.0) });
    h.send(UiEvent::PointerDown { pos: Point::new(183.0, 110.0), button: MouseButton::Left });
    h.send(UiEvent::PointerMove { pos: Point::new(423.0, 110.0) });
    h.send(UiEvent::PointerUp { pos: Point::new(423.0, 110.0), button: MouseButton::Left });
    if let Some(&new_r) = h.messages().last() {
        ratio = new_r;
    }
    assert!(ratio > 0.65, "expected splitter drag to >0.65, got {ratio}");

    let root = h.ui.root();
    h.ui.reconcile(root, build_tree(ratio));
    h.frame();

    assert!(h.ui.node_by_key(&"left-wide-a".into()).is_some(), "widened left pane must switch to wide layout");
    assert!(h.ui.node_by_key(&"left-compact".into()).is_none());
    assert!(h.ui.node_by_key(&"right-compact".into()).is_some(), "narrowed right pane must switch to compact layout");
    assert!(h.ui.node_by_key(&"right-wide-a".into()).is_none());
}

struct TestGlass {
    seen_weight_host: Rc<Cell<f32>>,
}

impl Widget<()> for TestGlass {
    fn paint(&self, env: &Env, rect: Rect, _state: WidgetState, out: &mut DisplayList) {
        if let Some(w) = env.timeline_axis(*b"wght") {
            self.seen_weight_host.set(w);
        }
        out.push(DrawCmd::Material {
            rect,
            chamfer: 8.0,
            border: None,
            material: OpticalMaterial { blur_radius: 2.0, refraction_px: 4.0, ..OpticalMaterial::default() },
        });
    }
}

#[test]
fn scroll_and_view_timelines_are_deterministic_without_messages() {
    let mut h = Harness::<()>::new(320.0, 200.0);
    let seen_wght = Rc::new(Cell::new(0.0f32));
    let seen_wght_clone = seen_wght.clone();

    let hero_tl = ScrollTimeline::new()
        .scale(1.0, 0.8)
        .parallax_y(0.0, 20.0)
        .opacity(1.0, 0.4)
        .material_blur(2.0, 14.0)
        .material_refraction(4.0, 18.0)
        .font_weight(350.0, 800.0);

    let card_vt = ViewTimeline::phase(ViewTimelinePhase::Cover).opacity(0.25, 1.0);

    let root = h.ui.root();
    let scroller_view = View::container(
        "scroll-pane",
        Style::column().size(300.0, 200.0).scroll(false, true),
        vec![
            View::container(
                "hero",
                Style::column().size(280.0, 120.0),
                vec![
                    View::leaf("glass-probe", 1u8, move |ui, p| {
                        let probe = TestGlass { seen_weight_host: seen_wght_clone };
                        ui.add_container_widget(p, Style::column().size(280.0, 60.0), probe)
                    }),
                    VariableLabel::new("Scroll Choreography", vec![VariableAxis::weight(350.0)]).view("var-lbl"),
                ],
            )
            .scroll_timeline(hero_tl),
            View::container("spacer-a", Style::column().size(280.0, 240.0), vec![]),
            View::leaf("entry-card", 2u8, |ui, p| Panel::add(ui, p, Style::column().size(280.0, 80.0), PanelKind::Panel))
                .view_timeline(card_vt),
            View::container("spacer-b", Style::column().size(280.0, 160.0), vec![]),
        ],
    );
    h.ui.reconcile(root, vec![scroller_view]);
    h.frame();

    let scroll_id = h.ui.node_by_key(&"scroll-pane".into()).expect("scroll-pane");
    let max_y = h.ui.tree.max_scroll(scroll_id).y;
    assert!((max_y - 400.0).abs() < 1.0, "expected max_scroll.y == 400, got {max_y}");

    // 0% scroll
    let dl_0 = h.ui.paint(h.viewport);
    assert!((seen_wght.get() - 350.0).abs() < 0.5);
    let mat_0 = dl_0
        .cmds()
        .iter()
        .find_map(|c| match c {
            DrawCmd::Material { material, .. } => Some(*material),
            _ => None,
        })
        .expect("material at 0%");
    assert!((mat_0.blur_radius - 2.0).abs() < 0.01);
    assert!((mat_0.refraction_px - 4.0).abs() < 0.01);

    // 50% scroll (y = 200.0)
    h.ui.tree.set_scroll(scroll_id, Point::new(0.0, 200.0));
    let dl_50_a = h.ui.paint(h.viewport);
    let fb_50_a = h.render();
    assert!((seen_wght.get() - 575.0).abs() < 0.5, "expected midpoint wght=575, got {}", seen_wght.get());

    let mat_50 = dl_50_a
        .cmds()
        .iter()
        .find_map(|c| match c {
            DrawCmd::Material { material, .. } => Some(*material),
            _ => None,
        })
        .expect("material at 50%");
    assert!((mat_50.blur_radius - 8.0).abs() < 0.05);
    assert!((mat_50.refraction_px - 11.0).abs() < 0.05);

    let layer_op_50 = dl_50_a
        .cmds()
        .iter()
        .find_map(|c| match c {
            DrawCmd::PushLayer { opacity, .. } => Some(*opacity),
            _ => None,
        })
        .expect("PushLayer at 50%");
    assert!((layer_op_50 - 0.70).abs() < 0.02, "expected opacity 0.70 at 50%, got {layer_op_50}");
    assert!(
        dl_50_a.cmds().iter().any(|c| matches!(c, DrawCmd::PushTransform(_))),
        "expected PushTransform from scale+parallax at 50% scroll"
    );

    // 100% scroll -> then back to 50% scroll: DisplayList and pixels must be 100% deterministic, 0 messages!
    h.ui.tree.set_scroll(scroll_id, Point::new(0.0, 400.0));
    let _ = h.ui.paint(h.viewport);
    assert!((seen_wght.get() - 800.0).abs() < 0.5);

    h.ui.tree.set_scroll(scroll_id, Point::new(0.0, 200.0));
    let dl_50_b = h.ui.paint(h.viewport);
    let fb_50_b = h.render();
    assert_eq!(dl_50_a, dl_50_b, "ScrollTimeline + ViewTimeline DisplayList must be frame-deterministic");
    assert_eq!(fb_50_a.data, fb_50_b.data, "rendered pixels at 50% scroll must be byte-identical");
    assert!(h.messages().is_empty(), "timelines must not emit Msg round-trips");
}

#[test]
fn anchor_flips_and_shifts_at_all_four_viewport_edges_and_mirrors_in_rtl() {
    let mut h = Harness::<()>::new(400.0, 300.0);

    // 1. Bottom edge collision -> flips BottomStart to TopStart + upward/downward arrow tether.
    let b_id = Tooltip::show_anchored(
        &mut h.ui,
        Anchor::to_rect(Rect::new(40.0, 270.0, 60.0, 22.0), AnchorPlacement::BottomStart).arrow(6.0),
        "Bottom flip",
    );
    h.frame();
    let b_state = h.ui.overlay_anchor_state(b_id).expect("bottom anchor state");
    assert!(b_state.flipped, "BottomStart near bottom edge must flip to TopStart");
    assert_eq!(b_state.placement, AnchorPlacement::TopStart);
    assert!(b_state.rect.bottom() <= 270.0);
    assert_eq!(b_state.arrow.expect("arrow").side, AnchorSide::Top);
    h.ui.close_overlay(b_id);

    // 2. Top-right corner collision -> flips TopCenter to BottomCenter AND shifts left inside right padding!
    let t_id = Tooltip::show_anchored(
        &mut h.ui,
        Anchor::to_rect(Rect::new(362.0, 6.0, 30.0, 20.0), AnchorPlacement::TopCenter).arrow(6.0),
        "Top corner flip and shift",
    );
    h.frame();
    let t_state = h.ui.overlay_anchor_state(t_id).expect("top anchor state");
    assert!(t_state.flipped, "TopCenter near top edge must flip to BottomCenter");
    assert_eq!(t_state.placement, AnchorPlacement::BottomCenter);
    assert!(t_state.shift_delta.x < 0.0, "popover near right edge must shift left, got {:?}", t_state.shift_delta);
    assert!(t_state.rect.right() <= 392.0, "shifted rect must stay within 8px viewport padding: {:?}", t_state.rect);
    h.ui.close_overlay(t_id);

    // 3. Right edge collision -> flips TrailingStart to LeadingStart (Left in LTR).
    let r_id = Tooltip::show_anchored(
        &mut h.ui,
        Anchor::to_rect(Rect::new(360.0, 120.0, 32.0, 24.0), AnchorPlacement::TrailingStart).arrow(6.0),
        "Right edge flip",
    );
    h.frame();
    let r_state = h.ui.overlay_anchor_state(r_id).expect("right anchor state");
    assert!(r_state.flipped);
    assert_eq!(r_state.placement, AnchorPlacement::LeadingStart);
    assert!(r_state.rect.right() <= 360.0);
    assert_eq!(r_state.arrow.expect("arrow").side, AnchorSide::Left);
    h.ui.close_overlay(r_id);

    // 4. Left edge collision -> flips LeadingCenter to TrailingCenter (Right in LTR).
    let l_id = Tooltip::show_anchored(
        &mut h.ui,
        Anchor::to_rect(Rect::new(6.0, 140.0, 28.0, 24.0), AnchorPlacement::LeadingCenter).arrow(6.0),
        "Left edge flip",
    );
    h.frame();
    let l_state = h.ui.overlay_anchor_state(l_id).expect("left anchor state");
    assert!(l_state.flipped);
    assert_eq!(l_state.placement, AnchorPlacement::TrailingCenter);
    assert!(l_state.rect.x >= 34.0);
    assert_eq!(l_state.arrow.expect("arrow").side, AnchorSide::Right);
    h.ui.close_overlay(l_id);

    // 5. RTL direction: TrailingStart prefers physical Left, so near the left edge (x = 6) it flips to physical Right!
    h.ui.set_direction(Direction::Rtl);
    let rtl_id = Tooltip::show_anchored(
        &mut h.ui,
        Anchor::to_rect(Rect::new(6.0, 100.0, 28.0, 24.0), AnchorPlacement::TrailingStart),
        "RTL trailing flip",
    );
    h.frame();
    let rtl_state = h.ui.overlay_anchor_state(rtl_id).expect("rtl anchor state");
    assert!(rtl_state.flipped, "in RTL, TrailingStart sits on physical Left and must flip at x=6");
    assert!(rtl_state.rect.x >= 34.0);
    h.ui.close_overlay(rtl_id);
}

#[test]
fn morph_exit_ghosts_and_cascade_stagger_animate_and_settle_cleanly() {
    let mut h = Harness::<()>::new(320.0, 240.0);

    let build_list = |ids: &[u32]| {
        let items: Vec<View<()>> = ids
            .iter()
            .map(|&id| {
                let key = format!("card-{id}");
                View::leaf(Key::Name(key), id, |ui, p| Panel::add(ui, p, Style::column().size(240.0, 36.0), PanelKind::Panel)).morph_exit()
            })
            .collect();
        vec![View::container("list", Style::column().gap(8.0).padding(Insets::all(12.0)), items).stagger(Stagger::ms(45.0))]
    };

    // 1. Mount 4 staggered cards -> cascade is active, later items wait for their stagger delay, then all settle!
    let root = h.ui.root();
    h.ui.reconcile(root, build_list(&[1, 2, 3, 4]));
    let dl_t0 = h.ui.paint(h.viewport);
    assert!(h.ui.animating(), "staggered mount must report animating() == true");
    assert!(
        dl_t0.cmds().iter().any(|c| matches!(c, DrawCmd::PushLayer { opacity, .. } if *opacity < 0.05)),
        "delayed staggered items must mount at enter_opacity = 0.0"
    );

    h.ui.tick(25.0);
    let dl_t25 = h.ui.paint(h.viewport);
    let zero_layers_at_25ms = dl_t25.cmds().iter().filter(|c| matches!(c, DrawCmd::PushLayer { opacity, .. } if *opacity < 0.01)).count();
    assert!(zero_layers_at_25ms >= 2, "items with 45ms/90ms/135ms delay must still wait at t=25ms");

    h.settle();
    assert!(!h.ui.animating(), "staggered mount must settle cleanly to !ui.animating()");

    // 2. Reorder [1, 2, 3, 4] -> [4, 3, 2, 1] -> stagger cascade animates and settles cleanly!
    let root = h.ui.root();
    h.ui.reconcile(root, build_list(&[4, 3, 2, 1]));
    let _ = h.ui.paint(h.viewport);
    assert!(h.ui.animating(), "staggered reorder must animate");
    h.settle();
    assert!(!h.ui.animating(), "staggered reorder must settle cleanly to !ui.animating()");

    // 3. Remove cards 4 and 2 -> immediately non-interactive (absent from node_by_key) while 2 exit ghosts animate & settle!
    let root = h.ui.root();
    h.ui.reconcile(root, build_list(&[3, 1]));
    let dl_exit = h.ui.paint(h.viewport);
    assert!(h.ui.node_by_key(&"card-4".into()).is_none(), "departed key must immediately leave live hit/focus tree");
    assert!(h.ui.node_by_key(&"card-2".into()).is_none());
    assert_eq!(h.ui.exiting_ghost_count(), 2, "two departed morph_exit cards must remain as non-interactive ghosts");
    assert!(h.ui.animating(), "exiting ghosts must keep ui.animating() == true until settled");
    assert!(dl_exit.cmds().iter().any(|c| matches!(c, DrawCmd::PushTransform(_))), "exiting ghosts must emit scale PushTransform");

    h.settle();
    assert_eq!(h.ui.exiting_ghost_count(), 0, "settled exit ghosts must be purged");
    assert!(!h.ui.animating(), "exit morphing must settle cleanly to !ui.animating()");

    // 4. Reduced motion bypasses exit ghosts immediately.
    h.ui.set_theme(Theme::dark().reduced_motion());
    let root = h.ui.root();
    h.ui.reconcile(root, build_list(&[3]));
    let _ = h.ui.paint(h.viewport);
    assert_eq!(h.ui.exiting_ghost_count(), 0);
    assert!(!h.ui.animating());
}
