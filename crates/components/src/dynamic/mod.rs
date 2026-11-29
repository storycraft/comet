//! Attaching a node chosen by a signal.

use std::{cell::RefCell, rc::Rc};

use comet_reactivity::cx::UiCx;
use comet_tree::node::NodeKey;
use reactive_graph::{effect::RenderEffect, traits::Get, wrappers::read::Signal};

use crate::common::keep;

/// The node `node` holds, attached in place of the returned view, or
/// nothing while it holds `None`.
///
/// The nodes are built by the caller, usually detached, and only moved
/// here: a node replaced by another one is detached, not deleted, so it
/// keeps its state and can be attached again later, here or elsewhere.
/// Its owner is the caller's to clean up.
///
/// Returns a view to place among the children of a node, holding the
/// initial node between two invisible markers: see
/// [`Region`](comet_reactivity::region::Region).
#[bon::builder(finish_fn = build)]
pub fn dynamic(
    #[builder(start_fn)] cx: &UiCx,
    #[builder(into)] node: Signal<Option<NodeKey>>,
) -> Vec<NodeKey> {
    let region = cx.region();
    let initial = Rc::new(RefCell::new(None));

    let effect = RenderEffect::new({
        let (region, initial) = (region.clone(), initial.clone());
        move |attached: Option<Option<NodeKey>>| {
            let next = node.get();
            match attached {
                None => *initial.borrow_mut() = next,
                Some(current) if current == next => {}
                Some(_) => {
                    region.take();
                    region.push(next);
                }
            }
            next
        }
    });
    keep(effect);

    region.view(initial.take())
}
