//! Names of materials, which are tags of faces such as `mat.wood`.

use clai_mesh::{FaceId, Mesh};

const PREFIX: &str = "mat.";
/// For faces without a material, if other faces of the same mesh have one.
const NONE: &str = "default";

/// Materials have no colour yet. This is what Maya gives to new ones.
pub const GREY: f64 = 0.5;

/// The tag for a material with this name in a file.
pub fn tag(name: &str) -> Option<String> {
    (name != NONE).then(|| format!("{PREFIX}{name}"))
}

/// The materials of a mesh or file in the order of their first use.
#[derive(Default)]
pub struct Materials {
    pub names: Vec<String>,
}

impl Materials {
    /// The number of the material of a face, if it has one.
    pub fn of(&mut self, mesh: &Mesh, f: FaceId) -> Option<usize> {
        let name = mesh.face_tags(f).find_map(|tag| tag.strip_prefix(PREFIX))?;
        Some(self.number(name))
    }

    pub fn number(&mut self, name: &str) -> usize {
        let known = self.names.iter().position(|other| other == name);
        known.unwrap_or_else(|| {
            self.names.push(name.to_owned());
            self.names.len() - 1
        })
    }

    /// The number of the material of each face, in the order of the faces. `None` if the mesh
    /// has no materials at all.
    pub fn of_all(&mut self, mesh: &Mesh) -> Option<Vec<usize>> {
        let numbers: Vec<Option<usize>> = mesh.faces().map(|f| self.of(mesh, f)).collect();
        if numbers.iter().all(Option::is_none) {
            return None;
        }
        let numbers = numbers.into_iter();
        Some(
            numbers
                .map(|n| n.unwrap_or_else(|| self.number(NONE)))
                .collect(),
        )
    }
}
