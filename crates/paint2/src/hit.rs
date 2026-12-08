//! Hit testing a [`PaintBuffer`], finding the fragment painted on top under
//! a point.
//!
//! Chunks are in paint order, so walking them backwards, and the
//! [records](crate::buffer::HitRecord) of each chunk backwards, finds the
//! fragment painted last under the point first: a fragment draws itself
//! before its children, so they are tested before it.

use kurbo::{Point, Shape, Vec2};

use crate::buffer::{PaintChunk, PaintChunkType};

/// Map `point`, in scene coordinates before the display scale, into each
/// chunk of `chunks`, in the coordinates its commands record in: the local
/// coordinates of a [`Fragment`](PaintChunkType::Fragment) chunk, or the
/// scrolled contents of a [`Contents`](PaintChunkType::Contents) chunk.
///
/// `None` for chunks nothing of which is under the point: those collapsing
/// an axis, those whose clip leaves the point out, and the chunks inside
/// them. Opacity and filters do not change what can be hit.
pub fn chunk_points(chunks: &[PaintChunk], point: Point, points: &mut Vec<Option<Point>>) {
    points.clear();
    points.reserve(chunks.len());

    for chunk in chunks {
        // Parents come before the chunks inside them.
        let placed = match chunk.parent {
            Some(parent) => points.get(parent as usize).copied().flatten(),
            None => Some(point),
        };
        points.push(placed.and_then(|placed| chunk_point(chunk, placed)));
    }
}

/// `point`, in the coordinates the parent of `chunk` records in, in those
/// the chunk records in: see [`chunk_points`].
fn chunk_point(chunk: &PaintChunk, point: Point) -> Option<Point> {
    let properties = &chunk.properties;
    let local = properties.inverse_transform? * point;

    match chunk.kind {
        PaintChunkType::Fragment => Some(local),
        PaintChunkType::Contents => {
            if let Some(clip) = &properties.clip
                && !clip.contains(local)
            {
                return None;
            }

            Some(local + properties.scroll.unwrap_or(Vec2::ZERO))
        }
    }
}
