// Copyright (c) Vitaly Golik (mjojo)

//! Declarative tree description and reconciliation (reconcile) with the live `Ui` by `Key`.

use crate::ui::{MorphSpec, Ui, Widget};
use hey_core::{Key, NodeId};
use hey_layout::Style;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

type Build<Msg> = Box<dyn FnOnce(&mut Ui<Msg>, NodeId) -> NodeId>;
type BuildWidget<Msg> = Box<dyn FnOnce(&mut Ui<Msg>) -> Box<dyn Widget<Msg>>>;

enum Kind<Msg> {
    Leaf { hash: u64, build: Build<Msg> },
    Container { style: Style, children: Vec<View<Msg>> },
    Widget { style: Style, hash: u64, build: BuildWidget<Msg>, children: Vec<View<Msg>> },
}

/// Description of a single node: key + either a widget (recreated when the props hash changes),
/// or a container with children (always kept, style is updated).
pub struct View<Msg> {
    key: Key,
    kind: Kind<Msg>,
    morph: Option<MorphSpec>,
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
        View { key: key.into(), kind: Kind::Leaf { hash: h.finish() | 1, build: Box::new(build) }, morph: None }
    }

    /// Layout container with `style` around `children`.
    pub fn container(key: impl Into<Key>, style: Style, children: Vec<View<Msg>>) -> Self {
        View { key: key.into(), kind: Kind::Container { style, children }, morph: None }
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
        View { key: key.into(), kind: Kind::Widget { style, hash: h.finish(), build, children }, morph: None }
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
            let found = pool.remove(&v.key).map(|id| (id, self.keys[&id].1));
            let id = match v.kind {
                Kind::Leaf { hash, build } => {
                    // Leaves capture sizes and the env at build time: a size-affecting theme change must rebuild them.
                    let hash = (hash ^ (self.theme_gen << 1)) | 1;
                    match found {
                        Some((id, h)) if h == hash => id,
                        other => {
                            let (state, had_focus) = match other {
                                Some((old_id, _)) => {
                                    let st = self.nodes.get(&old_id).and_then(|n| n.widget.save_state());
                                    let f = self.focused() == Some(old_id);
                                    self.remove_subtree(old_id);
                                    (st, f)
                                }
                                None => (None, false),
                            };
                            let id = build(self, parent);
                            if let (Some(st), Some(n)) = (state, self.nodes.get_mut(&id)) {
                                n.widget.load_state(st);
                            }
                            if had_focus {
                                self.focus_quiet(id);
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
                    self.reconcile(id, children);
                    id
                }
            };
            self.set_morph_spec(id, morph);
            order.push(id);
        }

        for (_, id) in pool {
            self.remove_subtree(id);
        }
        self.tree.reorder_children(parent, &order);
    }
}
