//! Draws the content of the preview window: the model, and the controls above it.

use super::viewer::Viewer;
use crate::gpu::{Gpu, GpuError};
use crate::painter::{Canvas, Drawing, Painter};
use egui::{PlatformOutput, RawInput, ViewportId};
use egui_wgpu::{RendererOptions, ScreenDescriptor};
use std::time::Duration;

pub struct Screen {
    pub gpu: Gpu,
    painter: Painter,
    controls: egui_wgpu::Renderer,
    /// Belongs to the current size of the window.
    canvas: Option<Canvas>,
    drawing: Drawing,
}

/// What the window has to do after it was drawn.
pub struct Drawn {
    pub output: PlatformOutput,
    /// When it wants to be drawn again even if nothing happens.
    pub next: Duration,
}

impl Screen {
    pub fn new(gpu: Gpu, format: wgpu::TextureFormat) -> Result<Self, GpuError> {
        let (painter, controls) = gpu.checked(|| {
            let options = RendererOptions::default();
            (
                Painter::new(&gpu.device, format),
                egui_wgpu::Renderer::new(&gpu.device, format, options),
            )
        })?;
        Ok(Self {
            gpu,
            painter,
            controls,
            canvas: None,
            drawing: Drawing::default(),
        })
    }

    /// Handles the input and draws into an image with `size` pixels.
    pub fn draw(
        &mut self,
        viewer: &mut Viewer,
        input: RawInput,
        size: [u32; 2],
        image: &wgpu::TextureView,
    ) -> Drawn {
        self.update(viewer);
        let context = viewer.ctx.clone();
        let output = context.run_ui(input, |ui| viewer.ui(ui));
        // The controls may have changed what is shown, and labels follow with the next frame
        let has_changed = self.update(viewer);

        let Gpu { device, queue, .. } = &self.gpu;
        let canvas = match self.canvas.take().filter(|canvas| canvas.size == size) {
            Some(canvas) => canvas,
            None => self.painter.canvas(device, size),
        };
        let mut encoder = device.create_command_encoder(&Default::default());
        let eyes: Vec<_> = viewer
            .eye(size, output.pixels_per_point)
            .into_iter()
            .collect();
        self.painter.draw(
            device,
            &mut encoder,
            &canvas,
            image,
            &self.drawing,
            &eyes,
            viewer.mode(),
        );
        self.canvas = Some(canvas);

        let mut textures = output.textures_delta;
        for (id, changes) in textures.set.drain() {
            for change in &changes {
                self.controls.update_texture(device, queue, id, change);
            }
        }
        let screen = ScreenDescriptor {
            size_in_pixels: size,
            pixels_per_point: output.pixels_per_point,
        };
        let shapes = context.tessellate(output.shapes, output.pixels_per_point);
        let mut commands =
            self.controls
                .update_buffers(device, queue, &mut encoder, &shapes, &screen);
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("controls"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: image,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            })
            .forget_lifetime();
        self.controls.render(&mut pass, &shapes, &screen);
        drop(pass);
        commands.push(encoder.finish());
        queue.submit(commands);
        for id in textures.free.drain() {
            self.controls.free_texture(&id);
        }

        let window = output.viewport_output.get(&ViewportId::ROOT);
        Drawn {
            output: output.platform_output,
            next: match has_changed {
                true => Duration::ZERO,
                false => window.map_or(Duration::MAX, |w| w.repaint_delay),
            },
        }
    }

    /// Moves the model to the graphics device if it has changed.
    fn update(&mut self, viewer: &mut Viewer) -> bool {
        let Some(model) = viewer.rebuild() else {
            return false;
        };
        self.drawing = model.map_or(Drawing::default(), |(model, grid)| {
            Drawing::new(&self.gpu.device, &model, grid.as_ref())
        });
        true
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::Image;
    use clai_mesh::glam::{DVec3, dvec3};
    use clai_mesh::primitives;
    use clai_scene::{Scene, Transform};
    use egui::{
        Event, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2, Rect, TouchPhase,
        Vec2, pos2,
    };
    use std::sync::Arc;

    const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
    const SIZE: [u32; 2] = [900, 600];

    /// A window that only exists in memory.
    struct Display {
        screen: Screen,
        viewer: Viewer,
        time: f64,
    }

    impl Display {
        fn new(scene: Scene) -> Self {
            let gpu = Gpu::headless().unwrap();
            let mut display = Self {
                screen: Screen::new(gpu, FORMAT).unwrap(),
                viewer: Viewer::new(scene),
                time: 0.0,
            };
            // The first frame only finds out how large everything is
            display.draw(Vec::new());
            display
        }

        fn draw(&mut self, events: Vec<Event>) -> Image {
            self.time += 0.1;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(SIZE[0] as f32, SIZE[1] as f32),
                )),
                time: Some(self.time),
                events,
                ..RawInput::default()
            };
            let gpu = self.screen.gpu.clone();
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: SIZE[0],
                    height: SIZE[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FORMAT,
                usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            let drawn = gpu.checked(|| self.screen.draw(&mut self.viewer, input, SIZE, &view));
            drawn.unwrap();
            let encoder = gpu.device.create_command_encoder(&Default::default());
            Image {
                width: SIZE[0],
                height: SIZE[1],
                pixels: gpu.read_back(encoder, &texture).unwrap(),
            }
        }

        /// Presses a button at one position and releases it at another one.
        fn drag(&mut self, button: PointerButton, from: Pos2, to: Pos2) -> Image {
            let press = |pos, pressed| Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Modifiers::NONE,
            };
            self.draw(vec![Event::PointerMoved(from)]);
            self.draw(vec![press(from, true)]);
            self.draw(vec![Event::PointerMoved(to)]);
            self.draw(vec![press(to, false)])
        }

        fn click(&mut self, at: Pos2) -> Image {
            self.drag(PointerButton::Primary, at, at)
        }
    }

    /// A box on the left and a small ball on the right.
    fn scene() -> Scene {
        let mut scene = Scene::new();
        let block = primitives::cuboid(DVec3::ONE, [1; 3]).unwrap();
        let ball = primitives::sphere(0.2, 24, 12).unwrap();
        for (name, mesh, at) in [
            ("block", block, dvec3(-1.0, 0.5, 0.0)),
            ("ball", ball, dvec3(1.5, 0.2, 0.0)),
        ] {
            let id = scene.add(name, Some(Arc::new(mesh))).unwrap();
            let transform = Transform {
                translation: at,
                ..Transform::IDENTITY
            };
            scene.set_transform(id, transform).unwrap();
        }
        scene
    }

    /// The smallest rectangle around everything with the colour of clay.
    fn model_area(image: &Image) -> Option<[u32; 4]> {
        let is_clay = |[r, g, b]: [u8; 3]| r > g.saturating_add(12) && g > b.saturating_add(8);
        let mut area: Option<[u32; 4]> = None;
        for y in 0..image.height {
            for x in 0..image.width {
                if is_clay(image.pixel(x, y)) {
                    let [left, top, right, bottom] = area.unwrap_or([x, y, x, y]);
                    area = Some([left.min(x), top.min(y), right.max(x), bottom.max(y)]);
                }
            }
        }
        area
    }

    #[test]
    fn the_model_fills_the_window() {
        let mut display = Display::new(scene());
        let image = display.draw(Vec::new());
        let [left, top, right, bottom] = model_area(&image).unwrap();
        let width = f64::from(right - left) / f64::from(SIZE[0]);
        let height = f64::from(bottom - top) / f64::from(SIZE[1]);
        assert!(width.max(height) > 0.6, "{width} {height}");
    }

    #[test]
    fn an_empty_scene_can_be_shown() {
        let mut display = Display::new(Scene::new());
        assert_eq!(model_area(&display.draw(Vec::new())), None);
        display.viewer.show(scene());
        assert!(model_area(&display.draw(Vec::new())).is_some());
        display.viewer.show(Scene::new());
        assert_eq!(model_area(&display.draw(Vec::new())), None);
    }

    #[test]
    fn the_pointer_moves_the_camera() {
        let mut display = Display::new(scene());
        let before = display.draw(Vec::new());
        let area = model_area(&before).unwrap();
        let center = pos2(450.0, 300.0);

        // Panning moves everything by the same distance as the pointer
        let to = center + Vec2::new(60.0, 0.0);
        let image = display.drag(PointerButton::Secondary, center, to);
        let moved = i64::from(model_area(&image).unwrap()[0]) - i64::from(area[0]);
        assert!((moved - 60).abs() < 20, "{moved}");

        display.drag(PointerButton::Primary, center, to);
        assert_ne!(display.draw(Vec::new()).pixels, image.pixels);

        // Scrolling up brings the model closer
        let width = |area: [u32; 4]| area[2] - area[0];
        let before = width(model_area(&display.draw(Vec::new())).unwrap());
        display.draw(vec![Event::MouseWheel {
            source: MouseWheelSource::Unknown,
            unit: MouseWheelUnit::Point,
            delta: Vec2::new(0.0, -200.0),
            phase: TouchPhase::Move,
            modifiers: Modifiers::NONE,
        }]);
        // It is smoothed over some frames
        for _ in 0..20 {
            display.draw(Vec::new());
        }
        let after = width(model_area(&display.draw(Vec::new())).unwrap());
        assert!(after < before * 3 / 4, "{before} {after}");
    }

    #[test]
    fn the_camera_follows_until_it_is_moved() {
        let mut display = Display::new(scene());
        let first = display.draw(Vec::new());
        let mut grown = scene();
        let tower = primitives::cuboid(dvec3(1.0, 9.0, 1.0), [1; 3]).unwrap();
        grown.add("tower", Some(Arc::new(tower))).unwrap();

        display.viewer.show(grown.clone());
        let [_, top, _, bottom] = model_area(&display.draw(Vec::new())).unwrap();
        assert!(top > 5 && bottom < SIZE[1] - 5, "{top} {bottom}");

        display.viewer.show(scene());
        assert!(display.draw(Vec::new()) == first);
        let center = pos2(450.0, 300.0);
        display.drag(PointerButton::Middle, center, center + Vec2::new(0.0, 20.0));
        display.viewer.show(grown);
        // The tower is cut off, because the camera stays where the user has put it
        assert!(model_area(&display.draw(Vec::new())).unwrap()[1] < 5);
    }

    #[test]
    fn a_double_click_shows_one_object() {
        let mut display = Display::new(scene());
        let [_, _, right, _] = model_area(&display.draw(Vec::new())).unwrap();
        // The ball is at the right end of the model
        let image = display.draw(Vec::new());
        let column = right - 15;
        let row = (0..SIZE[1]).find(|&y| {
            let [r, _, b] = image.pixel(column, y);
            r > b.saturating_add(30)
        });
        let at = pos2(column as f32, row.unwrap() as f32 + 6.0);
        display.click(at);
        display.click(at);
        let [_, top, _, bottom] = model_area(&display.draw(Vec::new())).unwrap();
        assert!(bottom - top > SIZE[1] * 7 / 10, "{top} {bottom}");
    }
}
