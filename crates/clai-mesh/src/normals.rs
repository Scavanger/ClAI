//! Shading normals.

use crate::attr::{Domain, NORMAL};
use crate::id::{EdgeId, FaceId, HalfId};
use crate::mesh::Mesh;
use glam::DVec3;

/// Edges with a larger angle between their faces look sharp, in degrees.
pub const SMOOTH_ANGLE: f64 = 30.0;

/// Smallest cosine between the normals of faces that look smooth.
fn smooth_limit(max_angle: f64) -> f64 {
    max_angle.to_radians().cos() - 1e-9
}

impl Mesh {
    /// The unit normal of each corner, indexed by half-edge: the stored one if the mesh has
    /// a [`NORMAL`] layer, otherwise the calculated one.
    pub fn corner_normals(&self) -> Vec<DVec3> {
        let mut normals = self.smooth_normals(SMOOTH_ANGLE);
        if let Some(stored) = self.attrs(Domain::Corner).get::<DVec3>(NORMAL) {
            for (normal, stored) in normals.iter_mut().zip(stored) {
                if let Some(stored) = stored.try_normalize() {
                    *normal = stored;
                }
            }
        }
        normals
    }

    /// Calculates normals that are smooth across edges up to an angle in degrees.
    pub fn smooth_normals(&self, max_angle: f64) -> Vec<DVec3> {
        let mut face_normals = vec![DVec3::ZERO; self.face_half.len()];
        let mut areas = vec![0.0; self.face_half.len()];
        for f in self.faces() {
            let vector = self.face_area_vector(f);
            face_normals[f.index()] = vector.normalize_or_zero();
            areas[f.index()] = vector.length();
        }
        let normal = |h: HalfId| self.face(h).map(|f| face_normals[f.index()]);
        let limit = smooth_limit(max_angle);
        // Faces without an area have no direction and adapt to their neighbours
        let is_smooth = |h: HalfId| match (normal(h), normal(h.twin())) {
            (Some(a), Some(b)) => a.dot(b) >= limit || a == DVec3::ZERO || b == DVec3::ZERO,
            _ => false,
        };

        let mut result = vec![DVec3::Y; self.halves.len()];
        let mut corners: Vec<HalfId> = Vec::new();
        for v in self.verts() {
            // Neighbours in this list share the edge of the first one
            corners.clear();
            corners.extend(self.vert_halves(v));
            let start = corners.iter().position(|&h| !is_smooth(h));
            corners.rotate_left(start.map_or(0, |i| i + 1));
            for group in corners.chunk_by(|&h, _| is_smooth(h)) {
                // Large faces count more, so that they look flat next to a narrow bevel
                let weight = |h: HalfId, f: FaceId| areas[f.index()] * self.corner_angle(h);
                let sum: DVec3 = group
                    .iter()
                    .filter_map(|&h| Some(normal(h)? * weight(h, self.face(h)?)))
                    .sum();
                let smooth = sum.try_normalize();
                for &h in group {
                    let fallback = normal(h).and_then(DVec3::try_normalize);
                    if let Some(normal) = smooth.or(fallback) {
                        result[h.index()] = normal;
                    }
                }
            }
        }
        result
    }

    /// Whether the edge has a face on one side only, or faces that meet at a larger angle
    /// than this, in degrees.
    pub fn is_sharp(&self, e: EdgeId, max_angle: f64) -> bool {
        match self.edge_faces(e) {
            [Some(a), Some(b)] => {
                let (a, b) = (self.face_normal(a), self.face_normal(b));
                a != DVec3::ZERO && b != DVec3::ZERO && a.dot(b) < smooth_limit(max_angle)
            }
            _ => true,
        }
    }

    /// Angle between the two edges of a corner in radians.
    pub(crate) fn corner_angle(&self, h: HalfId) -> f64 {
        let point = self.point(self.start(h));
        let next = self.point(self.end(h)) - point;
        let previous = self.point(self.start(self.prev(h))) - point;
        next.cross(previous).length().atan2(next.dot(previous))
    }
}
