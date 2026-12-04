//! Animations moving on a window's frames.
//!
//! An animation is always bound to a node: on each frame while it runs, its
//! handler gets the time since its previous frame, then the node is marked
//! with [`PropHint::FRAME`], asking the window for the next frame. The mark
//! invalidates nothing: what the handler changes, such as a transform
//! composited again or a background painted again, marks what it needs on
//! its own. Frames continue while any animation runs, and stop once none
//! does.

use core::time::Duration;
use std::rc::Rc;

use comet_reactivity::{cx::UiCx, prop::PropHint};
use comet_tree::node::NodeKey;
use reactive_graph::{
    effect::RenderEffect,
    graph::untrack,
    owner::{StoredValue, use_context},
    signal::ReadSignal,
    traits::Get,
    wrappers::read::Signal,
};

/// Time of the frame being drawn, since the window opened, provided as
/// context by the window.
#[derive(Clone, Copy)]
pub(crate) struct FrameClock(pub ReadSignal<Duration>);

/// Call `handler` on every frame of the current window, with the time since
/// its previous call, zero on the first, and mark `node` with
/// [`PropHint::FRAME`], which asks for the next frame. Frames are drawn
/// continuously while it runs.
///
/// It runs until the current owner is cleaned up, such as when its
/// component is removed. Does nothing outside a window.
pub fn animate(cx: &UiCx, node: NodeKey, handler: impl FnMut(Duration) + 'static) {
    animate_while(cx, node, true, handler);
}

/// Like [`animate`], but only while `active` is true, so frames stop once
/// nothing animates. The time since the previous call is zero again on the
/// first frame after it becomes active.
pub fn animate_while(
    cx: &UiCx,
    node: NodeKey,
    active: impl Into<Signal<bool>>,
    mut handler: impl FnMut(Duration) + 'static,
) {
    let Some(FrameClock(time)) = use_context::<FrameClock>() else {
        return;
    };
    let active = active.into();
    let tree = Rc::downgrade(cx.tree());

    let effect = RenderEffect::new(move |last: Option<Option<Duration>>| {
        if !active.get() {
            return None;
        }
        let time = time.get();
        let delta = last
            .flatten()
            .map_or(Duration::ZERO, |last| time.saturating_sub(last));

        untrack(|| handler(delta));
        // Asks for the next frame, invalidating nothing.
        if let Some(tree) = tree.upgrade()
            && let Ok(mut tree) = tree.try_borrow_mut()
        {
            tree.mark(node, PropHint::FRAME);
        }

        Some(time)
    });
    // Kept until the owner is cleaned up.
    StoredValue::new_local(effect);
}
