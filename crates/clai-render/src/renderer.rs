//! Draws a model from one or more directions into one image.

use crate::camera::{Camera, View};
use crate::gpu::{Gpu, GpuError};
use crate::image::Image;
use crate::model::{Grid, LINE_SIZE, Model, VERTEX_SIZE};
use crate::overlay::{self, Area};
use crate::{Mode, RenderError, Shot};
use clai_mesh::glam::DVec2;
use std::num::NonZeroU64;
use wgpu::util::DeviceExt;

/// Background, as a value of the image and not of the light.
const BACKGROUND: [u8; 3] = [240, 242, 245];
const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SAMPLES: u32 = 4;

/// Largest part of the triangles or lines that goes into one buffer of the adapter.
const BUFFER_SIZE: usize = 64 << 20;

/// Draws images without a window. Opening it takes a moment, so it should be kept.
pub struct Renderer {
    gpu: Gpu,
    surfaces: wgpu::RenderPipeline,
    lines: wgpu::RenderPipeline,
    views: wgpu::BindGroupLayout,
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
        gpu.checked(|| create_pipelines(&gpu.device))
            .map(|(surfaces, lines, views)| Self {
                gpu,
                surfaces,
                lines,
                views,
            })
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
        let model = Model::new(scene, shot)?;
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
        annotate(&mut image, &tiles, &layout, grid.as_ref());
        if layout.area(&tiles[0]).has_labels() {
            overlay::legend(&mut image, &model.legend, BACKGROUND);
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
        let size = wgpu::Extent3d {
            width: layout.columns * layout.width,
            height: layout.rows * layout.height,
            depth_or_array_layers: 1,
        };
        let texture = |label, format, sample_count, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size,
                mip_level_count: 1,
                sample_count,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: usage | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
        };
        let buffers = |label, bytes: &[u8], item: usize| -> Vec<(wgpu::Buffer, u32)> {
            let chunks = bytes.chunks(BUFFER_SIZE / item * item);
            let create = |chunk: &[u8]| {
                let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(label),
                    contents: chunk,
                    usage: wgpu::BufferUsages::VERTEX,
                });
                (buffer, (chunk.len() / item) as u32)
            };
            chunks.map(create).collect()
        };
        let (encoder, image) = self.gpu.checked(|| {
            let none = wgpu::TextureUsages::empty();
            let samples = texture("samples", COLOR_FORMAT, SAMPLES, none);
            let depth = texture("depth", DEPTH_FORMAT, SAMPLES, none);
            let image = texture("image", COLOR_FORMAT, 1, wgpu::TextureUsages::COPY_SRC);

            // Whole triangles, so three vertices count as one item
            let triangles = buffers("triangles", &model.triangles, 3 * VERTEX_SIZE);
            let edges = buffers("edges", &model.lines, LINE_SIZE);
            let ground = buffers("grid", grid.map_or(&[], |g| &g.lines), LINE_SIZE);
            let (views, stride) = self.bind_views(tiles, layout, mode);

            let mut encoder = device.create_command_encoder(&Default::default());
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("views"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &samples.create_view(&Default::default()),
                    depth_slice: None,
                    resolve_target: Some(&image.create_view(&Default::default())),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(linear(BACKGROUND)),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth.create_view(&Default::default()),
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            for (i, tile) in tiles.iter().enumerate() {
                let (width, height) = (layout.width, layout.height);
                pass.set_viewport(
                    tile.x as f32,
                    tile.y as f32,
                    width as f32,
                    height as f32,
                    0.0,
                    1.0,
                );
                pass.set_scissor_rect(tile.x, tile.y, width, height);
                pass.set_bind_group(0, &views, &[i as u32 * stride]);
                pass.set_pipeline(&self.surfaces);
                for (buffer, count) in &triangles {
                    pass.set_vertex_buffer(0, buffer.slice(..));
                    pass.draw(0..3 * count, 0..1);
                }
                pass.set_pipeline(&self.lines);
                let ground = ground.iter().filter(|_| tile.view.shows_ground());
                for (buffer, count) in ground.chain(&edges) {
                    pass.set_vertex_buffer(0, buffer.slice(..));
                    pass.draw(0..4, 0..*count);
                }
            }
            drop(pass);
            (encoder, image)
        })?;
        self.gpu.read_back(encoder, &image)
    }

    /// The data of all tiles in one buffer, and the distance between two of them.
    fn bind_views(&self, tiles: &[Tile], layout: &Layout, mode: Mode) -> (wgpu::BindGroup, u32) {
        let device = &self.gpu.device;
        let alignment = device.limits().min_uniform_buffer_offset_alignment;
        let stride = (VIEW_SIZE as u32).next_multiple_of(alignment);
        let mut bytes = Vec::with_capacity(tiles.len() * stride as usize);
        for (i, tile) in tiles.iter().enumerate() {
            bytes.resize(i * stride as usize, 0);
            put_view(&mut bytes, tile, layout, mode);
        }
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("views"),
            contents: &bytes,
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("views"),
            layout: &self.views,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &buffer,
                    offset: 0,
                    size: NonZeroU64::new(VIEW_SIZE as u64),
                }),
            }],
        });
        (group, stride)
    }
}

/// Size of `View` in the shader.
const VIEW_SIZE: usize = 2 * 64 + 8 * 4;

fn put_view(bytes: &mut Vec<u8>, tile: &Tile, layout: &Layout, mode: Mode) {
    let camera = &tile.camera;
    let mut put = |value: f64| bytes.extend((value as f32).to_le_bytes());
    for matrix in [camera.view_matrix(), camera.projection_matrix()] {
        matrix.to_cols_array().into_iter().for_each(&mut put);
    }
    put(layout.width.into());
    put(layout.height.into());
    put(camera.near());
    put(camera.pixel(layout.height));
    bytes.extend(u32::from(tile.view.has_perspective()).to_le_bytes());
    let mode: u32 = match mode {
        Mode::Clay | Mode::Wire => 0,
        Mode::Tags => 1,
        Mode::Normals => 2,
    };
    bytes.extend(mode.to_le_bytes());
    bytes.extend([0; 8]);
}

/// Labels the views.
fn annotate(image: &mut Image, tiles: &[Tile], layout: &Layout, grid: Option<&Grid>) {
    overlay::borders(image, tiles.iter().map(|tile| layout.area(tile)));
    for tile in tiles {
        let area = layout.area(tile);
        if !area.has_labels() {
            continue;
        }
        overlay::name(image, area, &tile.view.to_string());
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

/// The amount of light that a value of the image stands for.
fn linear(color: [u8; 3]) -> wgpu::Color {
    let [r, g, b] = color.map(|value| {
        let value = f64::from(value) / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    });
    wgpu::Color { r, g, b, a: 1.0 }
}

fn create_pipelines(
    device: &wgpu::Device,
) -> (
    wgpu::RenderPipeline,
    wgpu::RenderPipeline,
    wgpu::BindGroupLayout,
) {
    let shader = device.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));
    let views = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("views"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: true,
                min_binding_size: NonZeroU64::new(VIEW_SIZE as u64),
            },
            count: None,
        }],
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("views"),
        bind_group_layouts: &[Some(&views)],
        immediate_size: 0,
    });
    let pipeline = |name: &str, buffer: wgpu::VertexBufferLayout, topology, is_surface: bool| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(name),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some(&format!("{name}_vertex")),
                compilation_options: Default::default(),
                buffers: &[Some(buffer)],
            },
            primitive: wgpu::PrimitiveState {
                topology,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(is_surface),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: SAMPLES,
                ..Default::default()
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(&format!("{name}_fragment")),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: COLOR_FORMAT,
                    blend: (!is_surface).then_some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
    };
    let surfaces = pipeline(
        "surface",
        wgpu::VertexBufferLayout {
            array_stride: VERTEX_SIZE as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Unorm8x4],
        },
        wgpu::PrimitiveTopology::TriangleList,
        true,
    );
    let lines = pipeline(
        "line",
        wgpu::VertexBufferLayout {
            array_stride: LINE_SIZE as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![
                0 => Float32x3, 1 => Float32x3, 2 => Unorm8x4, 3 => Float32x2
            ],
        },
        wgpu::PrimitiveTopology::TriangleStrip,
        false,
    );
    (surfaces, lines, views)
}
