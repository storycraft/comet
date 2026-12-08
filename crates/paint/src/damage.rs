//! Where chunks paint in the scene, to mark what changed between paints.

use comet_damage::DamageRect;
use kurbo::{Rect, Vec2};

use crate::buffer::{PaintChunk, PaintChunkType};

/// The scene area `rect` covers, in the local coordinates of the commands
/// of `chunks[index]`, once placed, scrolled, clipped and filtered by the
/// chunk and its ancestors: in logical units, before the display scale.
/// `None` if nothing of it paints, such as inside a collapsed or fully
/// transparent chunk, or outside a clip.
pub fn scene_rect(chunks: &[PaintChunk], index: usize, rect: Rect) -> Option<Rect> {
    let mut rect = rect;
    let mut next = Some(index);

    while let Some(index) = next {
        let chunk = chunks.get(index)?;
        let properties = &chunk.properties;
        properties.inverse_transform?;

        match chunk.kind {
            PaintChunkType::Fragment => {
                if properties.opacity <= 0.0 {
                    return None;
                }
                // Filters reach past what they filter, such as blurs.
                if let Some(filter) = &properties.filter {
                    rect = grow(rect, filter.expansion_rect());
                }
            }
            PaintChunkType::Contents => {
                let scroll = properties.scroll.unwrap_or(Vec2::ZERO);
                rect = rect - scroll;
                if let Some(clip) = &properties.clip {
                    rect = rect.intersect(kurbo::Shape::bounding_box(clip));
                    if rect.width() <= 0.0 || rect.height() <= 0.0 {
                        return None;
                    }
                }
            }
        }

        rect = properties.transform.transform_rect_bbox(rect);
        next = chunk.parent.map(|parent| parent as usize);
    }

    Some(rect)
}

/// Where each chunk's commands paint in the scene: see [`scene_rect`].
/// `None` for chunks painting nothing.
pub fn scene_rects(chunks: &[PaintChunk], rects: &mut Vec<Option<Rect>>) {
    rects.clear();
    rects.extend((0..chunks.len()).map(|index| {
        let chunk = &chunks[index];
        if chunk.range.is_empty() || chunk.bounds.is_zero_area() {
            return None;
        }
        scene_rect(chunks, index, chunk.bounds)
    }));
}

/// Where what the chunk at `index` filters behind it lies in the scene:
/// its backdrop area, grown by the reach of its backdrop filter. `None`
/// without a backdrop filter.
pub fn backdrop_rect(chunks: &[PaintChunk], index: usize) -> Option<Rect> {
    let properties = &chunks.get(index)?.properties;
    let filter = properties.backdrop_filter.as_ref()?;
    let area = kurbo::Shape::bounding_box(properties.backdrop_clip.as_ref()?);

    scene_rect(chunks, index, grow(area, filter.expansion_rect()))
}

/// `rect` grown by `expansion`, a rect around the origin.
fn grow(rect: Rect, expansion: Rect) -> Rect {
    Rect::new(
        rect.x0 + expansion.x0.min(0.0),
        rect.y0 + expansion.y0.min(0.0),
        rect.x1 + expansion.x1.max(0.0),
        rect.y1 + expansion.y1.max(0.0),
    )
}

/// The smallest rectangle of whole pixels covering `rect`, in physical
/// pixels, cut to the range of `u32`: negative coordinates become 0. `None`
/// when `rect` is not finite, as nothing bounds it.
pub fn damage_rect(rect: Rect) -> Option<DamageRect> {
    if !(rect.x0.is_finite() && rect.y0.is_finite() && rect.x1.is_finite() && rect.y1.is_finite()) {
        return None;
    }

    // Float casts saturate, cutting the coordinates to the range.
    let rect = rect.abs().expand();
    Some(DamageRect::new(
        rect.x0 as u32,
        rect.y0 as u32,
        rect.x1 as u32,
        rect.y1 as u32,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damage_rects_grow_to_whole_pixels_from_zero() {
        assert_eq!(
            damage_rect(Rect::new(-3.5, 0.25, 10.25, 10.75)),
            Some(DamageRect::new(0, 0, 11, 11))
        );
        assert_eq!(
            damage_rect(Rect::new(10.0, 10.0, 0.0, 0.0)),
            Some(DamageRect::new(0, 0, 10, 10))
        );
        assert_eq!(damage_rect(Rect::new(f64::NAN, 0.0, 1.0, 1.0)), None);
    }
}
