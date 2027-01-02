//! Renderer for headless images and the preview window.

mod camera;
mod gpu;
mod image;
mod model;
mod overlay;
mod painter;
pub mod preview;
mod reference;
mod renderer;
mod section;
mod sheets;
mod theme;

pub use camera::{UnknownView, View};
pub use gpu::{Gpu, GpuError};
pub use image::Image;
pub use reference::{Match, Reference, ReferenceError, compare};
pub use renderer::Renderer;
pub use section::{Section, UnknownSection};

use clai_mesh::{Mesh, Selection, SelectionError, glam::DVec3, primitives};
use clai_scene::{NodeId, Scene, SceneError};
use std::ops::RangeInclusive;
use std::sync::Arc;

/// How surfaces are shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Shaded in one colour, with lines at sharp edges.
    #[default]
    Clay,
    /// All edges.
    Wire,
    /// One colour for each tag, with a legend below the image.
    Tags,
    /// Directions as colours: red for +X, green for +Y and blue for +Z.
    Normals,
    /// A texture with squares in the colour of each island. Seams are red lines.
    Checker,
    /// Where a texture is larger or smaller than on average.
    Distortion,
    /// The texture itself with its islands, one for each object instead of the views.
    Uv,
}

/// Something that should fill the image.
#[derive(Clone, Debug)]
pub struct Target {
    pub object: NodeId,
    /// A part of its mesh. Without it, the object and everything below it.
    pub selection: Option<Selection>,
}

/// What an image shows.
#[derive(Clone, Debug)]
pub struct Shot {
    /// One image contains all of them side by side.
    pub views: Vec<View>,
    pub mode: Mode,
    /// The objects to draw, all if `None`.
    pub objects: Option<Vec<NodeId>>,
    /// Fills the image, everything if empty.
    pub focus: Vec<Target>,
    /// Cuts the model open.
    pub section: Option<Section>,
    /// The image has about `size` x `size` pixels. Its shape follows the content.
    pub size: u32,
}

impl Mode {
    pub(crate) const ALL: [(&str, Mode); 7] = [
        ("Clay", Mode::Clay),
        ("Wire", Mode::Wire),
        ("Tags", Mode::Tags),
        ("Normals", Mode::Normals),
        ("Checker", Mode::Checker),
        ("Distortion", Mode::Distortion),
        ("UV", Mode::Uv),
    ];
}

impl Shot {
    pub const SIZES: RangeInclusive<u32> = 64..=2048;
    pub const MAX_VIEWS: usize = 9;
    /// For images that show each view before and after a change.
    pub const MAX_PAIRS: usize = 4;
}

impl Default for Shot {
    fn default() -> Self {
        Self {
            views: vec![View::PERSPECTIVE],
            mode: Mode::default(),
            objects: None,
            focus: Vec::new(),
            section: None,
            size: 800,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    #[error("there is nothing to show, no object has faces")]
    Empty,
    #[error("the size must be from {} to {}", Shot::SIZES.start(), Shot::SIZES.end())]
    Size,
    #[error("this image can show 1 to {0} views")]
    Views(usize),
    #[error("a reference image can only be compared with one view and without a section")]
    Comparison,
    #[error("the mode uv shows only the current state, use the mode checker to compare")]
    Layout,
    #[error("no object has texture coordinates, make them with unwrap or project")]
    NoUvs,
    #[error("{0}")]
    Section(String),
    #[error(transparent)]
    Scene(#[from] SceneError),
    #[error(transparent)]
    Selection(#[from] SelectionError),
    #[error(transparent)]
    Gpu(#[from] GpuError),
}

/// Renders a small image without a window. Used by `clai doctor`.
pub fn self_check() -> Result<String, String> {
    let cube: Mesh = primitives::cuboid(DVec3::ONE, [1; 3]).map_err(|e| e.to_string())?;
    let mut scene = Scene::new();
    let added = scene.add("cube", Some(Arc::new(cube)));
    added.map_err(|e| e.to_string())?;
    let renderer = Renderer::new().map_err(|e| e.to_string())?;
    let shot = Shot {
        size: 64,
        ..Shot::default()
    };
    let image = renderer.render(&scene, &shot);
    let image = image.map_err(|e| format!("{}: {e}", renderer.description()))?;
    if image.pixel(0, 0) == image.pixel(image.width / 2, image.height / 2) {
        return Err(format!("{} drew nothing", renderer.description()));
    }
    Ok(renderer.description())
}

#[cfg(test)]
mod tests {
    #[test]
    fn self_check_passes() {
        super::self_check().unwrap();
    }
}
