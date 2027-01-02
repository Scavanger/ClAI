//! USD as text (`.usda`), in binary form (`.usdc`) and as an archive (`.usdz`).

mod export;
mod files;
mod import;

pub use export::export;
pub use import::import;

use crate::IoError;

/// Meshes of objects that also have others below them are stored next to those, because a mesh
/// should not contain other objects. Their names are made like those of shapes in Maya.
const SHAPE: &str = "Shape";

impl From<openusd::Error> for IoError {
    fn from(error: openusd::Error) -> Self {
        Self::new(error)
    }
}
