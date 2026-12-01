use comet::prelude::*;
use comet_geometry::AutoValue;
use comet_reactivity::cx::NodeBuild;
use peniko::Color;
use taffy::{AlignItems, FlexWrap, JustifyContent};

use super::{MUTED, panel, solid};

pub(super) fn showcase(cx: &UiCx) {
    let cx = &panel(cx, "01 / Flexbox", Color::WHITE);
    label(cx, "GROW / shared space in a 1 : 2 : 1 ratio");
    {
        let cx = &cx.within(flex_row(cx).append());
        for (caption, grow, color) in [
            ("1×", 1.0, Color::from_rgb8(224, 233, 255)),
            ("2× flexible", 2.0, Color::from_rgb8(198, 215, 255)),
            ("1×", 1.0, Color::from_rgb8(224, 233, 255)),
        ] {
            let cx = &cx.within(
                tile(cx, color)
                    .flex_basis(AutoValue::from(px(0)))
                    .flex_grow(grow)
                    .min_size(size(px(0), auto()))
                    .append(),
            );
            cx.text(caption).append();
        }
    }

    label(cx, "ALIGN / different heights, one bottom edge");
    {
        let cx = &cx.within(
            flex_row(cx)
                .align_items(AlignItems::END)
                .justify_content(JustifyContent::SPACE_BETWEEN)
                .append(),
        );
        for (caption, height) in [("Small", 32), ("Medium", 44), ("Tall", 56)] {
            let cx = &cx.within(
                tile(cx, Color::from_rgb8(222, 242, 233))
                    .size(size(auto(), px(height)))
                    .flex_grow(1.0)
                    .append(),
            );
            cx.text(caption).append();
        }
    }

    label(cx, "WRAP / resize the window to reflow these items");
    let cx = &cx.within(flex_row(cx).flex_wrap(FlexWrap::Wrap).append());
    for caption in [
        "Layout",
        "Text",
        "Styles",
        "Flexbox",
        "Wrapping",
        "Gaps",
        "Alignment",
        "Comet",
    ] {
        let cx = &cx.within(
            tile(cx, Color::from_rgb8(242, 238, 250))
                .flex_basis(AutoValue::from(px(112)))
                .flex_shrink(0.0)
                .append(),
        );
        cx.text(caption).append();
    }
}

fn flex_row(cx: &UiCx) -> NodeBuild<'_> {
    cx.div().flex().gap(size(px(8), px(8)))
}

fn label(cx: &UiCx, value: &str) {
    let cx = &cx.within(
        cx.div()
            .font_size(px(11))
            .font_weight(parley::FontWeight::SEMI_BOLD)
            .color(AutoValue::Value(solid(MUTED)))
            .padding(sides(px(10), px(0), px(6), px(0)))
            .append(),
    );
    cx.text(value).append();
}

/// A tile, left open for more styles and its caption.
fn tile(cx: &UiCx, color: Color) -> NodeBuild<'_> {
    cx.div()
        .background(solid(color))
        .border_radius(all(px(6)))
        .padding(axis(px(8), px(10)))
        .font_size(px(13))
        .font_weight(parley::FontWeight::SEMI_BOLD)
}
