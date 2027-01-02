//! Draws the content of the preview window: the model, and the controls above it.

use super::viewer::Viewer;
use crate::gpu::{Gpu, GpuError};
use crate::painter::{Canvas, Drawing, Painter};
use crate::theme::DARK;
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
                Painter::new(&gpu.device, format, &DARK),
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
        let device = &self.gpu.device;
        let model = viewer.rebuild();
        let has_changed = model.is_some();
        if let Some(model) = model {
            self.drawing = model.map_or(Drawing::default(), |(model, grid)| {
                Drawing::new(device, &model, grid.as_ref())
            });
        }
        let marks = viewer.marks();
        if let Some(lines) = &marks {
            self.drawing.set_marks(device, lines);
        }
        has_changed || marks.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::NAMED;
    use crate::{Image, Mode};
    use clai_mesh::glam::{DVec3, dvec3};
    use clai_mesh::primitives;
    use clai_scene::{Scene, Transform};
    use egui::{
        Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2, Rect,
        TouchPhase, Vec2, pos2,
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

        fn input(&mut self, events: Vec<Event>) -> RawInput {
            self.time += 1.0 / 60.0;
            RawInput {
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(SIZE[0] as f32, SIZE[1] as f32),
                )),
                time: Some(self.time),
                events,
                ..RawInput::default()
            }
        }

        fn draw(&mut self, events: Vec<Event>) -> Image {
            let input = self.input(events);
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
            for events in dragging(button, from, to) {
                self.draw(events);
            }
            self.draw(Vec::new())
        }

        fn click(&mut self, at: Pos2) -> Image {
            self.drag(PointerButton::Primary, at, at)
        }

        /// Clicks without drawing, which is much faster. Nothing can be drawn afterwards.
        fn click_unseen(&mut self, at: Pos2) {
            for events in dragging(PointerButton::Primary, at, at) {
                let input = self.input(events);
                let context = self.viewer.ctx.clone();
                let mut output = context.run_ui(input, |ui| self.viewer.ui(ui));
                output.textures_delta.set.drain();
                output.textures_delta.free.drain();
                self.viewer.rebuild();
            }
        }

        fn press(&mut self, key: Key) -> Image {
            let event = |pressed| Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            };
            self.draw(vec![event(true), event(false)])
        }

        /// Where the ball is, which is at the right end of the model.
        fn ball(&mut self) -> Pos2 {
            let image = self.draw(Vec::new());
            let [_, _, right, _] = model_area(&image).unwrap();
            let column = right - 12;
            let is_ball = |y: &u32| is_clay(image.pixel(column, *y));
            let rows: Vec<u32> = (0..SIZE[1]).filter(is_ball).collect();
            pos2(column as f32, rows[rows.len() / 2] as f32)
        }
    }

    /// The events of some frames in a row.
    fn dragging(button: PointerButton, from: Pos2, to: Pos2) -> [Vec<Event>; 4] {
        let press = |pos, pressed| Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        };
        [
            vec![Event::PointerMoved(from)],
            vec![press(from, true)],
            vec![Event::PointerMoved(to)],
            vec![press(to, false)],
        ]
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

    fn is_clay([r, g, b]: [u8; 3]) -> bool {
        r > g.saturating_add(12) && g > b.saturating_add(8)
    }

    /// The smallest rectangle around everything with the colour of clay.
    fn model_area(image: &Image) -> Option<[u32; 4]> {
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
        let area = display.viewer.area;
        let width = (right - left) as f32 / area.width();
        let height = (bottom - top) as f32 / area.height();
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
    fn another_adapter_shows_the_same() {
        let mut display = Display::new(scene());
        let center = display.viewer.area.center();
        let to = center + Vec2::new(60.0, 30.0);
        display.drag(PointerButton::Primary, center, to);
        display.viewer.selected = Some("block".to_owned());
        display.viewer.set_hidden("ball", true);
        // Without the pointer nothing is highlighted
        display.draw(vec![Event::PointerGone]);
        let before = display.draw(Vec::new());

        display.screen.gpu.device.destroy();
        display.screen = Screen::new(Gpu::headless().unwrap(), FORMAT).unwrap();
        display.viewer.renew();
        display.draw(Vec::new());
        display.draw(Vec::new());
        assert!(display.draw(Vec::new()).pixels == before.pixels);
    }

    #[test]
    fn the_window_is_dark() {
        let mut display = Display::new(Scene::new());
        let image = display.draw(Vec::new());
        let corner = display.viewer.area.right_bottom() - Vec2::splat(20.0);
        let background = image.pixel(corner.x as u32, corner.y as u32);
        assert!(
            background
                .iter()
                .zip(DARK.background)
                .all(|(a, b)| a.abs_diff(b) <= 1)
        );
        let panel = image.pixel(5, corner.y as u32);
        assert!(panel.iter().all(|value| *value < 40), "{panel:?}");
    }

    #[test]
    fn the_pointer_moves_the_camera() {
        let mut display = Display::new(scene());
        let before = display.draw(Vec::new());
        let area = model_area(&before).unwrap();
        let center = display.viewer.area.center();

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
        let limits = display.viewer.area.shrink(5.0).y_range();
        assert!(top as f32 > limits.min && (bottom as f32) < limits.max);

        display.viewer.show(scene());
        assert!(display.draw(Vec::new()) == first);
        let center = display.viewer.area.center();
        display.drag(PointerButton::Middle, center, center + Vec2::new(0.0, 20.0));
        display.viewer.show(grown);
        // The tower is cut off, because the camera stays where the user has put it
        let [_, top, _, _] = model_area(&display.draw(Vec::new())).unwrap();
        assert!(top as f32 <= limits.min);
        // Until the user wants to see everything again
        let [_, top, _, _] = model_area(&display.press(Key::F)).unwrap();
        assert!(top as f32 > limits.min);
    }

    #[test]
    fn objects_can_be_selected_and_shown_alone() {
        let mut display = Display::new(scene());
        let ball = display.ball();
        display.click(ball);
        assert_eq!(display.viewer.selected.as_deref(), Some("ball"));

        // The camera is behind the second click of a double click
        display.click(ball);
        let [_, top, _, bottom] = model_area(&display.draw(Vec::new())).unwrap();
        let share = (bottom - top) as f32 / display.viewer.area.height();
        assert!(share > 0.7, "{share}");

        let corner = display.viewer.area.right_top() + Vec2::new(-5.0, 5.0);
        display.press(Key::F);
        display.click(corner);
        assert_eq!(display.viewer.selected, None);
    }

    #[test]
    fn hidden_objects_are_not_drawn() {
        let mut display = Display::new(scene());
        let first = display.draw(Vec::new());
        let ball = display.ball();
        display.viewer.set_hidden("ball", true);
        let image = display.draw(Vec::new());
        assert!(!is_clay(image.pixel(ball.x as u32, ball.y as u32)));
        display.click(ball);
        assert_eq!(display.viewer.selected, None);

        // It stays hidden when the scene changes
        let mut changed = scene();
        changed.add("group", None).unwrap();
        display.viewer.show(changed);
        display.viewer.set_hidden("block", true);
        assert_eq!(model_area(&display.draw(Vec::new())), None);
        for name in ["ball", "block"] {
            display.viewer.set_hidden(name, false);
        }
        display.viewer.show(scene());
        display.draw(vec![Event::PointerGone]);
        assert_eq!(model_area(&display.draw(Vec::new())), model_area(&first));
    }

    #[test]
    fn problems_are_shown_until_the_next_scene() {
        let mut display = Display::new(scene());
        let has_red = |image: &Image, area: Rect| {
            let is_red = |[r, g, b]: [u8; 3]| r > 200 && g < 140 && b < 140;
            let mut pixels =
                (area.bottom() as u32..SIZE[1]).flat_map(|y| (0..SIZE[0]).map(move |x| [x, y]));
            pixels.any(|[x, y]| is_red(image.pixel(x, y)))
        };
        for has_problem in [false, true, false] {
            display.viewer.show(scene());
            if has_problem {
                display.viewer.problem = Some("the file is damaged".to_owned());
            }
            let image = display.draw(Vec::new());
            assert_eq!(has_red(&image, display.viewer.area), has_problem);
            // The last model stays visible
            assert!(model_area(&image).is_some());
        }
    }

    #[test]
    fn keys_choose_the_mode() {
        let mut display = Display::new(scene());
        for (key, mode, has_clay) in [
            (Key::Num2, Mode::Wire, false),
            (Key::Num3, Mode::Tags, false),
            (Key::Num4, Mode::Normals, false),
            (Key::Num5, Mode::Checker, false),
            (Key::Num6, Mode::Distortion, false),
            (Key::Num7, Mode::Uv, false),
            (Key::Num1, Mode::Clay, true),
        ] {
            let image = display.press(key);
            assert_eq!(display.viewer.mode(), mode);
            let middle = display.viewer.area.center() - Vec2::new(150.0, 0.0);
            let color = image.pixel(middle.x as u32, middle.y as u32);
            assert_eq!(is_clay(color), has_clay, "{mode:?}: {color:?}");
        }
    }

    #[test]
    fn textures_have_their_own_camera() {
        let mut scene = scene();
        for name in ["block", "ball"] {
            let id = scene.find(name).unwrap();
            let mut mesh = scene.mesh_mut(id).unwrap();
            let faces = mesh.select_all(clai_mesh::Element::Face);
            clai_uv::unwrap(&mut mesh, &faces, &clai_uv::Options::default()).unwrap();
        }
        let mut display = Display::new(scene);
        let model = display.draw(Vec::new());
        display.press(Key::Num7);
        let sheets = display.draw(Vec::new());
        let area = display.viewer.area;
        let quarter = Vec2::new(area.width() / 4.0, 0.0);
        for (at, name) in [
            (area.center() - quarter, Some("block")),
            (area.center() + quarter, Some("ball")),
            (area.center_bottom() - Vec2::new(0.0, 5.0), None),
        ] {
            display.click(at);
            assert_eq!(display.viewer.selected.as_deref(), name);
        }
        let to = area.center() + Vec2::new(40.0, 0.0);
        let image = display.drag(PointerButton::Primary, area.center(), to);
        assert_ne!(image, sheets);
        // Everything fits again
        display.press(Key::F);
        display.draw(vec![Event::PointerGone]);
        assert_eq!(display.draw(Vec::new()), sheets);
        display.press(Key::Num1);
        assert_eq!(display.draw(Vec::new()), model);
    }

    #[test]
    fn the_panels_react_to_clicks() {
        let mut display = Display::new(scene());
        display.draw(Vec::new());
        let area = display.viewer.area;
        // Down the column of the checkboxes until one of them is hit
        let mut hit = None;
        let mut y = area.top();
        while hit.is_none() && y < area.bottom() {
            display.click_unseen(pos2(18.0, y));
            hit = display.viewer.is_any_hidden().then_some(y);
            y += 6.0;
        }
        let y = hit.expect("no checkbox was hit");
        display.click_unseen(pos2(18.0, y));
        assert!(!display.viewer.is_any_hidden());

        // Along the bar at the top, whose buttons choose modes first and then directions
        let mut modes = Vec::new();
        let mut views = Vec::new();
        let mut x = 4.0;
        while x < 760.0 {
            display.click_unseen(pos2(x, area.top() / 2.0));
            let mode = display.viewer.mode();
            if !modes.contains(&mode) {
                modes.push(mode);
            }
            views.push(display.viewer.view());
            // Textures cannot be seen from other directions
            display.viewer.set_mode(Mode::Clay);
            x += 8.0;
        }
        views.dedup();
        assert_eq!(modes, Mode::ALL.map(|(_, mode)| mode));
        assert_eq!(views, NAMED.map(|(_, view)| view));
    }
}
