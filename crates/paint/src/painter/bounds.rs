//! A scene measuring what is painted into it.

use std::sync::Arc;

use anyrender::{
    AntiAliasing, BoxShadowKind, Filter, Glyph, MaskMode, NonUniformRoundedRect, NormalizedCoord,
    PaintRef, PaintScene, RenderContext,
};
use kurbo::{Affine, Insets, Join, Rect, Shape, Stroke, Vec2};
use peniko::{BlendMode, Color, Fill, FontData, StyleRef};

/// A scene collecting the bounds of everything painted into it, in scene
/// coordinates, cut to the clips it is painted inside of. It draws nothing.
///
/// Bounds are conservative: strokes grow by their width, glyphs by their
/// font size around their origin, and box shadows by their spread and three
/// standard deviations of their blur.
#[derive(Default)]
pub(crate) struct BoundsScene {
    /// Bounds of the clips of the layers pushed, `None` where a layer does
    /// not clip.
    clips: Vec<Option<Rect>>,
    bounds: Option<Rect>,
}

impl BoundsScene {
    /// Bounds of what was painted, `None` if nothing was.
    pub fn bounds(&self) -> Option<Rect> {
        self.bounds
    }

    fn clip(&self) -> Option<Rect> {
        self.clips.last().copied().flatten()
    }

    fn push(&mut self, transform: Affine, clip: &impl Shape) {
        let area = transform.transform_rect_bbox(clip.bounding_box());
        let area = self.clip().map_or(area, |clip| clip.intersect(area));
        self.clips.push(Some(area));
    }

    fn add(&mut self, transform: Affine, area: Rect) {
        let mut area = transform.transform_rect_bbox(area);

        if let Some(clip) = self.clip() {
            area = area.intersect(clip);
        }

        if area.width() <= 0.0 || area.height() <= 0.0 || !area.is_finite() {
            return;
        }

        self.bounds = Some(self.bounds.map_or(area, |bounds| bounds.union(area)));
    }
}

impl RenderContext for BoundsScene {}

impl PaintScene for BoundsScene {
    fn reset(&mut self) {
        self.clips.clear();
        self.bounds = None;
    }

    fn push_layer(
        &mut self,
        _: Fill,
        _: impl Into<BlendMode>,
        _: f32,
        transform: Affine,
        clip: &impl Shape,
        _: Option<Arc<Filter>>,
        _: Option<Arc<Filter>>,
    ) {
        self.push(transform, clip);
    }

    fn push_clip_layer(&mut self, _: Fill, transform: Affine, clip: &impl Shape) {
        self.push(transform, clip);
    }

    fn push_mask_layer(&mut self, _: Fill, _: MaskMode, transform: Affine, clip: &impl Shape) {
        self.push(transform, clip);
    }

    fn pop_layer(&mut self) {
        self.clips.pop();
    }

    fn stroke<'a>(
        &mut self,
        style: &Stroke,
        transform: Affine,
        _: impl Into<PaintRef<'a>>,
        _: Option<Affine>,
        shape: &impl Shape,
        _: AntiAliasing,
    ) {
        // Miter joins reach further than half the width.
        let half = style.width / 2.0;
        let reach = match style.join {
            Join::Miter => half * style.miter_limit.max(1.0),
            _ => half,
        };
        self.add(transform, shape.bounding_box() + Insets::uniform(reach));
    }

    fn fill<'a>(
        &mut self,
        _: Fill,
        transform: Affine,
        _: impl Into<PaintRef<'a>>,
        _: Option<Affine>,
        shape: &impl Shape,
        _: AntiAliasing,
    ) {
        self.add(transform, shape.bounding_box());
    }

    fn draw_glyphs<'a, 's: 'a>(
        &'s mut self,
        _: &'a FontData,
        font_size: f32,
        _: bool,
        _: &'a [NormalizedCoord],
        embolden: Vec2,
        _: impl Into<StyleRef<'a>>,
        _: impl Into<PaintRef<'a>>,
        _: f32,
        transform: Affine,
        glyph_transform: Option<Affine>,
        glyphs: impl Iterator<Item = Glyph> + Clone,
        _: AntiAliasing,
    ) {
        let reach = f64::from(font_size) + embolden.x.abs().max(embolden.y.abs());
        let around = glyph_transform
            .unwrap_or(Affine::IDENTITY)
            .transform_rect_bbox(Rect::new(-reach, -reach, reach, reach));

        let mut area: Option<Rect> = None;
        for glyph in glyphs {
            let glyph = around + Vec2::new(f64::from(glyph.x), f64::from(glyph.y));
            area = Some(area.map_or(glyph, |area| area.union(glyph)));
        }

        if let Some(area) = area {
            self.add(transform, area);
        }
    }

    fn draw_box_shadow(
        &mut self,
        transform: Affine,
        box_shape: &NonUniformRoundedRect,
        offset: Vec2,
        spread: f64,
        std_dev: f64,
        _: Color,
        kind: BoxShadowKind,
    ) {
        let area = match kind {
            BoxShadowKind::Inset => box_shape.rect,
            _ => {
                let reach = spread.max(0.0) + 3.0 * std_dev.max(0.0);
                (box_shape.rect + offset + Insets::uniform(reach)).union(box_shape.rect)
            }
        };
        self.add(transform, area);
    }
}
