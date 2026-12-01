//! Links.

use comet_accesskit::reactivity::AxStyled;
use comet_geometry::{AutoValue, unit::*};
use comet_layout::style::bx;
use comet_reactivity::{
    cx::{NodeBuild, UiCx},
    style::Styled,
};
use comet_shell::event::{ClickEvent, Handler};
use comet_tree::node::NodeKey;
use reactive_graph::{traits::Get, wrappers::read::Signal};

use crate::{
    common::palette::{self},
    common::{Track, activatable, emit, fade, focus_ring, interaction},
};

/// An inline link showing `text`, tinted while hovered, calling
/// `on_click` when clicked, or activated with Enter or Space while focused.
///
/// Comet opens nothing by itself: `on_click` decides what following the
/// link does.
#[bon::builder(finish_fn = build)]
pub fn link<'a>(
    #[builder(start_fn)] cx: &'a UiCx,
    /// Styles the root node, after the component's own styles.
    #[builder(finish_fn)]
    style: impl for<'b> FnOnce(NodeBuild<'b>) -> NodeBuild<'b>,
    #[builder(into)] text: Signal<String>,
    on_click: Option<Handler<ClickEvent>>,
) -> NodeKey {
    let node = cx.div();
    let node = node.role(accesskit::Role::Link);
    let (node, state) = interaction(node, Track::HOVER_FOCUS);
    let node = activatable(node, Signal::default(), move |cx, event| {
        emit(&on_click, cx, event)
    });
    let node = focus_ring(node, state.focused);
    let (color, hover) = (palette::LINK, palette::LINK_HOVER);

    let node = style(
        node.display_outer(bx::DisplayOuter::Inline)
            .color({
                let fill = fade(move || if state.hovered.get() { hover } else { color });
                Signal::derive(move || AutoValue::Value(fill.get()))
            })
            .border_radius(all(px(3)))
            .background(fade(move || {
                if state.hovered.get() {
                    palette::LINK_TINT
                } else {
                    peniko::Color::TRANSPARENT
                }
            })),
    );
    let node_key = node.append();
    let cx = &cx.within(node_key);
    cx.text_with(move || text.get()).append();
    node_key
}
