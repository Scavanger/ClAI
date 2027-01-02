//! Draws a model with a graphics device. Images and the preview window share this code.

use crate::Mode;
use crate::camera::Camera;
use crate::model::{Grid, LINE_SIZE, Model, VERTEX_SIZE};
use crate::theme::Theme;
use std::num::NonZeroU64;
use wgpu::util::DeviceExt;

const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SAMPLES: u32 = 4;

/// Largest part of the triangles or lines that goes into one buffer of the adapter.
const BUFFER_SIZE: usize = 64 << 20;

/// Buffers of the adapter with their number of vertices or lines.
type Buffers = Vec<(wgpu::Buffer, u32)>;

/// A model in the memory of the graphics device.
#[derive(Default)]
pub struct Drawing {
    triangles: Buffers,
    edges: Buffers,
    ground: Buffers,
    marks: Buffers,
}

impl Drawing {
    pub fn new(device: &wgpu::Device, model: &Model, grid: Option<&Grid>) -> Self {
        // Whole triangles must not be torn apart
        let triangles = upload(device, &model.triangles, 3 * VERTEX_SIZE);
        Self {
            triangles: triangles.into_iter().map(|(b, n)| (b, 3 * n)).collect(),
            edges: upload(device, &model.lines, LINE_SIZE),
            ground: upload(device, grid.map_or(&[], |g| &g.lines), LINE_SIZE),
            marks: Buffers::new(),
        }
    }

    /// Replaces the lines that are drawn above the model.
    pub fn set_marks(&mut self, device: &wgpu::Device, lines: &[u8]) {
        self.marks = upload(device, lines, LINE_SIZE);
    }
}

fn upload(device: &wgpu::Device, bytes: &[u8], item: usize) -> Buffers {
    let create = |chunk: &[u8]| {
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: chunk,
            usage: wgpu::BufferUsages::VERTEX,
        });
        (buffer, (chunk.len() / item) as u32)
    };
    bytes
        .chunks(BUFFER_SIZE / item * item)
        .map(create)
        .collect()
}

/// A camera and the part of the image that it fills.
pub struct Eye {
    pub camera: Camera,
    /// Left, top, width and height in pixels.
    pub area: [u32; 4],
    pub shows_ground: bool,
    /// Widens lines, for screens with a high resolution.
    pub line_scale: f32,
}

/// Collects the samples of an image before they are merged.
pub struct Canvas {
    pub size: [u32; 2],
    samples: wgpu::TextureView,
    depth: wgpu::TextureView,
}

/// The pipelines for images with a certain format.
pub struct Painter {
    format: wgpu::TextureFormat,
    background: wgpu::Color,
    surfaces: wgpu::RenderPipeline,
    lines: wgpu::RenderPipeline,
    views: wgpu::BindGroupLayout,
}

impl Painter {
    /// The format has to store sRGB values, because the shader calculates with light.
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, theme: &Theme) -> Self {
        let (surfaces, lines, views) = create_pipelines(device, format);
        Self {
            format,
            background: linear(theme.background),
            surfaces,
            lines,
            views,
        }
    }

    pub fn canvas(&self, device: &wgpu::Device, size: [u32; 2]) -> Canvas {
        let texture = |label, format| {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: SAMPLES,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            texture.create_view(&Default::default())
        };
        Canvas {
            size,
            samples: texture("samples", self.format),
            depth: texture("depth", DEPTH_FORMAT),
        }
    }

    /// Clears the image and draws the model once for each camera.
    #[expect(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        canvas: &Canvas,
        image: &wgpu::TextureView,
        drawing: &Drawing,
        eyes: &[Eye],
        mode: Mode,
    ) {
        let (views, stride) = self.bind_views(device, eyes, mode);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("views"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &canvas.samples,
                depth_slice: None,
                resolve_target: Some(image),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(self.background),
                    store: wgpu::StoreOp::Discard,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &canvas.depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        for (i, eye) in eyes.iter().enumerate() {
            let [x, y, width, height] = eye.area;
            let [left, top, w, h] = eye.area.map(|value| value as f32);
            pass.set_viewport(left, top, w, h, 0.0, 1.0);
            pass.set_scissor_rect(x, y, width, height);
            pass.set_bind_group(0, &views, &[i as u32 * stride]);
            pass.set_pipeline(&self.surfaces);
            for (buffer, count) in &drawing.triangles {
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..*count, 0..1);
            }
            pass.set_pipeline(&self.lines);
            let ground = drawing.ground.iter().filter(|_| eye.shows_ground);
            for (buffer, count) in ground.chain(&drawing.edges).chain(&drawing.marks) {
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..4, 0..*count);
            }
        }
    }

    /// The data of all cameras in one buffer, and the distance between two of them.
    fn bind_views(
        &self,
        device: &wgpu::Device,
        eyes: &[Eye],
        mode: Mode,
    ) -> (wgpu::BindGroup, u32) {
        let alignment = device.limits().min_uniform_buffer_offset_alignment;
        let stride = (VIEW_SIZE as u32).next_multiple_of(alignment);
        let mut bytes = Vec::with_capacity(eyes.len() * stride as usize);
        for (i, eye) in eyes.iter().enumerate() {
            bytes.resize(i * stride as usize, 0);
            put_view(&mut bytes, eye, mode);
        }
        // A buffer must not be empty, even if nothing is drawn
        bytes.resize(bytes.len().max(VIEW_SIZE), 0);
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

fn put_view(bytes: &mut Vec<u8>, eye: &Eye, mode: Mode) {
    let camera = &eye.camera;
    let [_, _, width, height] = eye.area;
    let mut put = |value: f64| bytes.extend((value as f32).to_le_bytes());
    for matrix in [camera.view_matrix(), camera.projection_matrix()] {
        matrix.to_cols_array().into_iter().for_each(&mut put);
    }
    put(width.into());
    put(height.into());
    put(camera.near());
    put(camera.pixel(height));
    bytes.extend(u32::from(camera.has_perspective()).to_le_bytes());
    let mode: u32 = match mode {
        Mode::Clay | Mode::Wire | Mode::Checker => 0,
        Mode::Tags | Mode::Distortion | Mode::Uv => 1,
        Mode::Normals => 2,
    };
    bytes.extend(mode.to_le_bytes());
    bytes.extend(eye.line_scale.to_le_bytes());
    bytes.extend([0; 4]);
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
    format: wgpu::TextureFormat,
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
                    format,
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
            attributes: &wgpu::vertex_attr_array![
                0 => Float32x3, 1 => Float32x3, 2 => Unorm8x4, 3 => Float32x2
            ],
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
