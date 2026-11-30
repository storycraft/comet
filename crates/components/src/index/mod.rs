//! Lists of components built from the items of a signal.

use std::{fmt, rc::Rc};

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
/// signal of its position in the list, it builds the item's nodes.
///
/// Created from any `Fn(&UiCx, T, ReadSignal<usize>)` closure; the value it
/// returns is dropped.
pub struct ItemFn<T: 'static>(Rc<ItemFnInner<T>>);

type ItemFnInner<T> = dyn Fn(&UiCx, T, ReadSignal<usize>);

impl<T, F, R> From<F> for ItemFn<T>
where
    F: Fn(&UiCx, T, ReadSignal<usize>) -> R + 'static,
{
    fn from(f: F) -> Self {
        Self(Rc::new(move |cx, item, index| {
            f(cx, item, index);
        }))
    }
}

impl<T> fmt::Debug for ItemFn<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("ItemFn").finish_non_exhaustive()
    }
}

/// A built item, its nodes in a region of their own.
struct Entry<T> {
    item: T,
    region: Region,
    owner: Owner,
    index: RwSignal<usize>,
}

/// The nodes of each item of `each`, built by `children`, in the order of
/// the items, appended to the parent of `cx`.
///
/// When `each` changes, the nodes of an item equal to an item of the
/// earlier list are reused, moved to their new position, with their
/// position signal updated; nodes of the other new items are built, each
/// under its own owner, and those of the removed items deleted, their
/// owners cleaned up. Equal items are matched in order. Components are
/// built without tracking the signals they read.
///
/// The list and each of its items are kept between two invisible markers:
/// see [`Region`].
#[bon::builder(finish_fn = build)]
pub fn index<T>(
    #[builder(start_fn)] cx: &UiCx,
    #[builder(into)] each: Signal<Vec<T>>,
    /// Builds the nodes of an item.
    #[builder(into)]
    children: ItemFn<T>,
) where
    T: Clone + PartialEq + Send + Sync + 'static,
{
    let region = cx.region();
    let cx = cx.clone();
    let mut entries: Vec<Entry<T>> = Vec::new();

    let effect = RenderEffect::new(move |_: Option<()>| {
        let items = each.get();
        entries = reconcile(&cx, &region, &children, std::mem::take(&mut entries), items);
        arrange(&region, &entries);
    });
    keep(effect);
}

/// The entries of `items`, reusing equal items of `old` and building the
/// others at the end of `list`. Old entries left over are deleted.
fn reconcile<T>(
    cx: &UiCx,
    list: &Region,
    children: &ItemFn<T>,
    old: Vec<Entry<T>>,
    items: Vec<T>,
) -> Vec<Entry<T>>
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
                let region = list.build(cx, |cx| cx.region());
                let (owner, index) = build_owned(cx, |cx| {
                    // Created under the item's owner, to go with it.
                    let index = RwSignal::new(position);
                    region.build(cx, |cx| (children.0)(cx, item.clone(), index.read_only()));
                    index
                });

                entries.push(Entry {
                    item,
                    region,
                    owner,
                    index,
                });
            }
        }
    }

    for entry in old.into_iter().flatten() {
        entry.region.clear();
        let mut tree = cx.tree().borrow_mut();
        tree.delete(entry.region.start());
        tree.delete(entry.region.end());
        drop(tree);
        entry.owner.cleanup();
    }

    entries
}

/// Put the nodes of `entries` in order between the markers of `region`,
/// moving them only when the order changed.
fn arrange<T>(region: &Region, entries: &[Entry<T>]) {
    let nodes: Vec<NodeKey> = entries
        .iter()
        .flat_map(|entry| {
            let region = &entry.region;
            std::iter::once(region.start())
                .chain(region.content())
                .chain(std::iter::once(region.end()))
        })
        .collect();

    if region.content() != nodes {
        region.push(nodes);
    }
}
