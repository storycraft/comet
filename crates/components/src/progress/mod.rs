//! Progress bars.

use comet_accesskit::reactivity::AxStyled;
use comet_geometry::unit::*;
use comet_reactivity::{
    cx::{NodeBuild, UiCx},
    style::Styled,
};
use comet_shell::listeners::on_frame;
use comet_tree::node::NodeKey;
use reactive_graph::{
    signal::signal,
    traits::{Get, Update},
    wrappers::read::Signal,
};

use crate::common::palette::{self, solid};

/// Height of the bar, in pixels.
const HEIGHT: f64 = 8.0;
/// Width of the moving segment of an indeterminate bar, in percent.
const SEGMENT: f64 = 30.0;
/// Seconds the segment of an indeterminate bar takes to run across.
const PERIOD: f64 = 1.4;

/// A bar filled to `value`, from 0 to 1, or with a segment running across
/// it while the progress is unknown, without `value`.
///
/// The node is a block 8px high unless it sets its own size, clipping the
/// fill.
#[bon::builder(finish_fn = build)]
pub fn progress_bar<'a>(
    #[builder(start_fn)] cx: &'a UiCx,
    /// Styles the root node, after the component's own styles.
    #[builder(finish_fn)]
    style: impl for<'b> FnOnce(NodeBuild<'b>) -> NodeBuild<'b>,
    /// Progress from 0 to 1, unknown without it.
    #[builder(into)]
    value: Option<Signal<f64>>,
) -> NodeKey {
    let node = cx.div().role(accesskit::Role::ProgressIndicator);
    // Unknown progress has no value.
    let node = match value {
        Some(value) => node
            .numeric_value(value)
            .min_numeric_value(0.0)
            .max_numeric_value(1.0),
        None => node,
    };
    let fill = palette::ACCENT;

    style(
        node.size(size(auto(), px(HEIGHT)))
            .border_radius(all(px(HEIGHT / 2.0)))
            .background(solid(palette::TRACK))
            .overflow(comet_geometry::Point::new(
                taffy::Overflow::Clip,
                taffy::Overflow::Clip,
            ))
            .position(taffy::Position::Relative),
    )
    .children(move |cx| {
        let bar = cx
            .div()
            .position(taffy::Position::Absolute)
            .inset(sides(px(0), auto(), px(0), px(0)))
            .border_radius(all(px(HEIGHT / 2.0)))
            .background(solid(fill));

        match value {
            Some(value) => bar
                .size(Signal::derive(move || {
                    size(percent(value.get().clamp(0.0, 1.0) * 100.0), auto())
                }))
                .build(),
            None => {
                // Runs from out of the left edge to out of the right one.
                let (phase, set_phase) = signal(0.0);
                on_frame(move |_, frame| {
                    set_phase.update(|phase| {
                        *phase = (*phase + frame.delta.as_secs_f64() / PERIOD).fract()
                    })
                });

                bar.size(size(percent(SEGMENT), auto()))
                    .inset(Signal::derive(move || {
                        let left = -SEGMENT + phase.get() * (100.0 + SEGMENT);
                        sides(px(0), auto(), px(0), percent(left))
                    }))
                    .build()
            }
        }
    })
}
