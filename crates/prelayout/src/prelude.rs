//! Common types for styling nodes and building input trees.

pub use crate::dirty::{DirtyEntry, DirtyFlags, DirtyMap};
pub use crate::input::{
    ChildLayout, LayoutInputItem, LayoutInputKey, LayoutInputKind, builder::LayoutInputTreeBuilder,
    tree::LayoutInputTree,
};
pub use crate::style::{self, bx::*};
pub use comet_geom as geometry;
pub use comet_geom::{AutoValue, Point, Rect, StyleUnit};
