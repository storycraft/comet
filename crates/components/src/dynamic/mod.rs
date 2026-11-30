//! Attaching a node chosen by a signal.

use comet_reactivity::cx::UiCx;
use comet_tree::node::NodeKey;
use reactive_graph::{effect::RenderEffect, traits::Get, wrappers::read::Signal};

use crate::common::keep;

/// The node `node` holds, attached appended to the parent of `cx`, or nothing
/// while it holds `None`.
///
/// The nodes are built by the caller, usually
/// [detached](comet_reactivity::cx::NodeBuild::build), and only moved here: a
/// node replaced by another one is detached, not deleted, so it keeps its
/// state and can be attached again later, here or elsewhere. Its owner is
/// the caller's to clean up.
///
/// The node is kept between two invisible markers: see
/// [`Region`](comet_reactivity::region::Region).
#[bon::builder(finish_fn = build)]
pub fn dynamic(#[builder(start_fn)] cx: &UiCx, #[builder(into)] node: Signal<Option<NodeKey>>) {
    let region = cx.region();

    let effect = RenderEffect::new(move |attached: Option<Option<NodeKey>>| {
        let next = node.get();
        if attached != Some(next) {
            region.take();
            region.push(next);
        }
        next
    });
    keep(effect);
}
