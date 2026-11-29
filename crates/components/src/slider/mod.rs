//! Sliders.

use comet_accesskit::reactivity::AxStyled;
use comet_geometry::unit::*;
use comet_reactivity::{
    cx::{NodeBuild, UiCx},
    style::Styled,
};
use comet_shell::{
    cursor::CursorIcon, event::EventCx, measure::use_box_metrics, style::InputStyled,
};
use comet_tree::node::NodeKey;
use kurbo::Affine;
use reactive_graph::{
    signal::{RwSignal, signal},
    traits::{Get, GetUntracked, Set},
    wrappers::read::Signal,
};
use ui_events::keyboard::{Key, NamedKey};

use crate::{
    common::palette::{self, solid},
    common::{Track, mark_disabled, focus_ring, interaction},
};

const HEIGHT: f64 = 20.0;
const THUMB: f64 = 16.0;
const RAIL: f64 = 4.0;

/// A slider choosing `value` between `min` and `max` along a horizontal
/// track, by `step`s if given. Pressing or dragging the track moves the
/// thumb under the pointer; the arrow keys move it by a step, or a
/// hundredth of the range without one, and Home and End to either end.
///
/// The node is a block 20px high, 160px wide unless it sets its own size.
#[bon::builder(finish_fn = build)]
pub fn slider<'a>(
    #[builder(start_fn)] cx: &'a UiCx,
    /// Styles the root node, after the component's own styles.
    #[builder(finish_fn)]
    style: impl for<'b> FnOnce(NodeBuild<'b>) -> NodeBuild<'b>,
    /// The value, starting at `min` by default.
    #[builder(into)]
    value: Option<RwSignal<f64>>,
    #[builder(default = 0.0)] min: f64,
    #[builder(default = 1.0)] max: f64,
    /// Values are rounded to multiples of it from `min`.
    step: Option<f64>,
    /// Ignore input, faded.
    #[builder(into, default)]
    disabled: Signal<bool>,
) -> NodeKey {
    let node = cx.div();
    let model = value.unwrap_or_else(|| RwSignal::new(min));
    let range = (max - min).max(f64::EPSILON);
    let snap = move |value: f64| {
        let value = value.clamp(min, max);
        match step {
            Some(step) if step > 0.0 => (min + ((value - min) / step).round() * step).min(max),
            _ => value,
        }
    };
    let fraction = {
        let value = model;
        Signal::derive(move || ((value.get() - min) / range).clamp(0.0, 1.0))
    };

    let key = node.key();
    let metrics = use_box_metrics(key);
    let (dragging, set_dragging) = signal(false);

    // The value under the pointer at window position `cx.position()`.
    let pointed = move |cx: &EventCx| -> Option<f64> {
        let metrics = metrics?.get_untracked()?;
        let local = metrics.to_local(cx.position()?);
        let width = (metrics.size.width - THUMB).max(1.0);
        Some(snap(
            min + ((local.x - THUMB / 2.0) / width).clamp(0.0, 1.0) * range,
        ))
    };

    let key_step = step.unwrap_or(range / 100.0);
    let node = node
        .role(accesskit::Role::Slider)
        .numeric_value(model)
        .min_numeric_value(min)
        .max_numeric_value(max)
        .numeric_value_step(key_step)
        .numeric_value_jump(key_step * 10.0);
    let (node, state) = interaction(node, Track::HOVER_FOCUS);
    let node = focus_ring(node, state.focused);
    let node = mark_disabled(node, disabled);

    let (down, moved, keys) = (model, model, model);

    let node = node
        .focusable(Signal::derive(move || !disabled.get()))
        .cursor(Signal::derive(move || {
            comet_geometry::AutoValue::Value(Some(if disabled.get() {
                CursorIcon::NotAllowed
            } else {
                CursorIcon::Pointer
            }))
        }))
        .selectable(comet_geometry::AutoValue::Value(
            comet_paint::style::UserSelect::None,
        ))
        .on_pointer_down(move |cx, _| {
            if disabled.get_untracked() {
                return;
            }
            cx.capture_pointer();
            cx.request_focus(Some(key));
            set_dragging.set(true);
            if let Some(value) = pointed(cx) {
                down.set(value);
            }
        })
        .on_pointer_move(move |cx, _| {
            if dragging.get_untracked()
                && let Some(value) = pointed(cx)
            {
                moved.set(value);
            }
        })
        .on_pointer_up(move |cx, _| {
            if dragging.get_untracked() {
                cx.release_pointer();
                set_dragging.set(false);
            }
        })
        .on_key_down(move |cx, event| {
            if disabled.get_untracked() {
                return;
            }
            let current = keys.get_untracked();
            let next = match &event.key {
                Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowDown) => current - key_step,
                Key::Named(NamedKey::ArrowRight | NamedKey::ArrowUp) => current + key_step,
                Key::Named(NamedKey::PageDown) => current - key_step * 10.0,
                Key::Named(NamedKey::PageUp) => current + key_step * 10.0,
                Key::Named(NamedKey::Home) => min,
                Key::Named(NamedKey::End) => max,
                _ => return,
            };
            cx.prevent_default();
            keys.set(snap(next));
        });

    let (rail, fill, thumb) = (palette::TRACK, palette::ACCENT, palette::SURFACE);
    let thumb_border = palette::ACCENT;

    style(
        node.size(size(px(160), px(HEIGHT)))
            .position(taffy::Position::Relative),
    )
    .children(move |cx| {
        // The thumb's centre runs along this box, half a thumb in from
        // either end, which the rail and its fill span.
        cx.div()
            .position(taffy::Position::Absolute)
            .inset(sides(px(0), px(THUMB / 2.0), px(0), px(THUMB / 2.0)))
            .children(move |cx| {
                let top = (HEIGHT - RAIL) / 2.0;
                [
                    cx.div()
                        .position(taffy::Position::Absolute)
                        .inset(sides(px(top), px(0), auto(), px(0)))
                        .size(size(auto(), px(RAIL)))
                        .border_radius(all(px(RAIL / 2.0)))
                        .background(solid(rail))
                        .build(),
                    cx.div()
                        .position(taffy::Position::Absolute)
                        .inset(sides(px(top), auto(), auto(), px(0)))
                        .size(Signal::derive(move || {
                            size(percent(fraction.get() * 100.0), px(RAIL))
                        }))
                        .border_radius(all(px(RAIL / 2.0)))
                        .background(solid(fill))
                        .build(),
                    cx.div()
                        .position(taffy::Position::Absolute)
                        .inset(Signal::derive(move || {
                            sides(
                                px((HEIGHT - THUMB) / 2.0),
                                auto(),
                                auto(),
                                percent(fraction.get() * 100.0),
                            )
                        }))
                        .size(size(px(THUMB), px(THUMB)))
                        // Centred on its position.
                        .transform(Affine::translate((-THUMB / 2.0, 0.0)))
                        .border_radius(all(px(THUMB / 2.0)))
                        .border(all(px(2)))
                        .border_fill(solid(thumb_border))
                        .background(solid(thumb))
                        .build(),
                ]
            })
    })
}
