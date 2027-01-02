//! The general way for what the other steps cannot lay flat: xatlas.

use crate::flatten::Places;
use clai_mesh::glam::{DVec2, DVec3, dvec2};
use clai_mesh::{Bounds, FaceId, HalfId, Mesh, VertId};
use std::collections::{BTreeMap, HashMap};

/// Divides faces into islands in their real size.
pub(crate) fn divide(mesh: &Mesh, faces: &[FaceId]) -> Vec<Vec<FaceId>> {
    let mut index_of: HashMap<VertId, u32> = HashMap::new();
    let mut points: Vec<DVec3> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    // The face of each triangle
    let mut owners: Vec<FaceId> = Vec::new();
    for &f in faces {
        for triangle in mesh.triangulate(f) {
            owners.push(f);
            indices.extend(triangle.map(|h| {
                let v = mesh.start(h);
                *index_of.entry(v).or_insert_with(|| {
                    points.push(mesh.point(v));
                    points.len() as u32 - 1
                })
            }));
        }
    }
    // Small numbers keep their precision
    let Some(bounds) = Bounds::of(points.iter().copied()) else {
        return Vec::new();
    };
    let size = bounds.size().max_element().max(f64::MIN_POSITIVE);
    let small = points
        .iter()
        .map(|p| ((*p - bounds.center()) / size).as_vec3().to_array());
    let small: Vec<[f32; 3]> = small.collect();
    let single = || faces.iter().map(|&f| vec![f]).collect();
    let Ok(atlas) = clai_xatlas::unwrap_triangles(&small, &indices) else {
        return single();
    };
    // Triangles of a face can be in several charts
    let mut charts: HashMap<FaceId, Vec<Option<u32>>> = HashMap::new();
    for (triangle, &f) in atlas.indices.as_chunks::<3>().0.iter().zip(&owners) {
        let chart = atlas.vertices[triangle[0] as usize].chart;
        charts.entry(f).or_default().push(chart);
    }
    let mut parts: BTreeMap<u32, Vec<FaceId>> = BTreeMap::new();
    let mut alone = Vec::new();
    for &f in faces {
        match charts.get(&f).map(|charts| &charts[..]) {
            Some([Some(first), rest @ ..]) if rest.iter().all(|c| *c == Some(*first)) => {
                parts.entry(*first).or_default().push(f);
            }
            _ => alone.push(vec![f]),
        }
    }
    parts.into_values().chain(alone).collect()
}

/// A face on its own, seen from above.
pub(crate) fn single(mesh: &Mesh, f: FaceId) -> Places {
    let normal = mesh.face_normal(f);
    let right = normal.any_orthonormal_vector();
    let up = normal.cross(right);
    let place = |h: HalfId| -> (HalfId, DVec2) {
        let p = mesh.point(mesh.start(h));
        (h, dvec2(p.dot(right), p.dot(up)))
    };
    mesh.face_halves(f).map(place).collect()
}
