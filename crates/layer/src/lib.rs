//! Paint layers of a fragment tree, deciding the order fragments paint in.
//!
//! A [`PaintLayerTree`](tree::PaintLayerTree) groups the fragments under a
//! root box into layers, like stacking contexts in CSS. Fragments are walked
//! in the paint order tree of [`comet_prepaint::fragment`]:
//! boxes hold their child boxes or the items of their inline layouts, and
//! pieces of inline elements hold the items of their subtrees.
//!
//! Layers are owned by box fragments. A principal box whose item sets a
//! transform, an opacity, a filter, a backdrop filter, a mix blend mode or a
//! z index other than auto, or is a scroll container, scrolling or hiding its
//! overflow on an axis, starts a child layer it owns. So does an inline
//! element setting one of them other than a transform, as inline elements
//! are not transformed: its layer is owned by the first of its linked
//! [inline part](comet_layout::fragment::BoxFragmentType::InlinePart) boxes,
//! and covers every piece of the element, across lines and runs. A layer
//! covers its owner and its descendants, except those starting layers of
//! their own and their descendants.
//!
//! A layer paints its owner, then its child layers with a negative z index,
//! then the rest of its fragments in paint order, then its other child
//! layers. It paints with the transform, opacity, filters and blend mode
//! resolved into the layer from its owner's item. Only layer owners are
//! transformed: other boxes are only placed at their layout location, see
//! [`PaintLayerTree::transform`](tree::PaintLayerTree::transform).
//! Its descendants, child layers included, paint moved against the scroll
//! offset of its owner, also resolved into the layer: only layer owners
//! scroll.
//!
//! Layers are resolved from the [`style`] props of their owners' items.
//! Building them reads the pre-paint data of their fragments only to bound
//! what they paint, into each layer's
//! [ink margin](PaintLayerItem::ink_margin). [`hit`] tests points against
//! the fragments of the layers, in the order they paint in.

pub mod builder;
pub mod hit;
pub mod prelude;
pub mod style;
pub mod tree;

use std::sync::Arc;

use comet_layout::fragment::BoxFragmentKey;
use kurbo::{Affine, Rect, Vec2};
use peniko::BlendMode;
use slotmap::new_key_type;

new_key_type! {
    pub struct PaintLayerKey;
}

/// A layer of fragments painting together, owned by a fragment.
#[derive(Debug, Clone)]
pub struct PaintLayerItem {
    /// Box starting the layer: a principal box, or the first inline part box
    /// of an inline element.
    pub owner: BoxFragmentKey,

    /// The owner's own [`Transform`](crate::style::Transform), applied
    /// around its [`TransformOrigin`](crate::style::TransformOrigin), in its
    /// local coordinates, with its border box's top-left corner at the
    /// origin: `translate(origin) * transform * translate(-origin)`. The
    /// origin resolves with the owner's font size, against its border box.
    /// Identity for inline elements, which are not transformed, and owners
    /// setting none.
    ///
    /// The owner is placed at its layout location after it: see
    /// [`PaintLayerTree::transform`](tree::PaintLayerTree::transform).
    pub transform: Affine,

    /// Inverse of [`Self::transform`], such as for hit testing. `None` when
    /// the transform is not invertible, such as when it scales an axis to
    /// zero: the owner and its contents then cover no area in the scene.
    pub inverse_transform: Option<Affine>,

    /// Z index of the layer among its sibling layers, from its owner's
    /// [`ZIndex`](crate::style::ZIndex). An auto z index counts as 0, and
    /// the root layer has z index 0.
    pub z_index: i32,

    /// Opacity the layer blends with, from its owner's
    /// [`Opacity`](crate::style::Opacity), clamped between 0 and 1.
    pub opacity: f32,

    /// Filter of the layer's contents, built from its owner's
    /// [`Filter`](crate::style::Filter) effects, in the owner's local
    /// coordinates. The filter region is the owner's
    /// [overflow](comet_layout::fragment::FragmentGeometry::overflow), joined
    /// with those of the other pieces of an inline element, grown by the
    /// expansion of each effect. `None` if the owner sets no filter.
    pub filter: Option<Arc<anyrender::Filter>>,

    /// Filter of what is painted behind the owner, built from its
    /// [`BackdropFilter`](crate::style::BackdropFilter) effects, in the
    /// owner's local coordinates. The filter region is the owner's border
    /// box, joined with those of the other pieces of an inline element, grown
    /// by the expansion of each effect. `None` if the owner sets
    /// no backdrop filter.
    pub backdrop_filter: Option<Arc<anyrender::Filter>>,

    /// Blend mode the layer is composited with onto what is painted behind
    /// it, from its owner's [`MixBlend`](crate::style::MixBlend). `None` if
    /// the owner sets none.
    pub blend_mode: Option<BlendMode>,

    /// Scroll offset the owner applies to its descendants, child layers
    /// included, from its [`ScrollLeft`](crate::style::ScrollLeft) and
    /// [`ScrollTop`](crate::style::ScrollTop), clamped to the range its
    /// content overflows the padding box by, towards the right and bottom.
    /// `None` unless the owner is a scroll container, scrolling or hiding
    /// its overflow on an axis, even at a zero offset: its descendants then
    /// move with the offset while the owner stays in place, so renderers
    /// keep them apart from the owner.
    ///
    /// A scroll container never splits, so it generates a single box
    /// fragment the offset applies to. The range is its
    /// [scroll range](comet_layout::fragment::tree::FragmentTree::scroll_range),
    /// which follows its overflow. The fragment builder marks the items
    /// whose fragments changed with
    /// [`DirtyFlags::LAYER`](comet_prelayout::dirty::DirtyFlags::LAYER),
    /// so the offset is resolved again.
    pub scroll: Option<Vec2>,

    /// How far the fragments painting in the layer, its owner aside, can
    /// paint past their layout rects, in logical units: their borders and
    /// outlines past their border boxes, and their glyphs past their line
    /// boxes. Grow layout rects, such as the owner's
    /// [overflow](comet_layout::fragment::FragmentGeometry::overflow), with
    /// [`Self::inflate_ink`] to bound what the layer paints.
    ///
    /// Exact once the layer was built, it only grows as its fragments
    /// change, until the layer is built again: never less than needed, but
    /// maybe more.
    pub ink_margin: f64,

    /// The last build or update that reached the layer, to find the layers
    /// it left behind.
    pub(crate) pass: u32,
}

impl PaintLayerItem {
    /// `rect`, a layout rect of the fragments painting in the layer, grown
    /// by the layer's [ink margin](Self::ink_margin).
    pub fn inflate_ink(&self, rect: Rect) -> Rect {
        rect.inflate(self.ink_margin, self.ink_margin)
    }
}
