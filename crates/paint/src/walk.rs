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
//!
//! Finding the stacking contexts in a stacking context searches every
//! fragment painting in it. [`PaintWalker::walk_reusing`] keeps what it
//! found for the next walk, and searches again only the stacking contexts
//! whose items changed.

use std::collections::HashMap;

use comet_geom::AutoValue;
use comet_layout::fragment::{
    BoxFragmentKey, FragmentRef, inline::InlineItemKind, tree::FragmentTree,
};
use comet_prelayout::{
    dirty::{DirtyFlags, DirtyMap},
    input::{LayoutInputKey, tree::LayoutInputTree},
};
use comet_prepaint::fragment::{BoxRole, for_each_paint_child, paint_props, part_of_piece};
use comet_tree::ui::Ui;

use crate::{resolve::sets_chunk_styles, style::ZIndex};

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
    /// Stacking contexts found in each stacking context by the walks
    /// reusing them, sorted, with the number of the last walk reaching it.
    found: HashMap<FragmentRef, Found>,
    /// Number of the current walk reusing [`Self::found`].
    pass: u32,
}

/// The stacking contexts found in a stacking context.
#[derive(Debug, Default)]
struct Found {
    /// The last walk reaching the stacking context.
    pass: u32,
    /// Its stacking contexts with their z index, sorted as they paint.
    contexts: Vec<(i32, FragmentRef)>,
}

impl PaintWalker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Walk the fragments of `fragments` from the box `start`, reading the
    /// [`ZIndex`] of their nodes from `ui`. `inputs` is the input tree
    /// `fragments` were built from. The walk is empty if `start` is missing.
    ///
    /// Forgets the stacking contexts kept by [`Self::walk_reusing`].
    pub fn walk<'a>(
        &'a mut self,
        ui: &'a Ui,
        inputs: &'a LayoutInputTree,
        fragments: &'a FragmentTree,
        start: BoxFragmentKey,
    ) -> PaintWalk<'a> {
        self.found.clear();
        self.start(ui, inputs, fragments, None, start)
    }

    /// Walk like [`Self::walk`], reusing the stacking contexts found in each
    /// stacking context by the last walk of this walker, unless `dirty`
    /// marks the item of its root or one below with [`DirtyFlags::PAINT`]:
    /// changes since that walk, of the same fragment tree from the same
    /// `start`. Fragments are added, moved or removed, and z indices or
    /// grouping styles change, only along such items.
    ///
    /// Stacking contexts the walk does not reach, such as those inside
    /// skipped children, are forgotten.
    pub fn walk_reusing<'a>(
        &'a mut self,
        ui: &'a Ui,
        inputs: &'a LayoutInputTree,
        fragments: &'a FragmentTree,
        dirty: &'a DirtyMap,
        start: BoxFragmentKey,
    ) -> PaintWalk<'a> {
        let pass = self.pass;
        self.found.retain(|_, found| found.pass == pass);
        self.pass = pass.wrapping_add(1);
        self.start(ui, inputs, fragments, Some(dirty), start)
    }

    fn start<'a>(
        &'a mut self,
        ui: &'a Ui,
        inputs: &'a LayoutInputTree,
        fragments: &'a FragmentTree,
        dirty: Option<&'a DirtyMap>,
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
            dirty,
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
    /// Changes since the last walk, when reusing the stacking contexts it
    /// found.
    dirty: Option<&'a DirtyMap>,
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

        let pass = walker.pass;
        let reused = self.dirty.is_some_and(|dirty| {
            let clean = source_item(fragments, root).is_some_and(|item| {
                let entry = dirty.entry(item);
                !(entry.flags | entry.child_bits).contains(DirtyFlags::PAINT)
            });
            let found = walker.found.get_mut(&root).filter(|_| clean);
            if let Some(found) = &found {
                walker.contexts.clone_from(&found.contexts);
            }
            found.map(|found| found.pass = pass).is_some()
        });

        if !reused {
            // Find its stacking contexts in paint order, not descending into
            // them: children pop in paint order, before the rest of their
            // parent.
            walker.contexts.clear();
            walker.search.clear();
            push_reversed(fragments, root, &mut walker.search);
            while let Some(fragment) = walker.search.pop() {
                match stacking(ui, inputs, fragments, fragment) {
                    Stacking::Context(z_index) => walker.contexts.push((z_index, fragment)),
                    // Paints in flow, holding its own stacking contexts.
                    Stacking::Group => {}
                    Stacking::Flow => push_reversed(fragments, fragment, &mut walker.search),
                }
            }
            // Stable, keeping paint order at the same z index.
            walker.contexts.sort_by_key(|&(z_index, _)| z_index);

            if self.dirty.is_some() {
                let found = walker.found.entry(root).or_default();
                found.pass = pass;
                found.contexts.clone_from(&walker.contexts);
            }
        }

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
                    match stacking(self.ui, self.inputs, self.fragments, fragment) {
                        // Painted by the stacking context holding it.
                        Stacking::Context(_) => continue,
                        Stacking::Group => self.push_context(fragment),
                        Stacking::Flow => self.push_flow(fragment),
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

/// How a fragment stacks in the stacking context holding it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stacking {
    /// It paints in flow, and its stacking contexts are those of the
    /// stacking context holding it.
    Flow,
    /// It opens a [`Fragment`](crate::buffer::PaintChunkType::Fragment)
    /// chunk with an auto z index: it paints in flow, holding its own
    /// stacking contexts.
    Group,
    /// It starts a stacking context with this z index: a principal box or a
    /// piece of an inline element whose node sets one.
    Context(i32),
}

/// How `fragment` stacks, reading the props of its item once.
fn stacking(
    ui: &Ui,
    inputs: &LayoutInputTree,
    fragments: &FragmentTree,
    fragment: FragmentRef,
) -> Stacking {
    // The item, whether it can set a z index, and whether it can open a
    // fragment chunk, transformed or not.
    let (source, stacks, chunk) = match fragment {
        FragmentRef::Box(key) => match fragments.get(key) {
            Some(fragment) if BoxRole::of(fragment).is_principal() => {
                (fragment.source, true, Some(true))
            }
            _ => return Stacking::Flow,
        },
        FragmentRef::Inline { owner, index } => {
            let Some(item) = fragments
                .inline_layout(owner)
                .and_then(|layout| layout.items.get(index as usize))
            else {
                return Stacking::Flow;
            };
            let stacks = matches!(item.kind, InlineItemKind::Box { .. });
            let piece = part_of_piece(fragments, fragment).is_some();
            if !stacks && !piece {
                return Stacking::Flow;
            }

            (item.source, stacks, piece.then_some(false))
        }
    };
    let Some(props) = paint_props(ui, inputs, source) else {
        return Stacking::Flow;
    };

    if stacks && let AutoValue::Value(z_index) = props.get_or_default::<ZIndex>().0 {
        return Stacking::Context(z_index);
    }
    match chunk {
        Some(transformable) if sets_chunk_styles(props, transformable) => Stacking::Group,
        _ => Stacking::Flow,
    }
}

/// The item a fragment paints.
fn source_item(fragments: &FragmentTree, fragment: FragmentRef) -> Option<LayoutInputKey> {
    match fragment {
        FragmentRef::Box(key) => Some(fragments.get(key)?.source),
        FragmentRef::Inline { owner, index } => Some(
            fragments
                .inline_layout(owner)?
                .items
                .get(index as usize)?
                .source,
        ),
    }
}

/// Push the paint children of `fragment` onto `stack` in reverse, so they
/// pop in paint order.
fn push_reversed(fragments: &FragmentTree, fragment: FragmentRef, stack: &mut Vec<FragmentRef>) {
    let start = stack.len();
    for_each_paint_child(fragments, fragment, |child| stack.push(child));
    stack[start..].reverse();
}
