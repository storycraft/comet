//! Drawing fragments into the commands of a chunk.
//!
//! Every function draws in the local coordinates of the chunk being
//! recorded, with a transform placing the fragment in them, and grows the
//! chunk's bounds by what it paints. Nothing is culled: chunks are kept
//! across paints, whatever is in view.

use anyrender::{
    AntiAliasing, NonUniformRoundedRect, NonUniformRoundedRectRadii, PaintRef, PaintScene, Scene,
};
use bytemuck::TransparentWrapper;
use comet_content::{ContentId, DrawInput};
use comet_layout::fragment::{BoxFragment, BoxFragmentKey, FragmentGeometry, inline::InlineItem};
use comet_prelayout::{input::LayoutInputKey, style::bx::DisplayInner};
use comet_prepaint::{
    FragmentData, JoinedSides, LayoutInputData,
    fragment::{BoxRole, paint_props},
    ink,
    shape::BoxShape,
    style::{self, Background, BorderFill, BoxDecorationBreak, OutlineFill, Paint},
};
use comet_tree::ui::Props;
use kurbo::{Affine, Insets, Rect, Shape, Stroke, Vec2};
use parley::PositionedLayoutItem;

use comet_layout::fragment::inline::InlineItemKind;

use crate::{Sources, resolve::local_rect};

/// The commands of the chunk being recorded, and the bounds of what they
/// paint in its local coordinates.
pub struct Canvas<'a> {
    pub scene: &'a mut Scene,
    pub bounds: &'a mut Option<Rect>,
}

impl Canvas<'_> {
    /// Grow the bounds by `rect`, placed in the chunk with `transform`.
    fn grow(&mut self, transform: Affine, rect: Rect) {
        let rect = transform.transform_rect_bbox(rect);
        *self.bounds = Some(self.bounds.map_or(rect, |bounds| bounds.union(rect)));
    }
}

/// Which glyphs of a glyph run to paint, by the selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlyphSide {
    Unselected,
    Selected,
}

/// Draws fragments, keeping its buffers between draws.
#[derive(Debug, Default)]
pub struct Drawer {
    /// Selected spans along the line of the glyph run being drawn, in the
    /// coordinates of its inline layout.
    spans: Vec<(f64, f64)>,
    /// Glyphs of the glyph run being drawn, of one side of the selection.
    glyphs: Vec<anyrender::Glyph>,
    /// Recording of the content being drawn, replayed into the chunk.
    content: Scene,
}

impl Drawer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Draw the background, border and outline of a box, without its
    /// descendants. Anonymous boxes draw nothing, and neither do the boxes
    /// of text items, which have no paint data.
    pub fn draw_box_fragment(
        &mut self,
        sources: Sources<'_>,
        canvas: &mut Canvas<'_>,
        key: BoxFragmentKey,
        fragment: &BoxFragment,
        transform: Affine,
    ) {
        if !BoxRole::of(fragment).decorates() {
            return;
        }
        let Some(data) = sources.prepaint.get(fragment.source) else {
            return;
        };

        let geometry = &fragment.layout.geometry;
        let rect = local_rect(geometry);
        let len = canvas.scene.commands.len();

        self.draw_box(
            sources,
            canvas,
            fragment,
            data,
            sources.prepaint.fragment(key),
            rect,
            transform,
        );

        if canvas.scene.commands.len() > len {
            canvas.grow(transform, rect + Insets::uniform(data.ink_reach(geometry)));
        }
    }

    /// Draw the background, border and outline of a box's border box `rect`.
    #[allow(clippy::too_many_arguments)]
    fn draw_box(
        &mut self,
        sources: Sources<'_>,
        canvas: &mut Canvas<'_>,
        fragment: &BoxFragment,
        data: &LayoutInputData,
        paint_data: Option<&FragmentData>,
        rect: Rect,
        transform: Affine,
    ) {
        let Some(props) = paint_props(sources.ui, sources.inputs, fragment.source) else {
            return;
        };
        let anti_aliasing = anti_aliasing(props);
        let decoration_break = data.box_decoration_break;
        let border = NonUniformRoundedRect::new(
            rect,
            paint_data.map_or_else(NonUniformRoundedRectRadii::default, |data| {
                data.border_radii(fragment, decoration_break)
            }),
        )
        .scale_overlapping_radii();

        if let Some(fill) = props.get::<Background>() {
            let shape = BoxShape::from(border);

            match &fill.0 {
                Paint::Content(id) => self.draw_content(
                    sources,
                    canvas.scene,
                    fragment.source,
                    *id,
                    props,
                    rect,
                    &shape,
                    transform,
                ),
                paint => {
                    if let Some(paint) = scene_paint(paint) {
                        canvas.scene.fill(
                            peniko::Fill::NonZero,
                            transform,
                            paint,
                            None,
                            &shape,
                            anti_aliasing,
                        );
                    }
                }
            }
        }

        let width = fragment.layout.geometry.border_width();

        // TODO: draw content border fills. `scene_paint` skips them for now.
        if width > 0.0
            && let Some(fill) = props.get::<BorderFill>()
            && let Some(paint) = scene_paint(&fill.0)
        {
            // A broken box leaves out the border on the sides joining its
            // other fragments: the border is stroked outside the box, so
            // clipping at those sides cuts it there.
            let joins = match decoration_break {
                BoxDecorationBreak::Break => JoinedSides::of(fragment),
                BoxDecorationBreak::Clone => JoinedSides::default(),
            };
            let clipped = !joins.is_empty();
            if clipped {
                canvas.scene.push_clip_layer(
                    peniko::Fill::NonZero,
                    transform,
                    &border_clip(rect, width, joins),
                );
            }

            canvas.scene.stroke(
                &Stroke::new(width),
                transform,
                paint,
                None,
                &BoxShape::from(NonUniformRoundedRect::new(
                    rect.inset(-width / 2.0),
                    border.radii,
                )),
                anti_aliasing,
            );

            if clipped {
                canvas.scene.pop_layer();
            }
        }

        // A box displaying a content draws it over its content box, under
        // its outline. Only the box generated by the node displays it.
        if BoxRole::of(fragment).is_principal()
            && let Some(DisplayInner::Content(id)) = props.get::<DisplayInner>().as_deref()
        {
            let content = content_box(&fragment.layout.geometry, rect);

            self.draw_content(
                sources,
                canvas.scene,
                fragment.source,
                *id,
                props,
                content,
                &content,
                transform,
            );
        }

        if data.outline_width > 0.0
            && let Some(fill) = props.get::<OutlineFill>()
            && let Some(paint) = scene_paint(&fill.0)
        {
            let width = data.outline_width;

            canvas.scene.stroke(
                &Stroke::new(width),
                transform,
                paint,
                None,
                &outline_path(
                    rect,
                    paint_data
                        .and_then(|data| data.border_radius)
                        .unwrap_or_default(),
                    data.outline_offset,
                    width,
                ),
                anti_aliasing,
            );
        }
    }

    /// Draw the content `id` into `rect` of a box, clipped to `clip`. The
    /// content is recorded at the size of `rect`, with the box's `props`,
    /// then replayed at its origin. A missing content draws nothing.
    #[allow(clippy::too_many_arguments)]
    fn draw_content(
        &mut self,
        sources: Sources<'_>,
        scene: &mut Scene,
        source: LayoutInputKey,
        id: ContentId,
        props: Props<'_>,
        rect: Rect,
        clip: &impl Shape,
        transform: Affine,
    ) {
        let Some(content) = sources.contents.get(id) else {
            return;
        };

        let mut units = sources.prepaint.units().clone();
        if let Some(item) = sources.inputs.items.get(source) {
            units.font_size = f64::from(item.text_style.span.font_size);
        }

        self.content.reset();
        content.draw(
            &DrawInput {
                props,
                size: rect.size(),
                scale_factor: sources.scale_factor,
                units,
            },
            &mut self.content,
        );

        if self.content.commands.is_empty() {
            return;
        }

        scene.push_clip_layer(peniko::Fill::NonZero, transform, clip);
        self.content.replay(
            scene,
            transform * Affine::translate(rect.origin().to_vec2()),
        );
        scene.pop_layer();
    }

    /// Draw the glyphs on `side` of the selection of the glyph run `item` of
    /// the inline layout of `owner`, the run `run` of its line `line`, with
    /// `transform` placing the border box of `owner`: unselected glyphs in
    /// the color of its text item, selected ones in its selection color, and
    /// the underline under unselected ones. A glyph is selected when the
    /// middle of its advance is in a selection rect of its line, and a glyph
    /// without advance, such as a combining mark, goes with the glyph before
    /// it. `None` if nothing was drawn.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_glyph_run(
        &mut self,
        sources: Sources<'_>,
        canvas: &mut Canvas<'_>,
        owner: BoxFragmentKey,
        item: &InlineItem,
        (line, run): (usize, usize),
        side: GlyphSide,
        transform: Affine,
    ) -> Option<()> {
        let inline = sources.fragments.inline_layout(owner)?;
        let PositionedLayoutItem::GlyphRun(glyph_run) =
            inline.layout.get(line)?.items().nth(run)?
        else {
            return None;
        };

        // The selected spans along the line, which spans the line box.
        let baseline = glyph_run.baseline();
        self.spans.clear();
        self.spans.extend(
            sources
                .selection
                .get(owner)
                .iter()
                .filter(|area| (area.rect.y0..area.rect.y1).contains(&f64::from(baseline)))
                .map(|area| (area.rect.x0, area.rect.x1)),
        );
        if side == GlyphSide::Selected && self.spans.is_empty() {
            return None;
        }

        let font_run = glyph_run.run();
        let geometry = &item.geometry;
        let rect = local_rect(geometry) + Vec2::new(geometry.location.x, geometry.location.y);
        let overhang = ink::glyph_overhang(font_run);

        // The brush of the run's style is the text item it was shaped from.
        // Runs without one belong to the owner.
        let key = glyph_run
            .style()
            .brush
            .or_else(|| sources.fragments.get(owner).map(|owner| owner.source))?;

        // Resolved by the pre-paint step. Runs of items it missed are skipped.
        let data = sources.prepaint.get(key)?;
        let paint = scene_paint(match side {
            GlyphSide::Unselected => &data.color,
            GlyphSide::Selected => &data.selection_color,
        })?;
        let anti_aliasing = paint_props(sources.ui, sources.inputs, key)
            .map_or(AntiAliasing::Enabled, anti_aliasing);

        // Parley's coordinates wrap the raw `i16` bits Anyrender takes.
        let normalized_coords: &[i16] =
            TransparentWrapper::peel_slice(font_run.normalized_coords());

        // Glyphs are shaped at their logical size but drawn at their physical
        // font size, so they are hinted for the display's pixels. Their
        // positions scale with them, and the display scale is taken out of
        // the transform. Parley's glyphs are positioned within the inline
        // layout, whose origin sits at the owner's content box.
        let scale_factor = sources.scale_factor;
        let scale = scale_factor as f32;
        let origin = inline.origin();
        let (offset_x, offset_y) = (origin.x as f32, origin.y as f32);
        let place = |pen: f32, glyph: &parley::Glyph| anyrender::Glyph {
            id: glyph.id,
            x: (offset_x + pen + glyph.x) * scale,
            y: (offset_y + baseline + glyph.y) * scale,
        };

        let mut drawn = false;

        // The underline spans the whole run, under selected glyphs too, in
        // the decoration color of the run's item. Its offset is from the
        // baseline up to its top.
        let decoration = (side == GlyphSide::Unselected)
            .then(|| glyph_run.style().underline.as_ref())
            .flatten()
            .map(|underline| (underline, data.text_decoration_paint()));
        if let Some((underline, decoration)) = &decoration
            && let Some(line_paint) = scene_paint(decoration)
        {
            let metrics = font_run.font_metrics();
            let offset = underline.offset.unwrap_or(metrics.underline_offset);
            let size = underline.size.unwrap_or(metrics.underline_size);
            let x0 = offset_x + glyph_run.offset();
            let y0 = offset_y + baseline - offset;
            let line = Rect::new(
                f64::from(x0),
                f64::from(y0),
                f64::from(x0 + glyph_run.advance()),
                f64::from(y0 + size),
            );
            canvas.scene.fill(
                peniko::Fill::NonZero,
                transform,
                line_paint,
                None,
                &line,
                anti_aliasing,
            );
            canvas.grow(transform, line);
            drawn = true;
        }

        let want = side == GlyphSide::Selected;
        let mut pen = glyph_run.offset();
        let mut selected = false;
        self.glyphs.clear();
        for glyph in glyph_run.glyphs() {
            if glyph.advance > 0.0 {
                let middle = f64::from(pen + glyph.advance / 2.0);
                selected = self
                    .spans
                    .iter()
                    .any(|&(x0, x1)| (x0..x1).contains(&middle));
            }
            if selected == want {
                self.glyphs.push(place(pen, &glyph));
            }
            pen += glyph.advance;
        }

        if !self.glyphs.is_empty() {
            canvas.scene.draw_glyphs(
                font_run.font(),
                font_run.font_size() * scale,
                true,
                normalized_coords,
                Vec2::ZERO,
                peniko::StyleRef::Fill(peniko::Fill::NonZero),
                paint,
                1.0,
                transform * Affine::scale(scale_factor.recip()),
                None,
                self.glyphs.iter().copied(),
                anti_aliasing,
            );
            canvas.grow(transform, rect.inflate(overhang, overhang));
            drawn = true;
        }

        drawn.then_some(())
    }

    /// Draw the selection of the inline layout of `owner` over its items,
    /// with `transform` placing the border box of `owner`: its selection
    /// rects, each filled with the selection background of its item, then
    /// its selected glyphs over them.
    pub fn draw_selection(
        &mut self,
        sources: Sources<'_>,
        canvas: &mut Canvas<'_>,
        owner: BoxFragmentKey,
        transform: Affine,
    ) -> Option<()> {
        let rects = sources.selection.get(owner);
        if rects.is_empty() {
            return None;
        }
        let inline = sources.fragments.inline_layout(owner)?;
        let origin = inline.origin();

        for area in rects {
            let rect = area.rect + origin;
            let Some(fill) = sources
                .prepaint
                .get(area.item)
                .and_then(|data| scene_paint(&data.selection_background))
            else {
                continue;
            };
            let anti_aliasing = paint_props(sources.ui, sources.inputs, area.item)
                .map_or(AntiAliasing::Enabled, anti_aliasing);

            canvas.scene.fill(
                peniko::Fill::NonZero,
                transform,
                fill,
                None,
                &rect,
                anti_aliasing,
            );
            canvas.grow(transform, rect);
        }

        for item in &inline.items {
            if let InlineItemKind::Run { line, run } = item.kind {
                self.draw_glyph_run(
                    sources,
                    canvas,
                    owner,
                    item,
                    (line as usize, run as usize),
                    GlyphSide::Selected,
                    transform,
                );
            }
        }

        Some(())
    }
}

/// Draw the caret of `sources` when the inline layout of `owner` holds it,
/// with `transform` placing the border box of `owner`. Nothing is drawn for
/// a text item without resolved data.
pub fn draw_caret(
    sources: Sources<'_>,
    canvas: &mut Canvas<'_>,
    owner: BoxFragmentKey,
    transform: Affine,
) -> Option<()> {
    let caret = sources.caret.get().filter(|caret| caret.owner == owner)?;
    let inline = sources.fragments.inline_layout(owner)?;
    let rect = caret.rect + inline.origin();

    let data = sources.prepaint.get(caret.item)?;
    let anti_aliasing = paint_props(sources.ui, sources.inputs, caret.item)
        .map_or(AntiAliasing::Enabled, anti_aliasing);

    canvas.scene.fill(
        peniko::Fill::NonZero,
        transform,
        data.caret_paint(),
        None,
        &rect,
        anti_aliasing,
    );
    canvas.grow(transform, rect);

    Some(())
}

/// The area a border `width` wide stroked outside the border box `rect`
/// paints in, cut at the sides in `joins`.
fn border_clip(rect: Rect, width: f64, joins: JoinedSides) -> Rect {
    let side = |joined: bool| if joined { 0.0 } else { width };

    rect + Insets::new(
        side(joins.left),
        side(joins.top),
        side(joins.right),
        side(joins.bottom),
    )
}

/// The scene paint of `paint`. `None` for [content](Paint::Content) paints,
/// which are drawn by their content.
fn scene_paint(paint: &Paint) -> Option<PaintRef<'_>> {
    match paint {
        Paint::Solid(color) => Some(anyrender::Paint::Solid(*color)),
        Paint::Gradient(gradient) => Some(anyrender::Paint::Gradient(gradient)),
        // TODO: draw the content over the filled shape.
        Paint::Content(_) => None,
    }
}

/// The content box of a box with `geometry`, inside its border box `rect`:
/// inset by its border and padding, at least empty.
fn content_box(geometry: &FragmentGeometry, rect: Rect) -> Rect {
    let (border, padding) = (geometry.border, geometry.padding);
    let x0 = rect.x0 + border.left_top.x + padding.left_top.x;
    let y0 = rect.y0 + border.left_top.y + padding.left_top.y;
    let x1 = rect.x1 - border.right_bottom.x - padding.right_bottom.x;
    let y1 = rect.y1 - border.right_bottom.y - padding.right_bottom.y;

    Rect::new(x0, y0, x1.max(x0), y1.max(y0))
}

/// How a node draws the edges of its shapes and glyphs, from its
/// [`AntiAliasing`](style::AntiAliasing) in `props`.
fn anti_aliasing(props: Props<'_>) -> AntiAliasing {
    if props.get_or_default::<style::AntiAliasing>().0 {
        AntiAliasing::Enabled
    } else {
        AntiAliasing::Disabled
    }
}

/// The path an outline of `width` is stroked along: each edge of the border
/// box `rect` moved out by `offset` and half the width, rounded with all
/// four border `radii` grown by the same distance. Square corners stay
/// square, and a negative offset shrinks the box no further than its centre.
fn outline_path(
    rect: Rect,
    radii: NonUniformRoundedRectRadii,
    offset: f64,
    width: f64,
) -> BoxShape {
    let shrink = rect.width().min(rect.height()) / 2.0;
    let distance = (offset + width / 2.0).max(-shrink);
    let radii = NonUniformRoundedRect::new(rect, radii)
        .scale_overlapping_radii()
        .radii;
    let grow = |radius: Vec2| {
        if radius.x > 0.0 && radius.y > 0.0 {
            Vec2::new(
                (radius.x + distance).max(0.0),
                (radius.y + distance).max(0.0),
            )
        } else {
            Vec2::ZERO
        }
    };

    BoxShape::new(
        rect + Insets::uniform(distance),
        NonUniformRoundedRectRadii {
            top_left: grow(radii.top_left),
            top_right: grow(radii.top_right),
            bottom_right: grow(radii.bottom_right),
            bottom_left: grow(radii.bottom_left),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn border_clips_cut_the_joined_sides() {
        let rect = Rect::new(10.0, 20.0, 50.0, 40.0);

        assert_eq!(
            border_clip(rect, 2.0, JoinedSides::default()),
            Rect::new(8.0, 18.0, 52.0, 42.0)
        );

        let middle = JoinedSides {
            left: true,
            right: true,
            ..JoinedSides::default()
        };
        assert_eq!(
            border_clip(rect, 2.0, middle),
            Rect::new(10.0, 18.0, 50.0, 42.0)
        );
    }
}
