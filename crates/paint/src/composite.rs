//! Compositing a [`PaintBuffer`] into a scene.

use anyrender::{PaintScene, recording::RenderCommand};
use comet_layout::fragment::FragmentRef;
use std::collections::HashMap;

use kurbo::{Affine, Rect};
use peniko::BlendMode;

use crate::{
    buffer::{PaintBuffer, PaintChunk, PaintChunkType},
    damage::{backdrop_rect, scene_rects},
    resolve::invert,
};

/// A chunk group being composited: the first chunk of a source and type,
/// and the chunks continuing it.
struct Group {
    /// Index of the chunk opening the group.
    opener: u32,
    source: FragmentRef,
    kind: PaintChunkType,
    parent: Option<u32>,
    /// Maps the local coordinates of the group's commands and nested chunks
    /// to the scene: scrolled for [`Contents`](PaintChunkType::Contents).
    content: Affine,
    /// Layers pushed for the group.
    pushed: u8,
    /// Whether the group paints nothing visible: collapsed, fully
    /// transparent, or drawing only outside the visible area.
    hidden: bool,
}

impl Group {
    /// Whether `chunk` continues the group.
    fn continues(&self, chunk: &PaintChunk) -> bool {
        self.source == chunk.source && self.kind == chunk.kind && self.parent == chunk.parent
    }
}

impl PaintBuffer {
    /// Draw the chunks into `scene`, nested in their parents, with
    /// `transform` mapping the root chunk's parent coordinates to the scene,
    /// such as the display scale. `viewport` bounds the groups of chunks with
    /// opacity, filters or blend modes, in scene coordinates.
    ///
    /// Chunks drawing nothing visible are skipped: outside `viewport`, or
    /// outside the clips of their ancestors, once the reach of the filters
    /// applying to them and of backdrop filters reading them is counted.
    pub fn replay(&self, scene: &mut impl PaintScene, transform: Affine, viewport: Rect) {
        let mut stack: Vec<Group> = Vec::new();
        let visible = Visible::new(self, transform, viewport);

        for (index, chunk) in self.chunks.iter().enumerate() {
            // Close the groups the chunk is not inside of.
            while let Some(top) = stack.last() {
                if Some(top.opener) == chunk.parent || top.continues(chunk) {
                    break;
                }
                pop(scene, &mut stack);
            }

            if !stack.last().is_some_and(|top| top.continues(chunk)) {
                let (content, hidden) = stack
                    .last()
                    .map_or((transform, false), |parent| (parent.content, parent.hidden));
                let hidden = hidden || !visible.group(index);
                stack.push(push(scene, index as u32, chunk, content, hidden, viewport));
            }

            let Some(group) = stack.last() else {
                continue;
            };
            if !group.hidden && visible.chunk(index) {
                replay(
                    &self.ops.commands[chunk.range.clone()],
                    scene,
                    group.content,
                );
            }
        }

        while !stack.is_empty() {
            pop(scene, &mut stack);
        }
    }
}

/// Open the group of `chunk`, the chunk at `opener`, inside a group mapping
/// its local coordinates to the scene with `parent`.
fn push(
    scene: &mut impl PaintScene,
    opener: u32,
    chunk: &PaintChunk,
    parent: Affine,
    hidden: bool,
    viewport: Rect,
) -> Group {
    let properties = &chunk.properties;
    let transform = parent * properties.transform;
    let mut group = Group {
        opener,
        source: chunk.source,
        kind: chunk.kind,
        parent: chunk.parent,
        content: transform,
        pushed: 0,
        hidden,
    };

    // A collapsed chunk covers no area, and its nested chunks with it.
    let inverse = invert(transform);
    if group.hidden || properties.inverse_transform.is_none() || inverse.is_none() {
        group.hidden = true;
        return group;
    }

    match chunk.kind {
        PaintChunkType::Fragment => {
            if properties.opacity <= 0.0 {
                group.hidden = true;
                return group;
            }

            if let (Some(filter), Some(clip)) =
                (&properties.backdrop_filter, &properties.backdrop_clip)
            {
                scene.push_layer(
                    peniko::Fill::NonZero,
                    BlendMode::default(),
                    1.0,
                    transform,
                    clip,
                    None,
                    Some(filter.clone()),
                );
                scene.pop_layer();
            }

            if properties.groups()
                && let Some(inverse) = inverse
            {
                scene.push_layer(
                    peniko::Fill::NonZero,
                    properties.blend_mode.unwrap_or_default(),
                    properties.opacity,
                    transform,
                    &inverse.transform_rect_bbox(viewport),
                    properties.filter.clone(),
                    None,
                );
                group.pushed = 1;
            }
        }
        PaintChunkType::Contents => {
            if let Some(clip) = &properties.clip {
                scene.push_clip_layer(peniko::Fill::NonZero, transform, clip);
                group.pushed = 1;
            }
            if let Some(scroll) = properties.scroll {
                group.content = transform * Affine::translate(-scroll);
            }
        }
    }

    group
}

/// Which chunks of a replay draw something visible.
struct Visible {
    /// Whether each chunk's own commands draw something visible.
    chunks: Vec<bool>,
    /// Whether each chunk opening a group draws something visible, with
    /// the chunks continuing it and its nested chunks.
    groups: Vec<bool>,
}

impl Visible {
    /// Find the chunks of `buffer` drawing inside the visible area of a
    /// replay: `viewport`, and the areas backdrop filters inside it read
    /// from, as what lies there shows through them. Where chunks draw counts
    /// their clips and the reach of their filters: see [`scene_rects`].
    fn new(buffer: &PaintBuffer, transform: Affine, viewport: Rect) -> Self {
        let chunks = &buffer.chunks;
        let backdrops: Vec<Option<Rect>> = (0..chunks.len())
            .map(|index| backdrop_rect(chunks, index))
            .collect();
        let mut visible = viewport;
        for rect in backdrops.iter().flatten() {
            let rect = transform.transform_rect_bbox(*rect);
            if overlaps(rect, viewport) {
                visible = visible.union(rect);
            }
        }

        let mut rects = Vec::new();
        scene_rects(chunks, &mut rects);
        let shows = |rect: Option<Rect>| {
            rect.is_some_and(|rect| overlaps(transform.transform_rect_bbox(rect), visible))
        };

        // A chunk continues the group of the first chunk with its source,
        // type and parent.
        let mut first = HashMap::new();
        let openers: Vec<usize> = chunks
            .iter()
            .enumerate()
            .map(|(index, chunk)| {
                *first
                    .entry((chunk.source, chunk.kind, chunk.parent))
                    .or_insert(index)
            })
            .collect();

        // Nested chunks come after the chunk opening the group they nest
        // in, so a backward pass gathers each group whole before its opener
        // passes it to its parent. A group filtering its backdrop draws
        // there too.
        let mut extents: Vec<Option<Rect>> = rects
            .iter()
            .zip(&backdrops)
            .map(|(rect, backdrop)| match (rect, backdrop) {
                (Some(rect), Some(backdrop)) => Some(rect.union(*backdrop)),
                (rect, backdrop) => rect.or(*backdrop),
            })
            .collect();
        for index in (0..chunks.len()).rev() {
            let Some(extent) = extents[index] else {
                continue;
            };
            let target = match openers[index] {
                opener if opener != index => Some(opener),
                _ => chunks[index].parent.map(|parent| parent as usize),
            };
            if let Some(target) = target {
                extents[target] = Some(extents[target].map_or(extent, |kept| kept.union(extent)));
            }
        }

        Self {
            chunks: rects.into_iter().map(shows).collect(),
            groups: extents.into_iter().map(shows).collect(),
        }
    }

    /// Whether the chunk at `index` draws something visible itself.
    fn chunk(&self, index: usize) -> bool {
        self.chunks.get(index).copied().unwrap_or(false)
    }

    /// Whether the group the chunk at `index` opens draws something
    /// visible.
    fn group(&self, index: usize) -> bool {
        self.groups.get(index).copied().unwrap_or(false)
    }
}

/// Whether `a` and `b` share some area, not just an edge. A rectangle
/// without area overlaps nothing.
fn overlaps(a: Rect, b: Rect) -> bool {
    a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1
}

/// Close the innermost group.
fn pop(scene: &mut impl PaintScene, stack: &mut Vec<Group>) {
    if let Some(group) = stack.pop() {
        for _ in 0..group.pushed {
            scene.pop_layer();
        }
    }
}

/// Draw `commands` into `scene`, transformed by `transform`.
fn replay(commands: &[RenderCommand], scene: &mut impl PaintScene, transform: Affine) {
    for command in commands {
        match command {
            RenderCommand::PushLayer(cmd) => scene.push_layer(
                cmd.fill,
                cmd.blend,
                cmd.alpha,
                transform * cmd.transform,
                &cmd.clip,
                cmd.filter.clone(),
                cmd.backdrop_filter.clone(),
            ),
            RenderCommand::PushClipLayer(cmd) => {
                scene.push_clip_layer(cmd.fill, transform * cmd.transform, &cmd.clip)
            }
            RenderCommand::PushMaskLayer(cmd) => {
                scene.push_mask_layer(cmd.fill, cmd.mode, transform * cmd.transform, &cmd.clip)
            }
            RenderCommand::PopLayer => scene.pop_layer(),
            RenderCommand::Stroke(cmd) => scene.stroke(
                &cmd.style,
                transform * cmd.transform,
                cmd.brush.as_ref(),
                cmd.brush_transform,
                &cmd.shape,
                cmd.anti_aliasing,
            ),
            RenderCommand::Fill(cmd) => scene.fill(
                cmd.fill,
                transform * cmd.transform,
                cmd.brush.as_ref(),
                cmd.brush_transform,
                &cmd.shape,
                cmd.anti_aliasing,
            ),
            RenderCommand::GlyphRun(cmd) => scene.draw_glyphs(
                &cmd.font_data,
                cmd.font_size,
                cmd.hint,
                &cmd.normalized_coords,
                cmd.embolden,
                &cmd.style,
                cmd.brush.as_ref(),
                cmd.brush_alpha,
                transform * cmd.transform,
                cmd.glyph_transform,
                cmd.glyphs.iter().copied(),
                cmd.anti_aliasing,
            ),
            RenderCommand::BoxShadow(cmd) => scene.draw_box_shadow(
                transform * cmd.transform,
                &cmd.box_shape,
                cmd.offset,
                cmd.spread,
                cmd.std_dev,
                cmd.color,
                cmd.kind,
            ),
        }
    }
}
