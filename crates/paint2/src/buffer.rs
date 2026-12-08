//! Recorded paint of a fragment tree, split into chunks of fragments.
//!
//! A [`PaintBuffer`] holds the draw commands of the fragments it painted in
//! one continuous [`Scene`], in paint order. Each [`PaintChunk`] marks the
//! range of commands a fragment recorded, with the [`PaintProperties`] they
//! paint with, so chunks can be repainted, composited and bounded for damage
//! apart from one another.

use std::{ops::Range, sync::Arc};

use anyrender::Scene;
use comet_layout::fragment::FragmentRef;
use comet_prepaint::shape::BoxShape;
use kurbo::{Affine, Rect, Vec2};
use peniko::BlendMode;

/// Draw commands of painted fragments, and the chunks splitting them.
#[derive(Debug, Clone, Default)]
pub struct PaintBuffer {
    /// Draw commands of every chunk, back to back in paint order.
    pub ops: Scene,

    /// Chunks of [`Self::ops`], in paint order. Their command ranges follow
    /// one another without overlapping.
    pub chunks: Vec<PaintChunk>,
}

impl PaintBuffer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Removes every command and chunk, keeping the allocations.
    pub fn clear(&mut self) {
        self.ops.commands.clear();
        self.chunks.clear();
    }
}

/// A run of draw commands recorded by a fragment, painting with the same
/// [`PaintProperties`].
#[derive(Debug, Clone)]
pub struct PaintChunk {
    /// Fragment that recorded the commands.
    pub source: FragmentRef,

    /// Range of the commands in the [`PaintBuffer::ops`] commands.
    pub range: Range<usize>,

    /// Bounds of what the commands paint, in the local coordinates of the
    /// chunk, before [`PaintProperties::transform`] and
    /// [`PaintProperties::scroll`] apply.
    pub bounds: Rect,

    /// Properties the commands paint with.
    pub properties: PaintProperties,
}

/// How the commands of a [`PaintChunk`] are placed and composited.
#[derive(Debug, Clone)]
pub struct PaintProperties {
    /// Transform from the chunk's local coordinates to the scene's.
    pub transform: Affine,

    /// Inverse of [`Self::transform`], such as for hit testing. `None` when
    /// the transform is not invertible, such as when it scales an axis to
    /// zero: the chunk then covers no area in the scene.
    pub inverse_transform: Option<Affine>,

    /// Clip shape
    pub clip: Option<BoxShape>,

    /// Scroll offset the commands move against. `None` outside of scroll
    /// containers.
    pub scroll: Option<Vec2>,

    /// Filter of the chunk's commands. `None` for none.
    pub filter: Option<Arc<anyrender::Filter>>,

    /// Filter of what is painted behind the chunk. `None` for none.
    pub backdrop_filter: Option<Arc<anyrender::Filter>>,

    /// Blend mode the chunk is composited with onto what is painted behind
    /// it. `None` for normal compositing.
    pub blend_mode: Option<BlendMode>,

    /// Opacity the chunk blends with, between 0 and 1.
    pub opacity: f32,
}

impl Default for PaintProperties {
    fn default() -> Self {
        Self {
            transform: Affine::IDENTITY,
            clip: None,
            inverse_transform: Some(Affine::IDENTITY),
            scroll: None,
            filter: None,
            backdrop_filter: None,
            blend_mode: None,
            opacity: 1.0,
        }
    }
}
