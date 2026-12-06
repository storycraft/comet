use comet_tree::ui::Props;
use taffy::style::{BlockContainerStyle, BlockItemStyle, CoreStyle, OofItemStyle};

use super::conv;
use crate::style::LayoutConstraint;
use comet_geom::{self as geometry, AutoValue, StyleUnit};
use comet_prelayout::style::bx::{self, DisplayInner};

/// Box style adapter shared by layout algorithms.
///
/// Resolves constraint-dependent units during construction. Percentages remain
/// symbolic so the algorithm can choose their basis. Algorithm selection is independent
/// of this adapter, allowing custom containers to reuse the common box styles.
#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    block: bool,
    replaced: bool,
    position: taffy::Position,
    box_sizing: taffy::BoxSizing,
    overflow: taffy::Point<taffy::Overflow>,
    inset: taffy::Rect<taffy::LengthPercentageAuto>,
    size: taffy::Size<taffy::Dimension>,
    min_size: taffy::Size<taffy::LengthPercentageAuto>,
    max_size: taffy::Size<taffy::LengthPercentageAuto>,
    aspect_ratio: Option<f32>,
    margin: taffy::Rect<taffy::LengthPercentageAuto>,
    padding: taffy::Rect<taffy::LengthPercentage>,
    border: taffy::Rect<taffy::LengthPercentage>,
}

/// Box properties never inherit. Anonymous boxes use the declared defaults.
pub fn resolve(props: Option<Props>, cx: &LayoutConstraint) -> Style {
    resolve_tracked(props, cx, &mut |_| {})
}

/// The style of an anonymous box: the declared defaults, but never
/// positioned, so it is no containing block of out-of-flow boxes.
pub fn anonymous(cx: &LayoutConstraint) -> Style {
    Style {
        position: taffy::Position::Static,
        ..resolve(None, cx)
    }
}

/// Resolve a box style as [`resolve`], passing the unit of every length it
/// reads to `track`.
pub fn resolve_tracked(
    props: Option<Props>,
    cx: &LayoutConstraint,
    track: &mut dyn FnMut(StyleUnit),
) -> Style {
    macro_rules! value {
        ($prop:ident) => {
            props
                .map(Props::get_or_default::<bx::$prop>)
                .unwrap_or_default()
                .0
        };
    }

    let inner = props.and_then(|props| props.get::<DisplayInner>());

    Style {
        block: matches!(inner.as_deref(), None | Some(DisplayInner::Flow)),
        replaced: matches!(inner.as_deref(), Some(DisplayInner::Content(_))),
        position: value!(Position),
        box_sizing: value!(BoxSizing),
        overflow: conv::to_point(value!(Overflow), |v| v),
        inset: conv::to_rect(value!(Inset), |v| {
            conv::length_auto(tracked_auto(v, track), cx)
        }),
        size: conv::to_size(value!(Size), |v| {
            conv::dimension(tracked_auto(v, track), cx)
        }),
        min_size: conv::to_size(value!(MinSize), |v| {
            conv::length_auto(tracked_auto(v, track), cx)
        }),
        max_size: conv::to_size(value!(MaxSize), |v| {
            conv::length_auto(tracked_auto(v, track), cx)
        }),
        aspect_ratio: props
            .and_then(Props::get_cloned)
            .and_then(|bx::AspectRatio(ratio)| aspect_ratio(ratio)),
        margin: conv::to_rect(value!(Margin), |v| {
            conv::length_auto(tracked_auto(v, track), cx)
        }),
        padding: conv::to_rect(value!(Padding), |v| conv::length(tracked(v, track), cx)),
        border: conv::to_rect(value!(Border), |v| conv::length(tracked(v, track), cx)),
    }
}

fn tracked(unit: StyleUnit, track: &mut dyn FnMut(StyleUnit)) -> StyleUnit {
    track(unit);
    unit
}

fn tracked_auto(
    value: AutoValue<StyleUnit>,
    track: &mut dyn FnMut(StyleUnit),
) -> AutoValue<StyleUnit> {
    if let AutoValue::Value(unit) = value {
        track(unit);
    }

    value
}

impl Style {
    /// Whether a block level box with this style establishes a new block
    /// formatting context: its inner display is not flow, or its overflow
    /// is hidden or scrolls.
    pub fn establishes_flow_root(&self) -> bool {
        !self.block
            || self.overflow.x.is_scroll_container()
            || self.overflow.y.is_scroll_container()
    }
}

impl CoreStyle for Style {
    type CustomIdent = String;

    fn is_block(&self) -> bool {
        self.block
    }

    fn is_replaced(&self) -> bool {
        self.replaced
    }

    /// Replaced boxes, displaying a content, resolve an auto width to the
    /// size of their content instead of being stretched by block layout, as
    /// in Taffy's own style.
    fn is_compressible_replaced(&self) -> bool {
        self.replaced
    }

    fn position(&self) -> taffy::Position {
        self.position
    }

    fn box_sizing(&self) -> taffy::BoxSizing {
        self.box_sizing
    }

    fn overflow(&self) -> taffy::Point<taffy::Overflow> {
        self.overflow
    }

    fn inset(&self) -> taffy::Rect<taffy::LengthPercentageAuto> {
        self.inset
    }

    fn size(&self) -> taffy::Size<taffy::Dimension> {
        self.size
    }

    fn min_size(&self) -> taffy::Size<taffy::LengthPercentageAuto> {
        self.min_size
    }

    fn max_size(&self) -> taffy::Size<taffy::LengthPercentageAuto> {
        self.max_size
    }

    fn aspect_ratio(&self) -> Option<f32> {
        self.aspect_ratio
    }

    fn margin(&self) -> taffy::Rect<taffy::LengthPercentageAuto> {
        self.margin
    }

    fn padding(&self) -> taffy::Rect<taffy::LengthPercentage> {
        self.padding
    }

    fn border(&self) -> taffy::Rect<taffy::LengthPercentage> {
        self.border
    }
}

impl BlockContainerStyle for Style {}

impl BlockItemStyle for Style {}

impl OofItemStyle for Style {}

/// Width over height of `ratio`, if set and neither is empty.
fn aspect_ratio(ratio: AutoValue<geometry::Size<f64>>) -> Option<f32> {
    match ratio {
        AutoValue::Value(ratio) if ratio.width > 0.0 && ratio.height > 0.0 => {
            Some((ratio.width / ratio.height) as f32)
        }
        _ => None,
    }
}
