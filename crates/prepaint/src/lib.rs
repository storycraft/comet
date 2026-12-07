//! Paint data resolved for a fragment tree before its paint layers are built
//! and painted.
//!
//! A [`PrepaintTree`](tree::PrepaintTree) holds the [`FragmentData`] of every
//! box fragment, such as its border radius, and the [`LayoutInputData`] of
//! every layout input item, text items included. Inline items placing no box,
//! such as lines and glyph runs, have no data: they paint at their location
//! in the box owning them.
//!
//! Layer styles, such as transforms, opacities and scroll offsets, are not
//! resolved here: `comet-layer` resolves them into the paint layers. Building
//! the layers reads pre-paint data only to bound what fragments paint, with
//! their [`ink`] reach, and hit testing follows the box
//! shapes resolved here, see [`PrepaintTree::hit_local`](tree::PrepaintTree::hit_local).
//!
//! Box data only depends on the box and its item's props, so a box is
//! resolved again on its own. Item data also inherits from the parent item,
//! such as text colors and percentage outlines, so an item resolved to new
//! inherited values resolves its children again too, down to the items whose
//! values stay the same. To resolve an item again, mark it
//! [`DirtyFlags::PRE_PAINT`] with
//! [`DirtyMap::mark`](comet_prelayout::dirty::DirtyMap::mark)
//! and resolve from the root.
//!
//! The crate also holds what the later steps share:
//!
//! - [`style`]: the paint styles of boxes and text, read here and by the
//!   painter.
//! - [`fragment`]: the paint order of the fragments of a fragment tree.
//! - [`ink`]: how far fragments paint past their layout rects.
//! - [`shape`]: the shapes rounded boxes are painted and hit with.
//! - [`selection`]: text selection, the rectangles painted behind it, and
//!   the caret.

pub mod builder;
pub mod fragment;
pub mod ink;
pub mod prelude;
pub mod selection;
pub mod shape;
pub mod style;
pub mod tree;

use anyrender::NonUniformRoundedRectRadii;
use comet_layout::fragment::{BoxFragment, BoxFragmentType, FragmentGeometry};
#[cfg(doc)]
use comet_prelayout::dirty::DirtyFlags;
use comet_prelayout::input::LayoutInputKey;
use kurbo::{Point, Rect, Vec2};
use peniko::Color;

use crate::{
    shape::BoxShape,
    style::{BoxDecorationBreak, Paint},
};

/// Paint data of a layout input item, shared by all fragments it generates.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutInputData {
    /// Axes the item clips its overflow on. Its box fragment clips its
    /// contents to its own border box; inline part and anonymous boxes do not
    /// clip.
    /// Hiding or scrolling the overflow on one axis clips both, while
    /// `Overflow::Clip` only clips its own axis.
    pub clip: (bool, bool),

    /// Width of the outline drawn around the item's fragments, resolved from
    /// its [`OutlineWidth`](crate::style::OutlineWidth) with its font size.
    /// Percentages resolve against the parent item's outline width, 0 for
    /// the root. At least 0, and 0 if the item sets none.
    pub outline_width: f64,

    /// Distance between the outline and the border box, outwards, resolved
    /// from its [`OutlineOffset`](crate::style::OutlineOffset) with its font
    /// size. Negative offsets draw the outline inside the box. Percentages
    /// resolve against the parent item's outline offset, 0 for the root.
    /// 0 if the item sets none.
    pub outline_offset: f64,

    /// How the item's split fragments paint their background, border and
    /// border radius: its
    /// [`BoxDecorationBreak`], not
    /// inherited. See [`FragmentData::border_radii`].
    pub box_decoration_break: BoxDecorationBreak,

    /// Primary color of the item's content, like `currentColor`, which its
    /// glyph runs paint with: its [`Color`](crate::style::Color), or the
    /// parent item's color when
    /// [auto](comet_geom::AutoValue::Auto). Black for the
    /// root. Inherited along the input item tree, not the fragment tree, so a
    /// block inside an inline span inherits from the span.
    pub color: Paint,

    /// Whether the item's text can be selected: not when its
    /// [`Selectable`](crate::style::Selectable) is
    /// [`None`](crate::style::UserSelect::None), yes when it is `Text` or
    /// `Contain`, else as the parent item. `true` at the root.
    pub selectable: bool,

    /// The item a selection starting in the item's text must end in: the
    /// nearest of the item and its ancestors whose
    /// [`Selectable`](crate::style::Selectable) is
    /// [`Contain`](crate::style::UserSelect::Contain). `None` if no item is.
    pub selection_container: Option<LayoutInputKey>,

    /// Color the item's selected glyphs paint with: its
    /// [`SelectionColor`](crate::style::SelectionColor), or the parent
    /// item's when auto. [`DEFAULT_SELECTION_COLOR`] at the root.
    pub selection_color: Paint,

    /// Fill of the [selection rects](crate::selection::rects::SelectionRects)
    /// behind the item's selected glyphs, or over a selected atomic inline
    /// box: its
    /// [`SelectionFill`](crate::style::SelectionFill), or the parent item's
    /// when auto. [`DEFAULT_SELECTION_BACKGROUND`] at the root.
    pub selection_background: Paint,

    /// Whether a caret is drawn in the item's text, at the extent of a
    /// collapsed selection: its
    /// [`CaretVisibility`](crate::style::CaretVisibility), or the parent
    /// item's when it sets none. `false` at the root.
    pub caret_visible: bool,

    /// Color of the caret drawn in the item's text: its
    /// [`CaretColor`](crate::style::CaretColor), or the parent item's when it
    /// sets none. `None` if no item up to the root sets one: the caret then
    /// follows the item's own [color](Self::color), see
    /// [`Self::caret_paint`].
    pub caret_color: Option<Color>,

    /// Color of the decorations, such as underlines, of the item's text:
    /// its [`TextDecorationColor`](crate::style::TextDecorationColor), or
    /// the parent item's when auto. `None` if no item up to the root sets
    /// one: the decorations then follow the item's own
    /// [color](Self::color), see [`Self::text_decoration_paint`].
    pub text_decoration_color: Option<Color>,

    /// Stacking order of the item's box among its siblings: its
    /// [`ZIndex2`](crate::style::ZIndex2), or `None` when auto. Not
    /// inherited.
    pub z_index: Option<i32>,
}

/// The [selection color](LayoutInputData::selection_color) of the root: a
/// deep navy in the hue of the light, semi transparent
/// [selection background](DEFAULT_SELECTION_BACKGROUND), softer than black
/// while keeping about 7:1 contrast over it on a white page.
pub const DEFAULT_SELECTION_COLOR: Color = Color::from_rgb8(20, 48, 110);

/// The [selection background](LayoutInputData::selection_background) of the
/// root: semi transparent blue.
pub const DEFAULT_SELECTION_BACKGROUND: Color = Color::from_rgba8(0, 120, 255, 96);

impl LayoutInputData {
    /// How far the background, border and outline of a box of the item,
    /// laid out in `geometry`, paint past its border box: the border is
    /// stroked outside the box, up to its widest side, and the outline past
    /// its offset.
    pub fn ink_reach(&self, geometry: &FragmentGeometry) -> f64 {
        let outline = if self.outline_width > 0.0 {
            self.outline_offset + self.outline_width
        } else {
            0.0
        };

        geometry.border_width().max(outline)
    }

    /// Color the caret in the item's text is drawn with: its
    /// [caret color](Self::caret_color), or else its [color](Self::color)
    /// when solid, like `currentColor`, or else black.
    pub fn caret_paint(&self) -> Color {
        self.caret_color.unwrap_or(match self.color {
            Paint::Solid(color) => color,
            _ => Color::BLACK,
        })
    }

    /// Paint the decorations of the item's text, such as underlines, are
    /// drawn with: its [decoration color](Self::text_decoration_color), or
    /// else its [color](Self::color), like `currentColor`.
    pub fn text_decoration_paint(&self) -> Paint {
        match self.text_decoration_color {
            Some(color) => Paint::Solid(color),
            None => self.color.clone(),
        }
    }

    /// Whether `self` and `other` pass the same values down to the children
    /// of their item: those the children resolve with.
    pub fn inherits_same(&self, other: &Self) -> bool {
        self.color == other.color
            && self.selectable == other.selectable
            && self.selection_container == other.selection_container
            && self.selection_color == other.selection_color
            && self.selection_background == other.selection_background
            && self.caret_visible == other.caret_visible
            && self.caret_color == other.caret_color
            && self.text_decoration_color == other.text_decoration_color
            && self.outline_width == other.outline_width
            && self.outline_offset == other.outline_offset
    }
}

/// Paint data of a box fragment.
#[derive(Debug, Clone, PartialEq)]
pub struct FragmentData {
    /// Corner radii of the fragment's border box, resolved from its item's
    /// [`BorderRadius`](crate::style::BorderRadius) with its font size,
    /// against the fragment's own size: percentages of horizontal radii
    /// resolve against its width, those of vertical radii against its
    /// height. Radii are not scaled down to fit yet, see
    /// [`BoxShape::new`]. All four corners are resolved, also for split
    /// fragments, such as for outlines. Backgrounds, borders, clips and hit
    /// testing square the corners joining a linked fragment, unless its item
    /// clones its decoration, see [`Self::border_radii`].
    ///
    /// `None` for [anonymous](BoxFragmentType::Anonymous) boxes, which paint
    /// nothing, and items setting no radius.
    pub border_radius: Option<NonUniformRoundedRectRadii>,
}

impl FragmentData {
    /// Corner radii of the border of `fragment`, the box this data was
    /// resolved for, painted with `decoration_break`, its item's
    /// [`LayoutInputData::box_decoration_break`]: its
    /// [border radius](Self::border_radius), with the corners joining a
    /// linked box square when it breaks. Inline part boxes continue to the
    /// right of their previous box, other boxes below it. A box cloning its
    /// decoration keeps all four corners. Square if it has no border radius.
    pub fn border_radii(
        &self,
        fragment: &BoxFragment,
        decoration_break: BoxDecorationBreak,
    ) -> NonUniformRoundedRectRadii {
        self.border_radius
            .map_or_else(
                NonUniformRoundedRectRadii::default,
                |radii| match decoration_break {
                    BoxDecorationBreak::Break => split_radii(fragment, radii),
                    BoxDecorationBreak::Clone => radii,
                },
            )
    }

    /// The border box of `fragment`, the box this data was resolved for, in
    /// its local coordinates, rounded with its
    /// [border radii](Self::border_radii) for `decoration_break`, scaled
    /// down to fit as [`BoxShape::new`] does.
    pub fn border_rect(
        &self,
        fragment: &BoxFragment,
        decoration_break: BoxDecorationBreak,
    ) -> BoxShape {
        let size = fragment.layout.geometry.size;

        BoxShape::new(
            Rect::from_origin_size(Point::ORIGIN, (size.width, size.height)),
            self.border_radii(fragment, decoration_break),
        )
    }
}

/// The sides of a box fragment joining a linked fragment it was split
/// from.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct JoinedSides {
    pub left: bool,
    pub top: bool,
    pub right: bool,
    pub bottom: bool,
}

impl JoinedSides {
    /// The sides of `fragment` joining its linked fragments. Inline part
    /// boxes continue to the right of their previous box, other boxes below
    /// it.
    pub fn of(fragment: &BoxFragment) -> Self {
        let (prev, next) = (fragment.link.prev.is_some(), fragment.link.next.is_some());

        if fragment.box_type == BoxFragmentType::InlinePart {
            Self {
                left: prev,
                right: next,
                ..Self::default()
            }
        } else {
            Self {
                top: prev,
                bottom: next,
                ..Self::default()
            }
        }
    }

    /// Whether no side joins another fragment.
    pub fn is_empty(self) -> bool {
        self == Self::default()
    }
}

/// `radii` of `fragment`, with the corners joining a linked fragment square.
fn split_radii(
    fragment: &BoxFragment,
    mut radii: NonUniformRoundedRectRadii,
) -> NonUniformRoundedRectRadii {
    let joins = JoinedSides::of(fragment);

    if joins.left || joins.top {
        radii.top_left = Vec2::ZERO;
    }
    if joins.top || joins.right {
        radii.top_right = Vec2::ZERO;
    }
    if joins.right || joins.bottom {
        radii.bottom_right = Vec2::ZERO;
    }
    if joins.bottom || joins.left {
        radii.bottom_left = Vec2::ZERO;
    }

    radii
}
