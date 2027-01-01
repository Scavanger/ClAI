//! Access to a graphics adapter.

use wgpu::{RequestAdapterError, RequestDeviceError};

/// Error while opening or using a graphics adapter.
#[derive(Debug, thiserror::Error)]
pub enum GpuError {
    #[error("no graphics adapter found (on Linux, install a Vulkan driver such as Mesa): {0}")]
    NoAdapter(RequestAdapterError),
    #[error("the graphics adapter could not be opened: {0}")]
    NoDevice(RequestDeviceError),
    #[error("drawing on the graphics adapter failed: {0}")]
    Draw(wgpu::Error),
    #[error("reading an image back from the graphics adapter failed: {0}")]
    Readback(String),
}

/// An open graphics device. Copies refer to the same one.
#[derive(Clone)]
pub struct Gpu {
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    info: wgpu::AdapterInfo,
}

/// Stops wgpu from naming the objects of the adapter for debuggers, as it does in debug builds.
///
/// On Linux the Vulkan loader crashes if an object is named while another thread looks for
/// adapters, for example when the preview window opens while an image is drawn. Set
/// `WGPU_DEBUG=1` to get the names anyway.
pub(crate) fn without_names(mut descriptor: wgpu::InstanceDescriptor) -> wgpu::InstanceDescriptor {
    use wgpu::InstanceFlags;

    let flags = InstanceFlags::from_build_config().difference(InstanceFlags::DEBUG);
    descriptor.flags = flags.with_env();
    descriptor
}

impl Gpu {
    /// Opens the default adapter, or a software adapter if that does not work.
    pub fn headless() -> Result<Self, GpuError> {
        pollster::block_on(async {
            let instance = wgpu::Instance::new(without_names(
                wgpu::InstanceDescriptor::new_without_display_handle_from_env(),
            ));
            Ok(Self::open(&instance, None).await?.0)
        })
    }

    /// Opens an adapter that can draw into a window.
    pub(crate) fn for_window(
        instance: &wgpu::Instance,
        surface: &wgpu::Surface,
    ) -> Result<(Self, wgpu::Adapter), GpuError> {
        pollster::block_on(Self::open(instance, Some(surface)))
    }

    async fn open(
        instance: &wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<(Self, wgpu::Adapter), GpuError> {
        match Self::open_one(instance, surface, false).await {
            Ok(opened) => Ok(opened),
            // The first error says more about the problem
            Err(error) => {
                let software = Self::open_one(instance, surface, true).await;
                software.map_err(|_| error)
            }
        }
    }

    async fn open_one(
        instance: &wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
        software: bool,
    ) -> Result<(Self, wgpu::Adapter), GpuError> {
        let options = wgpu::RequestAdapterOptions {
            force_fallback_adapter: software,
            compatible_surface: surface,
            ..Default::default()
        };
        let adapter = instance.request_adapter(&options).await;
        let adapter = adapter.map_err(GpuError::NoAdapter)?;
        let opened = adapter.request_device(&Default::default()).await;
        let (device, queue) = opened.map_err(GpuError::NoDevice)?;
        let gpu = Self {
            device,
            queue,
            info: adapter.get_info(),
        };
        Ok((gpu, adapter))
    }

    /// Adapter name and graphics API, for example `llvmpipe (vulkan)`.
    pub fn description(&self) -> String {
        format!("{} ({})", self.info.name, self.info.backend)
    }

    /// Runs code that uses the device and returns errors that wgpu would otherwise answer
    /// with a panic, for example when the memory is used up.
    pub(crate) fn checked<T>(&self, work: impl FnOnce() -> T) -> Result<T, GpuError> {
        use wgpu::ErrorFilter::{Internal, OutOfMemory, Validation};

        let scopes = [Validation, OutOfMemory, Internal].map(|f| self.device.push_error_scope(f));
        let result = work();
        let mut first = None;
        // Scopes have to be closed in reverse order
        for scope in scopes.into_iter().rev() {
            first = first.or(pollster::block_on(scope.pop()));
        }
        match first {
            Some(error) => Err(GpuError::Draw(error)),
            None => Ok(result),
        }
    }

    /// Copies a texture with four bytes per pixel to the main memory after running the
    /// other commands of the encoder.
    pub(crate) fn read_back(
        &self,
        mut encoder: wgpu::CommandEncoder,
        texture: &wgpu::Texture,
    ) -> Result<Vec<u8>, GpuError> {
        let row = texture.width() * 4;
        let padded_row = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.checked(|| {
            let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("readback"),
                size: u64::from(padded_row) * u64::from(texture.height()),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            encoder.copy_texture_to_buffer(
                texture.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(padded_row),
                        rows_per_image: None,
                    },
                },
                texture.size(),
            );
            self.queue.submit([encoder.finish()]);
            buffer
        })?;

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
        let rows = data.chunks_exact(padded_row as usize);
        Ok(rows.flat_map(|r| &r[..row as usize]).copied().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn adapters_can_be_opened_while_another_one_is_used() {
        let gpu = Gpu::headless().unwrap();
        let is_done = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !is_done.load(Ordering::Relaxed) {
                    let _ = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("named"),
                        size: 64,
                        usage: wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    });
                }
            });
            let opened: Vec<_> = (0..8).map(|_| Gpu::headless().map(drop)).collect();
            is_done.store(true, Ordering::Relaxed);
            assert!(opened.iter().all(Result::is_ok));
        });
    }
}
