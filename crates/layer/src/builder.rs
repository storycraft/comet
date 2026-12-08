//! A stub of the paint layer build, kept while its callers move to
//! `comet-paint2`.

use comet_geom::UnitResolveContext;
use comet_layout::fragment::{BoxFragmentKey, tree::FragmentTree};
use comet_prelayout::{
    dirty::DirtyMap,
    input::{LayoutInputKey, tree::LayoutInputTree},
};
use comet_prepaint::tree::PrepaintTree;
use comet_tree::ui::Ui;
use kurbo::Affine;

use crate::{PaintLayerItem, PaintLayerKey, tree::PaintLayerTree};

/// Builds a [`PaintLayerTree`] of a single root layer, owned by the root box,
/// with no transform, scroll offset, opacity, filter or blending. Styles are
/// not read: painting apart from the surroundings has moved to
/// `comet-paint2`.
#[derive(Debug, Default)]
pub struct PaintLayerBuilder {}

impl PaintLayerBuilder {
    pub fn new() -> Self {
        Self::default()
    }
}

#[bon::bon]
impl PaintLayerBuilder {
    /// Build the root layer of the fragments generated under the layout input
    /// item `root` into `tree`, owned by the box fragment of `root`, and
    /// return it. A tree holding another root is cleared first. The other
    /// arguments are kept for the callers and are not read.
    ///
    /// Returns `None` if `root` has no box fragment in `fragments`.
    #[builder(finish_fn = build)]
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        &mut self,
        #[builder(start_fn)] tree: &mut PaintLayerTree,
        ui: &Ui,
        inputs: &LayoutInputTree,
        dirty: &DirtyMap,
        fragments: &FragmentTree,
        prepaint: &PrepaintTree,
        units: &UnitResolveContext,
        root: LayoutInputKey,
        viewport_changed: bool,
    ) -> Option<PaintLayerKey> {
        let _ = (ui, inputs, dirty, prepaint, units, viewport_changed);
        let owner = fragments.box_fragment(root)?;

        if let Some(layer) = tree.layer_of(owner)
            && tree.layers.parent(layer).is_none()
            && tree.layers.children(layer).next().is_none()
        {
            return Some(layer);
        }

        tree.clear();
        Some(insert_root(tree, owner))
    }
}

/// Insert the root layer owned by `owner` into the empty `tree`.
fn insert_root(tree: &mut PaintLayerTree, owner: BoxFragmentKey) -> PaintLayerKey {
    let layer = tree.layers.insert(PaintLayerItem {
        owner,
        transform: Affine::IDENTITY,
        inverse_transform: Some(Affine::IDENTITY),
        z_index: 0,
        opacity: 1.0,
        filter: None,
        backdrop_filter: None,
        blend_mode: None,
        scroll: None,
        ink_margin: 0.0,
    });
    tree.by_owner.insert(owner, layer);

    layer
}
