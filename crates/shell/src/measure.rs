//! Following the laid out boxes of nodes with signals.
//!
//! Components that draw from their layout, such as a scrollbar sizing its
//! thumb by how far its container scrolls, or a slider mapping the pointer
//! to a value along its track, call [`use_box_metrics`] for a signal of a
//! node's [`BoxMetrics`]. The window updates it after each layout that
//! changes it.

use comet_tree::node::NodeKey;
use kurbo::{Affine, Point, Size, Vec2};
use reactive_graph::{
    owner::{LocalStorage, StoredValue, use_context},
    signal::{ReadSignal, Trigger, WriteSignal, signal},
    traits::{GetUntracked, IsDisposed, Notify, Set, UpdateValue},
};

use crate::pipeline::UiTrees;

/// The laid out box of a node, from the last layout.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoxMetrics {
    /// Size of the border box, in logical units.
    pub size: Size,
    /// How far the box can scroll its content, on each axis: see
    /// [`UiTrees::scroll_range`].
    pub scroll_range: Vec2,
    /// The scroll offset applied to its content, at most `scroll_range`.
    pub scroll: Vec2,
    /// Maps the local coordinates of the border box, with its top-left
    /// corner at the origin, to window coordinates in logical units.
    pub to_window: Affine,
}

impl BoxMetrics {
    /// `point`, in window coordinates, in the local coordinates of the
    /// border box.
    pub fn to_local(&self, point: Point) -> Point {
        self.to_window.inverse() * point
    }
}

struct Measured {
    node: NodeKey,
    metrics: ReadSignal<Option<BoxMetrics>>,
    set_metrics: WriteSignal<Option<BoxMetrics>>,
}

#[derive(Default)]
struct MeasureSet {
    measured: Vec<Measured>,
    /// Notified when a node is measured, asking for a layout to fill it
    /// in.
    redraw: Option<Trigger>,
}

/// The measured nodes of a window, provided as context to its components.
#[derive(Clone, Copy)]
pub(crate) struct Measures(StoredValue<MeasureSet, LocalStorage>);

impl Measures {
    /// Measures notifying `redraw` when a node is measured.
    pub fn new(redraw: Trigger) -> Self {
        Self(StoredValue::new_local(MeasureSet {
            redraw: Some(redraw),
            ..MeasureSet::default()
        }))
    }

    /// Update the metrics of every measured node from `trees`, after a
    /// layout. Signals of cleaned up owners are dropped.
    pub fn update(self, trees: &UiTrees) {
        let Some(changed) = self.0.try_update_value(|set| {
            let measured = &mut set.measured;
            measured.retain(|entry| !entry.set_metrics.is_disposed());
            measured
                .iter()
                .filter_map(|entry| {
                    let metrics = metrics(trees, entry.node);
                    (entry.metrics.try_get_untracked()? != metrics)
                        .then_some((entry.set_metrics, metrics))
                })
                .collect::<Vec<_>>()
        }) else {
            return;
        };

        // Set outside the update, as followers may measure other nodes.
        for (set_metrics, metrics) in changed {
            set_metrics.set(metrics);
        }
    }
}

/// The metrics of the box of `node` in `trees`, `None` without one.
fn metrics(trees: &UiTrees, node: NodeKey) -> Option<BoxMetrics> {
    let key = trees.box_fragment(node)?;
    let geometry = &trees.fragments.get(key)?.layout.geometry;
    let scroll_range = trees.scroll_range(node).unwrap_or(Vec2::ZERO);
    let scroll = trees.scroll(key);

    Some(BoxMetrics {
        size: Size::new(geometry.size.width, geometry.size.height),
        scroll_range,
        scroll: Vec2::new(
            scroll.x.clamp(0.0, scroll_range.x),
            scroll.y.clamp(0.0, scroll_range.y),
        ),
        to_window: trees.fragment_to_scene(key)?,
    })
}

/// A signal of the laid out box of `node` in the current window, `None`
/// until it is laid out, or while it has no box of its own, such as an
/// inline element or a text.
///
/// The signal belongs to the current owner and is no longer updated once
/// it is cleaned up. `None` outside a window.
pub fn use_box_metrics(node: NodeKey) -> Option<ReadSignal<Option<BoxMetrics>>> {
    let measures = use_context::<Measures>()?;
    let (metrics, set_metrics) = signal(None);
    let redraw = measures.0.try_update_value(|set| {
        set.measured.push(Measured {
            node,
            metrics,
            set_metrics,
        });
        set.redraw
    });
    if let Some(Some(redraw)) = redraw {
        redraw.notify();
    }

    Some(metrics)
}
