//! The window of the operating system.

use super::icon;
use super::screen::Screen;
use super::viewer::Viewer;
use crate::gpu::{Gpu, without_names};
use clai_scene::Scene;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use wgpu::CurrentSurfaceTexture;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;

pub struct Window {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    /// The surface no longer fits the window.
    is_outdated: bool,
    instance: wgpu::Instance,
    screen: Screen,
    viewer: Viewer,
    input: egui_winit::State,
    window: Arc<winit::window::Window>,
    /// Why the graphics adapter stopped working.
    failure: Arc<Mutex<Option<String>>>,
    /// When it has to be drawn again even if nothing happens.
    pub next_frame: Option<Instant>,
}

impl Window {
    pub fn open(
        event_loop: &ActiveEventLoop,
        title: &str,
        takes_focus: bool,
        scene: Scene,
    ) -> Result<Self, String> {
        let attributes = winit::window::Window::default_attributes()
            .with_title(title)
            .with_inner_size(LogicalSize::new(1100.0, 760.0))
            .with_theme(Some(winit::window::Theme::Dark))
            .with_active(takes_focus);
        let window = event_loop.create_window(attributes);
        let window = Arc::new(window.map_err(|error| error.to_string())?);
        icon::set(&window);

        let display = Box::new(event_loop.owned_display_handle());
        let instance = wgpu::Instance::new(without_names(
            wgpu::InstanceDescriptor::new_with_display_handle_from_env(display),
        ));
        let surface = instance.create_surface(window.clone());
        let surface = surface.map_err(|error| error.to_string())?;
        let (gpu, adapter) =
            Gpu::for_window(&instance, &surface).map_err(|error| error.to_string())?;
        let failure = Arc::new(Mutex::new(None));
        let shared = failure.clone();
        gpu.device.set_device_lost_callback(move |reason, message| {
            // Closing the window also ends here
            if reason != wgpu::DeviceLostReason::Destroyed {
                *shared.lock().unwrap_or_else(PoisonError::into_inner) = Some(message);
            }
        });

        let formats = surface.get_capabilities(&adapter).formats;
        let format = formats.into_iter().find(wgpu::TextureFormat::is_srgb);
        let format = format.ok_or("the graphics adapter has no suitable image format")?;
        let config = wgpu::SurfaceConfiguration {
            format,
            present_mode: wgpu::PresentMode::AutoVsync,
            ..surface
                .get_default_config(&adapter, 1, 1)
                .ok_or("the graphics adapter cannot draw into a window")?
        };
        let screen = Screen::new(gpu, format).map_err(|error| error.to_string())?;
        let viewer = Viewer::new(scene);
        let input = egui_winit::State::new(
            viewer.ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            Some(screen.gpu.device.limits().max_texture_dimension_2d as usize),
        );
        // Some systems show a window only after something was drawn into it
        window.request_redraw();
        Ok(Self {
            surface,
            config,
            is_outdated: true,
            instance,
            screen,
            viewer,
            input,
            window,
            failure,
            next_frame: None,
        })
    }

    pub fn show(&mut self, scene: Scene) {
        self.viewer.show(scene);
        self.window.request_redraw();
    }

    pub fn report(&mut self, problem: String) {
        self.viewer.problem = Some(problem);
        self.window.request_redraw();
    }

    /// Makes the window visible again if the user has minimized it.
    pub fn raise(&self) {
        self.window.set_minimized(false);
    }

    pub fn request_redraw(&self) {
        self.window.request_redraw();
    }

    /// Handles an event. After an error the window is of no use any more.
    pub fn handle(&mut self, event: &WindowEvent) -> Result<(), String> {
        let response = self.input.on_window_event(&self.window, event);
        match event {
            WindowEvent::RedrawRequested => return self.draw(),
            WindowEvent::Resized(_) => self.is_outdated = true,
            _ => {}
        }
        if response.repaint || matches!(event, WindowEvent::Occluded(false)) {
            self.window.request_redraw();
        }
        Ok(())
    }

    fn draw(&mut self) -> Result<(), String> {
        self.next_frame = None;
        let size = self.window.inner_size();
        // A minimized window has no size on some systems
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }
        (self.config.width, self.config.height) = (size.width, size.height);
        let frame = self.next_image()?;
        if let Some(frame) = frame {
            let input = self.input.take_egui_input(&self.window);
            let image = frame.texture.create_view(&Default::default());
            let size = [size.width, size.height];
            // Opened before each frame, because errors would otherwise end the program
            let drawn = self.checked(|own| {
                let drawn = own.screen.draw(&mut own.viewer, input, size, &image);
                own.window.pre_present_notify();
                own.screen.gpu.queue.present(frame);
                drawn
            })?;
            self.input
                .handle_platform_output(&self.window, drawn.output);
            if drawn.next.is_zero() {
                self.window.request_redraw();
            } else {
                self.next_frame = Instant::now().checked_add(drawn.next);
            }
        }
        let mut failure = self.failure.lock().unwrap_or_else(PoisonError::into_inner);
        match failure.take() {
            Some(message) => Err(format!("the graphics adapter was lost: {message}")),
            None => Ok(()),
        }
    }

    /// The image to draw into. `None` if the window is not visible at the moment.
    fn next_image(&mut self) -> Result<Option<wgpu::SurfaceTexture>, String> {
        for _ in 0..2 {
            let next = self.checked(|own| {
                if std::mem::take(&mut own.is_outdated) {
                    own.surface.configure(&own.screen.gpu.device, &own.config);
                }
                own.surface.get_current_texture()
            })?;
            match next {
                CurrentSurfaceTexture::Success(frame) => return Ok(Some(frame)),
                CurrentSurfaceTexture::Suboptimal(frame) => {
                    self.is_outdated = true;
                    return Ok(Some(frame));
                }
                CurrentSurfaceTexture::Outdated => self.is_outdated = true,
                CurrentSurfaceTexture::Lost => {
                    let surface = self.instance.create_surface(self.window.clone());
                    self.surface = surface.map_err(|error| error.to_string())?;
                    self.is_outdated = true;
                }
                // The system reports when the window becomes visible
                CurrentSurfaceTexture::Occluded => return Ok(None),
                CurrentSurfaceTexture::Timeout | CurrentSurfaceTexture::Validation => break,
            }
        }
        self.next_frame = Some(Instant::now() + Duration::from_millis(100));
        Ok(None)
    }

    /// Runs code that uses the graphics adapter. Its errors would otherwise be panics.
    fn checked<T>(&mut self, work: impl FnOnce(&mut Self) -> T) -> Result<T, String> {
        let gpu = self.screen.gpu.clone();
        gpu.checked(|| work(self))
            .map_err(|error| error.to_string())
    }
}
