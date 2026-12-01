//! Checkboxes.

use comet_accesskit::reactivity::AxStyled;
use comet_content::style::ObjectFit;
use comet_content_svg::{SvgContent, usvg};
use comet_geometry::unit::*;
use comet_layout::style::bx;
use comet_reactivity::{
    cx::{NodeBuild, UiCx},
    style::{FlexStyled, Styled},
};
use comet_tree::node::NodeKey;
use reactive_graph::{
    signal::RwSignal,
    traits::{Get, GetUntracked, Set},
    wrappers::read::Signal,
};

use crate::{
    common::palette::{self},
    common::{Track, activatable, fade, focus_ring, interaction, mark_disabled, own_content},
};

/// Side of the box, in pixels.
const BOX: f64 = 18.0;
/// Side of the check mark, in pixels.
const MARK: f64 = 14.0;
/// The check mark, stroked in [`palette::ON_ACCENT`].
const CHECK_SVG: &[u8] = include_bytes!("check.svg");

/// A box checked or not as `checked` says, followed by an optional
/// `label`. Clicking it, or Enter or Space while focused, toggles it.
///
/// The node is laid out as an inline flex row of the box and the label.
#[bon::builder(finish_fn = build)]
pub fn checkbox<'a>(
    #[builder(start_fn)] cx: &'a UiCx,
    /// Styles the root node, after the component's own styles.
    #[builder(finish_fn)]
    style: impl for<'b> FnOnce(NodeBuild<'b>) -> NodeBuild<'b>,
    /// Whether it is checked, starting unchecked by default.
    #[builder(default = RwSignal::new(false))]
    checked: RwSignal<bool>,
    #[builder(into)] label: Option<Signal<String>>,
    /// Ignore activations, faded.
    #[builder(into, default)]
    disabled: Signal<bool>,
) -> NodeKey {
    let node = cx.div();
    let value = checked;
    // Children are built detached, before the node, which refers to them,
    // and placed in it once it is built.
    // The label names the control.
    let label = label.map(|label| cx.text_with(move || label.get()).build());
    let node = node.role(accesskit::Role::CheckBox).checked(checked);
    let node = match label {
        Some(label) => node.labelled_by(label),
        None => node,
    };
    let (node, state) = interaction(node, Track::HOVER_FOCUS);
    let node = activatable(node, disabled, {
        move |_, _| checked.set(!checked.get_untracked())
    });
    let node = mark_disabled(node, disabled);

    let node = node
        .display_outer(bx::DisplayOuter::Inline)
        .flex()
        .align_items(taffy::AlignItems::CENTER)
        .gap(size(px(8), px(8)));

    let (accent, accent_hover, surface, border, border_hover) = (
        palette::ACCENT,
        palette::ACCENT_HOVER,
        palette::SURFACE,
        palette::BORDER,
        palette::BORDER_HOVER,
    );
    let check = usvg::Tree::from_data(CHECK_SVG, &usvg::Options::default())
        .expect("the check mark SVG parses");
    let check = own_content(cx, SvgContent::new(check));

    let square = focus_ring(cx.div(), state.focused)
        .flex()
        .align_items(taffy::AlignItems::CENTER)
        .justify_content(taffy::JustifyContent::CENTER)
        .flex_shrink(0.0)
        .size(size(px(BOX), px(BOX)))
        .border(all(px(1.5)))
        .border_radius(all(px(4)))
        .border_fill(fade(move || match (value.get(), state.hovered.get()) {
            (true, false) => accent,
            (true, true) => accent_hover,
            (false, true) => border_hover,
            (false, false) => border,
        }))
        .background(fade(move || match (value.get(), state.hovered.get()) {
            (true, false) => accent,
            (true, true) => accent_hover,
            (false, _) => surface,
        }))
        .build();
    cx.within(square)
        .div()
        .display_inner(bx::DisplayInner::Content(check))
        .object_fit(ObjectFit::Contain)
        .flex_shrink(0.0)
        .size(size(px(MARK), px(MARK)))
        .opacity(Signal::derive(move || if value.get() { 1.0 } else { 0.0 }))
        .append();

    let node = style(node);
    let node_key = node.append();
    let cx = &cx.within(node_key);
    cx.append(square);
    if let Some(label) = label {
        cx.append(label);
    }
    node_key
}
