//! Showing content while a condition holds.

use comet_reactivity::cx::UiCx;
use reactive_graph::{effect::RenderEffect, traits::Get, wrappers::read::Signal};

use crate::common::{Branch, ViewFn, keep};

/// The nodes of `children` while `when` is true, or else of `fallback`, if
/// any, built appended to the parent of `cx`.
///
/// Each time `when` changes, the content shown is deleted, its owner
/// cleaned up with its signals and handlers, and the other content built
/// again under a new owner. Content is built without tracking the signals
/// it reads, so only `when` decides when it is built.
///
/// The content is kept between two invisible markers: see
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
) {
    let mut branch = Branch::new(cx);

    let effect = RenderEffect::new(move |shown: Option<bool>| {
        let show = when.get();
        if shown == Some(show) {
            return show;
        }

        let content = if show {
            Some(&children)
        } else {
            fallback.as_ref()
        };
        match content {
            Some(content) => branch.replace(|cx| content.call(cx)),
            None => branch.clear(),
        }
        show
    });
    keep(effect);
}
