//! Layer level incremental rendering.
//!
//! Every paint layer, the root included, keeps its contents in a texture of
//! its own, drawn with a [`VelloGpuScenePainter`] only when the layer
//! changed, or when it is composited at another scale or subpixel offset.
//! A layer that scrolls, or whose owner paints apart from its contents,
//! keeps its owner and its unscrolled contents in two textures: scrolling
//! only moves the contents' texture, by whole pixels. Textures hold all of a
//! layer's contents, up to the device's largest texture size, so nothing is
//! drawn again as it comes into view. The window's scene is only the final
//! composite: each frame, it fills the textures where the layers are placed,
//! with their groups and clips, as [`Paint::Resource`] fills of textures
//! registered in the window renderer's
//! [`ExternalTextures`](anyrender_vello_gpu::ExternalTextures). Layers of
//! inline elements, whose pieces have no single box to draw from, are
//! painted directly into the composite.

use anyrender::{AntiAliasing, Paint, PaintScene, RenderContext, ResourceId};
use anyrender_vello_gpu::{ExternalTextures, ImageCache, ImageManager, VelloGpuScenePainter};
use std::collections::HashMap;

use comet_paint::{
    layer::PaintLayerKey,
    painter::{CometCompositePainter, LayerPart, LayerPlacement, LayerSurfaces},
};
use comet_shell::pipeline::PaintFrame;
use kurbo::{Affine, Insets, Rect, Vec2};
use peniko::{Fill, ImageBrush, ImageSampler};
use vello_gpu::{
    RenderOptions, RenderSettings, RenderTarget, RenderTargetConfig, Renderer, Resources, Scene,
};
use wgpu::{
    CommandEncoderDescriptor, DownlevelFlags, Extent3d, Texture, TextureDescriptor,
    TextureDimension, TextureFormat, TextureUsages, TextureView, TextureViewDescriptor,
};
use wgpu_context::DeviceHandle;

/// Format layer textures are created with.
const TEXTURE_FORMAT: TextureFormat = TextureFormat::Bgra8UnormSrgb;

/// Format layer textures are rendered into and sampled with, where the
/// device can view a texture in another format. Vello writes sRGB encoded
/// colors into a linear target, as it does into the window's `Bgra8Unorm`
/// surface, so the texture is viewed without sRGB conversion. Elsewhere,
/// such as on GL, textures are viewed in [`TEXTURE_FORMAT`]: colors are
/// encoded once more when drawn and decoded when sampled, which cancel out.
const LINEAR_VIEW_FORMAT: TextureFormat = TextureFormat::Bgra8Unorm;

/// Logical units added around a layer's contents for antialiasing.
const BLEED: f64 = 1.0;

/// Textures are allocated in steps of this many pixels, so they are reused
/// while a layer's area changes a little.
const ALLOCATION_STEP: u32 = 64;

/// Textures holding the contents of the layers of a window.
#[derive(Default)]
pub(crate) struct LayerCompositor {
    /// Composites the layers into the window's scene.
    composite: CometCompositePainter,
    /// Draws the contents of layers into their textures.
    contents: CometCompositePainter,
    gpu: Option<Gpu>,
    textures: HashMap<(PaintLayerKey, LayerPart), LayerTexture>,
    /// Bounds of what each layer part paints, measured once per change.
    bounds: HashMap<(PaintLayerKey, LayerPart), Measured>,
}

/// Bounds of what a layer part paints, in its owner's local coordinates,
/// in logical units: `None` if it paints nothing.
struct Measured {
    bounds: Option<Rect>,
    /// Whether its layer part was composited this frame.
    used: bool,
}

/// What drawing into layer textures needs, on the window's device.
struct Gpu {
    handle: DeviceHandle,
    renderer: Renderer,
    resources: Resources,
    /// Textures the scenes of layers sample, such as their images.
    bindings: ExternalTextures,
    images: ImageCache,
    settings: RenderSettings,
    /// Format layer textures are viewed in, which `renderer` draws into.
    view_format: TextureFormat,
    max_size: u32,
    /// Whether a layer was drawn this frame.
    drawn: bool,
}

/// How a layer's local coordinates map to its texture, and the texture to
/// the scene.
#[derive(Clone, Copy, PartialEq)]
struct Raster {
    /// Maps the owner's local coordinates, unscrolled, to raster space.
    /// Raster space is in physical pixels, its pixel grid aligned with the
    /// scene's.
    local: Affine,
}

struct LayerTexture {
    texture: Texture,
    /// Registered with the window renderer, which composites from it.
    resource: ResourceId,
    /// Raster space the contents were drawn in, `None` when they must be
    /// drawn again.
    raster: Option<Raster>,
    /// Area of raster space the texture holds, from its top-left pixel.
    region: PixelRegion,
    /// Whether its layer part was composited this frame, in view or not.
    used: bool,
}

impl LayerCompositor {
    /// Draw layers on the device of `handle`, the window renderer's, from
    /// now on. Textures of another device are dropped.
    pub fn set_device(&mut self, handle: &DeviceHandle) {
        if self
            .gpu
            .as_ref()
            .is_some_and(|gpu| gpu.handle.device == handle.device)
        {
            return;
        }

        self.reset();
        let settings = RenderSettings::default();
        let view_format = if handle
            .adapter
            .get_downlevel_capabilities()
            .flags
            .contains(DownlevelFlags::VIEW_FORMATS)
        {
            LINEAR_VIEW_FORMAT
        } else {
            TEXTURE_FORMAT
        };
        let (renderer, resources) = Renderer::new_with(
            &handle.device,
            &handle.queue,
            &RenderTargetConfig {
                format: view_format,
                width: 1,
                height: 1,
            },
            settings.clone(),
        );
        let max_size = handle
            .device
            .limits()
            .max_texture_dimension_2d
            .min(u32::from(u16::MAX));
        let mut images = ImageCache::default();
        images.set_max_image_size((max_size as u16, max_size as u16));

        self.gpu = Some(Gpu {
            handle: handle.clone(),
            renderer,
            resources,
            bindings: ExternalTextures::default(),
            images,
            settings,
            view_format,
            max_size,
            drawn: false,
        });
    }

    /// Drop every texture and the device, such as when the window renderer
    /// is suspended. Their registrations are dropped with the renderer's
    /// state.
    pub fn reset(&mut self) {
        self.gpu = None;
        self.textures.clear();
        self.bounds.clear();
    }

    /// Draw the contents of `layer` again before compositing it next.
    pub fn invalidate(&mut self, layer: PaintLayerKey) {
        for part in [LayerPart::Whole, LayerPart::Owner, LayerPart::Contents] {
            if let Some(texture) = self.textures.get_mut(&(layer, part)) {
                texture.raster = None;
            }
            self.bounds.remove(&(layer, part));
        }
    }

    /// Paint `frame` into the window's `scene`, drawing the layers that
    /// need it into their textures first.
    pub fn paint(&mut self, frame: &PaintFrame<'_>, scene: &mut VelloGpuScenePainter<'_>) {
        let Self {
            composite,
            contents,
            gpu,
            textures,
            bounds,
        } = self;

        match gpu {
            Some(gpu) => {
                for texture in textures.values_mut() {
                    texture.used = false;
                }
                for measured in bounds.values_mut() {
                    measured.used = false;
                }

                gpu.drawn = false;
                frame.paint(
                    composite,
                    &mut Surfaces {
                        frame,
                        painter: contents,
                        gpu,
                        textures,
                        bounds,
                    },
                    scene,
                );

                // Images not drawn by this frame's layers are evicted.
                if gpu.drawn {
                    ImageManager::new(
                        &mut gpu.resources,
                        &gpu.handle.device,
                        &gpu.handle.queue,
                        &mut gpu.images,
                        &mut gpu.bindings,
                    )
                    .finish_frame();
                }

                // Textures of layers deleted or no longer composited.
                textures.retain(|_, texture| {
                    if !texture.used {
                        scene.unregister_resource(texture.resource);
                    }
                    texture.used
                });
                bounds.retain(|_, measured| measured.used);
            }
            None => frame.paint(composite, &mut (), scene),
        }
    }
}

/// Draws layers from their textures, while compositing a frame.
struct Surfaces<'a, 'f> {
    frame: &'a PaintFrame<'f>,
    painter: &'a mut CometCompositePainter,
    gpu: &'a mut Gpu,
    textures: &'a mut HashMap<(PaintLayerKey, LayerPart), LayerTexture>,
    bounds: &'a mut HashMap<(PaintLayerKey, LayerPart), Measured>,
}

impl<'s> LayerSurfaces<VelloGpuScenePainter<'s>> for Surfaces<'_, '_> {
    fn draw_layer(
        &mut self,
        placement: &LayerPlacement,
        scene: &mut VelloGpuScenePainter<'s>,
    ) -> bool {
        let frame = self.frame;
        let key = (placement.layer, placement.part);

        // Kept while its layer part is composited, even out of view, so it
        // is not drawn again when it comes back.
        if let Some(texture) = self.textures.get_mut(&key) {
            texture.used = true;
        }

        let measured = self.bounds.entry(key).or_insert_with(|| Measured {
            bounds: frame.layer_contents_bounds(self.painter, placement.layer, placement.part),
            used: false,
        });
        measured.used = true;

        // Nothing to draw.
        let Some(bounds) = measured.bounds else {
            return true;
        };
        let bounds = bounds + Insets::uniform(BLEED);
        let (raster, to_scene) = raster_space(placement, frame.scale_factor);

        // A collapsed layer covers nothing.
        if to_scene.determinant() == 0.0 {
            return true;
        }

        // The part of the layer in view, in raster space.
        let contents = raster.local.transform_rect_bbox(bounds).expand();
        let view = placement
            .clip
            .map_or(frame.physical, |clip| clip.intersect(frame.physical));
        let visible = to_scene.inverse().transform_rect_bbox(view);
        let needed = contents.intersect(visible).expand();

        if needed.width() <= 0.0 || needed.height() <= 0.0 {
            return true;
        }

        let reusable = self.textures.get(&key).is_some_and(|texture| {
            texture.raster == Some(raster) && contains(texture.region.rect(), needed)
        });

        if !reusable {
            let region = PixelRegion::covering(
                texture_area(contents, needed, f64::from(self.gpu.max_size)),
                self.gpu.max_size,
            );

            if !self.draw(key, raster, region, scene) {
                return false;
            }
        }

        let Some(texture) = self.textures.get_mut(&key) else {
            return false;
        };
        texture.used = true;
        let region = texture.region.rect();

        // The texture's pixels are antialiased already: compositing them
        // again would blend its edges into what is behind.
        scene.fill(
            Fill::NonZero,
            to_scene * Affine::translate(region.origin().to_vec2()),
            Paint::Resource(ImageBrush {
                image: texture.resource,
                sampler: ImageSampler::default(),
            }),
            None,
            &Rect::from_origin_size((0.0, 0.0), region.size()),
            AntiAliasing::Disabled,
        );

        true
    }
}

impl Surfaces<'_, '_> {
    /// Draw a part of a layer into its texture, covering `region` of
    /// `raster` space. Returns whether it was drawn.
    fn draw(
        &mut self,
        key: (PaintLayerKey, LayerPart),
        raster: Raster,
        region: PixelRegion,
        scene: &mut VelloGpuScenePainter<'_>,
    ) -> bool {
        let PixelRegion { width, height, .. } = region;

        if width == 0 || height == 0 {
            return false;
        }

        let gpu = &mut *self.gpu;
        let reuse = self.textures.get(&key).filter(|texture| {
            let size = texture.texture.size();
            size.width >= width
                && size.height >= height
                && size.width <= allocation(width, gpu.max_size)
                && size.height <= allocation(height, gpu.max_size)
        });

        let (texture, resource) = match reuse {
            Some(texture) => (texture.texture.clone(), texture.resource),
            None => {
                let texture = gpu.handle.device.create_texture(&TextureDescriptor {
                    label: Some("comet layer"),
                    size: Extent3d {
                        width: allocation(width, gpu.max_size),
                        height: allocation(height, gpu.max_size),
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: TextureDimension::D2,
                    format: TEXTURE_FORMAT,
                    usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
                    view_formats: if gpu.view_format == TEXTURE_FORMAT {
                        &[]
                    } else {
                        &[LINEAR_VIEW_FORMAT]
                    },
                });
                let Ok(resource) = scene.try_register_custom_resource(Box::new(texture_view(
                    &texture,
                    gpu.view_format,
                ))) else {
                    return false;
                };

                if let Some(old) = self.textures.remove(&key) {
                    scene.unregister_resource(old.resource);
                }

                (texture, resource)
            }
        };

        let size = texture.size();
        let target = texture_view(&texture, gpu.view_format);
        let mut layer_scene =
            Scene::new_with(size.width as u16, size.height as u16, gpu.settings.level());
        {
            let mut painter = VelloGpuScenePainter::new(
                &mut layer_scene,
                ImageManager::new(
                    &mut gpu.resources,
                    &gpu.handle.device,
                    &gpu.handle.queue,
                    &mut gpu.images,
                    &mut gpu.bindings,
                ),
                &gpu.handle,
            );
            self.frame.paint_layer_contents(
                self.painter,
                key.0,
                Affine::translate(-region.rect().origin().to_vec2()) * raster.local,
                Rect::new(0.0, 0.0, f64::from(width), f64::from(height)),
                key.1,
                &mut painter,
            );
        }

        let mut encoder = gpu
            .handle
            .device
            .create_command_encoder(&CommandEncoderDescriptor {
                label: Some("comet layer"),
            });
        let rendered = gpu.renderer.render(
            &layer_scene,
            &mut gpu.resources,
            &mut encoder,
            RenderTarget {
                view: &target,
                depth_view: None,
            },
            gpu.bindings.bindings(),
            RenderOptions::default(),
        );
        // Submitted before the window's frame, which samples the texture.
        gpu.handle.queue.submit([encoder.finish()]);
        gpu.drawn = true;

        if rendered.is_err() {
            scene.unregister_resource(resource);
            self.textures.remove(&key);
            return false;
        }

        self.textures.insert(
            key,
            LayerTexture {
                texture,
                resource,
                raster: Some(raster),
                region,
                used: false,
            },
        );

        true
    }
}

/// The raster space of a layer part composited with `placement`, and the
/// transform from it to the scene.
///
/// A layer composited upright, only scaled and translated, is drawn at its
/// scale, offset by the subpixel part of its translation, and composited at
/// whole pixels, so it stays as sharp as when painted directly, and moving it
/// by whole pixels draws nothing again. Its scroll offset is rounded to
/// whole pixels, at most half a pixel from where hit testing places its
/// contents, so scrolling draws nothing again either. Other layers are drawn
/// at the display scale and composited with the rest of their transform and
/// their scroll offset.
fn raster_space(placement: &LayerPlacement, scale_factor: f64) -> (Raster, Affine) {
    let [a, b, c, d, e, f] = placement.transform.as_coeffs();
    let Vec2 { x: sx, y: sy } = placement.scroll;

    if b == 0.0 && c == 0.0 && a > 0.0 && d > 0.0 {
        let (x, y) = (e.floor(), f.floor());

        return (
            Raster {
                local: Affine::new([a, 0.0, 0.0, d, e - x, f - y]),
            },
            Affine::translate((x - (a * sx).round(), y - (d * sy).round())),
        );
    }

    (
        Raster {
            local: Affine::scale(scale_factor),
        },
        placement.transform
            * Affine::translate(-placement.scroll)
            * Affine::scale(scale_factor.recip()),
    )
}

/// The area of raster space a texture holds: all of `contents`, or, past
/// `max` pixels on an axis, `max` pixels of it around `needed`.
fn texture_area(contents: Rect, needed: Rect, max: f64) -> Rect {
    let axis = |start: f64, end: f64, needed_start: f64, needed_end: f64| {
        if end - start <= max {
            return (start, end);
        }

        let centre = (needed_start + needed_end) / 2.0;
        let start = (centre - max / 2.0).floor().clamp(start, end - max);

        (start, start + max)
    };
    let (x0, x1) = axis(contents.x0, contents.x1, needed.x0, needed.x1);
    let (y0, y1) = axis(contents.y0, contents.y1, needed.y0, needed.y1);

    Rect::new(x0, y0, x1, y1)
}

/// An area of whole pixels.
#[derive(Clone, Copy, PartialEq, Eq)]
struct PixelRegion {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

impl PixelRegion {
    /// The whole pixels covering `rect`, at most `max` pixels wide and high
    /// from its top-left corner.
    fn covering(rect: Rect, max: u32) -> Self {
        let rect = rect.expand();
        let size = |length: f64| (length.max(0.0) as u32).min(max);

        Self {
            x: rect.x0 as i32,
            y: rect.y0 as i32,
            width: size(rect.width()),
            height: size(rect.height()),
        }
    }

    fn rect(self) -> Rect {
        Rect::from_origin_size(
            (f64::from(self.x), f64::from(self.y)),
            (f64::from(self.width), f64::from(self.height)),
        )
    }
}

/// Whether `outer` contains all of `inner`.
fn contains(outer: Rect, inner: Rect) -> bool {
    outer.x0 <= inner.x0 && outer.y0 <= inner.y0 && outer.x1 >= inner.x1 && outer.y1 >= inner.y1
}

/// Size of a texture allocated to hold `size` pixels.
fn allocation(size: u32, max: u32) -> u32 {
    size.div_ceil(ALLOCATION_STEP)
        .saturating_mul(ALLOCATION_STEP)
        .min(max)
}

fn texture_view(texture: &Texture, format: TextureFormat) -> TextureView {
    texture.create_view(&TextureViewDescriptor {
        format: Some(format),
        ..Default::default()
    })
}
