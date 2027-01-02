//! What formats with a hierarchy have in common when they write objects.

use crate::{IoError, with_children};
use clai_mesh::Mesh;
use clai_mesh::glam::{DVec3, EulerRot};
use clai_scene::{Node, NodeId, Scene, Transform};
use std::collections::HashMap;
use std::sync::Arc;

/// An object as such formats store it.
pub struct Entry<'a> {
    pub node: &'a Node,
    /// The position of the parent in the list, which is before this one.
    pub parent: Option<usize>,
    /// Relative to the parent, or to the scene if there is none.
    pub transform: Transform,
}

impl<'a> Entry<'a> {
    /// The rotation in degrees around X, Y and Z, which are applied in this order.
    pub fn rotation(&self) -> DVec3 {
        let (z, y, x) = self.transform.rotation.to_euler(EulerRot::ZYX);
        // Without minus zero, which would only be confusing in the file
        DVec3::new(x, y, z).map(f64::to_degrees) + DVec3::ZERO
    }

    /// The mesh if it has faces.
    pub fn mesh(&self) -> Option<&'a Arc<Mesh>> {
        self.node.mesh().filter(|mesh| mesh.face_count() > 0)
    }
}

/// The objects and everything below them, parents first. An error if there are none.
pub fn entries<'a>(scene: &'a Scene, objects: &[NodeId]) -> Result<Vec<Entry<'a>>, IoError> {
    let ids = with_children(scene, objects)?;
    if ids.is_empty() {
        return Err(IoError::new("there are no objects to export"));
    }
    let index: HashMap<NodeId, usize> = ids.iter().enumerate().map(|(i, &id)| (id, i)).collect();
    let entries = ids.iter().map(|&id| {
        let node = scene.node(id)?;
        let parent = node.parent().and_then(|parent| index.get(&parent).copied());
        let transform = match parent.is_some() || node.parent().is_none() {
            true => node.transform(),
            false => Transform::from_affine(&scene.world(id)?).ok_or_else(|| {
                IoError(format!(
                    "'{}' is skewed by its parent and cannot be exported alone",
                    node.name()
                ))
            })?,
        };
        Ok(Entry {
            node,
            parent,
            transform,
        })
    });
    entries.collect()
}
