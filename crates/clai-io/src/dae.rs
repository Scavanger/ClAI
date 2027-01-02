//! COLLADA 1.4, which older programs read.

mod export;
mod import;

pub use export::export;
pub use import::import;

use crate::space::Space;

/// Like FBX, because programs such as Maya would give each object a scale otherwise.
pub const SPACE: Space = Space::y_up(0.01);
