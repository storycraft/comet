//! Geometry of the text selection, which the painter fills behind the
//! selected glyphs.

use comet_prepaint::selection::rects::SelectionRects;
use kurbo::{Affine, Rect};

use super::View;

impl View {
    /// The bounding boxes of the highlight of the current selection over the
    /// last layout, in logical scene coordinates: its [`SelectionRects`],
    /// in tree order. Empty without a selection or when it is collapsed.
    pub fn selection_rects(&self) -> Vec<Rect> {
        let mut rects = Vec::new();
        self.for_each_selection_rect(|transform, rect| {
            rects.push(transform.transform_rect_bbox(rect));
        });

        rects
    }

    /// Call `f` with each rectangle of the highlight, in the coordinates of
    /// its inline layout, and the transform from them to logical scene
    /// coordinates.
    fn for_each_selection_rect(&self, mut f: impl FnMut(Affine, Rect)) {
        let trees = &self.pipeline.trees;
        let Some(root) = trees.box_fragment(self.ui.root()) else {
            return;
        };
        let tree = self.ui.tree().borrow();
        let mut selection = SelectionRects::new();
        selection
            .prepare()
            .ui(&tree.ui)
            .inputs(&trees.inputs)
            .fragments(&trees.fragments)
            .prepaint(&trees.prepaint)
            .root(root)
            .maybe_selection(self.selection.current)
            .build();

        for (owner, rects) in selection.layouts() {
            let Some(to_scene) = trees.inline_to_scene(owner) else {
                continue;
            };
            for rect in rects {
                f(to_scene, rect.rect);
            }
        }
    }
}
