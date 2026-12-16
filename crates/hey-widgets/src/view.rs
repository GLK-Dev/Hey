// Copyright (c) Vitaly Golik (mjojo)

//! Declarative tree description and reconciliation (`reconcile`) with the live `Ui` by `Key`.

use crate::magnetic::MagneticReticle;
use crate::timeline::{ScrollTimeline, TimelineBinding, ViewTimeline};
use crate::ui::{BuildQuery, ContainerQueryEntry, MorphSpec, Ui, Widget};
use hey_core::{Key, NodeId};
use hey_layout::{ContainerSize, Style};
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

type Build<Msg> = Box<dyn FnOnce(&mut Ui<Msg>, NodeId) -> NodeId>;
type BuildWidget<Msg> = Box<dyn FnOnce(&mut Ui<Msg>) -> Box<dyn Widget<Msg>>>;
type BuildMemo<Msg> = Box<dyn FnOnce() -> Vec<View<Msg>>>;

enum Kind<Msg> {
    Leaf { hash: u64, build: Build<Msg> },
    Container { style: Style, children: Vec<View<Msg>> },
    ContainerQuery { style: Style, build: BuildQuery<Msg> },
    Widget { style: Style, hash: u64, build: BuildWidget<Msg>, children: Vec<View<Msg>> },
    Memo { style: Style, deps: u64, build: BuildMemo<Msg> },
}

/// Index-based spring stagger specification (`Stagger::ms(dt)`) for mounting or reordering
/// keyed children inside lists and grids.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stagger {
    /// Delay increment per child index in milliseconds (`index * step_ms`).
    pub step_ms: f32,
    /// Upper bound on total cascade delay in milliseconds (`400.0` by default).
    pub max_delay_ms: f32,
}

impl Stagger {
    /// Creates a cascade stagger stepping by `dt_ms` milliseconds per item (`0, dt_ms, 2*dt_ms, ...`),
    /// capped at `400.0` ms by default.
    pub const fn ms(dt_ms: f32) -> Self {
        Self { step_ms: if dt_ms > 0.0 { dt_ms } else { 0.0 }, max_delay_ms: 400.0 }
    }

    /// Sets the maximum cascade delay cap in milliseconds (`400.0` by default).
    pub const fn max_delay(mut self, max_ms: f32) -> Self {
        self.max_delay_ms = if max_ms >= 0.0 { max_ms } else { 0.0 };
        self
    }

    /// Computes the delay in milliseconds for item `index`.
    pub fn delay_for(self, index: usize) -> f32 {
        if !self.step_ms.is_finite() || self.step_ms <= 0.0 {
            0.0
        } else {
            (index as f32 * self.step_ms).min(self.max_delay_ms.max(0.0))
        }
    }

    /// Applies index-based stagger delays directly to a vector of keyed [`View`]s.
    pub fn apply<Msg: 'static>(self, views: Vec<View<Msg>>) -> Vec<View<Msg>> {
        views.into_iter().enumerate().map(|(i, v)| v.morph_delay_ms(self.delay_for(i))).collect()
    }
}

/// Description of a single node: key + either a widget (recreated when the props hash changes),
/// a container with children, or a responsive [`View::container_query`].
pub struct View<Msg> {
    key: Key,
    kind: Kind<Msg>,
    morph: Option<MorphSpec>,
    stagger: Option<Stagger>,
    timeline: Option<TimelineBinding>,
    magnet: Option<MagneticReticle>,
}

/// Container marker in `Ui::keys` (a leaf hash is always odd, a widget container's is even and not 0).
const CONTAINER: u64 = 0;

fn is_widget_container(h: u64) -> bool {
    h != CONTAINER && h & 1 == 0
}

impl<Msg: 'static> View<Msg> {
    /// Leaf: `props` is everything the look/behavior depends on (text, value…);
    /// `build` creates the widget in the given parent and returns its `NodeId`.
    pub fn leaf(key: impl Into<Key>, props: impl Hash, build: impl FnOnce(&mut Ui<Msg>, NodeId) -> NodeId + 'static) -> Self {
        let mut h = DefaultHasher::new();
        props.hash(&mut h);
        View {
            key: key.into(),
            kind: Kind::Leaf { hash: h.finish() | 1, build: Box::new(build) },
            morph: None,
            stagger: None,
            timeline: None,
            magnet: None,
        }
    }

    /// Layout container with `style` around `children`.
    pub fn container(key: impl Into<Key>, style: Style, children: Vec<View<Msg>>) -> Self {
        View { key: key.into(), kind: Kind::Container { style, children }, morph: None, stagger: None, timeline: None, magnet: None }
    }

    /// Component-level responsive container query: builds its child [`View`]s from the measured
    /// logical [`ContainerSize`] (`width`, `height`) of its enclosing parent pane (such as a
    /// resized [`crate::Splitter`] or [`crate::Dock`] panel) rather than the root window size,
    /// resolving in the same layout pass without a 1-frame lag.
    pub fn container_query(key: impl Into<Key>, style: Style, build: impl Fn(ContainerSize) -> Vec<View<Msg>> + 'static) -> Self {
        View {
            key: key.into(),
            kind: Kind::ContainerQuery { style, build: Rc::new(build) },
            morph: None,
            stagger: None,
            timeline: None,
            magnet: None,
        }
    }

    /// Container that also has a widget of its own, such as a splitter that drags the gap between
    /// its panes or a region with a context menu. Like a leaf, the widget is built again (with its
    /// [`Widget::save_state`] carried over) only when `props` change; like a container, the
    /// children are always kept and reconciled, so they never lose their state.
    pub fn widget<W: Widget<Msg> + 'static>(
        key: impl Into<Key>,
        style: Style,
        props: impl Hash,
        build: impl FnOnce(&mut Ui<Msg>) -> W + 'static,
        children: Vec<View<Msg>>,
    ) -> Self {
        let mut h = DefaultHasher::new();
        props.hash(&mut h);
        let build: BuildWidget<Msg> = Box::new(move |ui| Box::new(build(ui)));
        View {
            key: key.into(),
            kind: Kind::Widget { style, hash: h.finish(), build, children },
            morph: None,
            stagger: None,
            timeline: None,
            magnet: None,
        }
    }

    /// Memoized layout container with `style`: `build` runs (and its child [`View`]s are allocated
    /// and reconciled) only when the hash of `deps` differs from the one the live node was built
    /// with, or when the theme changed. Otherwise the whole subtree is kept as is, with its state,
    /// in O(1). `deps` must cover everything `build` reads; callbacks are fine to capture.
    ///
    /// ```ignore
    /// View::memo("sidebar", Style::column(), (&m.files, m.selected), move || sidebar(files, selected))
    /// ```
    pub fn memo(key: impl Into<Key>, style: Style, deps: impl Hash, build: impl FnOnce() -> Vec<View<Msg>> + 'static) -> Self {
        let mut h = DefaultHasher::new();
        deps.hash(&mut h);
        View {
            key: key.into(),
            kind: Kind::Memo { style, deps: h.finish(), build: Box::new(build) },
            morph: None,
            stagger: None,
            timeline: None,
            magnet: None,
        }
    }

    /// Smoothly morphs this node (and its subtree) across layout and visual changes using damped
    /// springs: position, size, primary surface chamfer, primary surface colour (interpolated in
    /// perceptual `Oklab`), and group opacity (`PushLayer` isolation without internal alpha bleeding).
    ///
    /// Drive it with [`Ui::tick`] while [`Ui::animating`]. Hit-testing uses the new layout geometry
    /// immediately; keys must be unique across the tree; reduced motion (`Theme::fast_ms <= 0`)
    /// snaps immediately.
    pub fn morph(mut self) -> Self {
        if self.morph.is_none() {
            self.morph = Some(MorphSpec::default());
        }
        self
    }

    /// Enables layout morphing and sets the target group opacity (`0.0..=1.0`) for this node's
    /// subtree, composited in an isolated offscreen layer when translucent.
    pub fn morph_opacity(mut self, opacity: f32) -> Self {
        let clamped = if opacity.is_finite() { opacity.clamp(0.0, 1.0) } else { 1.0 };
        let spec = self.morph.get_or_insert_with(MorphSpec::default);
        spec.target_opacity = clamped;
        self
    }

    /// Enables layout morphing and sets the initial mount opacity (`0.0..=1.0`) when this key first
    /// enters the tree, springing smoothly toward [`morph_opacity`](Self::morph_opacity) (`1.0` by default).
    pub fn morph_from_opacity(mut self, enter_opacity: f32) -> Self {
        let clamped = if enter_opacity.is_finite() { enter_opacity.clamp(0.0, 1.0) } else { 1.0 };
        let spec = self.morph.get_or_insert_with(MorphSpec::default);
        spec.enter_opacity = Some(clamped);
        self
    }

    /// Retains this keyed subtree in a non-interactive ghost layer when removed from the tree until
    /// its exit spring (`scale: 1.0 -> 0.88` and `opacity -> 0.0`) settles (`!ui.animating()`).
    /// Snaps out immediately under `prefers-reduced-motion`.
    pub fn morph_exit(self) -> Self {
        self.morph_exit_scale(0.88)
    }

    /// Like [`View::morph_exit`] with an explicit target `exit_scale` (clamped to `0.1..=2.0`).
    pub fn morph_exit_scale(mut self, exit_scale: f32) -> Self {
        let scale = if exit_scale.is_finite() { exit_scale.clamp(0.1, 2.0) } else { 0.88 };
        let spec = self.morph.get_or_insert_with(MorphSpec::default);
        spec.exit_scale = Some(scale);
        self
    }

    /// Enables layout morphing with a cascade start delay of `delay_ms` milliseconds on mount and
    /// layout reorder (also set automatically across children via [`View::stagger`]).
    pub fn morph_delay_ms(mut self, delay_ms: f32) -> Self {
        let d = if delay_ms.is_finite() { delay_ms.max(0.0) } else { 0.0 };
        let spec = self.morph.get_or_insert_with(MorphSpec::default);
        spec.delay_ms = spec.delay_ms.max(d);
        if d > 0.0 && spec.enter_opacity.is_none() {
            spec.enter_opacity = Some(0.0);
        }
        self
    }

    /// Applies index-based spring [`Stagger`] (`0, dt, 2*dt, ...`) to all direct children of this
    /// container on mount and reorder.
    pub fn stagger(mut self, stagger: Stagger) -> Self {
        self.stagger = Some(stagger);
        self
    }

    /// Binds this subtree's transform, opacity, optical material blur/refraction, and variable-font
    /// axes directly to a declarative [`ScrollTimeline`].
    pub fn scroll_timeline(mut self, timeline: ScrollTimeline) -> Self {
        self.timeline = Some(TimelineBinding::Scroll(timeline));
        self
    }

    /// Binds this subtree's transform, opacity, optical material blur/refraction, and variable-font
    /// axes directly to its viewport intersection [`ViewTimeline`].
    pub fn view_timeline(mut self, timeline: ViewTimeline) -> Self {
        self.timeline = Some(TimelineBinding::View(timeline));
        self
    }

    /// Opts this node into a [`MagneticReticle`]: on hover its painted subtree is pulled 2–3 px
    /// toward the pointer on a spring and wrapped in a soft aura, while layout and hit-testing stay
    /// put. Bypassed under reduced motion.
    pub fn magnetic(mut self, reticle: MagneticReticle) -> Self {
        self.magnet = Some(reticle);
        self
    }
}

impl<Msg: 'static> Ui<Msg> {
    /// Brings the children of `parent` in line with the `views` list: nodes with the same key and hash are kept
    /// (together with their state), changed ones are recreated with state carried over,
    /// extra ones are removed, order follows the list. Children without a key stay first.
    pub fn reconcile(&mut self, parent: NodeId, views: Vec<View<Msg>>) {
        let old: Vec<NodeId> = self.tree.children(parent).to_vec();
        let mut order: Vec<NodeId> = old.iter().copied().filter(|id| !self.keys.contains_key(id)).collect();
        let mut pool: HashMap<Key, NodeId> = HashMap::new();
        for id in &old {
            if let Some((k, _)) = self.keys.get(id) {
                if let Some(dup) = pool.insert(k.clone(), *id) {
                    self.remove_subtree(dup);
                }
            }
        }

        for v in views {
            let morph = v.morph;
            let stagger = v.stagger;
            let timeline = v.timeline;
            let magnet = v.magnet;
            let found = pool.remove(&v.key).map(|id| (id, self.keys[&id].1));
            let id = match v.kind {
                Kind::Leaf { hash, build } => {
                    // Leaves capture sizes and the env at build time: a size-affecting theme change must rebuild them.
                    let hash = (hash ^ (self.theme_gen << 1)) | 1;
                    match found {
                        Some((id, h)) if h == hash => id,
                        other => {
                            let (state, had_focus, had_press) = match other {
                                Some((old_id, _)) => {
                                    let st = self.nodes.get(&old_id).and_then(|n| n.widget.save_state());
                                    let f = self.focused() == Some(old_id);
                                    let p = self.is_pressed(old_id);
                                    self.remove_subtree(old_id);
                                    (st, f, p)
                                }
                                None => (None, false, false),
                            };
                            let id = build(self, parent);
                            if let (Some(st), Some(n)) = (state, self.nodes.get_mut(&id)) {
                                n.widget.load_state(st);
                            }
                            if had_focus {
                                self.focus_quiet(id);
                            }
                            if had_press {
                                self.press_quiet(id);
                            }
                            self.keys.insert(id, (v.key, hash));
                            id
                        }
                    }
                }
                Kind::Container { style, children } => {
                    let id = match found {
                        Some((id, CONTAINER)) => {
                            self.tree.set_style(id, style);
                            id
                        }
                        other => {
                            if let Some((old_id, _)) = other {
                                self.remove_subtree(old_id);
                            }
                            let id = self.add_container(parent, style);
                            self.keys.insert(id, (v.key, CONTAINER));
                            id
                        }
                    };
                    self.container_queries.remove(&id);
                    self.memos.remove(&id);
                    let children = match stagger {
                        Some(s) => s.apply(children),
                        None => children,
                    };
                    self.reconcile(id, children);
                    id
                }
                Kind::Memo { style, deps, build } => {
                    // Leaves inside capture the theme at build time, so a theme change invalidates too.
                    let deps = deps ^ self.theme_gen.rotate_left(17);
                    let (id, kept) = match found {
                        Some((id, CONTAINER)) => {
                            self.tree.set_style(id, style);
                            (id, self.memos.get(&id) == Some(&deps))
                        }
                        other => {
                            if let Some((old_id, _)) = other {
                                self.remove_subtree(old_id);
                            }
                            let id = self.add_container(parent, style);
                            self.keys.insert(id, (v.key, CONTAINER));
                            (id, false)
                        }
                    };
                    self.container_queries.remove(&id);
                    if kept {
                        self.memo_skips += 1;
                    } else {
                        let children = build();
                        let children = match stagger {
                            Some(s) => s.apply(children),
                            None => children,
                        };
                        self.reconcile(id, children);
                        self.memos.insert(id, deps);
                    }
                    id
                }
                Kind::ContainerQuery { style, build } => {
                    let id = match found {
                        Some((id, CONTAINER)) => {
                            self.tree.set_style(id, style);
                            id
                        }
                        other => {
                            if let Some((old_id, _)) = other {
                                self.remove_subtree(old_id);
                            }
                            let id = self.add_container(parent, style);
                            self.keys.insert(id, (v.key, CONTAINER));
                            id
                        }
                    };
                    self.memos.remove(&id);
                    let seed_size =
                        self.container_queries.get(&id).and_then(|e| e.last_size).unwrap_or_else(|| self.tree.enclosing_container_size(id));
                    let raw_children = build(seed_size);
                    let children = match stagger {
                        Some(s) => s.apply(raw_children),
                        None => raw_children,
                    };
                    self.container_queries.insert(id, ContainerQueryEntry { build, stagger, last_size: Some(seed_size) });
                    self.reconcile(id, children);
                    id
                }
                Kind::Widget { style, hash, build, children } => {
                    let hash = ((hash ^ (self.theme_gen << 2)) & !1) | 2;
                    let id = match found {
                        Some((id, h)) if is_widget_container(h) => {
                            self.tree.set_style(id, style);
                            if h != hash {
                                let w = build(self);
                                self.replace_boxed(id, w);
                                self.keys.insert(id, (v.key, hash));
                            }
                            id
                        }
                        other => {
                            if let Some((old_id, _)) = other {
                                self.remove_subtree(old_id);
                            }
                            let w = build(self);
                            let id = self.add_container_boxed(parent, style, w);
                            self.keys.insert(id, (v.key, hash));
                            id
                        }
                    };
                    self.container_queries.remove(&id);
                    self.memos.remove(&id);
                    let children = match stagger {
                        Some(s) => s.apply(children),
                        None => children,
                    };
                    self.reconcile(id, children);
                    id
                }
            };
            self.set_morph_spec(id, morph);
            self.set_timeline_binding(id, timeline);
            self.set_magnetic(id, magnet);
            order.push(id);
        }

        for (_, id) in pool {
            self.remove_subtree(id);
        }
        self.tree.reorder_children(parent, &order);
    }
}
