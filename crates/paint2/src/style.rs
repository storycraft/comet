//! Styles of boxes painting apart from their surroundings: transforms,
//! scrolling, stacking, opacity, filters and blending.

use anyrender::filters::FilterEffect;
use comet_geom::{AutoValue, Point, StyleUnit};
use comet_tree::style::define_style_props;
use kurbo::Affine;
use peniko::BlendMode;

define_style_props!(
    /// Transform of a box and its contents, applied around
    /// [`TransformOrigin`].
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub Transform: Affine = Affine::IDENTITY;
    /// Point of the border box the [`Transform`] is applied around.
    /// Percentages use the border box width and height. Defaults to the centre.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub TransformOrigin: Point<StyleUnit> = Point::new(StyleUnit::Percent(0.5), StyleUnit::Percent(0.5));

    /// Horizontal scroll position of a scroll container, in logical pixels
    /// from the left edge of its content. Only boxes whose
    /// [`Overflow`](comet_prelayout::style::bx::Overflow) scrolls or hides
    /// their overflow on an axis scroll; others ignore it. Clamped to the
    /// scrollable range when used.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub ScrollLeft: f64 = 0.0;
    /// Vertical scroll position of a scroll container, in logical pixels
    /// from the top edge of its content. See [`ScrollLeft`].
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub ScrollTop: f64 = 0.0;

    /// Whether the box always paints apart, with its contents, even without
    /// other styles of this module. Defaults to false.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub Layer: bool = false;

    /// Stacking order of a box among its siblings: higher values paint
    /// above lower ones, and negative values paint below the parent's own
    /// content. Auto stacks in tree order. Not inherited. A principal box or
    /// a piece of an inline element setting one starts a stacking context,
    /// see [`walk`](crate::walk).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub ZIndex: AutoValue<i32> = AutoValue::Auto;

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub Opacity: f64 = 1.0;

    /// Filter effects applied in order to a box and its contents, as a list
    /// of CSS filter functions.
    #[derive(Debug, Clone, PartialEq)]
    pub Filter: Vec<FilterEffect>;

    /// Filter effects applied in order to what is painted behind a box.
    #[derive(Debug, Clone, PartialEq)]
    pub BackdropFilter: Vec<FilterEffect>;

    /// Blend mode a box and its contents are composited with onto what is
    /// painted behind them.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub MixBlend: BlendMode;
);
