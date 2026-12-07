use comet_content::ContentId;
use comet_geom::{AutoValue, Point, Rect, StyleUnit};
use comet_tree::style::{StyleProp, define_style_props};

define_style_props!(
    // Box draw styles
    /// Paint filling the border box of a node, behind its border.
    #[derive(Debug, Clone, PartialEq)]
    pub Background: Paint;
    #[derive(Debug, Clone, PartialEq)]
    pub BorderFill: Paint;
    #[derive(Debug, Clone, PartialEq)]
    pub OutlineFill: Paint;

    /// Whether the node's shapes and glyphs are drawn with anti-aliased
    /// edges: its background, border, outline, glyphs and selection
    /// background. Not inherited.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub AntiAliasing: bool = true;

    /// Width of the outline. Percentages resolve against the parent's
    /// outline width.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub OutlineWidth: StyleUnit;

    /// Distance between the outline and the border box. Percentages resolve
    /// against the parent's outline offset.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub OutlineOffset: StyleUnit;

    /// Elliptical corner radii, clockwise from top-left, using Rect's
    /// top/right/bottom/left slots: top-left, top-right, bottom-right and
    /// bottom-left. Each corner's `x` is its horizontal radius, resolving
    /// percentages against the border box width, and `y` its vertical
    /// radius, against the border box height.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub BorderRadius: Rect<Point<StyleUnit>> = Rect::default();

    // Text selection
    /// How the text of the node and its descendants can be selected, or
    /// [`AutoValue::Auto`] to select as the parent does. Text is selectable
    /// at the root. Resolved into
    /// [`LayoutInputData::selectable`](crate::LayoutInputData::selectable)
    /// and
    /// [`LayoutInputData::selection_container`](crate::LayoutInputData::selection_container).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub Selectable: AutoValue<UserSelect> = AutoValue::Auto;

    // Content draw styles
    /// Primary color of the content of a node and its descendants, like
    /// `currentColor`: its text is drawn with it. Auto follows the parent's
    /// color, black at the root. Resolved into
    /// [`LayoutInputData::color`](crate::LayoutInputData::color).
    #[derive(Debug, Clone, PartialEq)]
    pub Color: AutoValue<Paint> = AutoValue::Auto;

    /// Color of the selected text of a node and its descendants. Auto
    /// follows the parent's selection color, a deep navy at the root.
    #[derive(Debug, Clone, PartialEq)]
    pub SelectionColor: AutoValue<Paint> = AutoValue::Auto;

    /// Fill behind the selected text of a node and its descendants. Auto
    /// follows the parent's selection fill, a semi transparent blue at the
    /// root.
    #[derive(Debug, Clone, PartialEq)]
    pub SelectionFill: AutoValue<Paint> = AutoValue::Auto;

    // Caret
    /// Whether a caret is drawn in the text of a node and its descendants,
    /// at the extent of a collapsed selection in it. A node without it
    /// follows its parent, no caret at the root. Resolved into
    /// [`LayoutInputData::caret_visible`](crate::LayoutInputData::caret_visible).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub CaretVisibility: AutoValue<bool> = AutoValue::Auto;

    /// Color of the caret drawn in the text of a node and its descendants.
    /// A node without it follows its parent, and the caret is drawn in the
    /// [`Color`] of its text when no node sets one. Resolved into
    /// [`LayoutInputData::caret_color`](crate::LayoutInputData::caret_color).
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub CaretColor: AutoValue<peniko::Color> = AutoValue::Auto;

    // Text decoration
    /// Color of the decorations, such as underlines, of the text of a node
    /// and its descendants. Auto follows the parent's, and the decorations
    /// are drawn in the [`Color`] of their text when no node sets one, like
    /// `currentColor`. Resolved into
    /// [`LayoutInputData::text_decoration_color`](crate::LayoutInputData::text_decoration_color).
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub TextDecorationColor: AutoValue<peniko::Color> = AutoValue::Auto;

    // Stacking
    /// Stacking order of a box among its siblings: higher values paint
    /// above lower ones, and negative values paint below the parent's own
    /// content. Auto stacks in tree order. Not inherited. Resolved into
    /// [`LayoutInputData::z_index`](crate::LayoutInputData::z_index).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub ZIndex2: AutoValue<i32> = AutoValue::Auto;

);

/// How the text of a node and its descendants can be selected, set with
/// [`Selectable`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UserSelect {
    /// The text cannot be selected at all: pressing it selects nothing.
    None,
    /// The text can be selected.
    Text,
    /// The text can be selected, like [`Self::Text`], but a selection
    /// starting in the node's subtree ends in it too, and, like an editable
    /// element on the web, a selection from outside selects it whole or not
    /// at all.
    Contain,
}

/// How the background, border and border radius of a box split into
/// several fragments, such as an inline element broken across lines, are
/// painted on each fragment. Not inherited. Resolved into
/// [`LayoutInputData::box_decoration_break`](crate::LayoutInputData::box_decoration_break).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BoxDecorationBreak {
    /// The fragments are painted as pieces of one box: the sides joining
    /// another fragment have no border, and their corners are square.
    #[default]
    Break,
    /// Each fragment is painted as a box of its own, closed on every side:
    /// all four corners keep the border radius.
    Clone,
}

impl StyleProp for BoxDecorationBreak {}

/// How a shape or glyph run is filled, such as by a box's
/// [`Background`] or a node's [`Color`].
#[derive(Debug, Clone, PartialEq, derive_more::From)]
pub enum Paint {
    /// A solid color.
    Solid(#[from] peniko::Color),
    /// A gradient.
    Gradient(#[from] peniko::Gradient),
    /// The content of the id, drawn over the filled shape.
    Content(#[from] ContentId),
}
