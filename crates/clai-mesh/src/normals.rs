//! Shading normals, and which edges look hard.

use crate::attr::{LOOK, NORMAL, SMOOTH};
use crate::edit::{EditError, refuse, root};
use crate::id::{EdgeId, FaceId, HalfId};
use crate::mesh::Mesh;
use crate::select::{Element, Selection};
use glam::DVec3;

/// Edges with a larger angle between their faces look sharp, in degrees.
pub const SMOOTH_ANGLE: f64 = 30.0;

/// Faces in the same plane count as one. This is the smallest cosine between their normals.
const SAME_PLANE: f64 = 1.0 - 1e-7;

/// How an edge looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Look {
    /// It depends on the angle between its faces.
    #[default]
    Auto,
    Hard,
    Smooth,
}

/// Smallest cosine between the normals of faces that look smooth.
fn smooth_limit(max_angle: f64) -> f64 {
    max_angle.to_radians().cos() - 1e-9
}

impl Mesh {
    /// The unit normal of each corner, indexed by half-edge: the stored one if the mesh has
    /// a [`NORMAL`] layer, otherwise the calculated one.
    pub fn corner_normals(&self) -> Vec<DVec3> {
        let mut normals = self.normals_with(|e| self.look_limit(e));
        if let Some(stored) = self.corner_attrs.get::<DVec3>(NORMAL) {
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
        let limit = smooth_limit(max_angle);
        self.normals_with(|_| limit)
    }

    /// Calculates normals that are smooth across an edge if the cosine between its faces is not
    /// below the limit for this edge.
    fn normals_with(&self, limit: impl Fn(EdgeId) -> f64) -> Vec<DVec3> {
        let mut face_normals = vec![DVec3::ZERO; self.face_half.len()];
        let mut areas = vec![0.0; self.face_half.len()];
        for f in self.faces() {
            let vector = self.face_area_vector(f);
            face_normals[f.index()] = vector.normalize_or_zero();
            areas[f.index()] = vector.length();
        }
        let normal = |h: HalfId| self.face(h).map(|f| face_normals[f.index()]);
        // Faces without an area have no direction and adapt to their neighbours
        let is_smooth = |h: HalfId| match (normal(h), normal(h.twin())) {
            (Some(a), Some(b)) => {
                a.dot(b) >= limit(h.edge()) || a == DVec3::ZERO || b == DVec3::ZERO
            }
            _ => false,
        };

        // A flat side that is divided into small faces counts as much as one large face
        let mut roots: Vec<u32> = (0..self.face_half.len() as u32).collect();
        for e in self.edges() {
            if let [Some(a), Some(b)] = self.edge_faces(e)
                && face_normals[a.index()].dot(face_normals[b.index()]) > SAME_PLANE
            {
                let [a, b] = [a, b].map(|f| root(&mut roots, f.0));
                if a != b {
                    roots[b as usize] = a;
                    areas[a as usize] += areas[b as usize];
                }
            }
        }
        for f in 0..areas.len() {
            areas[f] = areas[root(&mut roots, f as u32) as usize];
        }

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

    /// Whether an edge is drawn as a hard edge. Edges at a border always are.
    pub fn looks_hard(&self, e: EdgeId) -> bool {
        match self.edge_faces(e).map(|f| f.map(|f| self.face_normal(f))) {
            [Some(a), Some(b)] => {
                a != DVec3::ZERO && b != DVec3::ZERO && a.dot(b) < self.look_limit(e)
            }
            _ => true,
        }
    }

    /// Whether an edge was made hard or smooth, whatever its angle is.
    pub fn look(&self, e: EdgeId) -> Look {
        let look = self.edge_attrs.get::<i32>(LOOK);
        match look.map_or(0, |look| look[e.index()]) {
            1 => Look::Hard,
            -1 => Look::Smooth,
            _ => Look::Auto,
        }
    }

    /// Smallest cosine between the faces of an edge at which it looks smooth.
    fn look_limit(&self, e: EdgeId) -> f64 {
        match self.look(e) {
            Look::Hard => return f64::INFINITY,
            Look::Smooth => return f64::NEG_INFINITY,
            Look::Auto => {}
        }
        let Some(angles) = self.face_attrs.get::<f64>(SMOOTH) else {
            return smooth_limit(SMOOTH_ANGLE);
        };
        let angle = |f: FaceId| match angles[f.index()] {
            0.0 => SMOOTH_ANGLE,
            angle => angle.max(0.0),
        };
        let angles = self.edge_faces(e).into_iter().flatten().map(angle);
        smooth_limit(angles.fold(180.0, f64::min))
    }

    /// Sets up to which angle between two faces an edge looks smooth, in degrees. New faces
    /// that later operations add to these ones have the same angle.
    pub fn set_smooth_angle(&mut self, max_angle: f64) -> Result<(), EditError> {
        if !(0.0..=180.0).contains(&max_angle) {
            return refuse("the angle must be from 0 to 180");
        }
        // Zero is the value of faces without a setting
        let value = if max_angle == 0.0 { -1.0 } else { max_angle };
        match self.face_attrs.ensure::<f64>(SMOOTH) {
            Ok(layer) => layer.fill(value),
            Err(error) => return refuse(error.to_string()),
        }
        self.corner_attrs.remove(NORMAL);
        Ok(())
    }

    /// Sets how edges look, or all edges of faces.
    pub fn set_look(&mut self, selection: &Selection, look: Look) -> Result<(), EditError> {
        if selection.element() == Element::Vert {
            return refuse("select edges or faces");
        }
        let edges = self.convert(selection, Element::Edge)?;
        let verts = self.verts_of(&edges)?;
        let ids: Vec<usize> = self.existing(&edges).collect();
        let value = match look {
            Look::Auto => 0,
            Look::Hard => 1,
            Look::Smooth => -1,
        };
        match self.edge_attrs.ensure::<i32>(LOOK) {
            Ok(layer) => ids.into_iter().for_each(|id| layer[id] = value),
            Err(error) => return refuse(error.to_string()),
        }
        self.reset_normals_at(&verts);
        Ok(())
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
