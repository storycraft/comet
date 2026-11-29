//! Scrollbars, and scroll areas showing them over their content.
//!
//! Scroll containers draw no scrollbars of their own. A [`scrollbar`]
//! follows the scroll of another node, its target, from its laid out box,
//! and scrolls it when its thumb is dragged or its track pressed.

use comet_geometry::{Point, unit::*};
use comet_paint::style::{ScrollLeft, ScrollTop, UserSelect};
use comet_reactivity::{
    cx::{NodeBuild, UiCx},
    style::Styled,
    view::IntoView,
};
use comet_shell::{
    measure::{BoxMetrics, use_box_metrics},
    style::InputStyled,
};
use comet_tree::node::NodeKey;
use reactive_graph::{
    signal::{ReadSignal, signal},
    traits::{Get, GetUntracked, Set},
    wrappers::read::Signal,
};

use crate::common::{
    Track, interaction,
    palette::{self, solid},
};

/// Thickness of scrollbars, in pixels.
const THICKNESS: f64 = 8.0;
/// Shortest thumb, in pixels.
const MIN_THUMB: f64 = 24.0;

/// The axis a [`scrollbar`] scrolls along.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ScrollAxis {
    #[default]
    Vertical,
    Horizontal,
}

impl ScrollAxis {
    /// The component of `vec` along the axis.
    fn of(self, x: f64, y: f64) -> f64 {
        match self {
            Self::Vertical => y,
            Self::Horizontal => x,
        }
    }
}

/// Where the thumb lies along the track, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Thumb {
    offset: f64,
    length: f64,
    /// Pixels of scroll per pixel of thumb movement.
    ratio: f64,
}

/// The thumb on a track of `track` for a target measured as `target`, or
/// `None` while the target does not scroll along `axis`.
fn thumb(axis: ScrollAxis, track: BoxMetrics, target: BoxMetrics) -> Option<Thumb> {
    let range = axis.of(target.scroll_range.x, target.scroll_range.y);
    if range <= 0.0 {
        return None;
    }

    let view = axis.of(target.size.width, target.size.height);
    let track = axis.of(track.size.width, track.size.height);
    let length = (track * view / (view + range)).clamp(MIN_THUMB.min(track), track);
    let travel = (track - length).max(f64::EPSILON);
    let scroll = axis.of(target.scroll.x, target.scroll.y);

    Some(Thumb {
        offset: scroll / range * travel,
        length,
        ratio: range / travel,
    })
}

/// Scroll `target` to `offset` along `axis`, clamped to its range.
fn scroll_to(cx: &UiCx, target: NodeKey, axis: ScrollAxis, metrics: BoxMetrics, offset: f64) {
    let range = axis.of(metrics.scroll_range.x, metrics.scroll_range.y);
    let offset = offset.clamp(0.0, range);
    let mut tree = cx.tree().borrow_mut();

    match axis {
        ScrollAxis::Vertical => tree.set_prop(target, ScrollTop(offset)),
        ScrollAxis::Horizontal => tree.set_prop(target, ScrollLeft(offset)),
    };
}

/// A scrollbar of `target`, a scroll container, along `axis`. The node is
/// its track, which the thumb runs along, sized by how much of the target's
/// content is in view. Dragging the thumb scrolls the target; pressing the
/// track scrolls the thumb's centre to the pointer.
///
/// The track is hidden while the target does not scroll along `axis`.
/// Place and size it with its node, such as over the target's edge.
#[bon::builder(finish_fn = build)]
pub fn scrollbar<'a>(
    #[builder(start_fn)] cx: &'a UiCx,
    /// Styles the root node, after the component's own styles.
    #[builder(finish_fn)]
    style: impl for<'b> FnOnce(NodeBuild<'b>) -> NodeBuild<'b>,
    /// The scroll container to follow and scroll.
    target: NodeKey,
    #[builder(default)] axis: ScrollAxis,
) -> NodeKey {
    let node = cx.div();
    let cx = cx.clone();
    let target_metrics = use_box_metrics(target);
    let track_metrics = use_box_metrics(node.key());
    let measured = move || Some((track_metrics?.get()?, target_metrics?.get()?));
    let current = move || thumb_untracked(axis, track_metrics, target_metrics);
    let state = Signal::derive(move || {
        let (track, target) = measured()?;
        thumb(axis, track, target)
    });

    // While dragged, the scroll and pointer position it started at.
    let (drag, set_drag) = signal(None::<(f64, f64)>);
    let (node, hover) = interaction(
        node,
        Track {
            hover: true,
            ..Track::default()
        },
    );

    let node = node
        .selectable(comet_geometry::AutoValue::Value(UserSelect::None))
        .opacity(Signal::derive(move || {
            if state.get().is_some() { 1.0 } else { 0.0 }
        }))
        .border_radius(all(px(THICKNESS / 2.0)))
        .on_pointer_down({
            let cx = cx.clone();
            move |event, _| {
                let (Some((track, target_box)), Some(position)) = (current(), event.position())
                else {
                    return;
                };
                let Some(thumb) = thumb(axis, track, target_box) else {
                    return;
                };
                let local = track.to_local(position);
                let along = axis.of(local.x, local.y);

                // A press beside the thumb moves its centre there first.
                let scroll = axis.of(target_box.scroll.x, target_box.scroll.y);
                let scroll = if along < thumb.offset || along > thumb.offset + thumb.length {
                    let scroll = (along - thumb.length / 2.0) * thumb.ratio;
                    scroll_to(&cx, target, axis, target_box, scroll);
                    scroll
                } else {
                    scroll
                };

                event.capture_pointer();
                event.prevent_default();
                set_drag.set(Some((scroll, along)));
            }
        })
        .on_pointer_move({
            let cx = cx.clone();
            move |event, _| {
                let (Some((start, from)), Some((track, target_box)), Some(position)) =
                    (drag.get_untracked(), current(), event.position())
                else {
                    return;
                };
                let Some(thumb) = thumb(axis, track, target_box) else {
                    return;
                };
                let local = track.to_local(position);
                let along = axis.of(local.x, local.y);
                scroll_to(
                    &cx,
                    target,
                    axis,
                    target_box,
                    start + (along - from) * thumb.ratio,
                );
            }
        })
        .on_pointer_up(move |event, _| {
            if drag.get_untracked().is_some() {
                event.release_pointer();
                set_drag.set(None);
            }
        });

    let (idle, active) = (palette::SCROLLBAR, palette::SCROLLBAR_HOVER);
    style(node).children(move |cx| {
        let thumb = cx
            .div()
            .position(taffy::Position::Absolute)
            .border_radius(all(px(THICKNESS / 2.0)))
            .background(Signal::derive(move || {
                solid(if hover.hovered.get() || drag.get().is_some() {
                    active
                } else {
                    idle
                })
            }));
        let placed = Signal::derive(move || {
            state.get().unwrap_or(Thumb {
                offset: 0.0,
                length: 0.0,
                ratio: 0.0,
            })
        });

        match axis {
            ScrollAxis::Vertical => thumb
                .inset(Signal::derive(move || {
                    sides(px(placed.get().offset), px(0), auto(), px(0))
                }))
                .size(Signal::derive(move || {
                    size(auto(), px(placed.get().length))
                })),
            ScrollAxis::Horizontal => thumb
                .inset(Signal::derive(move || {
                    sides(px(0), auto(), px(0), px(placed.get().offset))
                }))
                .size(Signal::derive(move || {
                    size(px(placed.get().length), auto())
                })),
        }
        .build()
    })
}

fn thumb_untracked(
    _axis: ScrollAxis,
    track: Option<ReadSignal<Option<BoxMetrics>>>,
    target: Option<ReadSignal<Option<BoxMetrics>>>,
) -> Option<(BoxMetrics, BoxMetrics)> {
    Some((track?.get_untracked()?, target?.get_untracked()?))
}

/// A box scrolling the view of `content` along `axes`, with
/// [`scrollbar`]s over its edges, which the wheel and the scrollbars
/// scroll.
///
/// The node is the outer box, positioned relative: give it a size, or a
/// maximum one, for its content to overflow. The content is laid out in an
/// inner scroll container filling it.
#[bon::builder(finish_fn = build)]
pub fn scroll_area<'a, V: IntoView>(
    #[builder(start_fn)] cx: &'a UiCx,
    /// Styles the root node, after the component's own styles.
    #[builder(finish_fn)]
    style: impl for<'b> FnOnce(NodeBuild<'b>) -> NodeBuild<'b>,
    content: impl FnOnce(&UiCx) -> V,
    /// Whether it scrolls vertically.
    #[builder(default = true)]
    vertical: bool,
    /// Whether it scrolls horizontally.
    #[builder(default = false)]
    horizontal: bool,
) -> NodeKey {
    let node = cx.div();
    let node = node
        .position(taffy::Position::Relative)
        .overflow(Point::new(taffy::Overflow::Hidden, taffy::Overflow::Hidden));

    style(node).children(move |cx| {
        let kind = |scrolls: bool| {
            if scrolls {
                taffy::Overflow::Scroll
            } else {
                taffy::Overflow::Hidden
            }
        };
        let viewport = cx
            .div()
            .size(size(percent(100), percent(100)))
            .max_size(size(percent(100), percent(100)))
            .overflow(Point::new(kind(horizontal), kind(vertical)))
            .children(content);

        let bar = |axis: ScrollAxis| {
            scrollbar(cx)
                .target(viewport)
                .axis(axis)
                .build(move |track| {
                    let track = track.position(taffy::Position::Absolute);
                    match axis {
                        ScrollAxis::Vertical => track
                            .inset(sides(px(2), px(2), px(2), auto()))
                            .size(size(px(THICKNESS), auto())),
                        ScrollAxis::Horizontal => track
                            .inset(sides(auto(), px(2), px(2), px(2)))
                            .size(size(auto(), px(THICKNESS))),
                    }
                })
        };

        let vertical = vertical.then(|| bar(ScrollAxis::Vertical));
        let horizontal = horizontal.then(|| bar(ScrollAxis::Horizontal));
        std::iter::once(viewport).chain(vertical).chain(horizontal)
    })
}
