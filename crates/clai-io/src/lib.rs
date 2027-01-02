//! Importers, exporters and the `.clai` project format.

mod access;
mod archive;
mod color;
mod dae;
mod fbx;
mod gltf;
mod hierarchy;
mod layout;
mod losses;
mod materials;
mod obj;
mod ply;
pub mod project;
mod space;
mod stl;
mod surface;
mod text;
mod threemf;
mod tree;
mod usd;
mod vertices;
mod xml;

pub use access::{AccessError, FileAccess};
pub use layout::{App, Layout, Up};
pub use materials::name as material;

use clai_mesh::Mesh;
use clai_scene::{NodeId, Scene, SceneError};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// A supported file format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Obj,
    Gltf,
    Glb,
    Stl,
    Ply,
    ThreeMf,
    Fbx,
    Usd,
    Usda,
    Usdc,
    Usdz,
    Dae,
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

impl From<SceneError> for IoError {
    fn from(error: SceneError) -> Self {
        Self::new(error)
    }
}

impl From<std::fmt::Error> for IoError {
    fn from(error: std::fmt::Error) -> Self {
        Self::new(error)
    }
}

impl Format {
    const ALL: [(&str, Format); 12] = [
        ("glb", Format::Glb),
        ("gltf", Format::Gltf),
        ("obj", Format::Obj),
        ("fbx", Format::Fbx),
        ("usd", Format::Usd),
        ("usda", Format::Usda),
        ("usdc", Format::Usdc),
        ("usdz", Format::Usdz),
        ("dae", Format::Dae),
        ("stl", Format::Stl),
        ("ply", Format::Ply),
        ("3mf", Format::ThreeMf),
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

/// The files of an export.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Exported {
    /// The first one has the wanted name, others belong next to it.
    pub files: Vec<OutputFile>,
    /// What the format cannot store.
    pub warnings: Vec<String>,
}

/// Converts objects and everything below them to a file.
pub fn export(
    scene: &Scene,
    objects: &[NodeId],
    format: Format,
    layout: Layout,
    name: &str,
) -> Result<Exported, IoError> {
    let space = layout.of_new(format)?;
    let nodes = with_children(scene, objects)?;
    let scene = &space.enter(scene, &nodes)?;
    let files = match format {
        Format::Obj => obj::export(scene, objects, name, space, layout.app.is_none()),
        Format::Gltf => gltf::export(scene, objects, name, false),
        Format::Glb => gltf::export(scene, objects, name, true),
        Format::Stl => stl::export(scene, objects, name, space),
        Format::Ply => ply::export(scene, objects, name, space),
        Format::ThreeMf => threemf::export(scene, objects, name),
        Format::Fbx => fbx::export(scene, objects, name, space),
        Format::Dae => dae::export(scene, objects, name, space),
        Format::Usd | Format::Usda | Format::Usdc | Format::Usdz => {
            usd::export(scene, objects, format, name, space)
        }
    }?;
    Ok(Exported {
        files,
        warnings: losses::describe(scene, &nodes, format)
            .into_iter()
            .collect(),
    })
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
/// `name` is used for objects that have none. What `layout` tells counts more than the file. `read` loads other files the first one refers
/// to, with paths relative to it.
pub fn import(
    scene: &mut Scene,
    format: Format,
    layout: Layout,
    name: &str,
    bytes: &[u8],
    read: &mut dyn FnMut(&str) -> Result<Vec<u8>, IoError>,
) -> Result<Imported, IoError> {
    let usual = format.space();
    let (imported, space) = match format {
        Format::Obj => (obj::import(scene, name, bytes)?, usual),
        Format::Gltf | Format::Glb => (gltf::import(scene, name, bytes, read)?, usual),
        Format::Stl => (stl::import(scene, name, bytes)?, usual),
        Format::Ply => (ply::import(scene, name, bytes)?, usual),
        Format::ThreeMf => threemf::import(scene, name, bytes)?,
        Format::Fbx => fbx::import(scene, name, bytes)?,
        Format::Dae => dae::import(scene, name, bytes)?,
        Format::Usd | Format::Usda | Format::Usdc | Format::Usdz => {
            usd::import(scene, name, bytes, read)?
        }
    };
    let space = layout.of_file(format, space);
    space.leave(scene, &imported.roots)?;
    Ok(imported)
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

/// Tells what a file has that ClAI does not read yet.
fn left_out(counts: &[(usize, &str)]) -> Option<String> {
    let present = counts.iter().filter(|(count, _)| *count > 0);
    let present: Vec<String> = present
        .map(|(count, what)| format!("{count} {what}"))
        .collect();
    (!present.is_empty()).then(|| format!("not imported: {}", present.join(", ")))
}

/// The objects with faces, for formats that have nothing else. An error if there are none.
fn with_faces(scene: &Scene, objects: &[NodeId]) -> Result<Vec<NodeId>, IoError> {
    let mut nodes = with_children(scene, objects)?;
    let has_faces = |id: &NodeId| scene.mesh(*id).is_ok_and(|mesh| mesh.face_count() > 0);
    nodes.retain(has_faces);
    match nodes.is_empty() {
        true => Err(IoError::new("there are no faces to export")),
        false => Ok(nodes),
    }
}

/// The objects with faces. Those that belong to the same object are together.
fn bodies(scene: &Scene, objects: &[NodeId]) -> Result<Vec<Vec<NodeId>>, IoError> {
    let with_faces: HashSet<NodeId> = with_faces(scene, objects)?.into_iter().collect();
    let mut bodies: Vec<Vec<NodeId>> = Vec::new();
    let mut body_of: HashMap<NodeId, usize> = HashMap::new();
    for id in with_children(scene, objects)? {
        let parent = scene.node(id)?.parent();
        let body = parent.and_then(|parent| body_of.get(&parent).copied());
        let body = body.unwrap_or_else(|| {
            bodies.push(Vec::new());
            bodies.len() - 1
        });
        body_of.insert(id, body);
        if with_faces.contains(&id) {
            bodies[body].push(id);
        }
    }
    bodies.retain(|body| !body.is_empty());
    Ok(bodies)
}

/// The mesh of a node in the coordinates of the scene.
fn placed(scene: &Scene, id: NodeId) -> Result<Mesh, IoError> {
    let mut mesh = Mesh::clone(scene.mesh(id)?);
    mesh.transform(&scene.world(id)?);
    Ok(mesh)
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
