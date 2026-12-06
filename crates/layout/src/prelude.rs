//! Common types for laying out input trees into fragment trees. Box styles
//! and input trees are in `comet_prelayout::prelude`.

pub use crate::container::{ContainerAlgorithm, ContainerContext, ContainerLayout};
pub use crate::fragment::{
    BoxFragment, BoxFragmentKey, BoxFragmentType, ChildLayoutType, FragmentGeometry, FragmentRef,
    NodeLayoutBits, builder::FragmentTreeBuilder, inline::InlineLayout, tree::FragmentTree,
};
pub use crate::style::{self, LayoutConstraint};
pub use comet_geom as geometry;
pub use comet_geom::{AutoValue, Point, Rect, StyleUnit};
