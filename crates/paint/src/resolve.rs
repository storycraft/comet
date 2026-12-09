//! Resolving the [`PaintProperties`] of chunks from the [`style`](crate::style)
//! props of their sources.
//!
//! A principal box or a piece of an inline element setting a transform (on
//! principal boxes only), an opacity, a filter, a backdrop filter, a blend
//! mode or a true [`Layer`] opens a [`Fragment`](PaintChunkType::Fragment)
//! chunk. A principal box clipping its overflow on an axis opens a
//! [`Contents`](PaintChunkType::Contents) chunk, scrolled when it is a
//! scroll container.

use std::sync::Arc;

use anyrender::filters::FilterEffect;
use comet_geom::{Point as StylePoint, StyleUnit, UnitResolveContext};
use comet_layout::fragment::{
    BoxFragment, BoxFragmentKey, FragmentGeometry, FragmentRef, tree::FragmentTree,
};
use comet_prelayout::{input::tree::LayoutInputTree, style::bx::Overflow};
use comet_prepaint::{
    fragment::{BoxRole, paint_props, part_of_piece},
    shape::BoxShape,
};
use comet_tree::ui::{Props, Ui};
use kurbo::{Affine, Point, Rect, Size, Vec2};

use crate::{
    Sources,
    buffer::{PaintChunkType, PaintProperties},
    style::{
        BackdropFilter, Filter, Layer, MixBlend, Opacity, ScrollLeft, ScrollTop, Transform,
        TransformOrigin,
    },
};

/// How far an axis a box does not clip on reaches in its clip, in logical
/// units: far past any viewport.
const UNCLIPPED: f64 = 1.0e7;

/// The box whose local coordinates a chunk of `fragment` records in: a box
/// itself, or the box owning the inline layout of an inline item.
pub fn anchor(fragment: FragmentRef) -> BoxFragmentKey {
    match fragment {
        FragmentRef::Box(key) => key,
        FragmentRef::Inline { owner, .. } => owner,
    }
}

impl Sources<'_> {
    /// The props of the item `fragment` paints.
    fn fragment_props(&self, fragment: FragmentRef) -> Option<(Props<'_>, Option<&BoxFragment>)> {
        let (source, fragment) = match fragment {
            FragmentRef::Box(key) => {
                let fragment = self.fragments.get(key)?;
                (fragment.source, Some(fragment))
            }
            FragmentRef::Inline { owner, index } => {
                let item = self
                    .fragments
                    .inline_layout(owner)?
                    .items
                    .get(index as usize)?;
                (item.source, None)
            }
        };

        Some((paint_props(self.ui, self.inputs, source)?, fragment))
    }

    /// Whether `fragment` opens a [`Fragment`](PaintChunkType::Fragment)
    /// chunk: a principal box, or a piece of an inline element, setting one
    /// of the chunk's styles.
    ///
    /// Other boxes, such as anonymous run boxes, take the styles of the item
    /// they belong to, whose principal box already applies them: they never
    /// open one, and draw in the chunk of that box.
    pub fn opens_fragment(&self, fragment: FragmentRef) -> bool {
        opens_fragment(self.ui, self.inputs, self.fragments, fragment)
    }

    /// Whether `fragment` opens a [`Contents`](PaintChunkType::Contents)
    /// chunk: a principal box clipping its overflow on an axis.
    pub fn opens_contents(&self, fragment: FragmentRef) -> bool {
        let FragmentRef::Box(key) = fragment else {
            return false;
        };

        self.fragments.get(key).is_some_and(|box_fragment| {
            BoxRole::of(box_fragment).is_principal()
                && self
                    .prepaint
                    .get(box_fragment.source)
                    .is_some_and(|data| data.clip.0 || data.clip.1)
        })
    }

    /// Resolve the properties of the chunk of `kind` that `fragment` opens,
    /// placed at `offset` in its parent chunk.
    pub fn resolve(
        &self,
        fragment: FragmentRef,
        kind: PaintChunkType,
        offset: Vec2,
    ) -> PaintProperties {
        match kind {
            PaintChunkType::Fragment => self.resolve_fragment(fragment, offset),
            PaintChunkType::Contents => self.resolve_contents(anchor(fragment), offset),
        }
    }

    /// The properties of the [`Fragment`](PaintChunkType::Fragment) chunk of
    /// `fragment`: its location, then its own transform for principal boxes,
    /// and its opacity, filters and blend mode.
    fn resolve_fragment(&self, fragment: FragmentRef, offset: Vec2) -> PaintProperties {
        let mut properties = PaintProperties {
            transform: Affine::translate(offset),
            ..PaintProperties::default()
        };
        let Some((props, box_fragment)) = self.fragment_props(fragment) else {
            return properties;
        };

        // The box whose area filters cover: the box itself, or the inline
        // part box of a piece, placed in the owner of its inline layout.
        let (area_box, area_offset) = match fragment {
            FragmentRef::Box(key) => (Some(key), Vec2::ZERO),
            FragmentRef::Inline { .. } => match part_of_piece(self.fragments, fragment) {
                Some(part) => (Some(part), location(self.fragments, part)),
                None => (None, Vec2::ZERO),
            },
        };
        let area_fragment = area_box.and_then(|key| self.fragments.get(key));
        let area = |rect: fn(&FragmentGeometry) -> Rect| {
            area_fragment.map(|fragment| rect(&fragment.layout.geometry) + area_offset)
        };

        if let Some(box_fragment) =
            box_fragment.filter(|fragment| BoxRole::of(fragment).is_principal())
        {
            properties.transform *= self.own_transform(box_fragment, props);
        }
        properties.inverse_transform = invert(properties.transform);

        properties.opacity = props.get_or_default::<Opacity>().0.clamp(0.0, 1.0) as f32;
        properties.filter = props
            .get::<Filter>()
            .and_then(|effects| Some(filter(&effects.0, area(|geometry| geometry.overflow)?)));
        properties.backdrop_filter = props
            .get::<BackdropFilter>()
            .and_then(|effects| Some(filter(&effects.0, area(FragmentGeometry::border_box)?)));
        properties.backdrop_clip = properties.backdrop_filter.as_ref().and_then(|_| {
            let (key, fragment) = area_box.zip(area_fragment)?;
            Some(
                match (area_offset == Vec2::ZERO, self.prepaint.fragment(key)) {
                    (true, Some(data)) => data.border_rect(
                        fragment,
                        self.prepaint.box_decoration_break(fragment.source),
                    ),
                    _ => BoxShape::Rect(local_rect(&fragment.layout.geometry) + area_offset),
                },
            )
        });
        properties.blend_mode = props.get_cloned::<MixBlend>().map(|MixBlend(mode)| mode);

        properties
    }

    /// The properties of the [`Contents`](PaintChunkType::Contents) chunk of
    /// the box `key`: its location, its clip, and its scroll offset when it
    /// is a scroll container.
    fn resolve_contents(&self, key: BoxFragmentKey, offset: Vec2) -> PaintProperties {
        let transform = Affine::translate(offset);
        let mut properties = PaintProperties {
            transform,
            inverse_transform: invert(transform),
            ..PaintProperties::default()
        };
        let Some(fragment) = self.fragments.get(key) else {
            return properties;
        };
        let axes = self
            .prepaint
            .get(fragment.source)
            .map_or((false, false), |data| data.clip);

        properties.clip = Some(self.clip_shape(key, fragment, axes));

        let props = paint_props(self.ui, self.inputs, fragment.source);
        properties.scroll = props
            .filter(|&props| scrolls(props))
            .zip(self.fragments.scroll_range(key))
            .map(|(props, max)| {
                let ScrollLeft(left) = props.get_or_default();
                let ScrollTop(top) = props.get_or_default();

                // `max` first maps NaN to 0, which `min` would map to the
                // range instead. The range is at least 0.
                Vec2::new(left.max(0.0).min(max.x), top.max(0.0).min(max.y))
            });

        properties
    }

    /// The clip of a box clipping its overflow on the `(x, y)` axes, in its
    /// local coordinates: its border box on the clipped axes, rounded with
    /// its border radius when clipping both, and reaching far out on the
    /// others.
    fn clip_shape(
        &self,
        key: BoxFragmentKey,
        fragment: &BoxFragment,
        (x, y): (bool, bool),
    ) -> BoxShape {
        let bounds = local_rect(&fragment.layout.geometry);
        let rect = Rect::new(
            if x { bounds.x0 } else { -UNCLIPPED },
            if y { bounds.y0 } else { -UNCLIPPED },
            if x { bounds.x1 } else { UNCLIPPED },
            if y { bounds.y1 } else { UNCLIPPED },
        );

        self.prepaint
            .fragment(key)
            .filter(|data| x && y && data.border_radius.is_some())
            .map_or(BoxShape::Rect(rect), |data| {
                BoxShape::new(
                    rect,
                    data.border_radii(
                        fragment,
                        self.prepaint.box_decoration_break(fragment.source),
                    ),
                )
            })
    }

    /// The own transform of a principal box with `props`: its [`Transform`]
    /// applied around its [`TransformOrigin`], resolved with its item's font
    /// size against its border box.
    fn own_transform(&self, fragment: &BoxFragment, props: Props<'_>) -> Affine {
        let Transform(transform) = props.get_or_default();

        if transform == Affine::IDENTITY {
            return Affine::IDENTITY;
        }

        let TransformOrigin(origin) = props.get_or_default();
        let mut units = self.prepaint.units().clone();
        if let Some(item) = self.inputs.items.get(fragment.source) {
            units.font_size = f64::from(item.text_style.span.font_size);
        }

        let size = fragment.layout.geometry.size;
        let origin = resolve_origin(origin, &units, Size::new(size.width, size.height));

        Affine::translate(origin) * transform * Affine::translate(-origin)
    }
}

/// The location of the box `key` in its parent box.
pub(crate) fn location(fragments: &FragmentTree, key: BoxFragmentKey) -> Vec2 {
    fragments.get(key).map_or(Vec2::ZERO, |fragment| {
        let location = fragment.layout.geometry.location;
        Vec2::new(location.x, location.y)
    })
}

/// The location of the box `key` in the local coordinates of the box
/// `anchor`, one of its ancestors, or in the coordinates its root is placed
/// in without one.
pub(crate) fn offset(
    fragments: &FragmentTree,
    key: BoxFragmentKey,
    anchor: Option<BoxFragmentKey>,
) -> Vec2 {
    let mut offset = Vec2::ZERO;
    let mut next = Some(key);

    while let Some(key) = next {
        if Some(key) == anchor {
            break;
        }
        offset += location(fragments, key);
        next = fragments.boxes.parent(key);
    }

    offset
}

/// The border box of a fragment, in its local coordinates.
pub(crate) fn local_rect(geometry: &FragmentGeometry) -> Rect {
    Rect::from_origin_size(Point::ORIGIN, (geometry.size.width, geometry.size.height))
}

/// The point of a border box of `size` that `origin` resolves to, as a
/// vector from its top-left corner. Percentages use its width and height.
fn resolve_origin(origin: StylePoint<StyleUnit>, units: &UnitResolveContext, size: Size) -> Vec2 {
    let origin = origin.resolve(units, StylePoint::new(size.width, size.height));

    Point::new(origin.x, origin.y).to_vec2()
}

/// The inverse of `transform`, or `None` if it collapses an axis and has no
/// inverse.
pub(crate) fn invert(transform: Affine) -> Option<Affine> {
    let determinant = transform.determinant();

    if determinant == 0.0 || !determinant.is_finite() {
        return None;
    }

    Some(transform.inverse()).filter(Affine::is_finite)
}

/// Whether an item with `props` is a scroll container, scrolling or hiding
/// its overflow on an axis.
fn scrolls(props: Props<'_>) -> bool {
    let Overflow(overflow) = props.get_or_default();

    overflow.x.is_scroll_container() || overflow.y.is_scroll_container()
}

/// A filter applying `effects` in order to content within `bounds`, its
/// region grown by the expansion of each effect.
fn filter(effects: &[FilterEffect], bounds: Rect) -> Arc<anyrender::Filter> {
    Arc::new(anyrender::Filter::linear_list(
        effects.iter().cloned(),
        bounds,
    ))
}

/// Whether `fragment` opens a [`Fragment`](PaintChunkType::Fragment) chunk,
/// see [`Sources::opens_fragment`].
pub fn opens_fragment(
    ui: &Ui,
    inputs: &LayoutInputTree,
    fragments: &FragmentTree,
    fragment: FragmentRef,
) -> bool {
    let (source, transformable) = match fragment {
        FragmentRef::Box(key) => match fragments.get(key) {
            Some(box_fragment) if BoxRole::of(box_fragment).is_principal() => {
                (box_fragment.source, true)
            }
            _ => return false,
        },
        // Only pieces of inline elements, which are not transformed.
        FragmentRef::Inline { owner, index } if part_of_piece(fragments, fragment).is_some() => {
            let Some(item) = fragments
                .inline_layout(owner)
                .and_then(|layout| layout.items.get(index as usize))
            else {
                return false;
            };
            (item.source, false)
        }
        FragmentRef::Inline { .. } => return false,
    };
    paint_props(ui, inputs, source).is_some_and(|props| sets_chunk_styles(props, transformable))
}

/// Whether `props` set one of the styles of a
/// [`Fragment`](PaintChunkType::Fragment) chunk, a transform only counting
/// when `transformable`.
pub(crate) fn sets_chunk_styles(props: Props<'_>, transformable: bool) -> bool {
    transformable && props.get::<Transform>().is_some()
        || props.get_or_default::<Layer>().0
        || props.get::<Opacity>().is_some()
        || props.get::<Filter>().is_some()
        || props.get::<BackdropFilter>().is_some()
        || props.get::<MixBlend>().is_some()
}
