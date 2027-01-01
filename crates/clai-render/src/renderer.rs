//! Draws a model from one or more directions into one image.

use crate::camera::{Camera, View};
use crate::gpu::{Gpu, GpuError};
use crate::image::Image;
use crate::model::{Grid, Model};
use crate::overlay::{self, Area};
use crate::painter::{Drawing, Eye, Painter};
use crate::section::Plane;
use crate::theme::LIGHT;
use crate::{Mode, RenderError, Shot};
use clai_mesh::glam::DVec2;

const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

/// Draws images without a window. Opening it takes a moment, so it should be kept.
pub struct Renderer {
    gpu: Gpu,
    painter: Painter,
}

/// A rectangle of the image with its own camera.
struct Tile {
    view: View,
    camera: Camera,
    x: u32,
    y: u32,
}

/// Position and size of the views in the image.
struct Layout {
    columns: u32,
    rows: u32,
    width: u32,
    height: u32,
}

impl Layout {
    /// Spreads views over an image with about `size` x `size` pixels. Their shape follows
    /// the shape of the content.
    fn new(count: usize, size: u32, content: DVec2) -> Self {
        let columns = match count as u32 {
            count @ 1..=3 => count,
            4 => 2,
            _ => 3,
        };
        let rows = (count as u32).div_ceil(columns);
        let aspect = (content.x / content.y).clamp(0.6, 1.7);
        let aspect = if aspect.is_finite() { aspect } else { 1.0 };
        // Two and three views stay as large as they would be in a square image
        let side = f64::from(size) / f64::from(columns);
        Self {
            columns,
            rows,
            width: (side * aspect.sqrt()).round() as u32,
            height: (side / aspect.sqrt()).round() as u32,
        }
    }

    fn area(&self, tile: &Tile) -> Area {
        Area {
            x: tile.x as i32,
            y: tile.y as i32,
            width: self.width as i32,
            height: self.height as i32,
        }
    }
}

impl Renderer {
    /// Opens a graphics adapter, or a software renderer if there is none.
    pub fn new() -> Result<Self, GpuError> {
        let gpu = Gpu::headless()?;
        let painter = gpu.checked(|| Painter::new(&gpu.device, COLOR_FORMAT, &LIGHT))?;
        Ok(Self { gpu, painter })
    }

    /// Adapter name and graphics API.
    pub fn description(&self) -> String {
        self.gpu.description()
    }

    pub fn render(&self, scene: &clai_scene::Scene, shot: &Shot) -> Result<Image, RenderError> {
        if !Shot::SIZES.contains(&shot.size) {
            return Err(RenderError::Size);
        }
        if shot.views.is_empty() || shot.views.len() > Shot::MAX_VIEWS {
            return Err(RenderError::Views);
        }
        let model = Model::new(scene, shot, &LIGHT)?;
        let extents = shot.views.iter().map(|&v| Camera::extent(v, &model.focus));
        let content = extents.reduce(DVec2::max).unwrap_or(DVec2::ONE);
        let layout = Layout::new(shot.views.len(), shot.size, content);
        let grid = model.grid();
        let tiles = arrange(&shot.views, &model, grid.as_ref(), &layout);
        let pixels = self.draw(&model, grid.as_ref(), &tiles, &layout, shot.mode)?;
        let mut image = Image {
            width: layout.columns * layout.width,
            height: layout.rows * layout.height,
            pixels,
        };
        annotate(&mut image, &tiles, &layout, grid.as_ref(), model.section);
        if layout.area(&tiles[0]).has_labels() {
            overlay::legend(&mut image, &model.legend, LIGHT.background);
        }
        Ok(image)
    }

    fn draw(
        &self,
        model: &Model,
        grid: Option<&Grid>,
        tiles: &[Tile],
        layout: &Layout,
        mode: Mode,
    ) -> Result<Vec<u8>, GpuError> {
        let device = &self.gpu.device;
        let (width, height) = (layout.columns * layout.width, layout.rows * layout.height);
        let eyes: Vec<Eye> = tiles
            .iter()
            .map(|tile| Eye {
                camera: tile.camera,
                area: [tile.x, tile.y, layout.width, layout.height],
                shows_ground: tile.view.shows_ground(),
                line_scale: 1.0,
            })
            .collect();
        let (encoder, image) = self.gpu.checked(|| {
            let image = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("image"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: COLOR_FORMAT,
                usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let mut encoder = device.create_command_encoder(&Default::default());
            self.painter.draw(
                device,
                &mut encoder,
                &self.painter.canvas(device, [width, height]),
                &image.create_view(&Default::default()),
                &Drawing::new(device, model, grid),
                &eyes,
                mode,
            );
            (encoder, image)
        })?;
        self.gpu.read_back(encoder, &image)
    }
}

/// Labels the views.
fn annotate(
    image: &mut Image,
    tiles: &[Tile],
    layout: &Layout,
    grid: Option<&Grid>,
    section: Option<Plane>,
) {
    overlay::borders(image, tiles.iter().map(|tile| layout.area(tile)));
    for tile in tiles {
        let area = layout.area(tile);
        if !area.has_labels() {
            continue;
        }
        let name = match section {
            Some(plane) => format!("{} cut at {plane}", tile.view),
            None => tile.view.to_string(),
        };
        overlay::name(image, area, &name);
        overlay::axes(image, area, tile.view.axes());
        if !tile.view.has_perspective() {
            overlay::scale(image, area, tile.camera.pixel(layout.height));
        } else if let Some(grid) = grid.filter(|_| tile.view.shows_ground()) {
            overlay::grid(image, area, grid.spacing);
        }
    }
}

/// Places the cameras. Views without perspective share one scale.
fn arrange(views: &[View], model: &Model, grid: Option<&Grid>, layout: &Layout) -> Vec<Tile> {
    let aspect = f64::from(layout.width) / f64::from(layout.height);
    let cameras: Vec<Camera> = views
        .iter()
        .map(|&view| Camera::framing(view, &model.focus, aspect))
        .collect();
    let half_heights = cameras.iter().filter_map(Camera::half_height);
    let half_height = half_heights.fold(0.0, f64::max);
    let place = |(i, (&view, camera)): (usize, (&View, Camera))| {
        let corners = grid.map_or(&[][..], |g| &g.corners);
        let points = model.points.iter().chain(corners);
        Tile {
            view,
            camera: camera
                .with_half_height(half_height)
                .with_depth_of(points.copied()),
            x: i as u32 % layout.columns * layout.width,
            y: i as u32 / layout.columns * layout.height,
        }
    };
    views.iter().zip(cameras).enumerate().map(place).collect()
}
