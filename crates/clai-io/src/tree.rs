//! What formats with a hierarchy have in common when they add their objects to a scene.

use crate::{Imported, IoError};
use clai_mesh::Mesh;
use clai_mesh::glam::DAffine3;
use clai_scene::{NodeId, Scene, Transform};
use std::sync::Arc;

/// Small files can describe endless numbers of objects if groups contain groups several times.
const MAX_NODES: usize = 100_000;

/// Adds nodes to a scene, parents before their children.
pub struct Tree<'a> {
    pub scene: &'a mut Scene,
    /// Name of objects that have none.
    name: &'a str,
    nodes: usize,
    pub imported: Imported,
}

/// A node that others can be placed below.
#[derive(Clone, Copy)]
pub struct Above {
    id: NodeId,
    /// What is missing in the transform of the node, because it is skewed. Meshes and nodes
    /// below it have to make up for it.
    rest: DAffine3,
}

impl<'a> Tree<'a> {
    pub fn new(scene: &'a mut Scene, name: &'a str) -> Self {
        Self {
            scene,
            name,
            nodes: 0,
            imported: Imported::default(),
        }
    }

    /// A free name for an object with a name that may be missing in the file.
    pub fn free_name(&self, wanted: Option<&str>) -> String {
        let wanted = wanted.filter(|name| !name.trim().is_empty());
        self.scene.free_name(wanted.unwrap_or(self.name))
    }

    /// Adds a node with a transform relative to the node above.
    pub fn add_at(
        &mut self,
        above: Option<Above>,
        name: &str,
        transform: Transform,
        mesh: Option<Arc<Mesh>>,
    ) -> Result<Above, IoError> {
        // The parts of a matrix would be other ones, for example with a mirrored scale
        let is_plain = above.is_none_or(|above| above.rest == DAffine3::IDENTITY);
        if is_plain && transform.is_valid() {
            return self.insert(above, name, transform, DAffine3::IDENTITY, mesh);
        }
        self.add(above, name, transform.to_affine(), mesh)
    }

    /// Like [`Tree::add_at`] with a matrix, which may also be skewed.
    pub fn add(
        &mut self,
        above: Option<Above>,
        name: &str,
        matrix: DAffine3,
        mesh: Option<Arc<Mesh>>,
    ) -> Result<Above, IoError> {
        let matrix = above.map_or(matrix, |above| above.rest * matrix);
        let (transform, rest) = match Transform::from_affine(&matrix) {
            Some(transform) => (transform, DAffine3::IDENTITY),
            None if matrix.is_finite() && matrix.matrix3.determinant() != 0.0 => {
                let moved = Transform {
                    translation: matrix.translation,
                    ..Transform::IDENTITY
                };
                (moved, DAffine3::from_mat3(matrix.matrix3))
            }
            None => {
                let warning = format!("{name}: flat transform ignored");
                self.imported.warnings.push(warning);
                (Transform::IDENTITY, DAffine3::IDENTITY)
            }
        };
        self.insert(above, name, transform, rest, mesh)
    }

    fn insert(
        &mut self,
        above: Option<Above>,
        name: &str,
        transform: Transform,
        rest: DAffine3,
        mesh: Option<Arc<Mesh>>,
    ) -> Result<Above, IoError> {
        self.nodes += 1;
        if self.nodes > MAX_NODES {
            return Err(IoError(format!(
                "the file has more than {MAX_NODES} objects"
            )));
        }
        let mesh = match rest == DAffine3::IDENTITY {
            true => mesh,
            false => mesh.map(|mesh| {
                let mut mesh = Mesh::clone(&mesh);
                mesh.transform(&rest);
                Arc::new(mesh)
            }),
        };
        let id = self.scene.add(name, mesh).map_err(IoError::new)?;
        let parent = above.map(|above| above.id);
        let attached = self.scene.attach(id, parent, transform);
        attached.map_err(IoError::new)?;
        if parent.is_none() {
            self.imported.roots.push(id);
        }
        Ok(Above { id, rest })
    }

    /// What was added. An error if there is nothing.
    pub fn finish(self) -> Result<Imported, IoError> {
        if self.imported.roots.is_empty() {
            return Err(IoError::new("the file has no objects"));
        }
        Ok(self.imported)
    }
}
