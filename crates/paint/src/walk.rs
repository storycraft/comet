//! Walking the fragments of a fragment tree in the order they paint in.
//!
//! A [`PaintWalker`] walks the paint order tree of
//! [`comet_prepaint::fragment`] from a box fragment, stepping into and out
//! of every fragment it paints, see [`PaintStep`]. Inline part boxes are not
//! stepped into: they decorate the piece of the inline element holding them,
//! see [`part_of_piece`](comet_prepaint::fragment::part_of_piece).
//!
//! Fragments whose item sets a [`ZIndex`] other than auto
//! start a stacking context, like positioned boxes with a z index in CSS:
//! principal boxes, and pieces of inline elements. So do fragments opening a
//! [`Fragment`](crate::buffer::PaintChunkType::Fragment) chunk, setting a
//! transform, an opacity, a filter, a backdrop filter, a blend mode or a
//! [`Layer`](crate::style::Layer), but with an auto z index they keep their
//! place in the paint order of their parent: they only hold the stacking
//! contexts below them, which paint inside their group instead of escaping
//! it. The starting box always starts one, whatever its z index. A stacking
//! context paints:
//!
//! 1. its root fragment,
//! 2. the stacking contexts in it with a negative z index,
//! 3. the rest of its fragments in paint order,
//! 4. the stacking contexts in it with a z index of 0 or more.
//!
//! Its stacking contexts are the fragments setting a z index below its root,
//! except those inside another stacking context below it. They paint in
//! ascending z index, and in paint order at the same z index. A stacking
//! context paints whole at its place, out of the subtree of its paint
//! parent: it steps out of its parent before it steps in, so the painter
//! applies what its ancestors apply, such as clips, on its own.

use comet_geom::AutoValue;
use comet_layout::fragment::{
    BoxFragmentKey, FragmentRef, inline::InlineItemKind, tree::FragmentTree,
};
use comet_prelayout::input::tree::LayoutInputTree;
use comet_prepaint::fragment::{BoxRole, for_each_paint_child, paint_props};
use comet_tree::ui::Ui;

use crate::{resolve::opens_fragment, style::ZIndex};

/// A step of a [`PaintWalk`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PaintStep {
    /// Into a fragment: paint what it paints behind its children, such as
    /// its background and border, then the steps until its
    /// [`Leave`](Self::Leave).
    Enter(FragmentRef),
    /// Out of a fragment, once all its children painted.
    Leave(FragmentRef),
}

impl PaintStep {
    /// The fragment stepped into or out of.
    pub const fn fragment(self) -> FragmentRef {
        match self {
            Self::Enter(fragment) | Self::Leave(fragment) => fragment,
        }
    }
}

/// What is left to do on the walk, as a stack popping from the end.
#[derive(Debug, Clone, Copy)]
enum Task {
    /// Paint a stacking context: its root, then the stacking contexts in it,
    /// sorted around its other fragments.
    Context(FragmentRef),
    /// Paint a fragment in the paint order of its stacking context, unless
    /// it starts a stacking context with a z index of its own. One starting
    /// a stacking context with an auto z index paints it here.
    Flow(FragmentRef),
    /// Step out of a fragment.
    Leave(FragmentRef),
}

/// Walks fragment trees in paint order, keeping its buffers between walks.
///
/// Keep it to walk again without allocating: [`Self::walk`] borrows it for
/// one walk.
///
/// ```ignore
/// let mut walker = PaintWalker::new();
/// let mut walk = walker.walk(&ui, &inputs, &fragments, root);
/// while let Some(step) = walk.next() {
///     match step {
///         PaintStep::Enter(fragment) if !visible(fragment) => walk.skip_children(),
///         PaintStep::Enter(fragment) => paint(fragment),
///         PaintStep::Leave(fragment) => finish(fragment),
///     }
/// }
/// ```
#[derive(Debug, Default)]
pub struct PaintWalker {
    tasks: Vec<Task>,
    /// Stacking contexts of the context being entered, with their z index.
    contexts: Vec<(i32, FragmentRef)>,
    /// Fragments left to search for stacking contexts.
    search: Vec<FragmentRef>,
}

impl PaintWalker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Walk the fragments of `fragments` from the box `start`, reading the
    /// [`ZIndex`] of their nodes from `ui`. `inputs` is the input tree
    /// `fragments` were built from. The walk is empty if `start` is missing.
    pub fn walk<'a>(
        &'a mut self,
        ui: &'a Ui,
        inputs: &'a LayoutInputTree,
        fragments: &'a FragmentTree,
        start: BoxFragmentKey,
    ) -> PaintWalk<'a> {
        self.tasks.clear();
        if fragments.get(start).is_some() {
            self.tasks.push(Task::Context(FragmentRef::Box(start)));
        }

        PaintWalk {
            walker: self,
            ui,
            inputs,
            fragments,
            entered: false,
        }
    }
}

/// One walk of a [`PaintWalker`], iterating its [`PaintStep`]s.
pub struct PaintWalk<'a> {
    walker: &'a mut PaintWalker,
    ui: &'a Ui,
    inputs: &'a LayoutInputTree,
    fragments: &'a FragmentTree,
    /// Whether the last step stepped into a fragment, for
    /// [`Self::skip_children`].
    entered: bool,
}

impl PaintWalk<'_> {
    /// Skip what is left inside the fragment last stepped into: the next step
    /// steps out of it. Its stacking contexts are skipped too when it is the
    /// root of one, but not when it only holds them in paint order: they paint
    /// apart from it.
    ///
    /// Does nothing if the last step stepped out of a fragment.
    pub fn skip_children(&mut self) {
        // Entering pushes the leave step under its children, and children
        // push their own leave steps only once entered.
        if !std::mem::take(&mut self.entered) {
            return;
        }

        while let Some(Task::Context(_) | Task::Flow(_)) = self.walker.tasks.last() {
            self.walker.tasks.pop();
        }
    }

    /// Push the tasks painting the stacking context of `root`, after its
    /// root: its negative stacking contexts, its paint children, its other
    /// stacking contexts, then the step out of it.
    fn push_context(&mut self, root: FragmentRef) {
        let (ui, inputs, fragments) = (self.ui, self.inputs, self.fragments);
        let walker = &mut *self.walker;

        // Find its stacking contexts in paint order, not descending into
        // them: children pop in paint order, before the rest of their parent.
        walker.contexts.clear();
        walker.search.clear();
        push_reversed(fragments, root, &mut walker.search);
        while let Some(fragment) = walker.search.pop() {
            match z_index(ui, inputs, fragments, fragment) {
                Some(z_index) => walker.contexts.push((z_index, fragment)),
                // Paints in flow, holding its own stacking contexts.
                None if opens_fragment(ui, inputs, fragments, fragment) => {}
                None => push_reversed(fragments, fragment, &mut walker.search),
            }
        }
        // Stable, keeping paint order at the same z index.
        walker.contexts.sort_by_key(|&(z_index, _)| z_index);
        let split = walker.contexts.partition_point(|&(z_index, _)| z_index < 0);
        let (negative, positive) = walker.contexts.split_at(split);

        let tasks = &mut walker.tasks;
        tasks.push(Task::Leave(root));
        tasks.extend(
            positive
                .iter()
                .rev()
                .map(|&(_, context)| Task::Context(context)),
        );
        let start = tasks.len();
        for_each_paint_child(fragments, root, |child| tasks.push(Task::Flow(child)));
        tasks[start..].reverse();
        tasks.extend(
            negative
                .iter()
                .rev()
                .map(|&(_, context)| Task::Context(context)),
        );
    }

    /// Push the tasks painting `fragment` in paint order, after it: its
    /// paint children, then the step out of it.
    fn push_flow(&mut self, fragment: FragmentRef) {
        let tasks = &mut self.walker.tasks;
        tasks.push(Task::Leave(fragment));
        let start = tasks.len();
        for_each_paint_child(self.fragments, fragment, |child| {
            tasks.push(Task::Flow(child))
        });
        tasks[start..].reverse();
    }
}

impl Iterator for PaintWalk<'_> {
    type Item = PaintStep;

    fn next(&mut self) -> Option<PaintStep> {
        loop {
            match self.walker.tasks.pop()? {
                Task::Context(root) => {
                    self.push_context(root);
                    self.entered = true;
                    return Some(PaintStep::Enter(root));
                }
                Task::Flow(fragment) => {
                    // Painted by the stacking context holding it.
                    if z_index(self.ui, self.inputs, self.fragments, fragment).is_some() {
                        continue;
                    }

                    if opens_fragment(self.ui, self.inputs, self.fragments, fragment) {
                        self.push_context(fragment);
                    } else {
                        self.push_flow(fragment);
                    }
                    self.entered = true;
                    return Some(PaintStep::Enter(fragment));
                }
                Task::Leave(fragment) => {
                    self.entered = false;
                    return Some(PaintStep::Leave(fragment));
                }
            }
        }
    }
}

/// The z index of `fragment`, if it starts a stacking context: a principal
/// box or a piece of an inline element whose node sets one.
fn z_index(
    ui: &Ui,
    inputs: &LayoutInputTree,
    fragments: &FragmentTree,
    fragment: FragmentRef,
) -> Option<i32> {
    let source = match fragment {
        FragmentRef::Box(key) => {
            let fragment = fragments.get(key)?;
            if !BoxRole::of(fragment).is_principal() {
                return None;
            }

            fragment.source
        }
        FragmentRef::Inline { owner, index } => {
            let item = fragments.inline_layout(owner)?.items.get(index as usize)?;
            if !matches!(item.kind, InlineItemKind::Box { .. }) {
                return None;
            }

            item.source
        }
    };

    match paint_props(ui, inputs, source)?
        .get_or_default::<ZIndex>()
        .0
    {
        AutoValue::Value(z_index) => Some(z_index),
        AutoValue::Auto => None,
    }
}

/// Push the paint children of `fragment` onto `stack` in reverse, so they
/// pop in paint order.
fn push_reversed(fragments: &FragmentTree, fragment: FragmentRef, stack: &mut Vec<FragmentRef>) {
    let start = stack.len();
    for_each_paint_child(fragments, fragment, |child| stack.push(child));
    stack[start..].reverse();
}
