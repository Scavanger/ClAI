//! Access to a graphics adapter without a window.

/// Error while opening or using a graphics adapter.
#[derive(Debug, thiserror::Error)]
pub enum GpuError {
    #[error("no graphics adapter found (on Linux, install a Vulkan driver such as Mesa): {0}")]
    NoAdapter(wgpu::RequestAdapterError),
    #[error("the graphics adapter could not be opened: {0}")]
    NoDevice(#[from] wgpu::RequestDeviceError),
    #[error("reading an image back from the graphics adapter failed: {0}")]
    Readback(String),
}

/// An open graphics device for offscreen work.
pub struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    info: wgpu::AdapterInfo,
}

impl Gpu {
    /// Opens the default adapter, or a software adapter if there is no other.
    pub fn headless() -> Result<Self, GpuError> {
        pollster::block_on(async {
            let instance = wgpu::Instance::new(
                wgpu::InstanceDescriptor::new_without_display_handle_from_env(),
            );
            let adapter = match instance.request_adapter(&Default::default()).await {
                Ok(adapter) => adapter,
                Err(_) => instance
                    .request_adapter(&wgpu::RequestAdapterOptions {
                        force_fallback_adapter: true,
                        ..Default::default()
                    })
                    .await
                    .map_err(GpuError::NoAdapter)?,
            };
            let (device, queue) = adapter.request_device(&Default::default()).await?;
            Ok(Self {
                device,
                queue,
                info: adapter.get_info(),
            })
        })
    }

    /// Adapter name and graphics API, for example `llvmpipe (vulkan)`.
    pub fn description(&self) -> String {
        format!("{} ({})", self.info.name, self.info.backend)
    }

    /// Fills a small offscreen image with one colour and returns its first pixel.
    pub fn render_solid(&self, color: wgpu::Color) -> Result<[u8; 4], GpuError> {
        const SIZE: u32 = 4;
        const ROW: u32 = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let extent = wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        };

        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("solid"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("solid readback"),
            size: u64::from(ROW * SIZE),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = self.device.create_command_encoder(&Default::default());
        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("solid"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(color),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        }));
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(ROW),
                    rows_per_image: None,
                },
            },
            extent,
        );
        self.queue.submit([encoder.finish()]);

        let (sender, receiver) = std::sync::mpsc::channel();
        buffer.map_async(wgpu::MapMode::Read, .., move |result| {
            // The receiver only disappears if polling failed, which is reported below.
            let _ = sender.send(result);
        });
        let readback = |e: &dyn std::fmt::Display| GpuError::Readback(e.to_string());
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| readback(&e))?;
        receiver
            .recv()
            .map_err(|e| readback(&e))?
            .map_err(|e| readback(&e))?;
        let data = buffer.get_mapped_range(..).map_err(|e| readback(&e))?;
        Ok([data[0], data[1], data[2], data[3]])
    }
}
