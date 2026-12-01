//! Switches.

use comet_accesskit::reactivity::AxStyled;
use comet_geometry::unit::*;
use comet_layout::style::bx;
use comet_reactivity::{
    cx::{NodeBuild, UiCx},
    style::{FlexStyled, Styled},
};
use comet_transition::{Transition, easing};
use comet_tree::node::NodeKey;
use kurbo::Affine;
use reactive_graph::{
    signal::RwSignal,
    traits::{Get, GetUntracked, Set},
    wrappers::read::Signal,
};

use crate::{
    common::palette::{self, solid},
    common::{TRANSITION, Track, activatable, fade, focus_ring, interaction, mark_disabled},
};

const TRACK_WIDTH: f64 = 36.0;
const TRACK_HEIGHT: f64 = 20.0;
/// Gap between the thumb and the track's edges.
const INSET: f64 = 2.0;

/// A switch on or off as `checked` says, its thumb sliding across the
/// track, followed by an optional `label`. Clicking it, or Enter or Space
/// while focused, toggles it.
///
/// The node is laid out as an inline flex row of the track and the label.
#[bon::builder(finish_fn = build)]
pub fn switch<'a>(
    #[builder(start_fn)] cx: &'a UiCx,
    /// Styles the root node, after the component's own styles.
    #[builder(finish_fn)]
    style: impl for<'b> FnOnce(NodeBuild<'b>) -> NodeBuild<'b>,
    /// Whether it is on, starting off by default.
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
    let node = node.role(accesskit::Role::Switch).checked(checked);
    let node = match label {
        Some(label) => node.labelled_by(label),
        None => node,
    };
    let (node, state) = interaction(node, Track::HOVER_FOCUS);
    let node = activatable(node, disabled, {
        move |_, _| checked.set(!checked.get_untracked())
    });
    let node = mark_disabled(node, disabled)
        .display_outer(bx::DisplayOuter::Inline)
        .flex()
        .align_items(taffy::AlignItems::CENTER)
        .gap(size(px(8), px(8)));

    // 0 while off, 1 while on, sliding between.
    let progress = Transition::new(
        Signal::derive(move || if value.get() { 1.0 } else { 0.0 }),
        TRANSITION,
        easing::ease_in_out,
    );
    let (off, on, hover, knob) = (
        palette::TRACK,
        palette::ACCENT,
        palette::ACCENT_HOVER,
        palette::SURFACE,
    );

    let track = focus_ring(cx.div(), state.focused)
        .position(taffy::Position::Relative)
        .flex_shrink(0.0)
        .size(size(px(TRACK_WIDTH), px(TRACK_HEIGHT)))
        .border_radius(all(px(TRACK_HEIGHT / 2.0)))
        .background(fade(move || match (value.get(), state.hovered.get()) {
            (true, true) => hover,
            (true, false) => on,
            (false, _) => off,
        }))
        .build();
    {
        let cx = &cx.within(track);
        let side = TRACK_HEIGHT - INSET * 2.0;
        let travel = TRACK_WIDTH - TRACK_HEIGHT;

        cx.div()
            .position(taffy::Position::Absolute)
            .inset(sides(px(INSET), auto(), auto(), px(INSET)))
            .size(size(px(side), px(side)))
            .border_radius(all(px(side / 2.0)))
            .background(solid(knob))
            .transform(Signal::derive(move || {
                Affine::translate((progress.get() * travel, 0.0))
            }))
            .append();
    }

    let node = style(node);
    let node_key = node.append();
    let cx = &cx.within(node_key);
    cx.append(track);
    if let Some(label) = label {
        cx.append(label);
    }
    node_key
}
