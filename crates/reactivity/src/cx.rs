//! Building reactive nodes.

use std::{
    cell::RefCell,
    rc::{Rc, Weak},
};

use comet_tree::{
    builder::{NodeBuilder, ReservedNodeKey},
    node::{Node, NodeKey, Text},
    style::StyleProps,
};
use reactive_graph::{
    effect::RenderEffect,
    owner::{Owner, StoredValue},
};

use crate::{
    prop::{MergeProp, ReactiveProp},
    tree::UiTree,
};

/// Context for building nodes in a shared [`UiTree`], below an optional
/// parent node.
///
/// Nodes are built detached with [`NodeBuild::build`], or attached as they
/// are built with [`NodeBuild::append`], appending to the parent of the
/// context, or [`NodeBuild::before`] and [`NodeBuild::after`], placing them
/// next to a sibling. [`NodeBuild::open`] appends the node and returns a
/// context whose parent it is, to build its children with. Existing nodes
/// are attached with [`Self::append`], [`Self::before`] and [`Self::after`].
///
/// Signals and bindings created through it belong to its [`Owner`], and stop
/// once the last handle to that owner is dropped, so keep the root `UiCx`
/// alive while the UI is in use. The `reactive_graph` setup, such as the
/// executor that re-runs bindings, is left to the application.
#[derive(Clone)]
pub struct UiCx {
    tree: Rc<RefCell<UiTree>>,
    owner: Owner,
    parent: Option<NodeKey>,
}

impl UiCx {
    /// A context with a new [`Owner`], a child of the current one if any,
    /// without a parent.
    pub fn new(tree: Rc<RefCell<UiTree>>) -> Self {
        Self::with_owner(tree, Owner::new())
    }

    /// A context with `owner`, without a parent.
    pub fn with_owner(tree: Rc<RefCell<UiTree>>, owner: Owner) -> Self {
        Self {
            tree,
            owner,
            parent: None,
        }
    }

    pub fn tree(&self) -> &Rc<RefCell<UiTree>> {
        &self.tree
    }

    pub fn owner(&self) -> &Owner {
        &self.owner
    }

    /// The node this context appends to, if any.
    pub fn parent(&self) -> Option<NodeKey> {
        self.parent
    }

    /// This context with `parent` as its parent instead, and the same
    /// owner.
    pub fn within(&self, parent: NodeKey) -> Self {
        Self {
            tree: self.tree.clone(),
            owner: self.owner.clone(),
            parent: Some(parent),
        }
    }

    /// A context with the same parent under a new child [`Owner`] of this
    /// context's owner. The child owner lives as long as this owner, and is
    /// cleaned up with it.
    pub fn child(&self) -> Self {
        let owner = self.owner.child();
        // Owners hold their children weakly: the parent's arena keeps it.
        self.owner.with(|| StoredValue::new(owner.clone()));

        Self {
            tree: self.tree.clone(),
            owner,
            parent: self.parent,
        }
    }

    /// Run `f` under this context's owner.
    pub fn scope<R>(&self, f: impl FnOnce(&UiCx) -> R) -> R {
        self.owner.with(|| f(self))
    }

    /// Start building a box node.
    pub fn div(&self) -> NodeBuild<'_> {
        NodeBuild::new(self, Node::Box)
    }

    /// Start building a [marker](Node::Marker): a node marking a location
    /// among its siblings, in no layout, paint or accessibility tree.
    pub fn marker(&self) -> NodeBuild<'_> {
        NodeBuild::new(self, Node::Marker)
    }

    /// Start building a text node with fixed content.
    pub fn text(&self, text: impl Into<String>) -> NodeBuild<'_> {
        let mut build = NodeBuild::new(self, Node::Text);
        build.builder.add(Text(text.into()));
        build
    }

    /// Start building a text node whose content follows `text`.
    pub fn text_with(&self, text: impl Fn() -> String + 'static) -> NodeBuild<'_> {
        NodeBuild::new(self, Node::Text).style_with(move || Text(text()))
    }

    /// Append the existing `node` to the parent of this context, moving it
    /// from its old parent. Returns whether it was appended: not without a
    /// parent.
    pub fn append(&self, node: NodeKey) -> bool {
        match self.parent {
            Some(parent) => self.tree.borrow_mut().append(parent, node),
            None => false,
        }
    }

    /// Move the existing `node` right before `sibling`, among its siblings.
    /// Returns whether it was moved: not while `sibling` has no parent.
    pub fn before(&self, sibling: NodeKey, node: NodeKey) -> bool {
        self.tree.borrow_mut().insert_before(sibling, node)
    }

    /// Move the existing `node` right after `sibling`, among its siblings.
    /// Returns whether it was moved: not while `sibling` has no parent.
    pub fn after(&self, sibling: NodeKey, node: NodeKey) -> bool {
        self.tree.borrow_mut().insert_after(sibling, node)
    }
}

/// A node being built. Created with [`UiCx::div`] or [`UiCx::text`], and
/// created detached with [`Self::build`], attached with [`Self::append`],
/// [`Self::before`] or [`Self::after`], or appended with [`Self::open`] to
/// build its children as well.
#[must_use = "the node is only created by `build`, `append`, `before`, `after` or `open`"]
pub struct NodeBuild<'a> {
    cx: &'a UiCx,
    kind: Node,
    /// Taken when the node is created; released on drop otherwise.
    key: Option<ReservedNodeKey>,
    builder: NodeBuilder,
}

impl<'a> NodeBuild<'a> {
    fn new(cx: &'a UiCx, kind: Node) -> Self {
        Self {
            key: Some(cx.tree.borrow().ui.reserve_node()),
            cx,
            kind,
            builder: NodeBuilder::new(),
        }
    }

    /// The context the node is built with.
    pub fn cx(&self) -> &'a UiCx {
        self.cx
    }

    /// The key the node will have once built.
    pub fn key(&self) -> NodeKey {
        self.key.as_ref().expect("node is created once").key()
    }

    /// Add props, replacing earlier ones of the same types.
    pub fn style(mut self, props: impl StyleProps) -> Self {
        self.builder.add_bundle(props);
        self
    }

    /// Merge `value` into the prop `P` added earlier, or add it if there is
    /// none.
    pub fn merge<P: MergeProp>(mut self, value: P) -> Self {
        match self.builder.get_mut::<P>() {
            Some(prev) => prev.merge(value),
            None => {
                self.builder.add(value);
            }
        }
        self
    }

    /// Bind a prop to `f`. It runs now for the initial value, then again
    /// whenever a signal it read changes, writing the prop into the tree and
    /// recording the flags [`ReactiveProp::hint`] gives for the change.
    pub fn style_with<P: ReactiveProp>(mut self, f: impl Fn() -> P + 'static) -> Self {
        let node = self.key();
        let tree = Rc::downgrade(&self.cx.tree);

        // The synchronous first run returns its value, kept by the effect
        // until taken below. Later runs get `Some(None)` back as their
        // previous value, write into the tree and return `None`.
        let effect = self.cx.owner.with(|| {
            RenderEffect::new(move |prev: Option<Option<P>>| {
                let value = f();
                if prev.is_none() {
                    return Some(value);
                }

                write(&tree, node, value);
                None
            })
        });

        if let Some(value) = effect.with_value_mut(Option::take).flatten() {
            self.builder.add(value);
        }
        // Kept until the owner is cleaned up.
        self.cx.owner.with(|| StoredValue::new(effect));
        self
    }

    /// Create the node, without a parent. Returns the node's key.
    pub fn build(mut self) -> NodeKey {
        self.create()
    }

    /// Create the node and append it to the parent of its context, if any.
    /// Returns the node's key.
    pub fn append(self) -> NodeKey {
        let cx = self.cx;
        let key = self.build();
        cx.append(key);
        key
    }

    /// Create the node right before `sibling`. Returns the node's key.
    pub fn before(self, sibling: NodeKey) -> NodeKey {
        let cx = self.cx;
        let key = self.build();
        cx.before(sibling, key);
        key
    }

    /// Create the node right after `sibling`. Returns the node's key.
    pub fn after(self, sibling: NodeKey) -> NodeKey {
        let cx = self.cx;
        let key = self.build();
        cx.after(sibling, key);
        key
    }

    /// Create the node like [`Self::append`], and return a context whose
    /// parent it is, to build its children with after this call:
    ///
    /// ```ignore
    /// let cx = &cx.div().flex().open();
    /// cx.text("Name").append();
    /// cx.text("Value").append();
    /// ```
    ///
    /// The context keeps the [`Owner`] of the node's context, as the code
    /// using it runs under the caller's current owner.
    pub fn open(self) -> UiCx {
        let cx = self.cx;
        cx.within(self.append())
    }

    fn create(&mut self) -> NodeKey {
        let reserved = self.key.take().expect("node is created once");

        self.cx
            .tree
            .borrow_mut()
            .ui
            .create_prebuilt(reserved, self.builder.build(self.kind))
            .expect("reserved key is created once")
    }
}

impl Drop for NodeBuild<'_> {
    fn drop(&mut self) {
        // Not built: bindings stay with the owner but write nothing to a missing node.
        if let Some(key) = self.key.take()
            && let Ok(mut tree) = self.cx.tree.try_borrow_mut()
        {
            tree.ui.delete(key.key());
        }
    }
}

fn write<P: ReactiveProp>(tree: &Weak<RefCell<UiTree>>, node: NodeKey, value: P) {
    if let Some(tree) = tree.upgrade() {
        tree.borrow_mut().set_prop(node, value);
    }
}
