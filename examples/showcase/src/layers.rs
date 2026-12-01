use anyrender::filters::FilterEffect;
use comet::prelude::*;
use comet_geometry::AutoValue;
use comet_reactivity::cx::NodeBuild;
use comet_tree::node::NodeKey;
use kurbo::{Affine, Vec2};
use peniko::{BlendMode, Color, Mix};
use taffy::{Overflow, Position};

use super::{MUTED, panel, solid};

/// The transforms panel and the effects panel.
pub(super) fn showcase(cx: &UiCx) {
    transforms(cx);
    effects(cx);
}

fn transforms(cx: &UiCx) {
    let cx = &panel(cx, "06 / Transforms", Color::from_rgb8(250, 240, 246));
    transform_origins(cx);
    nested_transforms(cx);
}

fn effects(cx: &UiCx) {
    let cx = &panel(
        cx,
        "07 / Opacity, z-index, filters + blending",
        Color::from_rgb8(240, 244, 250),
    );
    opacity(cx);
    z_index(cx);
    filters(cx);
    mix_blend(cx);
}

/// The same rotation around different transform origins. Transforms do not
/// move the layout: the cards keep their row slots.
fn transform_origins(cx: &UiCx) {
    caption(cx, "Transform origin");
    let cx = &cx.within(row(cx).append());
    for (label, x, y, color) in [
        ("top left", 0, 0, Color::from_rgb8(255, 214, 231)),
        ("centre", 50, 50, Color::from_rgb8(224, 233, 255)),
        ("bottom right", 100, 100, Color::from_rgb8(222, 242, 233)),
    ] {
        card(cx, label, color)
            .transform(Affine::rotate(10f64.to_radians()))
            .transform_origin(point(percent(x), percent(y)))
            .append();
    }

    // Origins also take lengths, and combine with any transform.
    card(cx, "scale · 12px", Color::from_rgb8(255, 236, 200))
        .transform(Affine::scale(0.8))
        .transform_origin(point(px(12), px(12)))
        .append();
}

/// Opacity fades a box together with its contents, as one group.
fn opacity(cx: &UiCx) {
    caption(cx, "Opacity");
    let cx = &cx.within(row(cx).append());
    for opacity in [1.0, 0.7, 0.4] {
        card(
            cx,
            &format!("opacity {opacity}"),
            Color::from_rgb8(212, 198, 250),
        )
        .opacity(opacity)
        .append();
    }

    // The overlapping children fade as one: they do not show through each
    // other.
    {
        let built = card(cx, "group 0.5", Color::from_rgb8(255, 222, 161)).opacity(0.5);
        let built_key = built.append();
        let cx = &cx.within(built_key);
        chip(cx, Color::from_rgb8(229, 72, 77))
            .margin(axis(px(6), px(0)))
            .append();
        chip(cx, Color::from_rgb8(31, 111, 87))
            .margin(sides(px(-14), px(0), px(0), px(16)))
            .append();
        built_key
    };
}

/// Overlapping cards paint by z-index. Auto z-index cards paint in tree
/// order, after negative layers and before positive ones.
fn z_index(cx: &UiCx) {
    caption(cx, "Z-index");
    // The row starts its own layer, so negative layers paint above its
    // background instead of below the panel's.
    let cx = &cx.within(
        row(cx)
            .gap(size(px(0), px(0)))
            .z_index(AutoValue::Value(0))
            .background(solid(Color::WHITE))
            .border_radius(all(px(10)))
            .append(),
    );
    let cards = [
        ("z 2", AutoValue::Value(2), Color::from_rgb8(255, 214, 231)),
        (
            "z -1",
            AutoValue::Value(-1),
            Color::from_rgb8(224, 233, 255),
        ),
        ("auto", AutoValue::Auto, Color::from_rgb8(222, 242, 233)),
        ("z 1", AutoValue::Value(1), Color::from_rgb8(255, 236, 200)),
    ];
    for (index, (label, z_index, color)) in cards.into_iter().enumerate() {
        // Each card overlaps the previous one and sits a little lower.
        let left = if index == 0 { 0 } else { -40 };
        card(cx, label, color)
            .z_index(z_index)
            .margin(sides(px(index as f64 * 8.0), px(0), px(0), px(left)))
            .append();
    }
}

/// Filters apply to a box and its contents as one group, in its local
/// coordinates.
fn filters(cx: &UiCx) {
    caption(cx, "Filters");
    let cx = &cx.within(row(cx).append());
    card(cx, "blur 1.5", Color::from_rgb8(212, 198, 250))
        .filter(vec![FilterEffect::blur(1.5)])
        .append();
    card(cx, "drop shadow", Color::WHITE)
        .filter(vec![FilterEffect::drop_shadow(
            3.0,
            4.0,
            3.0,
            Color::from_rgba8(36, 46, 63, 90),
        )])
        .append();
    // The filter sees the box and its children as one image: the
    // shadow follows the chip poking out of the card too.
    {
        let cx = &cx.within(
            card(cx, "shadow · group", Color::from_rgb8(255, 214, 231))
                .filter(vec![FilterEffect::drop_shadow(
                    0.0,
                    6.0,
                    2.0,
                    Color::from_rgba8(229, 72, 77, 120),
                )])
                .append(),
        );
        chip(cx, Color::from_rgb8(229, 72, 77))
            .margin(sides(px(6), px(0), px(0), px(96)))
            .append();
    }

    // Offsets are in the box's local coordinates, so they turn with
    // it.
    card(cx, "offset · rotated", Color::from_rgb8(222, 242, 233))
        .filter(vec![FilterEffect::Offset(Vec2::new(12.0, 0.0))])
        .transform(Affine::rotate(20f64.to_radians()))
        .append();
}

/// Blend modes composite a box and its contents, as one group, onto what is
/// painted behind it: here the row and its stripe.
fn mix_blend(cx: &UiCx) {
    caption(cx, "Mix blend");
    // The row anchors the stripe running behind the cards.
    let cx = &cx.within(
        row(cx)
            .position(Position::Relative)
            .background(solid(Color::from_rgb8(255, 196, 120)))
            .border_radius(all(px(10)))
            .append(),
    );
    // A stripe running behind every card, so each mode shows on two
    // backdrop colours.
    cx.div()
        .position(Position::Absolute)
        .inset(sides(px(28), px(0), auto(), px(0)))
        .size(size(auto(), px(18)))
        .background(solid(Color::from_rgb8(52, 84, 209)))
        .append();

    for (label, mix) in [
        ("normal", Mix::Normal),
        ("multiply", Mix::Multiply),
        ("screen", Mix::Screen),
        ("difference", Mix::Difference),
    ] {
        card(cx, label, Color::from_rgb8(120, 200, 170))
            .mix_blend(BlendMode::from(mix))
            .append();
    }

    // The card and its chip blend as one image: the chip does not
    // blend with the card under it.
    {
        let built = card(cx, "multiply · group", Color::from_rgb8(212, 198, 250))
            .mix_blend(BlendMode::from(Mix::Multiply));
        let built_key = built.append();
        let cx = &cx.within(built_key);
        chip(cx, Color::from_rgb8(229, 72, 77))
            .margin(axis(px(6), px(0)))
            .append();
        built_key
    };
}

/// Nested transforms multiply, and overflow clips transformed contents.
fn nested_transforms(cx: &UiCx) {
    caption(cx, "Nesting + clipping");

    // Text colors are inherited through transforms.
    {
        let cx = &cx.within(
            card(cx, "rotated parent", Color::from_rgb8(236, 228, 255))
                .size(size(px(260), auto()))
                .margin(axis(px(18), px(16)))
                .color(AutoValue::Value(solid(Color::from_rgb8(96, 65, 177))))
                .transform(Affine::rotate((-4f64).to_radians()))
                .append(),
        );
        card(cx, "translated child", Color::from_rgb8(212, 198, 250))
            .size(size(px(170), auto()))
            .margin(sides(px(8), px(0), px(0), px(0)))
            .transform(Affine::translate((60.0, 0.0)))
            .append();
    }

    // The clip also applies to the translucent strip, painting in its own
    // layer.
    let cx = &cx.within(
        cx.div()
            .size(size(auto(), px(64)))
            .overflow(point(Overflow::Hidden, Overflow::Hidden))
            .padding(all(px(10)))
            .background(solid(Color::WHITE))
            .border_radius(all(px(10)))
            .append(),
    );
    card(
        cx,
        "overflow clips this rotated, translucent strip at the stage edges",
        Color::from_rgb8(255, 222, 161),
    )
    .size(size(px(640), auto()))
    .opacity(0.8)
    .transform(Affine::rotate((-5f64).to_radians()))
    .transform_origin(point(px(200), percent(50)))
    .append();
}

fn caption(cx: &UiCx, label: &str) {
    let cx = &cx.within(
        cx.div()
            .font_size(px(12))
            .font_weight(parley::FontWeight::SEMI_BOLD)
            .color(AutoValue::Value(solid(MUTED)))
            .padding(sides(px(8), px(0), px(4), px(0)))
            .append(),
    );
    cx.text(label).append();
}

fn row(cx: &UiCx) -> NodeBuild<'_> {
    cx.div()
        .flex()
        .gap(size(px(16), px(16)))
        .padding(axis(px(10), px(8)))
}

/// A labelled card, left open for more styles and children. The label comes
/// before them.
fn card<'a>(cx: &'a UiCx, label: &str, color: Color) -> Card<'a> {
    Card {
        build: cx
            .div()
            .size(size(px(110), auto()))
            .padding(axis(px(10), px(12)))
            .background(solid(color))
            .border_radius(all(px(8)))
            .font_size(px(14))
            .font_weight(parley::FontWeight::SEMI_BOLD),
        label: label.to_owned(),
    }
}

/// A card being built: [`Styled`] like a node, with its label added first
/// when it is finished.
struct Card<'a> {
    build: NodeBuild<'a>,
    label: String,
}

impl Card<'_> {
    /// Append the card with its label.
    fn append(self) -> NodeKey {
        let cx = self.build.cx();
        let key = self.build.append();
        cx.within(key).text(self.label).append();
        key
    }
}

impl Styled for Card<'_> {
    fn bind<P, T>(self, value: impl Into<Signal<T>>) -> Self
    where
        P: ReactiveProp + From<T>,
        T: Clone + Send + Sync + 'static,
    {
        Self {
            build: self.build.bind::<P, T>(value),
            label: self.label,
        }
    }

    fn merge<P: MergeProp>(self, value: P) -> Self {
        Self {
            build: self.build.merge(value),
            label: self.label,
        }
    }
}

/// A small solid square.
fn chip(cx: &UiCx, color: Color) -> NodeBuild<'_> {
    cx.div()
        .size(size(px(28), px(20)))
        .background(solid(color))
        .border_radius(all(px(4)))
}
