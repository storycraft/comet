//! A vello GPU window renderer repainting only damaged areas.
//!
//! [`DamageRenderer`] keeps the last frame in a texture of the window's
//! size. Each frame clears the damaged rectangles of it to the base color and
//! draws the scene clipped to them, leaving the rest of the frame as it was,
//! then copies the whole frame to the window surface and presents it. A frame
//! without damage presents nothing.
//!
//! The whole frame is repainted after it is created or resized, and whenever
//! a frame could not be rendered.

use std::sync::Arc;

use anyrender_vello_gpu::{ExternalTextures, ImageCache, ImageManager, VelloGpuScenePainter};
use comet_damage::{DamageRect, DamageRegion};
use kurbo::{Affine, BezPath, Rect, Shape};
use peniko::{Color, Fill};
use vello_gpu::{
    ClearSettings, RenderOptions, RenderSettings, RenderSize, RenderTarget, RenderTargetConfig,
    Renderer, Resources, Scene, TargetInit, geometry::RectU16,
};
use wgpu::{
    CommandEncoderDescriptor, CompositeAlphaMode, Features, PresentMode, TextureFormat,
    TextureUsages, TextureView,
};
use wgpu_context::{
    AlphaConversion, DeviceHandle, SurfaceRenderer, SurfaceRendererConfiguration,
    TextureConfiguration, WGPUContext,
};
use winit::window::Window;

#[cfg(target_os = "android")]
const TEXTURE_FORMAT: TextureFormat = TextureFormat::Rgba8Unorm;
#[cfg(not(target_os = "android"))]
const TEXTURE_FORMAT: TextureFormat = TextureFormat::Bgra8Unorm;

/// Rendering state of a window surface.
struct Active {
    renderer: Renderer,
    resources: Resources,
    depth_view: TextureView,
    textures: ExternalTextures,
    /// The window surface, rendered through a texture of its size holding
    /// the last frame, which presenting copies to the surface.
    surface: SurfaceRenderer<'static>,
}

/// Renders frames into a window with vello GPU, repainting only the damaged
/// areas of the last frame. See the [module documentation](self).
pub struct DamageRenderer {
    // Dropped before the context.
    active: Option<Active>,
    context: WGPUContext,
    scene: Scene,
    settings: RenderSettings,
    /// Color behind the scene.
    base_color: Color,
    images: ImageCache,
    /// Whether the next frame repaints everything: the last frame is
    /// missing or out of date.
    full: bool,
    /// Damaged rectangles of the frame being rendered, cut to its size.
    rects: Vec<RectU16>,
    /// The damaged rectangles as one clip shape.
    clip: BezPath,
}

impl Default for DamageRenderer {
    fn default() -> Self {
        Self::new(Color::WHITE)
    }
}

impl DamageRenderer {
    /// A suspended renderer painting the scene over `base_color`.
    pub fn new(base_color: Color) -> Self {
        let settings = RenderSettings::default();

        Self {
            active: None,
            context: WGPUContext::with_features_and_limits(
                Some(Features::CLEAR_TEXTURE | Features::PIPELINE_CACHE),
                None,
            ),
            scene: Scene::new_with(0, 0, settings.level()),
            settings,
            base_color,
            images: ImageCache::default(),
            full: true,
            rects: Vec::new(),
            clip: BezPath::new(),
        }
    }

    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    /// The device rendering the frames, while active.
    pub fn device_handle(&self) -> Option<&DeviceHandle> {
        Some(&self.active.as_ref()?.surface.device_handle)
    }

    /// Start rendering into `window`, whose surface is `width` by `height`
    /// physical pixels. Does nothing while active.
    pub fn resume(&mut self, window: Arc<Window>, width: u32, height: u32) {
        if self.active.is_some() {
            return;
        }

        let surface = self
            .context
            .create_surface(window)
            .expect("Error creating surface");
        let device_handle = match self.context.find_compatible_device_handle(Some(&surface)) {
            Some(device_handle) => device_handle,
            None => {
                let device_handle = pollster::block_on(DeviceHandle::new_from_compatible_surface(
                    self.context.instance.clone(),
                    Some(&surface),
                    self.context.extra_features(),
                    self.context.override_limits(),
                ))
                .expect("Error creating DeviceHandle");
                self.context.device_pool.push(device_handle.clone());
                device_handle
            }
        };

        // Opaque when the surface allows it, as the frame is.
        let alpha_modes = surface.get_capabilities(&device_handle.adapter).alpha_modes;
        let alpha_mode = if alpha_modes.contains(&CompositeAlphaMode::Opaque) {
            CompositeAlphaMode::Opaque
        } else {
            alpha_modes
                .first()
                .copied()
                .expect("Surface didn't report any alpha modes")
        };

        // The texture vello GPU renders into keeps the last frame. It holds
        // premultiplied alpha, which a straight alpha surface converts from
        // while copying.
        let frame = TextureConfiguration {
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            format: TEXTURE_FORMAT,
            alpha_conversion: (alpha_mode == CompositeAlphaMode::PostMultiplied)
                .then_some(AlphaConversion::Unpremultiply),
        };
        let surface = SurfaceRenderer::new(
            surface,
            SurfaceRendererConfiguration {
                usage: TextureUsages::RENDER_ATTACHMENT,
                formats: vec![TEXTURE_FORMAT],
                width,
                height,
                present_mode: PresentMode::AutoVsync,
                desired_maximum_frame_latency: 1,
                alpha_mode,
                view_formats: vec![],
            },
            Some(frame),
            device_handle,
        )
        .expect("Error creating SurfaceRenderer");

        let (renderer, resources) = Renderer::new_with(
            surface.device(),
            surface.queue(),
            &RenderTargetConfig {
                format: TEXTURE_FORMAT,
                width: width as u16,
                height: height as u16,
            },
            self.settings.clone(),
        );
        let depth_view = renderer.create_depth_texture_view(&RenderSize {
            width: width as u16,
            height: height as u16,
        });

        let max = surface
            .device()
            .limits()
            .max_texture_dimension_2d
            .min(u32::from(u16::MAX)) as u16;
        self.images.clear();
        self.images.set_max_image_size((max, max));
        self.scene = Scene::new_with(width as u16, height as u16, self.settings.level());
        self.active = Some(Active {
            renderer,
            resources,
            depth_view,
            textures: ExternalTextures::default(),
            surface,
        });
        self.full = true;
    }

    /// Stop rendering, dropping the window surface and the last frame.
    pub fn suspend(&mut self) {
        self.active = None;
        self.images.clear();
        self.full = true;
    }

    /// Resize the frame to `width` by `height` physical pixels. A new size
    /// repaints the whole next frame.
    pub fn set_size(&mut self, width: u32, height: u32) {
        let (width, height) = (width as u16, height as u16);
        if width == self.scene.width() && height == self.scene.height() {
            return;
        }

        self.scene = Scene::new_with(width, height, self.settings.level());
        self.full = true;
        if let Some(active) = &mut self.active {
            active.surface.resize(u32::from(width), u32::from(height));
            active.depth_view = active
                .renderer
                .create_depth_texture_view(&RenderSize { width, height });
        }
    }

    /// Repaint the areas of the last frame `damage` covers, in physical
    /// pixels, with what `draw` paints into the scene, then present the
    /// frame. Everything is repainted when the last frame is missing.
    ///
    /// Returns whether a frame was presented: not while suspended, nor
    /// without damage.
    pub fn render<F>(&mut self, damage: &DamageRegion, draw: F) -> bool
    where
        F: FnOnce(&mut VelloGpuScenePainter<'_>),
    {
        let Some(state) = &mut self.active else {
            return false;
        };

        let (width, height) = (self.scene.width(), self.scene.height());
        let full = self.full || damage.is_full();
        self.rects.clear();
        self.clip.truncate(0);
        if !full {
            let bounds = DamageRect::new(0, 0, u32::from(width), u32::from(height));
            for rect in damage.rects() {
                let rect = rect.intersect(bounds);
                if rect.is_empty() {
                    continue;
                }

                // Cut to the frame, so in range.
                self.rects.push(RectU16::new(
                    rect.x0 as u16,
                    rect.y0 as u16,
                    rect.x1 as u16,
                    rect.y1 as u16,
                ));
                self.clip.extend(rect_shape(rect).path_elements(0.0));
            }

            if self.rects.is_empty() {
                return false;
            }
        }
        // Set again if the frame fails.
        self.full = false;

        let surface = &mut state.surface;
        let mut encoder = surface
            .device()
            .create_command_encoder(&CommandEncoderDescriptor {
                label: Some("Render damaged areas"),
            });

        // Draws nothing outside the damaged areas, so they keep the last
        // frame. A layer of the scene, not a clip of the painter, which
        // would also clip what filters inside read.
        if !full {
            self.scene.set_transform(Affine::IDENTITY);
            self.scene.set_fill_rule(Fill::NonZero);
            self.scene.push_clip_layer(&self.clip);
        }
        let mut painter = VelloGpuScenePainter::new(
            &mut self.scene,
            ImageManager::new(
                &mut state.resources,
                surface.device(),
                surface.queue(),
                &mut self.images,
                &mut state.textures,
            ),
            &surface.device_handle,
        );
        draw(&mut painter);
        drop(painter);
        if !full {
            self.scene.pop_layer();
        }

        let mut options = RenderOptions::default();
        options.target_init = TargetInit::Clear(if full {
            ClearSettings::Viewport {
                color: self.base_color,
            }
        } else {
            ClearSettings::Rects {
                color: self.base_color,
                rects: &self.rects,
            }
        });

        // The texture holding the last frame, never the surface.
        let rendered = surface.target_texture_view().is_ok_and(|view| {
            state
                .renderer
                .render(
                    &self.scene,
                    &mut state.resources,
                    &mut encoder,
                    RenderTarget {
                        view: &view,
                        depth_view: Some(&state.depth_view),
                    },
                    state.textures.bindings(),
                    options,
                )
                .is_ok()
        });
        ImageManager::new(
            &mut state.resources,
            surface.device(),
            surface.queue(),
            &mut self.images,
            &mut state.textures,
        )
        .finish_frame();
        surface.queue().submit([encoder.finish()]);
        self.scene.reset();

        if !rendered {
            self.full = true;
            return false;
        }

        // The frame is kept, so a failed present only skips showing it: the
        // next one copies it whole.
        let presented = surface.maybe_blit_and_present().is_ok();
        let _ = surface.device().poll(wgpu::PollType::wait_indefinitely());

        presented
    }
}

/// The rectangle covering the pixels of `rect`.
fn rect_shape(rect: DamageRect) -> Rect {
    Rect::new(
        f64::from(rect.x0),
        f64::from(rect.y0),
        f64::from(rect.x1),
        f64::from(rect.y1),
    )
}
