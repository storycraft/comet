//! Spinners.

use comet_accesskit::reactivity::AxStyled;
use core::f64::consts::TAU;

use comet_geometry::unit::*;
use comet_layout::style::bx;
use comet_reactivity::{
    cx::{NodeBuild, UiCx},
    style::Styled,
};
use comet_shell::listeners::on_frame;
use comet_tree::node::NodeKey;
use kurbo::Affine;
use reactive_graph::{
    signal::signal,
    traits::{Get, Update},
    wrappers::read::Signal,
};

use crate::common::palette::{self, solid};

/// Dots around the circle.
const DOTS: usize = 8;
/// Turns per second.
const SPEED: f64 = 1.0;
/// Default width and height, in pixels.
const DIAMETER: f64 = 24.0;

/// A circle of dots fading around it, turning a dot at a time while it is
/// shown, to tell something is in progress.
///
/// The node is an inline box 24px wide and high; the dots scale with its
/// size.
#[bon::builder(finish_fn = build)]
pub fn spinner<'a>(
    #[builder(start_fn)] cx: &'a UiCx,
    /// Styles the root node, after the component's own styles.
    #[builder(finish_fn)]
    style: impl for<'b> FnOnce(NodeBuild<'b>) -> NodeBuild<'b>,
) -> NodeKey {
    let node = cx.div();
    let (turns, set_turns) = signal(0.0);
    on_frame(move |_, frame| {
        set_turns.update(|turns| *turns = (*turns + frame.delta.as_secs_f64() * SPEED).fract())
    });
    // Turned by whole steps, so the brightest dot moves from dot to dot.
    let step = Signal::derive(move || (turns.get() * DOTS as f64).floor() / DOTS as f64);

    // In percent of the size: the dots' side, and the radius of the
    // circle through their centres.
    let dot = 20.0;
    let radius = (100.0 - dot) / 2.0;
    let color = palette::ACCENT;

    style(
        node.role(accesskit::Role::ProgressIndicator)
            .display_outer(bx::DisplayOuter::Inline)
            .display_inner(bx::DisplayInner::FlowRoot)
            .size(size(px(DIAMETER), px(DIAMETER)))
            .position(taffy::Position::Relative)
            .transform_origin(point(percent(50), percent(50)))
            .transform(Signal::derive(move || Affine::rotate(step.get() * TAU))),
    )
    .children(move |cx| {
        (0..DOTS)
            .map(|index| {
                let angle = index as f64 / DOTS as f64 * TAU;
                let (x, y) = (radius * angle.sin(), -radius * angle.cos());

                cx.div()
                    .position(taffy::Position::Absolute)
                    .inset(sides(
                        percent(radius + y),
                        auto(),
                        auto(),
                        percent(radius + x),
                    ))
                    .size(size(percent(dot), percent(dot)))
                    .border_radius(all(percent(50)))
                    .background(solid(color))
                    // The leading dot is the brightest, the others fade
                    // behind it.
                    .opacity(0.15 + 0.85 * (index + 1) as f64 / DOTS as f64)
                    .build()
            })
            .collect::<Vec<_>>()
    })
}
