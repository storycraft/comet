use bitflags::bitflags;
use comet_tree::node::NodeKey;
use slotmap::SecondaryMap;

use crate::input::{LayoutInputKey, tree::LayoutInputTree};

bitflags! {
    /// Changes of an item, set with
    /// [`DirtyMap::mark`] and cleared
    /// with [`DirtyMap::clear`]
    /// once every step consumed them.
    #[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
    pub struct DirtyFlags: u8 {
        const LAYER = 1 << 0;

        /// The child list of the source node changed: children were
        /// inserted, removed or moved, or the item is new. The input builder
        /// reconciles the item's children with the source children, marking
        /// it [`Self::LAYER`] when any changed, as the layers its boxes start
        /// may have too. Later steps reconcile its boxes.
        const CHILDREN = 1 << 1;

        const PRE_PAINT = 1 << 2;

        const BOX_LAYOUT = 1 << 3;

        /// An inherited text style of the source node changed. The input
        /// builder resolves the item's text style again, and when it changed,
        /// marks the item [`Self::SHAPE`] and every child with this flag. It
        /// marks the item [`Self::PRE_PAINT`] when its font size changed.
        const TEXT_STYLE = 1 << 4;

        /// What the item's fragments paint changed: they were added, moved
        /// or resized, their resolved paint data changed, or a paint style
        /// read when painting changed. Renderers keeping what was painted,
        /// such as the paint layers holding the fragments, paint them again.
        /// Marked by the fragment builder and the pre-paint builder, and on
        /// paint style changes.
        const PAINT = 1 << 5;

        /// The inline content holding the item, or established by its box,
        /// is shaped again: its text or resolved text style changed, or its
        /// box moved in or out of flow. The fragment builder builds that
        /// inline layout again when it is laid out. The inline content
        /// holding a box is only built again when the box moved in or out of
        /// flow: other changes only change its size. Includes
        /// [`Self::BOX_LAYOUT`]: whether the shaped content keeps its size
        /// is not known before laying it out, so the box is always laid out
        /// again. Marked by the input builder when a text style resolves
        /// differently.
        const SHAPE = 1 << 6 | Self::BOX_LAYOUT.bits();

        /// The display of the source node changed. The input builder
        /// classifies the item again, and when its kind or child layout
        /// changed, marks it [`Self::CHILDREN`], [`Self::BOX_LAYOUT`] and
        /// [`Self::LAYER`].
        const DISPLAY = 1 << 7;
    }
}

#[derive(Debug, Clone, Default)]
pub struct DirtyMap {
    map: SecondaryMap<LayoutInputKey, DirtyEntry>,
}

impl DirtyMap {
    pub fn new() -> Self {
        Self {
            map: SecondaryMap::new(),
        }
    }

    pub fn entry(&self, key: LayoutInputKey) -> DirtyEntry {
        self.map.get(key).copied().unwrap_or_default()
    }

    pub fn mark_node(&mut self, tree: &LayoutInputTree, node: NodeKey, flags: DirtyFlags) {
        if let Some(key) = tree.item_for_node(node) {
            self.mark(tree, key, flags);
        }
    }

    pub fn mark(&mut self, tree: &LayoutInputTree, key: LayoutInputKey, flags: DirtyFlags) {
        if self.mark_flags(key, flags) {
            self.mark_parents(tree, key, flags);
        }
    }

    /// Clear the flags of `root` and its descendants. Only subtrees with
    /// child bits are visited, in preorder along the parent and sibling
    /// links, so nothing is allocated. Stale keys are ignored.
    pub fn clear(&mut self, tree: &LayoutInputTree, root: LayoutInputKey) {
        if tree.items.get(root).is_none() {
            return;
        }

        let mut current = root;

        loop {
            let child_bits = self
                .map
                .get_mut(current)
                .map(|entry| std::mem::take(entry).child_bits)
                .unwrap_or_default();

            // Flagged descendants always have flagged ancestors.
            if !child_bits.is_empty()
                && let Some(child) = tree.items.first_child(current)
            {
                current = child;
                continue;
            }

            // Next sibling of the nearest ancestor that has one, up to `root`.
            loop {
                if current == root {
                    return;
                }

                if let Some(sibling) = tree.items.next_sibling(current) {
                    current = sibling;
                    break;
                }

                match tree.items.parent(current) {
                    Some(parent) => current = parent,
                    None => return,
                }
            }
        }
    }

    fn mark_parents(&mut self, tree: &LayoutInputTree, key: LayoutInputKey, flags: DirtyFlags) {
        let mut ancestor = tree.items.parent(key);
        while let Some(key) = ancestor {
            if !self.mark_child_flags(key, flags) {
                break;
            }

            ancestor = tree.items.parent(key);
        }
    }

    fn entry_mut(&mut self, key: LayoutInputKey) -> Option<&mut DirtyEntry> {
        Some(self.map.entry(key)?.or_default())
    }

    fn mark_flags(&mut self, key: LayoutInputKey, flags: DirtyFlags) -> bool {
        let Some(entry) = self.entry_mut(key) else {
            return false;
        };

        let should_mark = !entry.flags.contains(flags);
        if should_mark {
            entry.flags.insert(flags);
        }
        should_mark
    }

    fn mark_child_flags(&mut self, key: LayoutInputKey, flags: DirtyFlags) -> bool {
        let Some(entry) = self.entry_mut(key) else {
            return false;
        };

        let should_mark = !entry.child_bits.contains(flags);
        if should_mark {
            entry.child_bits.insert(flags);
        }
        should_mark
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct DirtyEntry {
    pub child_bits: DirtyFlags,
    pub flags: DirtyFlags,
}
