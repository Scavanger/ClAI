//! Names of materials, which are tags of faces such as `mat.wood`.

use clai_mesh::{FaceId, Mesh};

const PREFIX: &str = "mat.";

/// The tag for a material with this name in a file.
pub fn tag(name: &str) -> String {
    format!("{PREFIX}{name}")
}

/// The material of a face, if it has one.
pub fn of(mesh: &Mesh, f: FaceId) -> Option<&str> {
    mesh.face_tags(f).find_map(|tag| tag.strip_prefix(PREFIX))
}

/// The materials of a file in the order of their first use.
#[derive(Default)]
pub struct Materials {
    pub names: Vec<String>,
}

impl Materials {
    /// The number of the material of a face.
    pub fn of(&mut self, mesh: &Mesh, f: FaceId) -> Option<usize> {
        let name = of(mesh, f)?;
        let known = self.names.iter().position(|other| other == name);
        Some(known.unwrap_or_else(|| {
            self.names.push(name.to_owned());
            self.names.len() - 1
        }))
    }
}
