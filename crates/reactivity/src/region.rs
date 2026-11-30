//! Ranges of sibling nodes whose content changes after they are built.
//!
//! A component replacing its nodes later, such as one showing a node only
//! while a condition holds, needs a place among its siblings that stays put.
//! A [`Region`] is that place: two [marker](comet_tree::node::Node::Marker)
//! nodes, its start and its end, with the region's content between them.
//!
//! The markers are appended to the parent of the context building the
//! region, and content is built into the region with [`Region::build`].
//! Regions nest: a region inside the content of another one is removed with
//! it.

use std::{cell::RefCell, rc::Weak};

use comet_tree::node::NodeKey;

use crate::{cx::UiCx, tree::UiTree};

/// A range of sibling nodes between two marker nodes, whose content can be
/// replaced. Created with [`UiCx::region`].
///
/// The markers are [`Node::Marker`](comet_tree::node::Node::Marker) nodes,
/// which are not laid out, so they take no space and are seen by no one.
/// Their content is whatever lies between them: nodes placed there by other
/// means are part of it.
#[derive(Clone)]
pub struct Region {
    start: NodeKey,
    end: NodeKey,
    tree: Weak<RefCell<UiTree>>,
}

impl UiCx {
    /// Append the markers of a new, empty [`Region`] to this context's
    /// parent.
    ///
    /// # Panics
    ///
    /// If this context has no parent: the content of a region is kept in
    /// the parent of its markers.
    pub fn region(&self) -> Region {
        assert!(
            self.parent().is_some(),
            "a region needs a parent; build it inside a node"
        );
        Region {
            start: self.marker().append(),
            end: self.marker().append(),
            tree: std::rc::Rc::downgrade(self.tree()),
        }
    }
}

impl Region {
    /// The marker before the content.
    pub fn start(&self) -> NodeKey {
        self.start
    }

    /// The marker after the content.
    pub fn end(&self) -> NodeKey {
        self.end
    }

    /// Run `f` with a context like `cx` appending to a detached holder
    /// node, then move the nodes it appended to the end of the region.
    /// Returns what `f` returns.
    ///
    /// The holder is deleted afterwards: keep no context `f` got to append
    /// more nodes later.
    pub fn build<R>(&self, cx: &UiCx, f: impl FnOnce(&UiCx) -> R) -> R {
        let holder = cx.div().build();
        let value = f(&cx.within(holder));

        self.with_tree(|tree| {
            let nodes: Vec<NodeKey> = tree.ui.children(holder).collect();
            for node in nodes {
                tree.insert_before(self.end, node);
            }
            tree.ui.delete(holder);
        });
        value
    }

    /// The nodes between the markers, in order.
    pub fn content(&self) -> Vec<NodeKey> {
        self.with_tree(|tree| self.content_in(tree))
            .unwrap_or_default()
    }

    fn content_in(&self, tree: &UiTree) -> Vec<NodeKey> {
        let ui = &tree.ui;
        if ui.parent(self.start).is_none() || ui.parent(self.start) != ui.parent(self.end) {
            return Vec::new();
        }

        let mut nodes = Vec::new();
        let mut next = ui.next_sibling(self.start);
        while let Some(node) = next.filter(|&node| node != self.end) {
            nodes.push(node);
            next = ui.next_sibling(node);
        }
        nodes
    }

    /// Detach every node between the markers without deleting them, and
    /// return them in order.
    pub fn take(&self) -> Vec<NodeKey> {
        self.with_tree(|tree| {
            let nodes = self.content_in(tree);
            for &node in &nodes {
                tree.detach(node);
            }
            nodes
        })
        .unwrap_or_default()
    }

    /// Delete every node between the markers with their subtrees.
    pub fn clear(&self) {
        self.with_tree(|tree| {
            for node in self.content_in(tree) {
                tree.delete(node);
            }
        });
    }

    /// Move the existing `nodes` to the end of the region, in order.
    /// Returns whether every node was placed.
    pub fn push(&self, nodes: impl IntoIterator<Item = NodeKey>) -> bool {
        self.with_tree(|tree| {
            let mut placed = true;
            for node in nodes {
                placed &= tree.insert_before(self.end, node);
            }
            placed
        })
        .unwrap_or(false)
    }

    fn with_tree<R>(&self, f: impl FnOnce(&mut UiTree) -> R) -> Option<R> {
        let tree = self.tree.upgrade()?;
        let mut tree = tree.try_borrow_mut().ok()?;
        Some(f(&mut tree))
    }
}
