//! What importers have in common: from polygons with corner data to a mesh.

use crate::IoError;
use clai_mesh::glam::{DVec2, DVec3, DVec4};
use clai_mesh::{Built, Domain, Mesh, Polygons, Repairs, Selection, attr, to_tag_name};
use std::collections::HashMap;

/// Polygons as they are read from a file. Corner data is empty or has one entry per corner.
#[derive(Default)]
pub struct Surface {
    pub polygons: Polygons,
    pub uvs: Vec<Option<DVec2>>,
    pub normals: Vec<Option<DVec3>>,
    pub colors: Vec<Option<DVec4>>,
    /// Names and the faces that have them.
    pub tags: Vec<(String, Vec<usize>)>,
    /// Points by their coordinates, see [`Surface::joined_point`].
    places: HashMap<[u64; 3], u32>,
}

impl Surface {
    /// Adds a point, or finds the one that is already there. For formats that store a point
    /// once for each face or normal. Without it, their surfaces would fall apart.
    pub fn joined_point(&mut self, point: DVec3) -> u32 {
        // Zero and minus zero are the same place
        let key = point.to_array().map(|n| (n + 0.0).to_bits());
        let polygons = &mut self.polygons;
        *self
            .places
            .entry(key)
            .or_insert_with(|| polygons.point(point))
    }

    pub fn tag(&mut self, name: &str, face: usize) {
        match self.tags.iter_mut().find(|(n, _)| n == name) {
            Some((_, faces)) => faces.push(face),
            None => self.tags.push((name.to_owned(), vec![face])),
        }
    }

    /// Builds the mesh. Repairs are added to the warnings together with the name.
    pub fn into_mesh(self, name: &str, warnings: &mut Vec<String>) -> Result<Mesh, IoError> {
        let built = Mesh::from_polygons(&self.polygons).map_err(IoError::new)?;
        warnings.extend(describe(name, built.repairs));
        let Built {
            mut mesh,
            faces,
            corners,
            ..
        } = built;

        let has_values = |values: &[Option<_>]| values.iter().any(Option::is_some);
        if has_values(&self.uvs) {
            let layer = mesh.attrs_mut(Domain::Corner).ensure(attr::UV0);
            fill(layer.map_err(IoError::new)?, &corners, &self.uvs);
        }
        if self.colors.iter().any(Option::is_some) {
            let layer = mesh.attrs_mut(Domain::Corner).ensure(attr::COLOR);
            fill(layer.map_err(IoError::new)?, &corners, &self.colors);
        }
        // Normals that ClAI would calculate anyway would only be in the way of later edits
        let calculated = mesh.corner_normals();
        let differs = corners.iter().zip(&self.normals).any(|(corner, normal)| {
            let normal = normal.and_then(DVec3::try_normalize);
            corner
                .zip(normal)
                .is_some_and(|(h, normal)| normal.distance_squared(calculated[h.index()]) > 1e-4)
        });
        if differs {
            let layer = mesh.attrs_mut(Domain::Corner).ensure(attr::NORMAL);
            fill(layer.map_err(IoError::new)?, &corners, &self.normals);
        }

        for (name, tagged) in self.tags {
            let Some(name) = to_tag_name(&name) else {
                continue;
            };
            let tagged = tagged.into_iter().filter_map(|face| faces[face]);
            let selection = Selection::of_faces(&mesh, tagged);
            mesh.add_tag(&selection, &name).map_err(IoError::new)?;
        }
        Ok(mesh)
    }
}

fn fill<T: Copy>(layer: &mut [T], corners: &[Option<clai_mesh::HalfId>], values: &[Option<T>]) {
    for (corner, value) in corners.iter().zip(values) {
        if let Some((corner, value)) = corner.zip(*value) {
            layer[corner.index()] = value;
        }
    }
}

fn describe(name: &str, repairs: Repairs) -> Option<String> {
    let Repairs {
        dropped_faces,
        split_edges,
        added_verts,
    } = repairs;
    let mut parts = Vec::new();
    if dropped_faces > 0 {
        parts.push(format!("{dropped_faces} faces without area dropped"));
    }
    if split_edges > 0 {
        parts.push(format!(
            "cut open at {split_edges} edges with more than two faces or opposite orientation"
        ));
    }
    if added_verts > 0 && split_edges == 0 {
        parts.push(format!(
            "{added_verts} vertices added where surfaces only touch"
        ));
    }
    (!parts.is_empty()).then(|| format!("{name}: {}", parts.join(", ")))
}
