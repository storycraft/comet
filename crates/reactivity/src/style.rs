//! Chainable style helpers.
//!
//! Every helper takes `impl Into<Signal<T>>`: a plain value, a signal, a memo
//! or a [`Signal::derive`] closure, and binds the matching prop with a render
//! effect, so the prop follows the value.
//!
//! ```ignore
//! cx.div()
//!     .padding(all(px(8)))
//!     .background(Signal::derive(move || if hovered.get() { dark } else { light }))
//!     .build()
//! ```

use comet_content::style as content;
use comet_geom::{AutoValue, Point, Rect, Size, StyleUnit};
use comet_layout::style::ContainerLayout;
use comet_layout_flex::{flex, style as flex_style};
use comet_paint2::style as paint2;
use comet_prelayout::style::bx;
use comet_prepaint::style as paint;
use reactive_graph::{traits::Get, wrappers::read::Signal};

use crate::{
    cx::NodeBuild,
    prop::{MergeProp, ReactiveProp},
};

/// Generate helpers binding `$prop` from a `Signal<$value>`.
macro_rules! style_helpers {
    ($($(#[$attr:meta])* $name:ident: $prop:ty => $value:ty;)*) => {$(
        $(#[$attr])*
        fn $name(self, value: impl Into<Signal<$value>>) -> Self {
            self.bind::<$prop, $value>(value)
        }
    )*};
}

/// Style helpers of a node being built, for the box, text and paint props.
///
/// Implement [`Self::bind`] to get every helper; other crates add helpers for
/// their own props with extension traits over `Styled`, like [`FlexStyled`].
pub trait Styled: Sized {
    /// Bind prop `P` to `value`, converting each value with `P::from`.
    fn bind<P, T>(self, value: impl Into<Signal<T>>) -> Self
    where
        P: ReactiveProp + From<T>,
        T: Clone + Send + Sync + 'static;

    /// Merge `value` into the prop `P` set earlier on the node, or set it
    /// if there is none. The value is fixed: a binding of `P` set earlier
    /// still writes its own value when it runs again, dropping the merge.
    fn merge<P: MergeProp>(self, value: P) -> Self;

    style_helpers! {
        // Display
        display_outer: bx::DisplayOuter => bx::DisplayOuter;
        display_inner: bx::DisplayInner => bx::DisplayInner;
        /// The algorithm laying out the children of a box with
        /// [`bx::DisplayInner::Container`].
        container_layout: ContainerLayout => ContainerLayout;

        // Position
        position: bx::Position => taffy::Position;
        inset: bx::Inset => Rect<AutoValue<StyleUnit>>;

        // Size
        size: bx::Size => Size<AutoValue<StyleUnit>>;
        min_size: bx::MinSize => Size<AutoValue<StyleUnit>>;
        max_size: bx::MaxSize => Size<AutoValue<StyleUnit>>;
        aspect_ratio: bx::AspectRatio => AutoValue<Size<f64>>;
        overflow: bx::Overflow => Point<taffy::Overflow>;
        box_sizing: bx::BoxSizing => taffy::BoxSizing;

        // Spacing
        margin: bx::Margin => Rect<AutoValue<StyleUnit>>;
        padding: bx::Padding => Rect<StyleUnit>;

        // Border
        border: bx::Border => Rect<StyleUnit>;
        border_join: bx::BorderJoin => kurbo::Join;
        border_miter_limit: bx::BorderMiterLimit => StyleUnit;
        border_start_cap: bx::BorderStartCap => kurbo::Cap;
        border_end_cap: bx::BorderEndCap => kurbo::Cap;
        border_dash_pattern: bx::BorderDashPattern => kurbo::Dashes;
        border_dash_offset: bx::BorderDashOffset => StyleUnit;
        border_radius: paint::BorderRadius => Rect<Point<StyleUnit>>;
        box_decoration_break: paint::BoxDecorationBreak => paint::BoxDecorationBreak;

        // Text
        font: bx::Font => parley::FontFamily<'static>;
        font_size: bx::FontSize => StyleUnit;
        font_variations: bx::FontVariations => parley::FontVariations<'static>;
        font_features: bx::FontFeatures => parley::FontFeatures<'static>;
        font_style: bx::FontStyle => parley::FontStyle;
        font_weight: bx::FontWeight => parley::FontWeight;
        locale: bx::Locale => parley::Language;
        underline: bx::Underline => bool;
        underline_offset: bx::UnderlineOffset => StyleUnit;
        underline_size: bx::UnderlineSize => StyleUnit;
        strikethrough_offset: bx::StrikethroughOffset => StyleUnit;
        strikethrough_size: bx::StrikethroughSize => StyleUnit;
        line_height: bx::LineHeight => StyleUnit;
        word_break: bx::WordBreak => parley::WordBreak;
        text_wrap_mode: bx::TextWrapMode => parley::TextWrapMode;
        word_spacing: bx::WordSpacing => StyleUnit;
        letter_spacing: bx::LetterSpacing => StyleUnit;
        text_align: bx::TextAlign => parley::Alignment;
        /// Let a press select the text of the node and its descendants, or
        /// not, or keep whether the node above does with [`AutoValue::Auto`].
        selectable: paint::Selectable => AutoValue<paint::UserSelect>;
        color: paint::Color => AutoValue<paint::Paint>;
        selection_color: paint::SelectionColor => AutoValue<paint::Paint>;
        selection_fill: paint::SelectionFill => AutoValue<paint::Paint>;
        /// Draw a caret at the extent of a collapsed selection in the text of
        /// the node and its descendants, or not.
        caret_visibility: paint::CaretVisibility => AutoValue<bool>;
        caret_color: paint::CaretColor => AutoValue<peniko::Color>;
        text_decoration_color: paint::TextDecorationColor => AutoValue<peniko::Color>;

        // Paint
        background: paint::Background => paint::Paint;
        border_fill: paint::BorderFill => paint::Paint;
        outline_fill: paint::OutlineFill => paint::Paint;
        anti_aliasing: paint::AntiAliasing => bool;
        outline_width: paint::OutlineWidth => StyleUnit;
        outline_offset: paint::OutlineOffset => StyleUnit;
        // Painting apart
        transform: paint2::Transform => kurbo::Affine;
        transform_origin: paint2::TransformOrigin => Point<StyleUnit>;
        layer: paint2::Layer => bool;
        z_index: paint2::ZIndex => AutoValue<i32>;
        opacity: paint2::Opacity => f64;
        filter: paint2::Filter => Vec<anyrender::filters::FilterEffect>;
        backdrop_filter: paint2::BackdropFilter => Vec<anyrender::filters::FilterEffect>;
        mix_blend: paint2::MixBlend => peniko::BlendMode;
        scroll_left: paint2::ScrollLeft => f64;
        scroll_top: paint2::ScrollTop => f64;

        // Content
        object_fit: content::ObjectFit => content::ObjectFit;
        object_anchor: content::ObjectAnchor => Point<StyleUnit>;
        object_position: content::ObjectPosition => Point<StyleUnit>;
    }
}

/// Flexbox helpers: [`flex`](Self::flex) to lay out the children as a flex
/// container, and the [`comet_layout_flex::styles`] props.
pub trait FlexStyled: Styled {
    /// Lay out the children with flexbox.
    fn flex(self) -> Self {
        self.display_inner(bx::DisplayInner::Container)
            .container_layout(flex())
    }

    style_helpers! {
        flex_direction: flex_style::FlexDirection => taffy::FlexDirection;
        flex_wrap: flex_style::FlexWrap => taffy::FlexWrap;
        flex_line_count: flex_style::FlexLineCount => u16;
        gap: flex_style::Gap => Size<StyleUnit>;
        align_items: flex_style::AlignItems => taffy::AlignItems;
        align_content: flex_style::AlignContent => taffy::AlignContent;
        justify_content: flex_style::JustifyContent => taffy::JustifyContent;
        flex_grow: flex_style::FlexGrow => f32;
        flex_shrink: flex_style::FlexShrink => f32;
        flex_basis: flex_style::FlexBasis => AutoValue<StyleUnit>;
        align_self: flex_style::AlignSelf => Option<taffy::AlignSelf>;
    }
}

impl<S: Styled> FlexStyled for S {}

impl Styled for NodeBuild<'_> {
    fn bind<P, T>(self, value: impl Into<Signal<T>>) -> Self
    where
        P: ReactiveProp + From<T>,
        T: Clone + Send + Sync + 'static,
    {
        let value = value.into();
        self.style_with(move || P::from(value.get()))
    }

    fn merge<P: MergeProp>(self, value: P) -> Self {
        NodeBuild::merge(self, value)
    }
}
