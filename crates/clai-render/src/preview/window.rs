//! The window of the operating system.

use super::icon;
use super::screen::Screen;
use super::viewer::Viewer;
use crate::gpu::{Gpu, without_names};
use clai_scene::Scene;
use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use wgpu::CurrentSurfaceTexture;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, OwnedDisplayHandle};

/// How often in a row the graphics adapter is opened again after errors.
const MAX_FAILURES: u32 = 10;
/// Time between an error and the next attempt.
const PAUSE: Duration = Duration::from_secs(1);
/// Errors that are further apart do not belong together.
const CALM: Duration = Duration::from_secs(60);

pub struct Window {
    /// Empty from an error until the next attempt.
    graphics: Option<Graphics>,
    viewer: Viewer,
    input: egui_winit::State,
    window: Arc<winit::window::Window>,
    display: OwnedDisplayHandle,
    /// Number of errors in a row, and when the last one was.
    failures: Option<(u32, Instant)>,
    /// When it has to be drawn again even if nothing happens.
    pub next_frame: Option<Instant>,
}

/// Everything that is lost together with the graphics adapter.
struct Graphics {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    /// The surface no longer fits the window.
    is_outdated: bool,
    instance: wgpu::Instance,
    screen: Screen,
    /// Why the graphics adapter stopped working.
    failure: Arc<Mutex<Option<String>>>,
}

enum Next {
    Image(wgpu::SurfaceTexture),
    /// The adapter is busy.
    Later,
    /// The system reports when the window becomes visible.
    Hidden,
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

        let display = event_loop.owned_display_handle();
        let graphics = Graphics::open(&display, &window)?;
        let viewer = Viewer::new(scene);
        let input = graphics.input(&viewer, &window);
        // Some systems show a window only after something was drawn into it
        window.request_redraw();
        Ok(Self {
            graphics: Some(graphics),
            viewer,
            input,
            window,
            display,
            failures: None,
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
            WindowEvent::Resized(_) => {
                if let Some(graphics) = &mut self.graphics {
                    graphics.is_outdated = true;
                }
            }
            _ => {}
        }
        if response.repaint || matches!(event, WindowEvent::Occluded(false)) {
            self.window.request_redraw();
        }
        Ok(())
    }

    /// Draws the window. After an error of the graphics adapter, for example because its
    /// driver was restarted, the adapter is opened again. Gives up if this does not help.
    fn draw(&mut self) -> Result<(), String> {
        if self.graphics.is_none()
            && let Some((_, last)) = self.failures
            && last.elapsed() < PAUSE
        {
            self.next_frame = Some(last + PAUSE);
            return Ok(());
        }
        self.next_frame = None;
        // The libraries answer some errors with a panic
        let result = catch_unwind(AssertUnwindSafe(|| self.try_draw()));
        let Err(message) = result.unwrap_or_else(|panic| Err(text(panic.as_ref()))) else {
            return Ok(());
        };
        let broken = self.graphics.take();
        // This says more than what went wrong because of it
        let message = broken.as_ref().and_then(Graphics::loss).unwrap_or(message);
        let message = message.split_whitespace().collect::<Vec<_>>().join(" ");
        let _ = catch_unwind(AssertUnwindSafe(|| drop(broken)));
        let now = Instant::now();
        let before = self.failures.filter(|(_, last)| now - *last < CALM);
        let count = before.map_or(1, |(count, _)| count + 1);
        if count > MAX_FAILURES {
            return Err(message);
        }
        eprintln!("the preview window opens the graphics adapter again: {message}");
        self.failures = Some((count, now));
        self.next_frame = Some(now + PAUSE);
        Ok(())
    }

    fn try_draw(&mut self) -> Result<(), String> {
        let size = self.window.inner_size();
        // A minimized window has no size on some systems
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }
        let graphics = match &mut self.graphics {
            Some(graphics) => graphics,
            empty => {
                let graphics = Graphics::open(&self.display, &self.window)?;
                self.viewer.renew();
                self.input = graphics.input(&self.viewer, &self.window);
                empty.insert(graphics)
            }
        };
        (graphics.config.width, graphics.config.height) = (size.width, size.height);
        match graphics.next_image(&self.window)? {
            Next::Image(frame) => {
                let input = self.input.take_egui_input(&self.window);
                let (viewer, window) = (&mut self.viewer, &self.window);
                // Opened before each frame, because errors would otherwise be panics
                let drawn = graphics.checked(|own| {
                    let image = frame.texture.create_view(&Default::default());
                    let size = [size.width, size.height];
                    let drawn = own.screen.draw(viewer, input, size, &image);
                    window.pre_present_notify();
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
            Next::Later => self.next_frame = Some(Instant::now() + Duration::from_millis(100)),
            Next::Hidden => {}
        }
        // Other functions do not report this
        graphics.loss().map_or(Ok(()), Err)
    }
}

impl Graphics {
    fn open(
        display: &OwnedDisplayHandle,
        window: &Arc<winit::window::Window>,
    ) -> Result<Self, String> {
        let instance = wgpu::Instance::new(without_names(
            wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(display.clone())),
        ));
        let surface = instance.create_surface(window.clone());
        let surface = surface.map_err(|error| error.to_string())?;
        let (gpu, adapter) =
            Gpu::for_window(&instance, &surface).map_err(|error| error.to_string())?;
        let failure = Arc::new(Mutex::new(None));
        let shared = failure.clone();
        gpu.device.set_device_lost_callback(move |_, message| {
            *shared.lock().unwrap_or_else(PoisonError::into_inner) = Some(message);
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
        Ok(Self {
            surface,
            config,
            is_outdated: true,
            instance,
            screen,
            failure,
        })
    }

    /// Collects the input of the window for the controls.
    fn input(&self, viewer: &Viewer, window: &winit::window::Window) -> egui_winit::State {
        egui_winit::State::new(
            viewer.ctx.clone(),
            egui::ViewportId::ROOT,
            window,
            Some(window.scale_factor() as f32),
            None,
            Some(self.screen.gpu.device.limits().max_texture_dimension_2d as usize),
        )
    }

    /// The image to draw into.
    fn next_image(&mut self, window: &Arc<winit::window::Window>) -> Result<Next, String> {
        for _ in 0..2 {
            let next = self.checked(|own| {
                if std::mem::take(&mut own.is_outdated) {
                    own.surface.configure(&own.screen.gpu.device, &own.config);
                }
                own.surface.get_current_texture()
            })?;
            match next {
                CurrentSurfaceTexture::Success(frame) => return Ok(Next::Image(frame)),
                CurrentSurfaceTexture::Suboptimal(frame) => {
                    self.is_outdated = true;
                    return Ok(Next::Image(frame));
                }
                CurrentSurfaceTexture::Outdated => self.is_outdated = true,
                CurrentSurfaceTexture::Lost => {
                    let surface = self.instance.create_surface(window.clone());
                    self.surface = surface.map_err(|error| error.to_string())?;
                    self.is_outdated = true;
                }
                CurrentSurfaceTexture::Occluded => return Ok(Next::Hidden),
                CurrentSurfaceTexture::Timeout => break,
                // All other errors have been returned above
                CurrentSurfaceTexture::Validation => {
                    let loss = self.loss();
                    return Err(loss.unwrap_or_else(|| "the graphics adapter was lost".to_owned()));
                }
            }
        }
        Ok(Next::Later)
    }

    /// Why the adapter has stopped working, if it has.
    fn loss(&self) -> Option<String> {
        let mut failure = self.failure.lock().unwrap_or_else(PoisonError::into_inner);
        let message = failure.take()?;
        Some(format!("the graphics adapter was lost: {message}"))
    }

    /// Runs code that uses the graphics adapter. Its errors would otherwise be panics.
    fn checked<T>(&mut self, work: impl FnOnce(&mut Self) -> T) -> Result<T, String> {
        let gpu = self.screen.gpu.clone();
        gpu.checked(|| work(self))
            .map_err(|error| error.to_string())
    }
}

/// The message of a panic.
fn text(panic: &(dyn Any + Send)) -> String {
    let text = panic.downcast_ref::<String>().map(String::as_str);
    let text = text.or_else(|| panic.downcast_ref::<&str>().copied());
    text.unwrap_or("unknown error").to_owned()
}
