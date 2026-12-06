//! Painting of fragments into a scene, in the order of their paint layers.
//!
//! A [`CometCompositePainter`] walks the [paint layers](comet_layer) of a
//! fragment tree. It places each layer with its transform and the scroll
//! offsets of its ancestors, filters what is behind it with its backdrop
//! filter, groups it with its opacity, filter and blend mode, and clips it
//! with the boxes clipping it, then paints its child layers in z order.
//!
//! The fragments of each layer are drawn by a [`CometLayerPainter`]: the
//! owner's background, border and outline, and its descendants painting in
//! the layer, without its child layers. It draws the contents of a single
//! layer, so it can also draw layers on their own, such as into compositor
//! surfaces.

pub mod composite;
pub mod layer;

pub use composite::CometCompositePainter;
pub use layer::CometLayerPainter;

use anyrender::PaintScene;
use comet_content::manager::ContentManager;
use comet_layout::fragment::{
    BoxFragment, BoxFragmentKey, FragmentGeometry, FragmentRef, tree::FragmentTree,
};
use comet_prelayout::input::tree::LayoutInputTree;
use comet_tree::ui::Ui;
use kurbo::{Affine, Point, Rect, Vec2};

use comet_layer::{
    PaintLayerKey,
    tree::{PaintLayerTree, layer_owner},
};
use comet_prepaint::{
    fragment::BoxRole,
    selection::{caret::Caret, rects::SelectionRects},
    shape::BoxShape,
    tree::PrepaintTree,
};

/// Which part of a layer's contents a surface holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LayerPart {
    /// The owner, then the fragments painting in the layer inside the
    /// owner's clip.
    Whole,
    /// The owner's background, border and outline, which stay in place when
    /// it scrolls.
    Owner,
    /// The fragments painting in the layer, unscrolled and unclipped: the
    /// compositor moves them with the layer's scroll offset, inside the
    /// owner's clip it has pushed.
    Contents,
}

/// Where a [`CometCompositePainter`] composites a part of a layer, offered to
/// [`LayerSurfaces`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayerPlacement {
    pub layer: PaintLayerKey,
    pub part: LayerPart,
    /// Maps the owner's local coordinates, in logical units, to the scene,
    /// with the transforms, scroll offsets and display scale above it. For
    /// [`LayerPart::Contents`], it maps them unscrolled: the owner's local
    /// coordinates are where its contents are at a zero scroll offset.
    pub transform: Affine,
    /// Scroll offset of the layer, in the owner's local coordinates, which
    /// moves [`LayerPart::Contents`] against it: they are composited with
    /// `transform * Affine::translate(-scroll)`. Zero for other parts.
    pub scroll: Vec2,
    /// Scene bounds of the clips around the part, already pushed, the
    /// owner's own clip included for [`LayerPart::Contents`]. `None` when
    /// nothing clips it.
    pub clip: Option<Rect>,
}

/// Surfaces holding the contents of paint layers, such as textures, which a
/// [`CometCompositePainter`] composites in place of painting them: see
/// [`CometCompositePainter::draw_with_surfaces`].
pub trait LayerSurfaces<S> {
    /// Draw a part of a layer into `scene` where `placement` puts it, as
    /// [`CometCompositePainter::draw_layer_contents`] draws
    /// `placement.part`. Returns whether it drew it: otherwise it is painted
    /// directly.
    fn draw_layer(&mut self, placement: &LayerPlacement, scene: &mut S) -> bool;
}

/// Paints every layer directly.
impl<S> LayerSurfaces<S> for () {
    fn draw_layer(&mut self, _: &LayerPlacement, _: &mut S) -> bool {
        false
    }
}

/// Bounds of what [`CometCompositePainter::draw_layer_contents`] draws for
/// `part` of `layer`, in its owner's local coordinates, in logical units.
/// `None` if the layer, or its owner, is not in the trees.
///
/// - [`LayerPart::Owner`]: the owner's background, border and outline.
/// - [`LayerPart::Contents`]: the owner's overflow, grown by the layer's
///   [ink margin](comet_layer::PaintLayerItem::ink_margin), then cut to its
///   border box on the axes it clips unless it scrolls, as all of its
///   scrollable overflow may come into view.
/// - [`LayerPart::Whole`]: both, the overflow cut on clipped axes.
pub fn layer_contents_bounds(
    tree: &FragmentTree,
    prepaint: &PrepaintTree,
    layers: &PaintLayerTree,
    layer: PaintLayerKey,
    part: LayerPart,
) -> Option<Rect> {
    let item = layers.layers.get(layer)?;
    let fragment = tree.get(item.owner)?;
    let geometry = &fragment.layout.geometry;
    let data = prepaint.get(fragment.source);
    let border_box = local_rect(geometry);
    // A box without data paints no decoration past its border box.
    let owner = || {
        data.map_or(border_box, |data| {
            layer::box_bounds(geometry, data, border_box)
        })
    };

    if part == LayerPart::Owner {
        return Some(owner());
    }

    let (x, y) = data
        .filter(|_| {
            BoxRole::of(fragment).is_principal()
                && !(part == LayerPart::Contents && item.scroll.is_some())
        })
        .map_or((false, false), |data| data.clip);
    let overflow = item.inflate_ink(geometry.overflow);
    let contents = Rect::new(
        if x { border_box.x0 } else { overflow.x0 },
        if y { border_box.y0 } else { overflow.y0 },
        if x { border_box.x1 } else { overflow.x1 },
        if y { border_box.y1 } else { overflow.y1 },
    );

    Some(match part {
        LayerPart::Contents => contents,
        _ => contents.union(owner()),
    })
}

/// A transform from local box coordinates to scene coordinates, and its
/// inverse.
#[derive(Clone, Copy)]
struct Transforms {
    transform: Affine,
    /// `None` when the transform collapses an axis and has no inverse.
    inverse: Option<Affine>,
}

impl Transforms {
    const IDENTITY: Self = Self {
        transform: Affine::IDENTITY,
        inverse: Some(Affine::IDENTITY),
    };

    /// The transforms of the box `key` to its parent box, from `layers`:
    /// see [`PaintLayerTree::transform`]. `None` if it is not in `tree`.
    fn own(tree: &FragmentTree, layers: &PaintLayerTree, key: BoxFragmentKey) -> Option<Self> {
        Some(Self {
            transform: layers.transform(tree, key)?,
            inverse: layers.inverse_transform(tree, key),
        })
    }

    /// The transforms of a box whose parent maps to the scene with `self`,
    /// and which maps to its parent with `own`.
    fn then(self, own: Self) -> Self {
        Self {
            transform: self.transform * own.transform,
            inverse: own
                .inverse
                .zip(self.inverse)
                .map(|(own, parent)| own * parent),
        }
    }

    /// The transforms of the parent of a box mapping to the scene with
    /// `self`, undoing `own`, its transforms to its parent. `None` if it has
    /// no inverse.
    fn undo(self, own: Self) -> Option<Self> {
        Some(Self {
            transform: self.transform * own.inverse?,
            inverse: self.inverse.map(|inverse| own.transform * inverse),
        })
    }

    /// The transforms of the contents of a box mapping to the scene with
    /// `self`, scrolled by `offset`: its descendants move against the
    /// scroll, while the box and its clip stay in place.
    fn scrolled(self, offset: Vec2) -> Self {
        if offset == Vec2::ZERO {
            return self;
        }

        Self {
            transform: self.transform * Affine::translate(-offset),
            inverse: self
                .inverse
                .map(|inverse| Affine::translate(offset) * inverse),
        }
    }

    /// The transforms of the contents of the box `key`, mapping to the scene
    /// with `self`: scrolled by the scroll offset of the layer it owns.
    fn contents(self, layers: &PaintLayerTree, key: BoxFragmentKey) -> Self {
        self.scrolled(layers.scroll_offset(key))
    }

    /// The transforms mapping the local coordinates of `key` to the scene,
    /// multiplied from the root down with the scroll offsets of its
    /// ancestors, or `None` if a box on the way is not resolved.
    fn of(tree: &FragmentTree, layers: &PaintLayerTree, key: BoxFragmentKey) -> Option<Self> {
        let parent = match tree.boxes.parent(key) {
            Some(parent) => Self::of(tree, layers, parent)?.contents(layers, parent),
            None => Self::IDENTITY,
        };

        Some(parent.then(Self::own(tree, layers, key)?))
    }
}

/// Boxes of a layer whose contents have known transforms, which the boxes
/// painting in the layer are placed from: the owner of a box layer, or the
/// boxes holding the inline content of an inline element's layer.
#[derive(Clone, Copy)]
struct Bases {
    boxes: [(BoxFragmentKey, Transforms); 2],
    len: usize,
}

impl Bases {
    fn one(key: BoxFragmentKey, transforms: Transforms) -> Self {
        Self {
            boxes: [(key, transforms); 2],
            len: 1,
        }
    }

    fn get(&self, key: BoxFragmentKey) -> Option<Transforms> {
        self.boxes[..self.len]
            .iter()
            .find(|(base, _)| *base == key)
            .map(|&(_, transforms)| transforms)
    }
}

/// What painting reads from.
#[derive(Clone, Copy)]
struct Sources<'a> {
    ui: &'a Ui,
    inputs: &'a LayoutInputTree,
    tree: &'a FragmentTree,
    prepaint: &'a PrepaintTree,
    /// Rectangles behind the selected content of each inline layout.
    selection: &'a SelectionRects,
    /// The caret drawn over its text.
    caret: &'a Caret,
    /// Contents drawn by content paints and content boxes.
    contents: &'a ContentManager,
    layers: &'a PaintLayerTree,
    /// The scene's viewport, in physical pixels.
    viewport: Rect,
    /// Physical pixels per logical layout unit.
    scale_factor: f64,
}

impl Sources<'_> {
    /// The transforms of the box `key` to its parent box.
    fn own(&self, key: BoxFragmentKey) -> Option<Transforms> {
        Transforms::own(self.tree, self.layers, key)
    }

    /// The transforms of the contents of `key`, placed from `bases`: the
    /// transforms of a base, or those of the boxes down from one. `None` if
    /// `key` is not under a base, or a box on the way is not resolved.
    fn contents_of(&self, bases: &Bases, key: BoxFragmentKey) -> Option<Transforms> {
        if let Some(transforms) = bases.get(key) {
            return Some(transforms);
        }

        let parent = self.contents_of(bases, self.tree.boxes.parent(key)?)?;

        Some(parent.then(self.own(key)?).contents(self.layers, key))
    }

    /// The transforms of an inline part box, and of the contents of the box
    /// it is placed in, placed from `bases`.
    fn part_transforms(
        &self,
        bases: &Bases,
        part: BoxFragmentKey,
    ) -> Option<(Transforms, Transforms)> {
        let parent = self.contents_of(bases, self.tree.boxes.parent(part)?)?;

        Some((parent.then(self.own(part)?), parent))
    }

    /// Whether a fragment starts a layer of its own, painting it with its
    /// descendants, and every piece of its inline element.
    fn starts_layer(&self, fragment: FragmentRef) -> bool {
        layer_owner(self.tree, fragment).is_some_and(|owner| self.layers.layer_of(owner).is_some())
    }

    /// Whether `bounds`, in coordinates mapped to the scene by `transform`,
    /// may paint inside the viewport and `clip`.
    fn visible(&self, transform: Affine, bounds: Rect, clip: Option<Rect>) -> bool {
        let bounds = transform.transform_rect_bbox(bounds);

        bounds.overlaps(self.viewport) && clip.is_none_or(|clip| bounds.overlaps(clip))
    }
}

/// Push the clip a box applies to its descendants, if it clips its
/// overflow, and return the bounds of the clips its descendants paint inside
/// of, with whether a clip layer was pushed.
fn push_clip(
    sources: Sources<'_>,
    key: BoxFragmentKey,
    fragment: &BoxFragment,
    transforms: Transforms,
    clip: Option<Rect>,
    scene: &mut impl PaintScene,
) -> (Option<Rect>, bool) {
    let axes = sources
        .prepaint
        .get(fragment.source)
        .map_or((false, false), |data| data.clip);

    let Some(layer) = clip_layer(fragment, axes, transforms, sources.viewport) else {
        return (clip, false);
    };

    let transform = transforms.transform;

    // Clipping on both axes follows the rounded corners of the box.
    let shape = sources
        .prepaint
        .fragment(key)
        .filter(|data| axes == (true, true) && data.border_radius.is_some())
        .map_or(BoxShape::Rect(layer), |data| {
            BoxShape::new(
                layer,
                data.border_radii(
                    fragment,
                    sources.prepaint.box_decoration_break(fragment.source),
                ),
            )
        });

    scene.push_clip_layer(peniko::Fill::NonZero, transform, &shape);

    let bounds = transform.transform_rect_bbox(layer);

    (
        Some(clip.map_or(bounds, |clip| clip.intersect(bounds))),
        true,
    )
}

/// The border box of a fragment, in its local coordinates.
fn local_rect(geometry: &FragmentGeometry) -> Rect {
    Rect::from_origin_size(Point::ORIGIN, (geometry.size.width, geometry.size.height))
}

/// The clip of a principal box whose item clips its overflow on the `clip`
/// axes, in its local coordinates: its border box on the clipped axes. Other
/// boxes do not clip. Unclipped axes are bounded by the viewport, mapped back
/// to local coordinates with `transforms`, the box's transforms to the
/// scene. Boxes whose scene transform has no inverse push no clip layer.
///
/// Boxes clipping on both axes round the layer with their border radius.
/// Clipping on one axis keeps it square, as every corner then lies on the
/// viewport bound of the unclipped axis.
fn clip_layer(
    fragment: &BoxFragment,
    (x, y): (bool, bool),
    transforms: Transforms,
    viewport: Rect,
) -> Option<Rect> {
    if !BoxRole::of(fragment).is_principal() || !x && !y {
        return None;
    }

    // A collapsed box paints its contents collapsed with it.
    let visible = transforms.inverse?.transform_rect_bbox(viewport);
    let bounds = local_rect(&fragment.layout.geometry);

    Some(Rect::new(
        if x { bounds.x0 } else { visible.x0 },
        if y { bounds.y0 } else { visible.y0 },
        if x { bounds.x1 } else { visible.x1 },
        if y { bounds.y1 } else { visible.y1 },
    ))
}
