//! Reactive UI in a winit window.
//!
//! Build the UI with [`comet_reactivity`] components and show it with
//! [`run`]. The window itself is a [`comet_shell::view::View`]: this crate feeds
//! it winit events, translated with `ui-events-winit`, and draws its frames
//! with vello. Each paint layer keeps its contents in a texture,
//! drawn again only when the layer changes, and the window only composites
//! them.
//!
//! Input methods are enabled while the window's
//! [`ime`](comet_shell::view::state::ViewState::ime) signal is set, with
//! their candidate windows placed at the caret at the extent of the
//! selection.
//!
//! While an assistive technology is active, the window exposes an
//! accessibility tree mirroring the layout through `accesskit_winit`.

mod cursor;
mod layers;
pub mod prelude;

use core::error::Error;
use std::{sync::Arc, time::Instant};

use accesskit_winit::{Adapter, WindowEvent as AccessKitEvent};
use anyrender::WindowRenderer;
use anyrender_vello_gpu::VelloGpuWindowRenderer;
use comet_reactivity::cx::UiCx;
use comet_shell::view::View;
use layers::LayerCompositor;
use reactive_graph::{
    effect::RenderEffect,
    traits::{Get, Track},
};
use ui_events::{keyboard::KeyboardEvent, pointer::PointerEvent};
use ui_events_winit::{WindowEventReducer, WindowEventTranslation};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalPosition, LogicalSize},
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy},
    window::{Window as WinitWindow, WindowAttributes, WindowId},
};

pub use accesskit;
pub use comet_reactivity as reactivity;
pub use comet_shell as shell;
pub use comet_shell::{
    animation::{animate, animate_while},
    listeners::{on_window_key, on_window_pointer, on_window_text_input},
    runtime::UiRoot,
    view::state::use_view,
};
pub use reactive_graph;
pub use ui_events;
pub use winit;

/// Build the UI with the `root` component and show it in a window opened with
/// `attributes`, until the window is closed.
pub fn run<R>(
    attributes: WindowAttributes,
    root: impl FnOnce(&UiCx) -> R,
) -> Result<(), Box<dyn Error>> {
    let window = View::new(root);
    let event_loop = EventLoop::<accesskit_winit::Event>::with_user_event().build()?;
    let proxy = event_loop.create_proxy();

    Ok(event_loop.run_app(&mut App {
        attributes,
        proxy,
        adapter: None,
        window,
        reducer: WindowEventReducer::default(),
        win: None,
        cursor: None,
        ime: None,
        redraw: None,
        renderer: VelloGpuWindowRenderer::new(),
        layers: LayerCompositor::default(),
        first_instant: None,
    })?)
}

struct App {
    attributes: WindowAttributes,
    /// Delivers accessibility events to the event loop.
    proxy: EventLoopProxy<accesskit_winit::Event>,
    /// Accessibility adapter of the window.
    adapter: Option<Adapter>,
    window: View,
    /// Translates winit input events into `ui-events`.
    reducer: WindowEventReducer,
    win: Option<Arc<WinitWindow>>,
    /// Shows the window's cursor signal over `win`, while it exists.
    cursor: Option<RenderEffect<()>>,
    /// Enables input methods over `win` with the window's IME signal, and
    /// places their candidate window at the caret at the extent of the
    /// selection, while it exists.
    ime: Option<RenderEffect<()>>,
    /// Asks `win` for a frame whenever the window's redraw trigger is
    /// notified, while it exists.
    redraw: Option<RenderEffect<()>>,
    renderer: VelloGpuWindowRenderer,
    /// Textures of the window's layers, on the renderer's device.
    layers: LayerCompositor,
    first_instant: Option<Instant>,
}

impl ApplicationHandler<accesskit_winit::Event> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        // The adapter must be created before the window is first shown.
        let visible = self.attributes.visible;
        let win: Arc<WinitWindow> = event_loop
            .create_window(self.attributes.clone().with_visible(false))
            .unwrap()
            .into();
        self.adapter = Some(Adapter::with_event_loop_proxy(
            event_loop,
            &win,
            self.proxy.clone(),
        ));
        win.set_visible(visible);
        let size = win.inner_size();
        self.window.resize(size, win.scale_factor());

        if size.width > 0 && size.height > 0 {
            self.renderer
                .resume(win.clone(), size.width, size.height, || {});
            self.renderer.complete_resume();
        }

        // Bindings re-run when the window is polled, after each batch of
        // events.
        self.cursor = Some(RenderEffect::new({
            let (win, cursor) = (win.clone(), self.window.state().cursor);
            move |_| cursor::set_cursor(&win, cursor.get())
        }));
        self.ime = Some(RenderEffect::new({
            let state = self.window.state();
            let (win, enabled, positions) = (win.clone(), state.ime, state.selection_positions);
            let mut allowed = false;
            move |_| {
                let enabled = enabled.get();
                if enabled != allowed {
                    win.set_ime_allowed(enabled);
                    allowed = enabled;
                }
                if !enabled {
                    return;
                }

                if let Some(positions) = positions.get() {
                    let caret = positions.extent;
                    win.set_ime_cursor_area(
                        LogicalPosition::new(caret.x0, caret.y0),
                        LogicalSize::new(caret.width(), caret.height()),
                    );
                }
            }
        }));
        // Runs once now, drawing the first frame.
        self.redraw = Some(RenderEffect::new({
            let (win, trigger) = (win.clone(), self.window.redraw_trigger());
            move |_| {
                trigger.track();
                win.request_redraw();
            }
        }));

        self.win = Some(win);
    }

    fn suspended(&mut self, _: &ActiveEventLoop) {
        self.renderer.suspend();
        self.layers.reset();
        self.adapter = None;
        self.window.set_accessibility(false);
        self.cursor = None;
        self.ime = None;
        self.redraw = None;
        self.win.take();
    }

    fn user_event(&mut self, _: &ActiveEventLoop, event: accesskit_winit::Event) {
        let Some(win) = self.win.clone() else {
            return;
        };

        if win.id() != event.window_id {
            return;
        }

        match event.window_event {
            // The next layout builds the whole tree, and sends it.
            AccessKitEvent::InitialTreeRequested => {
                self.window.set_accessibility(true);
                win.request_redraw();
            }
            AccessKitEvent::ActionRequested(request) => self.window.accessibility_action(&request),
            AccessKitEvent::AccessibilityDeactivated => self.window.set_accessibility(false),
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(win) = self.win.clone() else {
            return;
        };

        if win.id() != id {
            return;
        }

        if let Some(adapter) = &mut self.adapter {
            adapter.process_event(&win, &event);
        }

        let time = Instant::now()
            .duration_since(*self.first_instant.get_or_insert_with(Instant::now))
            .as_nanos() as u64;

        match &event {
            WindowEvent::Resized(size) => {
                self.window.resize(*size, win.scale_factor());

                if size.width == 0 || size.height == 0 {
                    return;
                }

                if self.renderer.is_active() {
                    self.renderer.set_size(size.width, size.height);
                } else {
                    self.renderer
                        .resume(win.clone(), size.width, size.height, || {});
                    self.renderer.complete_resume();
                }
            }
            // A resize usually follows, but the surface may keep its
            // physical size.
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.window.resize(win.inner_size(), *scale_factor);
            }
            WindowEvent::RedrawRequested => self.redraw(),
            WindowEvent::Focused(focused) => self.window.set_focused(*focused),
            WindowEvent::Occluded(occluded) => self.window.set_occluded(*occluded),
            WindowEvent::CloseRequested => {
                if self.window.request_close() {
                    event_loop.exit();
                }
            }
            _ => match self.reducer.reduce(win.scale_factor(), &event, time) {
                Some(WindowEventTranslation::Pointer(event)) => self.pointer_event(&event),
                Some(WindowEventTranslation::Keyboard(event)) => self.keyboard_event(&event),
                Some(WindowEventTranslation::Text(events)) => {
                    for event in &events {
                        self.window.text_input_event(event);
                    }
                }
                None => {}
            },
        }
    }

    /// Run the bindings woken by this batch of events. Those asking for a
    /// frame notify the window's redraw trigger, which requests one.
    fn about_to_wait(&mut self, _: &ActiveEventLoop) {
        self.window.poll();
    }
}

impl App {
    fn pointer_event(&mut self, event: &PointerEvent) {
        self.window.pointer_event(event);
    }

    fn keyboard_event(&mut self, event: &KeyboardEvent) {
        self.window.keyboard_event(event);
    }

    fn redraw(&mut self) {
        // Animations moved by the layout ask for the next frame through the
        // redraw trigger.
        let laid_out = self.window.layout();

        if !laid_out || !self.renderer.is_active() {
            return;
        }

        if let Some(update) = self.window.take_accessibility_update()
            && let Some(adapter) = &mut self.adapter
        {
            adapter.update_if_active(|| update);
        }

        // Layers changed since the last frame are drawn again, wherever they
        // are composited from now on.
        if let Some(handle) = self.renderer.current_device_handle() {
            self.layers.set_device(handle);
        }
        for layer in self.window.pipeline().changed_layers() {
            self.layers.invalidate(layer);
        }
        self.window.pipeline_mut().clear_changed_layers();

        let (window, layers) = (&self.window, &mut self.layers);
        self.renderer.render(|scene| {
            window.with_paint_frame(|frame| layers.paint(frame, scene));
        });
    }
}
