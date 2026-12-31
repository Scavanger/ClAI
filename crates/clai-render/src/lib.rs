//! Renderer for headless images and the preview window.

pub mod gpu;

pub use gpu::{Gpu, GpuError};

/// Renders a small image without a window. Used by `clai doctor`.
pub fn self_check() -> Result<String, String> {
    let gpu = Gpu::headless().map_err(|e| e.to_string())?;
    let pixel = gpu
        .render_solid(wgpu::Color {
            r: 1.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        })
        .map_err(|e| e.to_string())?;
    if pixel == [255, 0, 0, 255] {
        Ok(gpu.description())
    } else {
        Err(format!(
            "{} rendered {pixel:?} instead of red",
            gpu.description()
        ))
    }
}
