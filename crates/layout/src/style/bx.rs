use std::sync::Arc;

use comet_content::ContentId;
use comet_tree::style::{StyleProp, define_style_props};
use kurbo;
use parley;
use taffy;

use crate::container::ContainerLayout;
use comet_geometry as geometry;
use comet_geometry::{AutoValue, Point, Rect, StyleUnit};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DisplayOuter {
    #[default]
    /// Element generates a block layout box.
    Block,
    /// Element is part of inline content.
    Inline,
}
impl StyleProp for DisplayOuter {}

#[derive(Default, Clone)]
pub enum DisplayInner {
    #[default]
    /// Generate layout boxes and display children using Flow layout.
    Flow,
    /// Lay out independent child boxes using a custom algorithm.
    Container(Arc<dyn ContainerLayout>),
    /// Establish a new flow context and layout children inside.
    FlowRoot,
    /// Display the external content of the id inside, sized and drawn by
    /// it, as a replaced element. Children will not be laid out.
    Content(ContentId),
}
impl StyleProp for DisplayInner {}

/// Containers are equal when they share the same algorithm instance, and
/// contents when they show the same content.
impl PartialEq for DisplayInner {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Container(a), Self::Container(b)) => Arc::ptr_eq(a, b),
            (Self::Content(a), Self::Content(b)) => a == b,
            _ => core::mem::discriminant(self) == core::mem::discriminant(other),
        }
    }
}

define_style_props!(
    // Position
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub Position: taffy::Position = taffy::Position::Relative;
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub Inset: Rect<AutoValue<StyleUnit>> = Rect::default();

    // Size and modes
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub Size: geometry::Size<AutoValue<StyleUnit>> = geometry::Size::default();
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub MinSize: geometry::Size<AutoValue<StyleUnit>> = geometry::Size::default();
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub MaxSize: geometry::Size<AutoValue<StyleUnit>> = geometry::Size::default();
    /// Aspect ratio of the box, as a width and a height, or
    /// [`AutoValue::Auto`] for none of its own. A box displaying a content
    /// also measures and draws the content with it, and follows the
    /// content's own when auto. Defaults to auto.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub AspectRatio: AutoValue<geometry::Size<f64>> = AutoValue::Auto;
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub Overflow: Point<taffy::Overflow> = Point::default();
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub BoxSizing: taffy::BoxSizing = taffy::BoxSizing::BorderBox;

    // Margin; padding
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub Margin: Rect<AutoValue<StyleUnit>> = Rect::new(
        Point::new(AutoValue::value_default(), AutoValue::value_default()),
        Point::new(AutoValue::value_default(), AutoValue::value_default()),
    );
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub Padding: Rect<StyleUnit> = Rect::default();

    // border styles.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub Border: Rect<StyleUnit> = Rect::default();
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub BorderJoin: kurbo::Join = kurbo::Join::Bevel;
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub BorderMiterLimit: StyleUnit = StyleUnit::ZERO;
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub BorderStartCap: kurbo::Cap = kurbo::Cap::Butt;
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub BorderEndCap: kurbo::Cap = kurbo::Cap::Butt;
    #[derive(Debug, Clone, PartialEq)]
    pub BorderDashPattern: kurbo::Dashes = kurbo::Dashes::default();
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub BorderDashOffset: StyleUnit = StyleUnit::ZERO;

    // Font settings
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub Font: parley::FontFamily<'static>;
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub FontSize: StyleUnit;
    #[derive(Debug, Clone, PartialEq)]
    pub FontVariations: parley::FontVariations<'static>;
    #[derive(Debug, Clone, PartialEq)]
    pub FontFeatures: parley::FontFeatures<'static>;
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub FontStyle: parley::FontStyle;
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub FontWeight: parley::FontWeight;

    // Locale
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub Locale: parley::Language;

    // Underline
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub UnderlineOffset: StyleUnit;
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub UnderlineSize: StyleUnit;

    // Strikethrough
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub StrikethroughOffset: StyleUnit;
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub StrikethroughSize: StyleUnit;

    // Line settings
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub LineHeight: StyleUnit;
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub WordBreak: parley::WordBreak;
    /// Whether lines wrap at soft wrap opportunities, or only at hard
    /// breaks.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub TextWrapMode: parley::TextWrapMode;

    // Text spacing
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub WordSpacing: StyleUnit;
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub LetterSpacing: StyleUnit;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub TextAlign: parley::Alignment;
);

impl Position {
    /// Whether a box with this position is taken out of flow.
    pub const fn is_out_of_flow(self) -> bool {
        matches!(self.0, taffy::Position::Absolute)
    }
}
