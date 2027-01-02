//! 3MF: a ZIP archive with a model for 3D printing as XML.

mod export;
mod import;

pub use export::export;
pub use import::import;

use crate::space::Space;

/// Files name their unit, but not every program looks at it.
pub const SPACE: Space = Space::z_up(0.001);

const MODEL_FILE: &str = "3D/3dmodel.model";
const MODEL_TYPE: &str = "http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel";
