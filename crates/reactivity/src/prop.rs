//! Which pipeline steps a prop change invalidates.

use bitflags::bitflags;
use comet_content::style as content;
use comet_layout::style::ContainerLayout;
use comet_layout_flex::style as flex;
use comet_paint2::style as paint2;
use comet_prelayout::{dirty::DirtyFlags, style::bx};
use comet_prepaint::style as paint;
use comet_tree::{node::Text, style::StyleProp};

bitflags! {
    /// What a change of a node invalidates, from the steps that read it.
    ///
    /// Layout flags include [`Self::PAINT`]: whatever is laid out or
    /// pre-painted again paints differently. [`Self::LAYER`] does not: a
    /// layer moved, transformed or blended again composites the same
    /// contents. Neither includes [`Self::A11Y`]: the accessibility build
    /// follows the layout's own flags, so it is only for changes the layout
    /// does not see. [`Self::FRAME`] invalidates nothing.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct PropHint: u16 {
        /// What its fragments paint changed, such as its background: they
        /// are painted again, with the layers they paint in.
        const PAINT = 1 << 0;
        /// Its fragments are pre-painted again.
        const PRE_PAINT = 1 << 1 | Self::PAINT.bits();
        /// Its box is laid out again.
        const BOX_LAYOUT = 1 << 2 | Self::PAINT.bits();
        /// Its children changed: they are built and laid out again.
        const CHILDREN = 1 << 3 | Self::PAINT.bits();
        /// Its inherited text style is resolved again. Items whose text
        /// styles change are laid out again.
        const TEXT_STYLE = 1 << 4 | Self::PAINT.bits();
        /// Its accessibility nodes are resolved again.
        const A11Y = 1 << 5;
        /// The layers its fragments start are checked and resolved again,
        /// and composited again.
        const LAYER = 1 << 6;
        /// The node asks for the next frame without changing, such as while
        /// it animates: nothing is laid out, painted or composited again
        /// for it.
        const FRAME = 1 << 7;
        /// The inline content holding it, or established by it, is shaped
        /// again, and its box laid out again.
        const SHAPE = 1 << 8 | Self::BOX_LAYOUT.bits();
        /// Its display is resolved again. Items resolving differently are
        /// laid out again.
        const DISPLAY = 1 << 9 | Self::PAINT.bits();
    }
}

impl PropHint {
    /// Whether the change asks for the next frame: it paints or composites
    /// differently, or asks for it on its own.
    pub const fn redraws(self) -> bool {
        self.intersects(Self::PAINT.union(Self::LAYER).union(Self::FRAME))
    }

    /// The flags to mark on the node's layout item. Empty when the layout
    /// has nothing to do.
    pub const fn layout(self) -> DirtyFlags {
        let mut flags = DirtyFlags::empty();
        if self.contains(Self::PAINT) {
            flags = flags.union(DirtyFlags::PAINT);
        }
        if self.contains(Self::PRE_PAINT) {
            flags = flags.union(DirtyFlags::PRE_PAINT);
        }
        if self.contains(Self::LAYER) {
            flags = flags.union(DirtyFlags::LAYER);
        }
        if self.contains(Self::BOX_LAYOUT) {
            flags = flags.union(DirtyFlags::BOX_LAYOUT);
        }
        if self.contains(Self::CHILDREN) {
            flags = flags.union(DirtyFlags::CHILDREN);
        }
        if self.contains(Self::TEXT_STYLE) {
            flags = flags.union(DirtyFlags::TEXT_STYLE);
        }
        if self.contains(Self::SHAPE) {
            flags = flags.union(DirtyFlags::SHAPE);
        }
        if self.contains(Self::DISPLAY) {
            flags = flags.union(DirtyFlags::DISPLAY);
        }
        flags
    }
}

/// A prop that can be bound to a reactive value.
///
/// Implement it for custom props, choosing the flags of the first step of
/// each kind that reads the prop. Later layout steps follow from it: a laid
/// out item is pre-painted again, and its layers resolved again.
///
/// Most props invalidate the same steps whatever their values. Others tell
/// changes apart from the two values, like [`bx::Position`], which lays out
/// the whole flow again only when the box moves in or out of flow.
pub trait ReactiveProp: StyleProp + PartialEq {
    /// Flags recorded for the node when the prop changes between `self` and
    /// `other`, where `None` is a node without the prop. Only called when
    /// the values differ.
    ///
    /// Symmetric: a change and its reverse invalidate the same steps, so
    /// the call does not say which value is the new one.
    /// - Changing from `a` to `b` and from `b` to `a` are both
    ///   `b.hint(Some(&a))` or `a.hint(Some(&b))`, which return the same.
    /// - Setting `a` on a node without the prop and removing `a` from a
    ///   node are both `a.hint(None)`.
    fn hint(&self, other: Option<&Self>) -> PropHint;
}

/// A prop whose values combine, like a handler prop holding several
/// listeners.
pub trait MergeProp: ReactiveProp {
    /// Combine `other`, set later, into `self`.
    fn merge(&mut self, other: Self);
}

const TEXT_STYLE: PropHint = PropHint::TEXT_STYLE;
const SHAPE: PropHint = PropHint::SHAPE;
const BOX: PropHint = PropHint::BOX_LAYOUT;
const PRE_PAINT: PropHint = PropHint::PRE_PAINT;
const REPAINT: PropHint = PropHint::PAINT;
const LAYER: PropHint = PropHint::LAYER;

macro_rules! reactive_props {
    ($flags:expr => $($ty:ty),* $(,)?) => {
        $(impl ReactiveProp for $ty {
            fn hint(&self, _: Option<&Self>) -> PropHint {
                $flags
            }
        })*
    };
}

// Read by the fragment builder when it builds the inline content holding it.
reactive_props!(SHAPE => Text);

// Classified by the input builder, which lays the box out again when it
// classifies differently.
reactive_props!(PropHint::DISPLAY =>
    bx::DisplayOuter,
    bx::DisplayInner,
);

// Resolved by the input builder: inherited text styles.
reactive_props!(TEXT_STYLE =>
    bx::Font,
    bx::FontSize,
    bx::FontVariations,
    bx::FontFeatures,
    bx::FontStyle,
    bx::FontWeight,
    bx::Locale,
    bx::Underline,
    bx::UnderlineOffset,
    bx::UnderlineSize,
    bx::StrikethroughOffset,
    bx::StrikethroughSize,
    bx::LineHeight,
    bx::WordBreak,
    bx::TextWrapMode,
    bx::WordSpacing,
    bx::LetterSpacing,
    bx::TextAlign,
);

// Read by the fragment builder.
reactive_props!(BOX =>
    bx::Inset,
    bx::Size,
    bx::MinSize,
    bx::MaxSize,
    bx::AspectRatio,
    bx::BoxSizing,
    bx::Margin,
    bx::Padding,
    bx::Border,
    bx::BorderJoin,
    bx::BorderMiterLimit,
    bx::BorderStartCap,
    bx::BorderEndCap,
    bx::BorderDashPattern,
    bx::BorderDashOffset,
    content::ObjectFit,
    flex::FlexDirection,
    flex::FlexWrap,
    flex::FlexLineCount,
    flex::Gap,
    flex::AlignItems,
    flex::AlignContent,
    flex::JustifyContent,
    flex::FlexGrow,
    flex::FlexShrink,
    flex::FlexBasis,
    flex::AlignSelf,
);

// Affects both the layout and the clip resolved by the pre-paint step. A
// scroll container starts a layer, so only becoming or no longer being one
// changes layers.
impl ReactiveProp for bx::Overflow {
    fn hint(&self, other: Option<&Self>) -> PropHint {
        // A node without the prop has the default overflow.
        let other = other.copied().unwrap_or_default();
        let scrolls = |bx::Overflow(overflow): Self| {
            overflow.x.is_scroll_container() || overflow.y.is_scroll_container()
        };

        if scrolls(*self) == scrolls(other) {
            BOX.union(PRE_PAINT)
        } else {
            BOX.union(PRE_PAINT).union(LAYER)
        }
    }
}

// Resolved by the pre-paint step. Text colors and outlines are inherited, so
// children whose resolved values change are resolved again too.
reactive_props!(PRE_PAINT =>
    paint::BoxDecorationBreak,
    paint::Selectable,
    paint::Color,
    paint::SelectionColor,
    paint::SelectionFill,
    paint::CaretVisibility,
    paint::CaretColor,
    paint::TextDecorationColor,
    paint::BorderRadius,
    paint::OutlineWidth,
    paint::OutlineOffset,
);

// Read by the fragment builder. Moving a box in or out of flow changes the
// flow it is laid out in: the inline layout holding it is shaped again.
impl ReactiveProp for bx::Position {
    fn hint(&self, other: Option<&Self>) -> PropHint {
        // A node without the prop has the default position.
        let other = other.copied().unwrap_or_default();

        if self.is_out_of_flow() == other.is_out_of_flow() {
            BOX
        } else {
            SHAPE
        }
    }
}

impl ReactiveProp for ContainerLayout {
    fn hint(&self, other: Option<&Self>) -> PropHint {
        match other {
            // Another algorithm lays out the same child boxes.
            Some(_) => BOX,
            // A container without an algorithm is an empty leaf: its child
            // boxes are built again, with the layers they start.
            None => PropHint::CHILDREN.union(BOX).union(LAYER),
        }
    }
}

// Resolved by the paint step into the boxes painting apart: transforms,
// scroll offsets, opacity, filters and blending.
reactive_props!(LAYER =>
    paint2::Layer,
    paint2::Transform,
    paint2::TransformOrigin,
    paint2::ScrollLeft,
    paint2::ScrollTop,
    paint2::Opacity,
    paint2::Filter,
    paint2::BackdropFilter,
    paint2::MixBlend,
);

// Resolved by the pre-paint step, and decides stacking.
impl ReactiveProp for paint::ZIndex2 {
    fn hint(&self, _: Option<&Self>) -> PropHint {
        PRE_PAINT.union(LAYER)
    }
}

// Read by the painter every frame.
reactive_props!(REPAINT =>
    paint::Background,
    paint::BorderFill,
    paint::OutlineFill,
    paint::AntiAliasing,
    content::ObjectAnchor,
    content::ObjectPosition,
);
