use std::ops::Index;

use comet_geom::UnitResolveContext;
use comet_layout::fragment::{BoxFragmentKey, tree::FragmentTree};
#[cfg(doc)]
use comet_prelayout::dirty::DirtyFlags;
use comet_prelayout::input::LayoutInputKey;
use kurbo::{Point, Shape};
use slotmap::{SecondaryMap, SparseSecondaryMap};

use crate::{FragmentData, LayoutInputData, style::BoxDecorationBreak};

/// Paint data of the box fragments of a fragment tree, such as their
/// border radii, and of the layout input items they were built from.
///
/// Filled by a [`PrepaintTreeBuilder`](super::builder::PrepaintTreeBuilder),
/// which resolves the boxes of the layout input items marked
/// [`DirtyFlags::PRE_PAINT`], including those the fragment builder laid
/// out, and the boxes without data.
/// Keys are generational, so data left behind by deleted boxes and items
/// is never returned for the boxes and items reusing their slots, and is
/// overwritten when those are resolved.
#[derive(Default)]
pub struct PrepaintTree {
    pub(super) fragment_mapping: SecondaryMap<BoxFragmentKey, FragmentData>,
    pub(super) layout_mapping: SecondaryMap<LayoutInputKey, LayoutInputData>,
    /// Items whose paint values, or those of their fragments, use `vw` or
    /// `vh`, resolved again when the viewport changes. Few items use them,
    /// so the map is sparse. Keyed by item, since the fragments of an item
    /// share its props, and inline part boxes are replaced by layouts.
    pub(super) viewport_dependents: SparseSecondaryMap<LayoutInputKey, ()>,
    /// Root font size and viewport the tree was last resolved with.
    pub(super) units: UnitResolveContext,
}

impl PrepaintTree {
    pub fn new() -> Self {
        Self::default()
    }

    /// The paint data a box fragment was resolved to.
    pub fn fragment(&self, key: BoxFragmentKey) -> Option<&FragmentData> {
        self.fragment_mapping.get(key)
    }

    /// The paint data a layout input item was resolved to.
    pub fn get(&self, key: LayoutInputKey) -> Option<&LayoutInputData> {
        self.layout_mapping.get(key)
    }

    /// How the split fragments of an item paint their decoration, as
    /// resolved into its [`LayoutInputData::box_decoration_break`]. The
    /// default for items without data.
    pub fn box_decoration_break(&self, key: LayoutInputKey) -> BoxDecorationBreak {
        self.get(key)
            .map_or_default(|data| data.box_decoration_break)
    }

    /// Whether the text of an item can be selected, as resolved into its
    /// [`LayoutInputData::selectable`]. `false` for items without data.
    pub fn is_selectable(&self, key: LayoutInputKey) -> bool {
        self.get(key).is_some_and(|data| data.selectable)
    }

    /// Whether a caret is drawn in the text of an item, as resolved into
    /// its [`LayoutInputData::caret_visible`]. `false` for items without
    /// data.
    pub fn is_caret_visible(&self, key: LayoutInputKey) -> bool {
        self.get(key).is_some_and(|data| data.caret_visible)
    }

    /// The item a selection starting in the text of an item must end in, as
    /// resolved into its [`LayoutInputData::selection_container`].
    pub fn selection_container(&self, key: LayoutInputKey) -> Option<LayoutInputKey> {
        self.get(key)?.selection_container
    }

    /// Whether the paint values of an item, or of its fragments, were
    /// resolved with `vw` or `vh` lengths.
    pub fn depends_viewport(&self, key: LayoutInputKey) -> bool {
        self.viewport_dependents.contains_key(key)
    }

    /// Root font size and viewport the tree was last resolved with, such as
    /// to resolve other lengths of its items at paint time.
    pub fn units(&self) -> &UnitResolveContext {
        &self.units
    }

    pub fn clear(&mut self) {
        self.fragment_mapping.clear();
        self.layout_mapping.clear();
        self.viewport_dependents.clear();
    }

    /// Whether `point`, in the local coordinates of a box fragment, hits the
    /// box itself: it falls in its
    /// [border rect](FragmentData::border_rect), square at the joins of a
    /// split box.
    ///
    /// Boxes not in `fragments`, or not resolved in `self`, are never hit.
    pub fn hit_local(&self, fragments: &FragmentTree, key: BoxFragmentKey, point: Point) -> bool {
        let Some(fragment) = fragments.get(key) else {
            return false;
        };

        let Some(data) = self.fragment(key) else {
            return false;
        };

        data.border_rect(fragment, self.box_decoration_break(fragment.source))
            .contains(point)
    }
}

impl Index<BoxFragmentKey> for PrepaintTree {
    type Output = FragmentData;

    fn index(&self, key: BoxFragmentKey) -> &FragmentData {
        &self.fragment_mapping[key]
    }
}

impl Index<LayoutInputKey> for PrepaintTree {
    type Output = LayoutInputData;

    fn index(&self, key: LayoutInputKey) -> &LayoutInputData {
        &self.layout_mapping[key]
    }
}
