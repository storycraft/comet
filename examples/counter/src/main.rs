//! A reactive counter in a window: click the button to count up. A rounded
//! square spins on the right, driven by a frame handler.

use core::f64::consts::TAU;
use std::rc::Rc;

use comet::{
    prelude::*,
    ui_events::keyboard::{Key, NamedKey},
    winit::window::WindowAttributes,
};
use comet_geometry::{AutoValue, Point};
use comet_paint::style::{Paint, UserSelect};
use comet_shell::cursor::CursorIcon;
use kurbo::Affine;
use peniko::Color;
use taffy::{AlignItems, FlexDirection, JustifyContent};
use taffy::{Overflow, Position};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    comet::run(WindowAttributes::default().with_title("comet counter"), app)
}

/// The counter in a scroll container filling the window, which scrolls
/// when it overflows.
fn app(cx: &UiCx) {
    let cx = &cx.within(
        cx.div()
            .size(size(vw(100), vh(100)))
            .overflow(Point::new(Overflow::Scroll, Overflow::Scroll))
            .append(),
    );
    content(cx);
}

fn content(cx: &UiCx) {
    // A flex root shrinks to its content without a width; fill the window so
    // the halves below have a width to take.
    let cx = &cx.within(
        cx.div()
            .role(Role::Main)
            .flex()
            .size(size(vw(100), auto()))
            .min_size(size(auto(), vh(100)))
            .background(Paint::Solid(Color::from_rgb8(239, 242, 247)))
            .color(AutoValue::Value(Paint::Solid(Color::from_rgb8(36, 46, 63))))
            .append(),
    );
    counter(cx);
    spinner(cx);
}

fn counter(cx: &UiCx) {
    let (count, set_count) = signal(0);

    let cx = &cx.within(
        cx.div()
            .size(size(percent(50), auto()))
            .flex()
            .flex_direction(FlexDirection::Column)
            .align_items(AlignItems::CENTER)
            .justify_content(JustifyContent::CENTER)
            .gap(size(px(16), px(16)))
            .append(),
    );
    // Text changes lay out again.
    cx.text_with(move || format!("Clicked {} times", count.get()))
        .font_size(px(28))
        .append();
    button(cx, "Count up", move || {
        set_count.update(|count| *count += 1)
    });
}

/// Side of the spinning square.
const SPINNER_SIZE: f64 = 120.0;
/// Turns per second, clockwise.
const SPINNER_SPEED: f64 = 0.25;

fn spinner(cx: &UiCx) {
    let (turns, set_turns) = signal(0.0);

    // Its own transform is pre-painted again every frame; nothing is laid
    // out again.
    let transform = Signal::derive(move || {
        let half = SPINNER_SIZE / 2.0;
        // Move the top-left corner, anchored at the centre of the area, back
        // by half the size, then spin around the square's own centre.
        Affine::translate((-half, -half)) * Affine::rotate(turns.get() * TAU)
    });

    // The containing block of the square.
    let cx = &cx.within(
        cx.div()
            .size(size(percent(50), auto()))
            .position(Position::Relative)
            .append(),
    );
    let square = cx
        .div()
        .position(Position::Absolute)
        .inset(sides(percent(50), auto(), auto(), percent(50)))
        .size(size(px(SPINNER_SIZE), px(SPINNER_SIZE)))
        .border_radius(all(px(24)))
        .background(Paint::Solid(Color::from_rgb8(240, 128, 96)))
        .transform(transform);
    animate(cx, square.key(), move |delta| {
        set_turns.update(|turns| *turns += delta.as_secs_f64() * SPINNER_SPEED)
    });
    square.append();
}

/// A button whose fill follows the hover, with a ring while focused. Tab
/// moves the focus to it, and Enter, when pressed, or Space, when released,
/// clicks it. Fill and outline changes only repaint.
fn button(cx: &UiCx, label: impl Into<Signal<String>>, on_click: impl Fn() + 'static) {
    let (hovered, set_hovered) = signal(false);
    let (focused, set_focused) = signal(false);
    let on_click = Rc::new(on_click);

    let cx = &cx.within(
        cx.div()
            .role(Role::Button)
            .focusable(true)
            .cursor(AutoValue::Value(Some(CursorIcon::Pointer)))
            // Pressing the label clicks, without selecting it.
            .selectable(AutoValue::Value(UserSelect::None))
            .outline_width(px(2))
            .outline_offset(px(2))
            .outline_fill(Signal::derive(move || {
                solid(if focused.get() {
                    Color::from_rgb8(36, 46, 63)
                } else {
                    Color::TRANSPARENT
                })
            }))
            .padding(axis(px(10), px(18)))
            .border_radius(all(px(8)))
            .color(AutoValue::Value(solid(Color::WHITE)))
            .font_weight(parley::FontWeight::SEMI_BOLD)
            .background(Signal::derive(move || {
                solid(if hovered.get() {
                    Color::from_rgb8(66, 98, 220)
                } else {
                    Color::from_rgb8(96, 125, 240)
                })
            }))
            .on_click({
                let on_click = on_click.clone();
                move |_, _| on_click()
            })
            .on_key_down({
                let on_click = on_click.clone();
                move |cx, event| match &event.key {
                    Key::Named(NamedKey::Enter) => {
                        cx.prevent_default();
                        on_click();
                    }
                    // Clicked on release, like a pointer button.
                    Key::Character(text) if text == " " => cx.prevent_default(),
                    _ => {}
                }
            })
            .on_key_up(move |cx, event| {
                if matches!(&event.key, Key::Character(text) if text == " ") {
                    cx.prevent_default();
                    on_click();
                }
            })
            .on_focus(move |_, _| set_focused.set(true))
            .on_blur(move |_, _| set_focused.set(false))
            .on_hover(move |value| set_hovered.set(value))
            .append(),
    );
    cx.text_with({
        let label = label.into();
        move || label.get()
    })
    .append();
}

fn solid(color: Color) -> Paint {
    Paint::Solid(color)
}
