use std::sync::Arc;

use comet_tree::{
    node::{Node, NodeKey},
    ui::{Props, Ui},
};

use crate::{
    dirty::{DirtyEntry, DirtyFlags, DirtyMap},
    input::{
        ChildLayout, LayoutInputItem, LayoutInputKey, LayoutInputKind, TextStyle,
        text::{resolve_text_style, root_text_style},
        tree::LayoutInputTree,
    },
    style::bx::{DisplayInner, DisplayOuter},
};
use comet_geom::{Size, UnitResolveContext};

/// Flags of a new item, for later steps to build its boxes, lay it out and
/// find the layers it starts.
const NEW: DirtyFlags = DirtyFlags::BOX_LAYOUT
    .union(DirtyFlags::CHILDREN)
    .union(DirtyFlags::LAYER);

/// Flags of an item whose child list changed, for later steps to reconcile
/// its boxes and the layers they start.
const CHILDREN_CHANGED: DirtyFlags = DirtyFlags::CHILDREN.union(DirtyFlags::LAYER);

/// Flags of an item whose display resolved differently, for later steps to
/// reconcile its boxes, lay them out and find the layers they start.
const DISPLAY_CHANGED: DirtyFlags = CHILDREN_CHANGED.union(DirtyFlags::BOX_LAYOUT);

/// Builds a [`LayoutInputTree`] that mirrors the source UI 1:1.
#[derive(Default)]
pub struct LayoutInputTreeBuilder {
    /// Existing items to visit.
    pending: Vec<LayoutInputKey>,
    /// Items of a new subtree whose children are not built yet, with their
    /// source nodes.
    subtree: Vec<(LayoutInputKey, NodeKey)>,
}

impl LayoutInputTreeBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Resolve the item and reconcile its children as its flags require,
    /// queueing the children to visit.
    fn visit(
        &mut self,
        ui: &Ui,
        tree: &mut LayoutInputTree,
        dirty: &mut DirtyMap,
        key: LayoutInputKey,
        cx: &UnitResolveContext,
    ) {
        let node = tree.items[key].node;
        let Some(props) = ui.props(node) else {
            // The source node was deleted without marking its parent.
            delete_child(tree, dirty, key);
            return;
        };
        let flags = dirty.entry(key).flags;
        // Flags marked on every child: children inherit the resolved text
        // style. Children of an item resolving as before keep theirs.
        let mut cascade = DirtyFlags::empty();
        // Whether the children are checked against the source children: the
        // child list is marked, or which children get items changed.
        let mut reconcile = flags.contains(DirtyFlags::CHILDREN);

        if flags.contains(DirtyFlags::DISPLAY) {
            let (kind, child_layout) = classify(props.kind(), props);

            let item = &mut tree.items[key];
            let kind_changed = item.kind != kind;
            let child_layout_changed = item.child_layout != child_layout;
            item.kind = kind;
            item.child_layout = child_layout;

            // Only a display resolving differently changes its boxes: later
            // steps reconcile them, lay them out and find the layers they
            // start again.
            if kind_changed || child_layout_changed {
                dirty.mark(tree, key, DISPLAY_CHANGED);
            }

            reconcile |= child_layout_changed;

            if kind_changed {
                mark_content_owner(tree, dirty, key);
            }
        }

        if flags.contains(DirtyFlags::TEXT_STYLE) {
            let parent_style = match tree.items.parent(key) {
                Some(parent) => tree.items[parent].text_style.clone(),
                None => Arc::new(root_text_style(cx.root_font_size)),
            };
            let text_style = resolve_text_style(props, cx, &parent_style);

            let item = &tree.items[key];
            let font_size_changed = item.text_style.span.font_size != text_style.span.font_size;
            let changed =
                !(Arc::ptr_eq(&item.text_style, &text_style) || item.text_style == text_style);
            // Always take the new allocation so equal styles keep sharing it.
            tree.set_text_style(key, text_style);

            if changed {
                cascade |= DirtyFlags::TEXT_STYLE;
                dirty.mark(tree, key, DirtyFlags::SHAPE);
            }

            // Pre-paint resolves `em` lengths with the font size. Box styles
            // do too, which `SHAPE` lays out again.
            if font_size_changed {
                dirty.mark(tree, key, DirtyFlags::PRE_PAINT);
            }
        }

        // Subtrees are visited only for descendants needing it, or to
        // cascade a changed style to every child.
        let descend = !cascade.is_empty() || needs_visit_children(dirty.entry(key));

        if reconcile {
            let changed = self.reconcile_children(ui, tree, dirty, key, node, cascade, descend, cx);

            // The children of an inline element are inline content of its
            // owner, whose mode depends on their kinds.
            if changed && tree.items[key].kind == LayoutInputKind::Inline {
                mark_content_owner(tree, dirty, key);
            }

            return;
        }

        if !descend {
            return;
        }

        let mut next = tree.items.first_child(key);

        while let Some(child) = next {
            next = tree.items.next_sibling(child);
            self.queue(tree, dirty, child, cascade);
        }
    }

    /// Match the item's children to the source children, in order. Stale
    /// children are deleted, and the subtrees of new ones are built and
    /// attached. Kept children are marked `cascade`, to inherit the changed
    /// style or child layout; with `descend`, those needing a visit are
    /// queued. The item is marked [`CHILDREN_CHANGED`] when any child was
    /// added, moved or deleted, and `true` returned.
    #[allow(clippy::too_many_arguments)]
    fn reconcile_children(
        &mut self,
        ui: &Ui,
        tree: &mut LayoutInputTree,
        dirty: &mut DirtyMap,
        key: LayoutInputKey,
        node: NodeKey,
        cascade: DirtyFlags,
        descend: bool,
        cx: &UnitResolveContext,
    ) -> bool {
        let mut next = tree.items.first_child(key);
        let mut changed = false;

        if tree.items[key].child_layout != ChildLayout::None {
            let parent_style = tree.items[key].text_style.clone();

            for child in ui.children(node) {
                let existing = tree
                    .item_for_node(child)
                    .filter(|&item| tree.items.parent(item) == Some(key));
                let item = match existing {
                    Some(item) => item,
                    None => {
                        let Some(item) =
                            self.build_subtree(ui, tree, dirty, child, &parent_style, cx)
                        else {
                            continue;
                        };

                        item
                    }
                };

                // Items whose nodes left this parent are deleted first, so
                // the children after them are not taken as moved.
                while let Some(stale) = next
                    && stale != item
                    && ui
                        .props(tree.items[stale].node)
                        .and_then(|props| props.parent())
                        != Some(node)
                {
                    next = tree.items.next_sibling(stale);
                    delete_child(tree, dirty, stale);
                    changed = true;
                }

                if next == Some(item) {
                    next = tree.items.next_sibling(item);
                } else if let Some(next) = next {
                    tree.items.before(next, item);
                    changed = true;
                } else {
                    tree.items.append(key, item);
                    changed = true;
                }

                match existing {
                    Some(item) if descend => self.queue(tree, dirty, item, cascade),
                    Some(_) => {}
                    // Its descendants are marked already. Marking the
                    // attached root marks its new ancestors too.
                    None => dirty.mark(tree, item, NEW),
                }
            }
        }

        while let Some(item) = next {
            next = tree.items.next_sibling(item);
            delete_child(tree, dirty, item);
        }

        if changed {
            dirty.mark(tree, key, CHILDREN_CHANGED);
        }

        changed
    }

    /// Mark an existing child `cascade`, and queue it if its subtree has
    /// something to build.
    fn queue(
        &mut self,
        tree: &LayoutInputTree,
        dirty: &mut DirtyMap,
        key: LayoutInputKey,
        cascade: DirtyFlags,
    ) {
        if !cascade.is_empty() {
            dirty.mark(tree, key, cascade);
        }

        if needs_visit(dirty.entry(key)) {
            self.pending.push(key);
        }
    }

    /// Build the whole subtree of `node` as a detached tree, its root
    /// inheriting `parent_style`. Every descendant is marked
    /// [`DirtyFlags::BOX_LAYOUT`], [`DirtyFlags::CHILDREN`] and
    /// [`DirtyFlags::LAYER`]; the root is left for the caller to
    /// mark once attached, so the mark reaches its ancestors. Returns its
    /// root, or `None` if `node` is not in the UI or is a [`Node::Marker`],
    /// which generates no item.
    fn build_subtree(
        &mut self,
        ui: &Ui,
        tree: &mut LayoutInputTree,
        dirty: &mut DirtyMap,
        node: NodeKey,
        parent_style: &Arc<TextStyle>,
        cx: &UnitResolveContext,
    ) -> Option<LayoutInputKey> {
        let props = ui.props(node)?;
        if props.kind() == Node::Marker {
            return None;
        }
        let root = tree.add_item(new_item(node, props, parent_style, cx));

        self.subtree.clear();
        self.subtree.push((root, node));

        while let Some((key, node)) = self.subtree.pop() {
            if tree.items[key].child_layout == ChildLayout::None {
                continue;
            }

            let style = tree.items[key].text_style.clone();

            for child in ui.children(node) {
                let Some(props) = ui.props(child) else {
                    continue;
                };
                if props.kind() == Node::Marker {
                    continue;
                }
                let item = tree.add_item(new_item(child, props, &style, cx));

                tree.items.append(key, item);
                dirty.mark(tree, item, NEW);
                self.subtree.push((item, child));
            }
        }

        Some(root)
    }
}

#[bon::bon]
impl LayoutInputTreeBuilder {
    /// Build a new tree for `source` when the node has no item, or
    /// update its existing item with the source changes marked in `dirty`
    /// with [`DirtyMap::mark`]. Only subtrees whose
    /// [`DirtyEntry::child_bits`] have [`DirtyFlags::DISPLAY`],
    /// [`DirtyFlags::CHILDREN`] or [`DirtyFlags::TEXT_STYLE`] are visited.
    /// For each visited item, by its [`DirtyEntry::flags`]:
    ///
    /// - [`DirtyFlags::TEXT_STYLE`] resolves its text style again. When it
    ///   changed, the item is marked [`DirtyFlags::SHAPE`] for later steps,
    ///   and every child with [`DirtyFlags::TEXT_STYLE`], so the style
    ///   propagates down until items resolve as before. A changed font size
    ///   also marks the item [`DirtyFlags::PRE_PAINT`],
    /// - [`DirtyFlags::DISPLAY`] classifies the item again. When its kind or
    ///   child layout changed, it is marked [`DirtyFlags::CHILDREN`],
    ///   [`DirtyFlags::BOX_LAYOUT`] and [`DirtyFlags::LAYER`] for later
    ///   steps, and with a changed child layout, its children are reconciled,
    /// - [`DirtyFlags::CHILDREN`] reconciles its children with the source
    ///   children. The whole subtree of each new child is built at once,
    ///   every item marked [`DirtyFlags::CHILDREN`],
    ///   [`DirtyFlags::BOX_LAYOUT`] and [`DirtyFlags::LAYER`], and attached;
    ///   stale ones are deleted. When any child was added, moved or deleted,
    ///   the item is marked [`DirtyFlags::CHILDREN`] and
    ///   [`DirtyFlags::LAYER`]. [`Node::Marker`] children, and their
    ///   subtrees, get no items.
    ///
    /// Items whose text styles depend on the viewport are not resolved again
    /// when it changes; invalidate them with
    /// [`LayoutInputTree::invalidate_viewport`] first. Box styles are not
    /// resolved here, so the fragment builder handles boxes depending on the
    /// viewport.
    ///
    /// Keys are reused, and unmarked source changes are not seen. To insert a
    /// new node under an existing item, mark its parent
    /// [`DirtyFlags::CHILDREN`].
    ///
    /// Returns the item generated for `source`. Returns `None` and deletes its item
    /// if `source` is not in the UI, marking its parent
    /// [`DirtyFlags::CHILDREN`] and [`DirtyFlags::LAYER`]. Also returns `None` without changes when
    /// `source` has a UI parent but its item has no parent item, since the tree
    /// no longer mirrors the UI. Build from the UI root first.
    ///
    /// Flags are left in `dirty` for later steps, and cleared with
    /// [`DirtyMap::clear`] once consumed. Use `item_for_node`
    /// for child results.
    ///
    /// The root font size of an existing tree is not tracked:
    /// [clear](LayoutInputTree::clear) the tree after it changes.
    #[builder(finish_fn = build)]
    pub fn prepare(
        &mut self,
        #[builder(start_fn)] tree: &mut LayoutInputTree,
        #[builder(start_fn)] dirty: &mut DirtyMap,
        ui: &Ui,
        /// Source node to build. Its existing item in the tree is updated;
        /// without one, a new tree is built.
        source: NodeKey,
        /// Font size of the root element, used for `rem` and as the initial
        /// font size.
        root_font_size: f64,
        /// Viewport size, used for `vw` and `vh`.
        viewport: Size<f64>,
    ) -> Option<LayoutInputKey> {
        let target = tree.item_for_node(source);

        let Some(props) = ui.props(source) else {
            if let Some(key) = target {
                delete_child(tree, dirty, key);
            }

            return None;
        };

        // A source with a UI parent always has a parent item, so the tree
        // does not mirror the UI.
        if target.and_then(|key| tree.items.parent(key)).is_none() && props.parent().is_some() {
            return None;
        }

        let cx = UnitResolveContext {
            root_font_size,
            font_size: root_font_size,
            viewport,
        };

        // Without an item, the source is built like a new child.
        let Some(key) = target else {
            let style = Arc::new(root_text_style(root_font_size));

            let key = self.build_subtree(ui, tree, dirty, source, &style, &cx)?;
            dirty.mark(tree, key, NEW);

            return Some(key);
        };

        // Nothing under a clean item changed.
        if !needs_visit(dirty.entry(key)) {
            return Some(key);
        }

        self.pending.clear();
        self.pending.push(key);

        while let Some(key) = self.pending.pop() {
            self.visit(ui, tree, dirty, key, &cx);
        }

        Some(key)
    }
}

/// Delete an item and its subtree, and mark its parent
/// [`CHILDREN_CHANGED`]: its child list changed, so later steps reconcile
/// its boxes, laying out again those whose children changed. The builder
/// resolved the parent already, so the mark does not classify it again in
/// this build.
fn delete_child(tree: &mut LayoutInputTree, dirty: &mut DirtyMap, key: LayoutInputKey) {
    let parent = tree.items.parent(key);

    tree.delete_item(key);

    if let Some(parent) = parent {
        dirty.mark(tree, parent, CHILDREN_CHANGED);
    }
}

/// Mark [`DirtyFlags::CHILDREN`] the nearest ancestor of an item that is
/// not an inline element: the box whose children, or whose inline content,
/// include the item. Its layout mode depends on the kinds of those items, so
/// mark it when an item changes kind, or when an inline element's child list
/// changes. The builder visited the ancestor already, so the mark is only
/// read by later steps.
fn mark_content_owner(tree: &LayoutInputTree, dirty: &mut DirtyMap, key: LayoutInputKey) {
    let mut owner = tree.items.parent(key);

    while let Some(key) = owner
        && tree.items[key].kind == LayoutInputKind::Inline
    {
        owner = tree.items.parent(key);
    }

    if let Some(owner) = owner {
        dirty.mark(tree, owner, CHILDREN_CHANGED);
    }
}

/// Whether the item or its subtree has something to build.
fn needs_visit(entry: DirtyEntry) -> bool {
    entry.flags.intersects(VISIT) || needs_visit_children(entry)
}

/// Whether the subtree of the item, excluding itself, has something to
/// build.
fn needs_visit_children(entry: DirtyEntry) -> bool {
    entry.child_bits.intersects(VISIT)
}

/// Flags of the items the builder visits.
const VISIT: DirtyFlags = DirtyFlags::DISPLAY
    .union(DirtyFlags::CHILDREN)
    .union(DirtyFlags::TEXT_STYLE);

/// Resolve the source props of an item: its kind, child layout and the text
/// style inherited from `parent_style`.
fn resolve(
    props: Props,
    parent_style: &Arc<TextStyle>,
    cx: &UnitResolveContext,
) -> (LayoutInputKind, ChildLayout, Arc<TextStyle>) {
    let (kind, child_layout) = classify(props.kind(), props);

    (
        kind,
        child_layout,
        resolve_text_style(props, cx, parent_style),
    )
}

/// A resolved, detached item for `node`.
fn new_item(
    node: NodeKey,
    props: Props,
    parent_style: &Arc<TextStyle>,
    cx: &UnitResolveContext,
) -> LayoutInputItem {
    let (kind, child_layout, text_style) = resolve(props, parent_style, cx);

    LayoutInputItem {
        kind,
        node,
        text_style,
        child_layout,
    }
}

/// Derive the item kind and child layout from the node's own display.
/// Splitting inline content around blocks is left to later stages.
fn classify(node: Node, props: Props) -> (LayoutInputKind, ChildLayout) {
    if node == Node::Text {
        return (LayoutInputKind::Text, ChildLayout::None);
    }

    let outer = props.get_or_default::<DisplayOuter>();
    let inner = props.get::<DisplayInner>();
    let inner = inner.as_deref();

    let kind = match (outer, inner) {
        (DisplayOuter::Block, _) => LayoutInputKind::Block,
        (DisplayOuter::Inline, None | Some(DisplayInner::Flow)) => LayoutInputKind::Inline,
        // Inline-level boxes establishing their own context are atomic.
        (DisplayOuter::Inline, _) => LayoutInputKind::AtomicInline,
    };

    let child_layout = match inner {
        Some(DisplayInner::Content(_)) => ChildLayout::None,
        Some(DisplayInner::Container(_)) => ChildLayout::Container,
        // Inline flow children participate in the surrounding inline formatting context.
        _ if kind == LayoutInputKind::Inline => ChildLayout::Inline,
        _ => ChildLayout::Block,
    };

    (kind, child_layout)
}
