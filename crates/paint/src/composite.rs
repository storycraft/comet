//! Compositing a [`PaintBuffer`] into a scene.

use anyrender::{PaintScene, recording::RenderCommand};
use comet_layout::fragment::FragmentRef;
use kurbo::{Affine, Rect};
use peniko::BlendMode;

use crate::{
    buffer::{PaintBuffer, PaintChunk, PaintChunkType},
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
    /// Whether the group paints nothing: collapsed or fully transparent.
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
    pub fn replay(&self, scene: &mut impl PaintScene, transform: Affine, viewport: Rect) {
        let mut stack: Vec<Group> = Vec::new();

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
                stack.push(push(scene, index as u32, chunk, content, hidden, viewport));
            }

            let Some(group) = stack.last() else {
                continue;
            };
            if !group.hidden {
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
