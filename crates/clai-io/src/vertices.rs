//! Corners of faces as vertices, for formats that store all values once per vertex.

use crate::IoError;
use clai_mesh::glam::{DVec2, DVec4, Vec3, Vec4};
use clai_mesh::{Domain, Mesh, attr};
use std::collections::HashMap;

/// A point appears once for each normal, texture coordinate and colour it has.
#[derive(Default)]
pub struct Vertices {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    /// White without colours in the mesh.
    pub colors: Vec<[f32; 4]>,
}

/// All values of one vertex as bits, to find equal ones.
type Key = (u32, [u32; 3], [u32; 2], [u32; 4]);

impl Vertices {
    /// Adds the vertices of a mesh. Returns the vertex of each corner, indexed by half-edge.
    /// The name is for error messages.
    pub fn add(&mut self, name: &str, mesh: &Mesh) -> Result<Vec<u32>, IoError> {
        let first = self.positions.len();
        let normals = mesh.corner_normals();
        let layers = mesh.attrs(Domain::Corner);
        let uvs = layers.get::<DVec2>(attr::UV0);
        let colors = layers.get::<DVec4>(attr::COLOR);
        let mut known: HashMap<Key, u32> = HashMap::new();
        let mut vertex_of = vec![u32::MAX; normals.len()];
        for h in mesh.faces().flat_map(|f| mesh.face_halves(f)) {
            let v = mesh.start(h);
            // Zero and minus zero are the same place
            let normal = (normals[h.index()].as_vec3() + Vec3::ZERO).normalize_or(Vec3::Y);
            let normal = normal.to_array();
            let uv = uvs.map_or([0.0; 2], |uvs| uvs[h.index()].as_vec2().to_array());
            let color = colors.map_or(Vec4::ONE, |colors| {
                colors[h.index()].as_vec4().clamp(Vec4::ZERO, Vec4::ONE)
            });
            let color = color.to_array();
            let key = (
                v.index() as u32,
                normal.map(f32::to_bits),
                uv.map(f32::to_bits),
                color.map(f32::to_bits),
            );
            vertex_of[h.index()] = *known.entry(key).or_insert_with(|| {
                self.positions.push(mesh.point(v).as_vec3().to_array());
                self.normals.push(normal);
                self.uvs.push(uv);
                self.colors.push(color);
                self.positions.len() as u32 - 1
            });
        }
        let mut numbers = self.positions[first..].iter().flatten();
        if numbers.any(|n| !n.is_finite()) {
            return Err(too_large(name));
        }
        Ok(vertex_of)
    }
}

impl Vertices {
    /// Only the vertices that are used, and the indices for them.
    pub fn used_by(&self, indices: &[u32]) -> (Self, Vec<u32>) {
        let mut used = Self::default();
        let mut known: HashMap<u32, u32> = HashMap::new();
        let indices = indices.iter().map(|&old| {
            *known.entry(old).or_insert_with(|| {
                let i = old as usize;
                used.positions.push(self.positions[i]);
                used.normals.push(self.normals[i]);
                used.uvs.push(self.uvs[i]);
                used.colors.push(self.colors[i]);
                used.positions.len() as u32 - 1
            })
        });
        let indices = indices.collect();
        (used, indices)
    }
}

pub fn too_large(name: &str) -> IoError {
    IoError(format!("'{name}' is too large for this format"))
}

/// Whether a corner layer exists in a mesh.
pub fn has_layer(mesh: &Mesh, name: &str) -> bool {
    let mut layers = mesh.attrs(Domain::Corner).iter();
    layers.any(|(layer, _)| layer == name)
}

/// Different values, one after the other, and the number of the value for each entry.
pub fn indexed<const N: usize>(
    values: impl Iterator<Item = [f64; N]>,
) -> (Vec<[f64; N]>, Vec<i32>) {
    let mut known: HashMap<[u64; N], i32> = HashMap::new();
    let (mut list, mut indices) = (Vec::new(), Vec::new());
    for value in values {
        let next = known.len() as i32;
        indices.push(*known.entry(value.map(f64::to_bits)).or_insert_with(|| {
            list.push(value);
            next
        }));
    }
    (list, indices)
}
