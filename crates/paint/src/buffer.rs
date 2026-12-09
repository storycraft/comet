//! Recorded paint of a fragment tree, split into chunks of fragments.
//!
//! A [`PaintBuffer`] holds the draw commands of the fragments it painted in
//! one continuous [`Scene`], in paint order. Each [`PaintChunk`] marks the
//! range of commands a fragment recorded, with the [`PaintProperties`] they
//! paint with, so chunks can be repainted, composited and bounded for damage
//! apart from one another.
//!
//! Chunks nest: each one but the root paints inside its
//! [parent](PaintChunk::parent), and its properties are its own, relative to
//! its parent's coordinates. A chunk's commands are recorded in its own
//! local coordinates, so moving or scrolling it only changes its properties.
//!
//! A chunk interrupted by a nested chunk continues in a new chunk with the
//! same source, type, parent and properties: they composite as one group.
//!
//! Each chunk also keeps a [`HitRecord`] of every fragment it draws that
//! can be hit, in paint order, so the buffer can be hit tested in reverse.

use std::{collections::HashMap, ops::Range, sync::Arc};

use anyrender::Scene;
use comet_layout::fragment::{BoxFragmentKey, FragmentRef, tree::FragmentTree};
use comet_prepaint::shape::BoxShape;
use kurbo::{Affine, Rect, Vec2};
use peniko::BlendMode;

use crate::resolve::{anchor, offset};

/// Draw commands of painted fragments, and the chunks splitting them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PaintBuffer {
    /// Draw commands of every chunk, back to back in paint order.
    pub ops: Scene,

    /// Chunks of [`Self::ops`], in paint order. Their command ranges follow
    /// one another without overlapping.
    pub chunks: Vec<PaintChunk>,

    /// Fragments the chunks draw that can be hit, back to back in paint
    /// order.
    pub hits: Vec<HitRecord>,

    /// Index of the first chunk of each source and type in
    /// [`Self::chunks`], filled while recording.
    pub(crate) openers: HashMap<(FragmentRef, PaintChunkType), u32>,
}

impl PaintBuffer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Removes every command and chunk, keeping the allocations.
    pub fn clear(&mut self) {
        self.ops.commands.clear();
        self.chunks.clear();
        self.hits.clear();
        self.openers.clear();
    }

    /// The first chunk of `source` and `kind`: the one its other chunks
    /// continue, or `None` if it opens none.
    pub fn chunk_of(&self, source: FragmentRef, kind: PaintChunkType) -> Option<&PaintChunk> {
        self.chunks
            .get(*self.openers.get(&(source, kind))? as usize)
    }

    /// The own transform of the box `key`, as painted: its
    /// [`Transform`](crate::style::Transform) around its origin, in its
    /// local coordinates, mapping them to the box placed at its layout
    /// location. Identity if it opens no
    /// [`Fragment`](PaintChunkType::Fragment) chunk, so sets none.
    pub fn own_transform(&self, fragments: &FragmentTree, key: BoxFragmentKey) -> Affine {
        let Some(chunk) = self.chunk_of(FragmentRef::Box(key), PaintChunkType::Fragment) else {
            return Affine::IDENTITY;
        };
        // The chunk is placed at the location of the box in its parent's
        // anchor, then transformed.
        let parent = chunk
            .parent
            .and_then(|parent| self.chunks.get(parent as usize))
            .map(|parent| anchor(parent.source));

        Affine::translate(-offset(fragments, key, parent)) * chunk.properties.transform
    }

    /// The scroll offset the box `key` moves its contents against, as
    /// painted. Zero if it is no scroll container.
    pub fn scroll_offset(&self, key: BoxFragmentKey) -> Vec2 {
        self.chunk_of(FragmentRef::Box(key), PaintChunkType::Contents)
            .and_then(|chunk| chunk.properties.scroll)
            .unwrap_or_default()
    }
}

/// What a [`PaintChunk`] holds of its source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PaintChunkType {
    /// The source and its descendants, with the source's own transform,
    /// opacity, filters and blend mode. Its local coordinates are those of
    /// the source's border box, or of the box owning the inline layout of a
    /// piece of an inline element.
    Fragment,
    /// The descendants of the source, a box clipping its overflow, inside
    /// its clip and moved against its scroll offset. Its local coordinates
    /// are those of the source's border box, before scrolling.
    Contents,
}

/// A run of draw commands recorded by a fragment, painting with the same
/// [`PaintProperties`].
#[derive(Debug, Clone, PartialEq)]
pub struct PaintChunk {
    /// Fragment that recorded the commands.
    pub source: FragmentRef,

    /// What the chunk holds of its source.
    pub kind: PaintChunkType,

    /// Range of the commands in the [`PaintBuffer::ops`] commands.
    pub range: Range<usize>,

    /// Bounds of what the commands paint, in the local coordinates of the
    /// chunk, before [`PaintProperties::transform`] and
    /// [`PaintProperties::scroll`] apply.
    pub bounds: Rect,

    /// Properties the commands paint with.
    pub properties: PaintProperties,

    /// Range of the records of the fragments the chunk draws in
    /// [`PaintBuffer::hits`].
    pub hits: Range<usize>,

    /// Bounds of the areas hitting the fragments of [`Self::hits`], in the
    /// local coordinates of the chunk. Unlike [`Self::bounds`], it covers
    /// boxes drawing nothing.
    pub hit_bounds: Rect,

    /// Index of the chunk this one paints inside: the first chunk of the
    /// enclosing chunk's source and type. `None` for the root chunk.
    pub parent: Option<u32>,
}

/// A fragment a [`PaintChunk`] draws that can be hit: a principal box, a
/// glyph run, or a piece of an inline element.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HitRecord {
    /// The fragment drawn.
    pub fragment: FragmentRef,

    /// Location of the box the fragment is hit by, in the local coordinates
    /// of the chunk: the box itself, the box owning the inline layout of a
    /// glyph run, or the inline part box of a piece.
    pub offset: Vec2,

    /// Location of the box the fragment's local coordinates start from, in
    /// the local coordinates of the chunk: the box itself, or the box owning
    /// the inline layout of an inline item.
    pub origin: Vec2,
}

/// How the commands of a [`PaintChunk`] are placed and composited. Every
/// value is the chunk's own, in its local coordinates or mapping them to its
/// parent's.
#[derive(Debug, Clone, PartialEq)]
pub struct PaintProperties {
    /// Transform from the chunk's local coordinates to its parent's: the
    /// source's location in the parent, then its own transform. The root
    /// chunk maps to the scene, before the display scale.
    pub transform: Affine,

    /// Inverse of [`Self::transform`], such as for hit testing. `None` when
    /// the transform is not invertible, such as when it scales an axis to
    /// zero: the chunk then covers no area in the scene.
    pub inverse_transform: Option<Affine>,

    /// Shape the commands are clipped to, in local coordinates, before
    /// [`Self::scroll`] applies. Only set on
    /// [`Contents`](PaintChunkType::Contents) chunks.
    pub clip: Option<BoxShape>,

    /// Area what is painted behind the chunk is filtered in with
    /// [`Self::backdrop_filter`], in local coordinates: the source's border
    /// box shape.
    pub backdrop_clip: Option<BoxShape>,

    /// Scroll offset the commands move against, inside [`Self::clip`].
    /// `None` outside of scroll containers.
    pub scroll: Option<Vec2>,

    /// Filter of the chunk's commands. `None` for none.
    pub filter: Option<Arc<anyrender::Filter>>,

    /// Filter of what is painted behind the chunk, within
    /// [`Self::backdrop_clip`]. `None` for none.
    pub backdrop_filter: Option<Arc<anyrender::Filter>>,

    /// Blend mode the chunk is composited with onto what is painted behind
    /// it. `None` for normal compositing.
    pub blend_mode: Option<BlendMode>,

    /// Opacity the chunk blends with, between 0 and 1.
    pub opacity: f32,
}

impl PaintProperties {
    /// Whether the chunk paints in a group of its own, composited with its
    /// opacity, filter or blend mode.
    pub fn groups(&self) -> bool {
        self.opacity < 1.0 || self.filter.is_some() || self.blend_mode.is_some()
    }
}

impl Default for PaintProperties {
    fn default() -> Self {
        Self {
            transform: Affine::IDENTITY,
            inverse_transform: Some(Affine::IDENTITY),
            clip: None,
            backdrop_clip: None,
            scroll: None,
            filter: None,
            backdrop_filter: None,
            blend_mode: None,
            opacity: 1.0,
        }
    }
}
