use comet::prelude::*;
use comet_geometry::{AutoValue, Rect, StyleUnit};
use comet_reactivity::cx::NodeBuild;
use peniko::Color;
use taffy::Position;

use super::{panel, solid};

pub(super) fn showcase(cx: &UiCx) {
    let cx = &panel(
        cx,
        "05 / Absolute positioning",
        Color::from_rgb8(236, 246, 250),
    );
    // Positioned boxes are containing blocks for their absolute
    // descendants.
    let cx = &cx.within(
        cx.div()
            .position(Position::Relative)
            .min_size(size(auto(), px(210)))
            // Room above and below the flow for the corner tags.
            .padding(axis(px(44), px(14)))
            .background(solid(Color::WHITE))
            .border_radius(all(px(10)))
            .append(),
    );
    stage(cx);
}

fn stage(cx: &UiCx) {
    cx.text(
            "Absolute boxes leave the flow, so this text and the cards below are laid out as if the tags were not there.",
        )
        .append();

    // A relative card anchors its own absolute badge.
    {
        let cx = &cx.within(
            card(cx, Color::from_rgb8(224, 233, 255))
                .position(Position::Relative)
                .append(),
        );
        cx.text("Relative card").append();
        let cx = &cx.within(
            tag(
                cx,
                Color::from_rgb8(229, 72, 77),
                sides(px(-8), px(-8), auto(), auto()),
            )
            .color(AutoValue::Value(solid(Color::WHITE)))
            .border_radius(all(px(10)))
            .append(),
        );
        cx.text("3").append();
    }

    // A static card is not a containing block: its absolute child is placed
    // against the stage instead.
    {
        let built = card(cx, Color::from_rgb8(255, 236, 214)).position(Position::Static);
        let built_key = built.append();
        let cx = &cx.within(built_key);
        cx.text("Static card").append();
        let cx = &cx.within(
            tag(
                cx,
                Color::from_rgb8(255, 210, 160),
                sides(auto(), px(12), px(12), auto()),
            )
            .append(),
        );
        cx.text("declared in the static card").append();
        built_key
    };

    cx.within(
        tag(
            cx,
            Color::from_rgb8(198, 236, 220),
            sides(px(12), px(12), auto(), auto()),
        )
        .append(),
    )
    .text("top 12 · right 12")
    .append();

    let cx = &cx.within(
        tag(
            cx,
            Color::from_rgb8(226, 214, 250),
            sides(auto(), auto(), px(12), px(12)),
        )
        .append(),
    );
    cx.text("bottom 12 · left 12").append();
}

fn card(cx: &UiCx, color: Color) -> NodeBuild<'_> {
    cx.div()
        .size(size(percent(50), auto()))
        .padding(all(px(10)))
        .margin(sides(px(12), px(0), px(0), px(0)))
        .background(solid(color))
        .border_radius(all(px(8)))
        .font_weight(parley::FontWeight::SEMI_BOLD)
}

fn tag(cx: &UiCx, color: Color, inset: Rect<AutoValue<StyleUnit>>) -> NodeBuild<'_> {
    cx.div()
        .position(Position::Absolute)
        .inset(inset)
        .padding(axis(px(3), px(8)))
        .background(solid(color))
        .border_radius(all(px(6)))
        .font_size(px(12))
        .font_weight(parley::FontWeight::SEMI_BOLD)
}
