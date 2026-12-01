//! Buttons.

use comet_accesskit::reactivity::AxStyled;
use comet_geometry::{AutoValue, unit::*};
use comet_layout::style::bx;
use comet_reactivity::{
    cx::{NodeBuild, UiCx},
    style::{FlexStyled, Styled},
};
use comet_shell::event::{ClickEvent, Handler};
use comet_tree::node::NodeKey;
use reactive_graph::{traits::Get, wrappers::read::Signal};

use crate::{
    common::palette::{self, solid},
    common::{Track, activatable, emit, fade, focus_ring, interaction, mark_disabled},
};

/// A button showing an optional `icon` before its `label`, calling
/// `on_click` when clicked, or activated with Enter or Space while focused.
///
/// The node is laid out as an inline flex container, centering its
/// content. Its fill follows the hover and press, with a ring while
/// focused.
#[bon::builder(finish_fn = build)]
pub fn button<'a>(
    #[builder(start_fn)] cx: &'a UiCx,
    /// Styles the root node, after the component's own styles.
    #[builder(finish_fn)]
    style: impl for<'b> FnOnce(NodeBuild<'b>) -> NodeBuild<'b>,
    /// Text of the button.
    #[builder(into)]
    label: Option<Signal<String>>,
    /// A node shown before the label, such as an [`svg`](crate::svg),
    /// built by the caller, usually
    /// [detached](comet_reactivity::cx::NodeBuild::build), and moved into the
    /// button.
    icon: Option<NodeKey>,
    /// Ignore activations, faded.
    #[builder(into, default)]
    disabled: Signal<bool>,
    on_click: Option<Handler<ClickEvent>>,
) -> NodeKey {
    let node = cx.div();
    let node = node.role(accesskit::Role::Button);
    let (node, state) = interaction(node, Track::ALL);
    let node = activatable(node, disabled, move |cx, event| emit(&on_click, cx, event));
    let node = focus_ring(node, state.focused);
    let node = mark_disabled(node, disabled);

    let (fill, hover, press) = (
        palette::ACCENT,
        palette::ACCENT_HOVER,
        palette::ACCENT_PRESSED,
    );

    let node = style(
        node.display_outer(bx::DisplayOuter::Inline)
            .flex()
            .align_items(taffy::AlignItems::CENTER)
            .justify_content(taffy::JustifyContent::CENTER)
            .gap(size(px(8), px(8)))
            .padding(axis(px(8), px(16)))
            .border_radius(all(px(palette::RADIUS)))
            .color(AutoValue::Value(solid(palette::ON_ACCENT)))
            .font_weight(parley::FontWeight::SEMI_BOLD)
            .background(fade(move || {
                if state.pressed.get() {
                    press
                } else if state.hovered.get() {
                    hover
                } else {
                    fill
                }
            })),
    );
    let node_key = node.append();
    let cx = &cx.within(node_key);
    if let Some(icon) = icon {
        cx.append(icon);
    }
    if let Some(label) = label {
        cx.text_with(move || label.get()).append();
    }
    node_key
}
