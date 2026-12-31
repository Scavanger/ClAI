//! Importers, exporters and the `.clai` project format.

mod access;
mod gltf;
mod obj;
pub mod project;
mod surface;

pub use access::{AccessError, FileAccess};

use clai_scene::{NodeId, Scene};
use std::path::Path;

/// A supported file format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Obj,
    Gltf,
    Glb,
}

/// Why a file could not be read or written, for the user.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct IoError(String);

impl IoError {
    pub fn new(message: impl std::fmt::Display) -> Self {
        Self(message.to_string())
    }
}

impl Format {
    const ALL: [(&str, Format); 3] = [
        ("glb", Format::Glb),
        ("gltf", Format::Gltf),
        ("obj", Format::Obj),
    ];

    /// Finds the format by the file extension.
    pub fn of(path: &Path) -> Result<Self, IoError> {
        let extension = path.extension().unwrap_or_default().to_string_lossy();
        let mut formats = Self::ALL.iter();
        let found = formats.find(|(name, _)| extension.eq_ignore_ascii_case(name));
        found.map(|(_, format)| *format).ok_or_else(|| {
            let known = Self::ALL.map(|(name, _)| format!(".{name}"));
            IoError(format!(
                "'{}' has no supported extension: {}",
                path.display(),
                known.join(", ")
            ))
        })
    }
}

/// One file to be written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// Converts objects and everything below them to a file. The first result has the given
/// name, others belong next to it.
pub fn export(
    scene: &Scene,
    objects: &[NodeId],
    format: Format,
    name: &str,
) -> Result<Vec<OutputFile>, IoError> {
    match format {
        Format::Obj => obj::export(scene, objects, name),
        Format::Gltf => gltf::export(scene, objects, name, false),
        Format::Glb => gltf::export(scene, objects, name, true),
    }
}

/// What an import added to the scene.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Imported {
    /// The new objects without a parent.
    pub roots: Vec<NodeId>,
    /// What was changed or left out.
    pub warnings: Vec<String>,
}

/// Adds the content of a file to the scene.
///
/// `name` is used for objects that have none. `read` loads other files the first one refers
/// to, with paths relative to it.
pub fn import(
    scene: &mut Scene,
    format: Format,
    name: &str,
    bytes: &[u8],
    read: &mut dyn FnMut(&str) -> Result<Vec<u8>, IoError>,
) -> Result<Imported, IoError> {
    match format {
        Format::Obj => obj::import(scene, name, bytes),
        Format::Gltf | Format::Glb => gltf::import(scene, name, bytes, read),
    }
}

/// The objects and everything below them, without repetitions. Parents come first.
fn with_children(scene: &Scene, objects: &[NodeId]) -> Result<Vec<NodeId>, IoError> {
    let mut nodes = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for &object in objects {
        for node in scene.subtree(object).map_err(IoError::new)? {
            if seen.insert(node) {
                nodes.push(node);
            }
        }
    }
    Ok(nodes)
}

/// One triangle as ASCII FBX.
const TRIANGLE_FBX: &str = r#"; FBX 7.4.0 project file
FBXHeaderExtension:  {
	FBXVersion: 7400
}
Objects:  {
	Geometry: 1, "Geometry::triangle", "Mesh" {
		Vertices: *9 {
			a: 0,0,0,1,0,0,0,1,0
		}
		PolygonVertexIndex: *3 {
			a: 0,1,-3
		}
		GeometryVersion: 124
	}
	Model: 2, "Model::triangle", "Mesh" {
		Version: 232
	}
}
Connections:  {
	C: "OO",2,0
	C: "OO",1,2
}
"#;

/// Reads a tiny FBX file from memory. Used by `clai doctor`.
pub fn self_check() -> Result<String, String> {
    let scene = ufbx::load_memory(TRIANGLE_FBX.as_bytes(), ufbx::LoadOpts::default())
        .map_err(|e| format!("ufbx: {e:?}"))?;
    let faces: usize = scene.meshes.iter().map(|mesh| mesh.num_faces).sum();
    if faces == 1 {
        Ok("ufbx".to_owned())
    } else {
        Err(format!("ufbx read {faces} faces instead of 1"))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn self_check_passes() {
        super::self_check().unwrap();
    }
}
