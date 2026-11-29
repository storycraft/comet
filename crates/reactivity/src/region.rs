//! Ranges of sibling nodes whose content changes after they are built.
//!
//! Components build their nodes detached, and only learn their parent once
//! [`NodeBuild::children`](crate::cx::NodeBuild::children) attaches them. A
//! component replacing its nodes later, such as one showing a node only
//! while a condition holds, needs a place among its siblings that stays put.
//! A [`Region`] is that place: two invisible marker nodes, its start and its
//! end, with the region's content between them.
//!
//! The component returns [`Region::view`] holding the initial content, and
//! later edits the content between the markers. Regions nest: a region
//! inside the content of another one is removed with it.

use std::{cell::RefCell, rc::Weak};

use comet_geometry::{AutoValue, Size, StyleUnit};
use comet_paint::style::UserSelect;
use comet_tree::node::NodeKey;

use crate::{cx::UiCx, prop::PropHint, style::Styled, tree::UiTree, view::IntoView};

/// A range of sibling nodes between two invisible marker nodes, whose
/// content can be replaced once it is attached. Created with
/// [`UiCx::region`].
///
/// The markers are empty boxes taken out of flow, so they take no space,
/// in a flow or in a container. Their content is whatever lies between
/// them: nodes placed there by other means are part of it.
///
/// Edits need the markers attached to a parent, as the content is kept in
/// the parent. Before then, such as while the component building the
/// region still runs, only [`Self::view`] places content.
#[derive(Clone)]
pub struct Region {
    start: NodeKey,
    end: NodeKey,
    tree: Weak<RefCell<UiTree>>,
}

impl UiCx {
    /// Build the markers of a new [`Region`].
    pub fn region(&self) -> Region {
        Region {
            start: marker(self),
            end: marker(self),
            tree: std::rc::Rc::downgrade(self.tree()),
        }
    }
}

/// An empty box out of flow.
fn marker(cx: &UiCx) -> NodeKey {
    let zero = AutoValue::Value(StyleUnit::Px(0.0));

    cx.div()
        .position(taffy::Position::Absolute)
        .size(Size::new(zero, zero))
        .selectable(AutoValue::Value(UserSelect::None))
        .build()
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

    /// The view of the region holding `content`: its start, the nodes of
    /// `content` and its end, for the component to return.
    pub fn view(&self, content: impl IntoView) -> Vec<NodeKey> {
        let mut view = vec![self.start];
        view.extend(content);
        view.push(self.end);
        view
    }

    /// Whether the markers are attached to a parent, so the content can be
    /// edited.
    pub fn is_attached(&self) -> bool {
        self.with_tree(|tree| tree.ui.parent(self.start).is_some())
            .unwrap_or(false)
    }

    /// The nodes between the markers, in order. Empty while detached.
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

    /// Move the nodes of `content` to the end of the region, in order.
    /// Returns `false`, attaching nothing, while the markers are detached.
    pub fn push(&self, content: impl IntoView) -> bool {
        // Borrowed for each node only, as the view may build nodes lazily.
        let mut attached = true;
        for node in content {
            attached &= self
                .with_tree(|tree| tree.insert_before(self.end, node))
                .unwrap_or(false);
        }
        attached
    }

    /// Delete the content, then attach the nodes of `content` instead.
    /// Returns `false` while the markers are detached.
    pub fn replace(&self, content: impl IntoView) -> bool {
        self.clear();
        self.push(content)
    }

    fn with_tree<R>(&self, f: impl FnOnce(&mut UiTree) -> R) -> Option<R> {
        let tree = self.tree.upgrade()?;
        let mut tree = tree.try_borrow_mut().ok()?;
        Some(f(&mut tree))
    }
}

impl UiTree {
    /// Detach `node` from its parent without deleting it, recording the
    /// change of the parent's children. Returns the old parent.
    pub fn detach(&mut self, node: NodeKey) -> Option<NodeKey> {
        let parent = self.ui.remove_parent(node)?;
        self.mark(parent, PropHint::CHILDREN);
        Some(parent)
    }

    /// Delete `node` and its subtree, recording the change of its parent's
    /// children.
    pub fn delete(&mut self, node: NodeKey) {
        if let Some(parent) = self.ui.parent(node) {
            self.mark(parent, PropHint::CHILDREN);
        }
        self.ui.delete(node);
    }

    /// Move `node` before the attached node `target`, recording the change
    /// of the children of its old and new parents. Returns whether it was
    /// moved.
    pub fn insert_before(&mut self, target: NodeKey, node: NodeKey) -> bool {
        let Some(parent) = self.ui.parent(target) else {
            return false;
        };
        if self.ui.next_sibling(node) == Some(target) {
            return true;
        }

        if let Some(old) = self.ui.before(target, node)
            && old != parent
        {
            self.mark(old, PropHint::CHILDREN);
        }
        if self.ui.parent(node) != Some(parent) {
            return false;
        }

        self.mark(parent, PropHint::CHILDREN);
        true
    }
}
