//! Showing content while a condition holds.

use std::{cell::RefCell, rc::Rc};

use comet_reactivity::cx::UiCx;
use comet_tree::node::NodeKey;
use reactive_graph::{effect::RenderEffect, traits::Get, wrappers::read::Signal};

use crate::common::{Branch, ViewFn, keep};

/// The view of `children` while `when` is true, or else of `fallback`, if
/// any, in place of the returned view.
///
/// Each time `when` changes, the content shown is deleted, its owner
/// cleaned up with its signals and handlers, and the other content built
/// again under a new owner. Content is built without tracking the signals
/// it reads, so only `when` decides when it is built.
///
/// Returns a view to place among the children of a node, holding the
/// initial content between two invisible markers: see
/// [`Region`](comet_reactivity::region::Region).
#[bon::builder(finish_fn = build)]
pub fn show(
    #[builder(start_fn)] cx: &UiCx,
    #[builder(into)] when: Signal<bool>,
    /// Content shown while `when` is true.
    #[builder(into)]
    children: ViewFn,
    /// Content shown while `when` is false.
    #[builder(into)]
    fallback: Option<ViewFn>,
) -> Vec<NodeKey> {
    let region = cx.region();
    let mut branch = Branch::new(cx);
    let initial = Rc::new(RefCell::new(Vec::new()));

    let effect = RenderEffect::new({
        let (region, initial) = (region.clone(), initial.clone());
        move |shown: Option<bool>| {
            let show = when.get();
            if shown == Some(show) {
                return show;
            }

            if shown.is_some() {
                region.clear();
            }
            let content = if show {
                Some(&children)
            } else {
                fallback.as_ref()
            };
            let nodes = match content {
                Some(content) => branch.build(|cx| content.call(cx)),
                None => {
                    branch.dispose();
                    Vec::new()
                }
            };

            if shown.is_none() {
                *initial.borrow_mut() = nodes;
            } else {
                region.push(nodes);
            }
            show
        }
    });
    keep(effect);

    region.view(initial.take())
}
