//! Switches.

use comet_geometry::unit::*;
use comet_layout::style::bx;
use comet_reactivity::{
    cx::{NodeBuild, UiCx},
    style::{FlexStyled, Styled},
};
use comet_tree::node::NodeKey;
use kurbo::Affine;
use peniko::color::{AlphaColor, Srgb};
use reactive_graph::{traits::Get, wrappers::read::Signal};

use crate::{
    common::palette::{self, solid},
    common::{Model, Track, activatable, fade_disabled, focus_ring, interaction, tween},
};

const TRACK_WIDTH: f64 = 36.0;
const TRACK_HEIGHT: f64 = 20.0;
/// Gap between the thumb and the track's edges.
const INSET: f64 = 2.0;
/// Seconds the thumb takes to move across.
const DURATION: f64 = 0.12;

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
    #[builder(into, default = Model::new(false))]
    checked: Model<bool>,
    #[builder(into)] label: Option<Signal<String>>,
    /// Ignore activations, faded.
    #[builder(into, default)]
    disabled: Signal<bool>,
) -> NodeKey {
    let node = cx.div();
    let value = checked.signal();
    let node = node.role(accesskit::Role::Switch);
    let (node, state) = interaction(node, Track::HOVER_FOCUS);
    let node = activatable(node, disabled, {
        let checked = checked.clone();
        move |_, _| checked.set(!checked.get_untracked())
    });
    let node = fade_disabled(node, disabled)
        .display_outer(bx::DisplayOuter::Inline)
        .flex()
        .align_items(taffy::AlignItems::CENTER)
        .gap(size(px(8), px(8)));

    // 0 while off, 1 while on, sliding between.
    let progress = tween(
        Signal::derive(move || if value.get() { 1.0 } else { 0.0 }),
        DURATION,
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
        .background(Signal::derive(move || {
            let on = if state.hovered.get() { hover } else { on };
            solid(mix(off, on, progress.get()))
        }))
        .children(|cx| {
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
                .build()
        });

    style(node).children(move |cx| {
        let label = label.map(|label| cx.text_with(move || label.get()).build());
        std::iter::once(track).chain(label)
    })
}

/// `from` blended towards `to` by `amount`, from 0 to 1.
pub(crate) fn mix(from: AlphaColor<Srgb>, to: AlphaColor<Srgb>, amount: f64) -> AlphaColor<Srgb> {
    from.lerp(to, amount.clamp(0.0, 1.0) as f32, Default::default())
}
