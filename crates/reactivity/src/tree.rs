use comet_content::manager::ContentManager;
use comet_tree::{node::NodeKey, ui::Ui};
use reactive_graph::{signal::Trigger, traits::Notify};
use rustc_hash::FxHashMap;

use crate::prop::{PropHint, ReactiveProp};

/// A [`Ui`] with the changes made to it since they were last taken, and the
/// external contents its nodes display. Shared as `Rc<RefCell<UiTree>>`
/// between the application, which takes the changes to lay out and paint
/// them, and reactive bindings, which write props into it.
///
/// Components add contents to [`Self::contents`] while building, such as
/// through [`UiCx::tree`](crate::cx::UiCx::tree), and display them by their
/// id with `DisplayInner::Content` or a content paint.
///
/// Never hold a borrow across an executor poll or `.await`: bindings run as
/// executor tasks and borrow it mutably.
#[derive(Default)]
pub struct UiTree {
    pub ui: Ui,
    /// External contents displayed by the nodes of [`Self::ui`], sizing and
    /// drawing their boxes.
    pub contents: ContentManager,
    /// Flags of the nodes changed since the last
    /// [`take_changes`](Self::take_changes).
    changes: FxHashMap<NodeKey, PropHint>,
    /// Notified when a change marks [`PropHint::RENDER`], so the consumer
    /// paints again.
    redraw: Option<Trigger>,
}

impl UiTree {
    pub fn new() -> Self {
        Self::default()
    }

    /// The nodes changed since the changes were last taken, with what their
    /// changes invalidate. Nodes may have been removed since.
    pub fn changes(&self) -> &FxHashMap<NodeKey, PropHint> {
        &self.changes
    }

    /// Take the changes, for the consumer to process them.
    pub fn take_changes(&mut self) -> impl Iterator<Item = (NodeKey, PropHint)> + '_ {
        self.changes.drain()
    }

    /// The trigger notified when a change asks for a repaint.
    pub fn redraw_trigger(&self) -> Option<Trigger> {
        self.redraw
    }

    /// Notify `trigger` whenever a change marks [`PropHint::RENDER`]: the
    /// consumer tracks it to know when to paint again. `None` stops
    /// notifying.
    pub fn set_redraw_trigger(&mut self, trigger: Option<Trigger>) {
        self.redraw = trigger;
    }

    /// Record `flags` for `node`, adding them to its earlier flags. Flags
    /// with [`PropHint::RENDER`] notify the
    /// [redraw trigger](Self::set_redraw_trigger).
    pub fn mark(&mut self, node: NodeKey, flags: PropHint) {
        if flags.is_empty() {
            return;
        }

        *self.changes.entry(node).or_default() |= flags;
        if flags.contains(PropHint::RENDER)
            && let Some(redraw) = self.redraw
        {
            redraw.notify();
        }
    }

    /// Append `node` to `parent`, recording the change of the children of
    /// its old and new parents. Returns whether it was appended.
    pub fn append(&mut self, parent: NodeKey, node: NodeKey) -> bool {
        if let Some(old) = self.ui.append(parent, node)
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

    /// Move `node` after the attached node `target`, recording the change
    /// of the children of its old and new parents. Returns whether it was
    /// moved.
    pub fn insert_after(&mut self, target: NodeKey, node: NodeKey) -> bool {
        let Some(parent) = self.ui.parent(target) else {
            return false;
        };
        if self.ui.next_sibling(target) == Some(node) {
            return true;
        }

        if let Some(old) = self.ui.after(target, node)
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

    /// Set a prop of an existing node, recording the flags
    /// [`ReactiveProp::hint`] gives for `prop` and its current value, if any.
    /// Returns whether the prop changed: values equal to the current one and
    /// missing or reserved nodes are ignored.
    pub fn set_prop<P: ReactiveProp>(&mut self, node: NodeKey, prop: P) -> bool {
        let hint = match self.ui.props(node) {
            None => return false,
            Some(props) => match props.get::<P>() {
                Some(current) if *current == prop => return false,
                old => prop.hint(old.as_deref()),
            },
        };

        self.ui.set_props(node, (prop,));
        self.mark(node, hint);

        true
    }
}
