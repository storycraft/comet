use core::f64::consts::TAU;

use comet::prelude::*;
use comet_geometry::AutoValue;
use kurbo::Affine;
use peniko::Color;
use taffy::AlignItems;
use taffy::Position;

use crate::button;

use super::{MUTED, panel, solid};

/// Steps of the progress bar.
const STEPS: u32 = 8;
/// Side of the spinning square.
const SPINNER_SIZE: f64 = 56.0;
/// Turns per second, clockwise.
const SPINNER_SPEED: f64 = 0.5;

pub(super) fn showcase(cx: &UiCx) {
    let cx = &panel(cx, "08 / Reactivity", Color::from_rgb8(255, 246, 238));
    counter(cx);
    spinner(cx);
}

/// A button counting clicks. The label changes lay out the text again; the
/// bar width lays out its box again.
fn counter(cx: &UiCx) {
    let (count, set_count) = signal(0u32);

    caption(cx, "Signals / text and layout follow the count");
    {
        let cx = &cx.within(
            cx.div()
                .flex()
                .align_items(AlignItems::CENTER)
                .gap(size(px(12), px(12)))
                .append(),
        );
        button(cx, Signal::derive(|| "Count up".to_owned()), move || {
            set_count.update(|count| *count += 1)
        });
        cx.text_with(move || format!("Clicked {} times", count.get()))
            .font_weight(parley::FontWeight::SEMI_BOLD)
            .append();
    }

    // Progress through the steps, starting over once full.
    let cx = &cx.within(
        cx.div()
            .role(Role::ProgressIndicator)
            .size(size(auto(), px(10)))
            .margin(sides(px(10), px(0), px(0), px(0)))
            .background(solid(Color::from_rgb8(255, 226, 204)))
            .border_radius(all(px(5)))
            .append(),
    );
    cx.div()
        .size(Signal::derive(move || {
            let step = count.get() % (STEPS + 1);
            size(percent(step as f64 * 100.0 / STEPS as f64), percent(100))
        }))
        .background(solid(Color::from_rgb8(240, 128, 96)))
        .border_radius(all(px(5)))
        .append();
}

/// A square spinning while playing. Its transform is pre-painted again every
/// frame; nothing is laid out again. Frames stop while paused.
fn spinner(cx: &UiCx) {
    let (playing, set_playing) = signal(true);
    let (turns, set_turns) = signal(0.0);

    caption(cx, "Frames / a transform animated by a signal");
    let cx = &cx.within(
        cx.div()
            .flex()
            .align_items(AlignItems::CENTER)
            .gap(size(px(24), px(24)))
            .append(),
    );
    button(
        cx,
        Signal::derive(move || if playing.get() { "Pause" } else { "Play" }.to_owned()),
        move || set_playing.update(|playing| *playing = !*playing),
    );
    // The containing block of the square, which is centred in it
    // with a transform.
    let cx = &cx.within(
        cx.div()
            .position(Position::Relative)
            .size(size(px(SPINNER_SIZE * 1.5), px(SPINNER_SIZE * 1.5)))
            .append(),
    );
    let half = SPINNER_SIZE / 2.0;
    let square = cx
        .div()
        .position(Position::Absolute)
        .inset(sides(percent(50), auto(), auto(), percent(50)))
        .size(size(px(SPINNER_SIZE), px(SPINNER_SIZE)))
        .border_radius(all(px(12)))
        .background(solid(Color::from_rgb8(240, 128, 96)))
        // Move the top-left corner, at the centre, back by
        // half the size, then spin around the square's own
        // centre.
        .transform(Signal::derive(move || {
            Affine::translate((-half, -half)) * Affine::rotate(turns.get() * TAU)
        }))
        .append();
    animate_while(cx, square, playing, move |delta| {
        set_turns.update(|turns| *turns += delta.as_secs_f64() * SPINNER_SPEED)
    });
}

fn caption(cx: &UiCx, label: &str) {
    let cx = &cx.within(
        cx.div()
            .font_size(px(12))
            .font_weight(parley::FontWeight::SEMI_BOLD)
            .color(AutoValue::Value(solid(MUTED)))
            .padding(sides(px(8), px(0), px(6), px(0)))
            .append(),
    );
    cx.text(label).append();
}
