//! The part of a mesh that is unwrapped, divided into charts.

use clai_mesh::glam::{DMat3, DVec3};
use clai_mesh::{
    EdgeId, FaceId, HalfId, Look, Mesh, SMOOTH_ANGLE, Seam, Selection, SelectionError,
};

/// Faces that are not unwrapped belong to this group.
pub(crate) const NONE: u32 = u32::MAX;

/// Edges that bend less than this in degrees are never hard, unless they were made so.
const CLEAR: f64 = SMOOTH_ANGLE + 6.0;

/// Divides faces into groups, and says where a texture is cut within a group.
pub(crate) struct Surface<'a> {
    pub mesh: &'a Mesh,
    /// The group of each face by index.
    pub groups: Vec<u32>,
    pub is_cut: Vec<bool>,
    /// Unit normal of each face by index.
    pub normals: Vec<DVec3>,
    /// Edges sharper than this look hard, in degrees. Without it their own look counts.
    pub angle: Option<f64>,
}

impl<'a> Surface<'a> {
    /// All selected faces in one group, cut only at the seams that are given.
    pub fn new(
        mesh: &'a Mesh,
        faces: &Selection,
        angle: Option<f64>,
    ) -> Result<Self, SelectionError> {
        let count = mesh.faces().last().map_or(0, |f| f.index() + 1);
        let edges = mesh.edges().last().map_or(0, |e| e.index() + 1);
        let mut surface = Self {
            mesh,
            groups: vec![NONE; count],
            is_cut: vec![false; edges],
            normals: vec![DVec3::ZERO; count],
            angle,
        };
        for f in mesh.faces_of(faces)? {
            surface.groups[f.index()] = 0;
        }
        for f in mesh.faces() {
            surface.normals[f.index()] = mesh.face_normal(f);
        }
        for e in mesh.edges() {
            surface.is_cut[e.index()] = mesh.seam(e) == Seam::Cut;
        }
        Ok(surface)
    }

    pub fn faces(&self) -> impl Iterator<Item = FaceId> + '_ {
        let groups = &self.groups;
        self.mesh.faces().filter(|f| groups[f.index()] != NONE)
    }

    pub fn normal(&self, f: FaceId) -> DVec3 {
        self.normals[f.index()]
    }

    /// The face on the other side of an edge, if the texture can be continuous there.
    pub fn across(&self, h: HalfId) -> Option<FaceId> {
        let other = self.mesh.face(h.twin())?;
        let is_open = self.groups[other.index()] != NONE && !self.is_cut[h.edge().index()];
        is_open.then_some(other)
    }

    /// The face on the other side of an edge, if it belongs to the same chart.
    pub fn joined(&self, h: HalfId) -> Option<FaceId> {
        let own = self.mesh.face(h)?;
        self.across(h)
            .filter(|other| self.groups[other.index()] == self.groups[own.index()])
    }

    pub fn is_hard(&self, e: EdgeId) -> bool {
        match (self.mesh.seam(e), self.angle) {
            (Seam::Whole, _) => false,
            (_, Some(angle)) => self.mesh.is_sharp(e, angle),
            // Of a round part with few segments, some edges may look hard and others not
            (_, None) => {
                let is_clear = self.mesh.look(e) == Look::Hard || self.mesh.is_sharp(e, CLEAR);
                is_clear && self.mesh.looks_hard(e)
            }
        }
    }

    pub fn way(&self, h: HalfId) -> DVec3 {
        self.mesh.point(self.mesh.end(h)) - self.mesh.point(self.mesh.start(h))
    }

    /// How much it costs to cut the texture at an edge. What is seen least is cheap: the back
    /// and the bottom.
    pub fn cut_cost(&self, h: HalfId) -> f64 {
        let e = h.edge();
        let faces = self.mesh.edge_faces(e).into_iter().flatten();
        let normal = faces.map(|f| self.normal(f)).sum::<DVec3>();
        let normal = normal.normalize_or_zero();
        let look = match self.mesh.seam(e) {
            Seam::Whole => 100.0,
            _ if self.is_hard(e) => 0.6,
            _ => 1.0,
        };
        self.mesh.edge_length(e) * (1.0 + 0.5 * normal.z + 0.25 * normal.y) * look
    }

    /// Angle at a corner in radians.
    pub fn corner_angle(&self, h: HalfId) -> f64 {
        let (next, previous) = (self.way(h), -self.way(self.mesh.prev(h)));
        next.cross(previous).length().atan2(next.dot(previous))
    }
}

/// The directions in which faces look, weighted by their area.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Normals {
    pub area: f64,
    pub sum: DVec3,
    /// The sum of the outer products of each normal with itself.
    pub moment: DMat3,
}

impl Default for Normals {
    fn default() -> Self {
        // The default of a matrix is not zero
        Self::of(DVec3::ZERO, 0.0)
    }
}

impl Normals {
    pub fn of(normal: DVec3, area: f64) -> Self {
        let outer = DMat3::from_cols(normal * normal.x, normal * normal.y, normal * normal.z);
        Self {
            area,
            sum: normal * area,
            moment: outer * area,
        }
    }

    pub fn and(self, other: Self) -> Self {
        Self {
            area: self.area + other.area,
            sum: self.sum + other.sum,
            moment: self.moment + other.moment,
        }
    }

    /// The direction that all normals have the same angle to, the cosine of this angle and how
    /// far they are away from it. Such a surface can be unrolled.
    pub fn axis(&self) -> (DVec3, f64, f64) {
        let mean = self.sum / self.area;
        let outer = DMat3::from_cols(mean * mean.x, mean * mean.y, mean * mean.z);
        let spread = self.moment * (1.0 / self.area) - outer;
        let (axes, values) = eigen(spread);
        let away = |axis: DVec3| axis.dot(spread * axis).max(0.0).sqrt();
        // Two planes lie on many cones, but on one tube
        let main = axes.col(largest(values));
        let tube = mean.cross(main).normalize_or(main.any_orthonormal_vector());
        let cone = axes.col(largest(values.map(|value| -value)));
        let axis = match away(tube) <= away(cone).max(0.02) {
            true => tube,
            false => cone,
        };
        (axis, axis.dot(mean), away(axis))
    }
}

fn largest(values: [f64; 3]) -> usize {
    let order = |a: &usize, b: &usize| values[*a].total_cmp(&values[*b]);
    (0..3).max_by(order).unwrap_or(0)
}

/// The eigenvectors of a symmetric matrix and their eigenvalues.
fn eigen(mut m: DMat3) -> (DMat3, [f64; 3]) {
    let mut axes = DMat3::IDENTITY;
    for _ in 0..12 {
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            let off = m.col(q)[p];
            if off.abs() < 1e-18 {
                continue;
            }
            // A turn in the plane of both axes removes this entry
            let theta = (m.col(q)[q] - m.col(p)[p]) / (2.0 * off);
            let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
            let t = if theta == 0.0 { 1.0 } else { t };
            let cos = 1.0 / (t * t + 1.0).sqrt();
            let sin = t * cos;
            let mut turn = DMat3::IDENTITY;
            turn.col_mut(p)[p] = cos;
            turn.col_mut(q)[q] = cos;
            turn.col_mut(q)[p] = sin;
            turn.col_mut(p)[q] = -sin;
            m = turn.transpose() * m * turn;
            axes *= turn;
        }
    }
    (axes, [m.x_axis.x, m.y_axis.y, m.z_axis.z])
}

#[cfg(test)]
mod tests {
    use super::*;
    use clai_mesh::glam::dvec3;

    #[test]
    fn the_axis_of_a_cone_is_found() {
        let axis = dvec3(1.0, 2.0, -0.5).normalize();
        let side = axis.any_orthonormal_vector();
        let other = axis.cross(side);
        let normals = (0..7).map(|i| {
            let (sin, cos) = f64::from(i).sin_cos();
            Normals::of((side * cos + other * sin) * 0.8 + axis * 0.6, 1.0 + cos)
        });
        let normals = normals.reduce(Normals::and).unwrap();
        let (found, cos, spread) = normals.axis();
        assert!(found.dot(axis).abs() > 1.0 - 1e-9);
        assert!((cos.abs() - 0.6).abs() < 1e-9 && spread < 1e-6);
    }
}
