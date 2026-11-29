//! Lists of components built from the items of a signal.

use std::{cell::RefCell, fmt, rc::Rc};

use comet_reactivity::{cx::UiCx, region::Region};
use comet_tree::node::NodeKey;
use reactive_graph::{
    effect::RenderEffect,
    owner::Owner,
    signal::{ReadSignal, RwSignal},
    traits::{Get, GetUntracked, Set},
    wrappers::read::Signal,
};

use crate::common::{build_owned, keep};

/// The component of an item of an [`index`]: called with the item and a
/// signal of its position in the list, it builds the item's node.
///
/// Created from any `Fn(&UiCx, T, ReadSignal<usize>) -> NodeKey` closure.
pub struct ItemFn<T: 'static>(Rc<ItemFnInner<T>>);

type ItemFnInner<T> = dyn Fn(&UiCx, T, ReadSignal<usize>) -> NodeKey;

impl<T, F> From<F> for ItemFn<T>
where
    F: Fn(&UiCx, T, ReadSignal<usize>) -> NodeKey + 'static,
{
    fn from(f: F) -> Self {
        Self(Rc::new(f))
    }
}

impl<T> fmt::Debug for ItemFn<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("ItemFn").finish_non_exhaustive()
    }
}

/// A built item.
struct Entry<T> {
    item: T,
    node: NodeKey,
    owner: Owner,
    index: RwSignal<usize>,
}

/// A node for each item of `each`, built by `children`, in the order of the
/// items, in place of the returned view.
///
/// When `each` changes, the node of an item equal to an item of the earlier
/// list is reused, moved to its new position, with its position signal
/// updated; nodes of the other new items are built, each under its own
/// owner, and those of the removed items deleted, their owners cleaned
/// up. Equal items are matched in order. Components are built without
/// tracking the signals they read.
///
/// Returns a view to place among the children of a node, holding the
/// initial nodes between two invisible markers: see [`Region`].
#[bon::builder(finish_fn = build)]
pub fn index<T>(
    #[builder(start_fn)] cx: &UiCx,
    #[builder(into)] each: Signal<Vec<T>>,
    /// Builds the node of an item.
    #[builder(into)]
    children: ItemFn<T>,
) -> Vec<NodeKey>
where
    T: Clone + PartialEq + Send + Sync + 'static,
{
    let region = cx.region();
    let cx = cx.clone();
    let initial = Rc::new(RefCell::new(Vec::new()));

    let effect = RenderEffect::new({
        let (region, initial) = (region.clone(), initial.clone());
        let mut entries: Vec<Entry<T>> = Vec::new();
        let mut first = true;

        move |_: Option<()>| {
            let items = each.get();
            entries = reconcile(&cx, &children, std::mem::take(&mut entries), items);
            let nodes: Vec<NodeKey> = entries.iter().map(|entry| entry.node).collect();

            if std::mem::take(&mut first) {
                *initial.borrow_mut() = nodes;
            } else {
                arrange(&region, nodes);
            }
        }
    });
    keep(effect);

    region.view(initial.take())
}

/// The entries of `items`, reusing equal items of `old` and building the
/// others. Old entries left over are deleted.
fn reconcile<T>(cx: &UiCx, children: &ItemFn<T>, old: Vec<Entry<T>>, items: Vec<T>) -> Vec<Entry<T>>
where
    T: Clone + PartialEq + Send + Sync + 'static,
{
    let mut old: Vec<Option<Entry<T>>> = old.into_iter().map(Some).collect();
    let mut entries = Vec::with_capacity(items.len());

    for (position, item) in items.into_iter().enumerate() {
        let same =
            |entry: &Option<Entry<T>>| entry.as_ref().is_some_and(|entry| entry.item == item);
        // Unchanged positions first, then any equal item.
        let found = if old.get(position).is_some_and(same) {
            Some(position)
        } else {
            old.iter().position(same)
        };

        match found.and_then(|found| old[found].take()) {
            Some(entry) => {
                if entry.index.get_untracked() != position {
                    entry.index.set(position);
                }
                entries.push(entry);
            }
            None => {
                let mut index = None;
                let (owner, node) = build_owned(cx, |cx| {
                    // Created under the item's owner, to go with it.
                    let signal = RwSignal::new(position);
                    index = Some(signal);
                    (children.0)(cx, item.clone(), signal.read_only())
                });

                entries.push(Entry {
                    item,
                    node: node[0],
                    owner,
                    index: index.expect("the item is built"),
                });
            }
        }
    }

    for entry in old.into_iter().flatten() {
        cx.tree().borrow_mut().delete(entry.node);
        entry.owner.cleanup();
    }

    entries
}

/// Put `nodes` in order between the markers of `region`, moving them only
/// when the order changed.
fn arrange(region: &Region, nodes: Vec<NodeKey>) {
    if region.content() != nodes {
        region.push(nodes);
    }
}
