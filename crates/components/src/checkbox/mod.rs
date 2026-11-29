//! Checkboxes.

use comet_geometry::unit::*;
use comet_layout::style::bx;
use comet_reactivity::{
    cx::{NodeBuild, UiCx},
    style::{FlexStyled, Styled},
};
use comet_tree::node::NodeKey;
use kurbo::Affine;
use reactive_graph::{traits::Get, wrappers::read::Signal};

use crate::{
    common::palette::{self, solid},
    common::{Model, Track, activatable, corner_mark, fade_disabled, focus_ring, interaction},
};

/// Side of the box, in pixels.
const BOX: f64 = 18.0;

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
    #[builder(into, default = Model::new(false))]
    checked: Model<bool>,
    #[builder(into)] label: Option<Signal<String>>,
    /// Ignore activations, faded.
    #[builder(into, default)]
    disabled: Signal<bool>,
) -> NodeKey {
    let node = cx.div();
    let value = checked.signal();
    let node = node.role(accesskit::Role::CheckBox);
    let (node, state) = interaction(node, Track::HOVER_FOCUS);
    let node = activatable(node, disabled, {
        let checked = checked.clone();
        move |_, _| checked.set(!checked.get_untracked())
    });
    let node = fade_disabled(node, disabled);

    let node = node
        .display_outer(bx::DisplayOuter::Inline)
        .flex()
        .align_items(taffy::AlignItems::CENTER)
        .gap(size(px(8), px(8)));

    let (accent, accent_hover, surface, border, border_hover, mark) = (
        palette::ACCENT,
        palette::ACCENT_HOVER,
        palette::SURFACE,
        palette::BORDER,
        palette::BORDER_HOVER,
        palette::ON_ACCENT,
    );

    let square = focus_ring(cx.div(), state.focused)
        .position(taffy::Position::Relative)
        .flex_shrink(0.0)
        .size(size(px(BOX), px(BOX)))
        .border(all(px(1.5)))
        .border_radius(all(px(4)))
        .border_fill(Signal::derive(move || {
            solid(match (value.get(), state.hovered.get()) {
                (true, false) => accent,
                (true, true) => accent_hover,
                (false, true) => border_hover,
                (false, false) => border,
            })
        }))
        .background(Signal::derive(move || {
            solid(match (value.get(), state.hovered.get()) {
                (true, false) => accent,
                (true, true) => accent_hover,
                (false, _) => surface,
            })
        }))
        .children(|cx| {
            // A check mark: an L turned by 45 degrees.
            corner_mark(cx, (5.0, 9.0), 2.0, mark, |node| {
                node.position(taffy::Position::Absolute)
                    .inset(sides(px(1.5), auto(), auto(), px(5)))
                    .transform(Affine::rotate(core::f64::consts::FRAC_PI_4))
                    .opacity(Signal::derive(move || if value.get() { 1.0 } else { 0.0 }))
            })
        });

    style(node).children(move |cx| {
        let label = label.map(|label| cx.text_with(move || label.get()).build());
        std::iter::once(square).chain(label)
    })
}
