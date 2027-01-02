//! The part of a mesh that is unwrapped, divided into charts.

use crate::grid::DOME;
use clai_mesh::glam::{DMat3, DVec3};
use clai_mesh::{
    EdgeId, FaceId, HalfId, Look, Mesh, SMOOTH_ANGLE, Seam, Selection, SelectionError, VertId,
};
use std::collections::{HashMap, HashSet};

/// Faces that are not unwrapped belong to this group.
pub(crate) const NONE: u32 = u32::MAX;

/// Edges that bend less than this in degrees are never hard, unless they were made so.
const CLEAR: f64 = SMOOTH_ANGLE + 6.0;

/// The same as [`DOME`] for rough ground.
const GROUND: f64 = 0.02;

/// Only with this many faces, rough ground would leave too many pieces.
const MANY: usize = 400;

/// Divides faces into groups, and says where a texture is cut within a group.
pub(crate) struct Surface<'a> {
    pub mesh: &'a Mesh,
    /// The group of each face by index.
    pub groups: Vec<u32>,
    pub is_cut: Vec<bool>,
    /// Where the light changes, so that nobody notices a cut.
    is_hard: Vec<bool>,
    /// For each face of rough ground by index, the direction it is seen from as a whole.
    ground: Vec<DVec3>,
    /// Unit normal of each face by index.
    pub normals: Vec<DVec3>,
}

impl<'a> Surface<'a> {
    /// All selected faces in one group, cut only at the seams that are given. Edges sharper than
    /// the angle in degrees are hard, without it those that look hard.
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
            is_hard: vec![false; edges],
            ground: vec![DVec3::ZERO; count],
            normals: vec![DVec3::ZERO; count],
        };
        for f in mesh.faces_of(faces)? {
            surface.groups[f.index()] = 0;
        }
        for f in mesh.faces() {
            surface.normals[f.index()] = mesh.face_normal(f);
        }
        for e in mesh.edges() {
            surface.is_cut[e.index()] = mesh.seam(e) == Seam::Cut;
            surface.is_hard[e.index()] = mesh.seam(e) != Seam::Whole
                && match angle {
                    Some(angle) => mesh.is_sharp(e, angle),
                    // Of a round part with few segments, some edges may look hard and others not
                    None => {
                        mesh.looks_hard(e)
                            && (mesh.look(e) == Look::Hard || mesh.is_sharp(e, CLEAR))
                    }
                };
        }
        if angle.is_none() {
            surface.soften();
        }
        Ok(surface)
    }

    /// Rough surfaces have hard edges everywhere, which start and end at random. To divide them
    /// there would leave thousands of pieces.
    fn soften(&mut self) {
        let faces: Vec<FaceId> = self.faces().collect();
        for shell in self.parts(&faces, |_| true) {
            for up in self.views(&shell) {
                let is_above = |f: FaceId| self.normal(f).dot(up) >= GROUND;
                let is_open = |f: FaceId| self.ground[f.index()] == DVec3::ZERO && is_above(f);
                let parts = self.parts(&shell, is_open).into_iter();
                let rough: Vec<Vec<FaceId>> = parts.filter(|part| self.is_rough(part)).collect();
                for part in rough {
                    part.iter().for_each(|f| self.ground[f.index()] = up);
                    self.keep_hard(&part, 180.0);
                }
            }
            let is_rest = |f: &FaceId| self.ground[f.index()] == DVec3::ZERO;
            let rest: Vec<FaceId> = shell.into_iter().filter(is_rest).collect();
            for limit in [50.0, 65.0, 80.0] {
                if !self.has_loose_ends(&rest) {
                    break;
                }
                self.keep_hard(&rest, limit);
            }
        }
    }

    /// Connected parts of those faces that are wanted.
    fn parts(&self, faces: &[FaceId], is_wanted: impl Fn(FaceId) -> bool) -> Vec<Vec<FaceId>> {
        let mut done = vec![false; self.groups.len()];
        let mut parts = Vec::new();
        for &first in faces.iter().filter(|f| is_wanted(**f)) {
            if std::mem::replace(&mut done[first.index()], true) {
                continue;
            }
            let mut part = vec![first];
            let mut i = 0;
            while let Some(&f) = part.get(i) {
                i += 1;
                for h in self.mesh.face_halves(f) {
                    let next = self.across(h).filter(|f| is_wanted(*f));
                    part.extend(next.filter(|f| !std::mem::replace(&mut done[f.index()], true)));
                }
            }
            parts.push(part);
        }
        parts
    }

    /// Directions from which faces could be ground.
    fn views(&self, faces: &[FaceId]) -> Vec<DVec3> {
        if faces.len() < MANY {
            return Vec::new();
        }
        let area = |f: &FaceId| self.mesh.face_area(*f);
        let largest = faces.iter().max_by(|a, b| area(a).total_cmp(&area(b)));
        let sum: DVec3 = faces.iter().map(|&f| self.mesh.face_area_vector(f)).sum();
        let mut views = vec![
            DVec3::Y,
            DVec3::Z,
            DVec3::X,
            -DVec3::X,
            -DVec3::Z,
            -DVec3::Y,
        ];
        // Ground that is turned has a large bottom, or it is open
        views.extend(largest.map(|&f| -self.normal(f)));
        views.push(sum.normalize_or_zero());
        views.retain(|view| *view != DVec3::ZERO);
        views
    }

    /// Whether faces that are all seen from one side are rough ground: it ends at sharp edges,
    /// unlike one side of a rock, and many hard edges within it do not divide anything or divide
    /// nearly all faces from each other.
    fn is_rough(&self, faces: &[FaceId]) -> bool {
        if faces.len() < MANY {
            return false;
        }
        let mut is_part = vec![false; self.groups.len()];
        faces.iter().for_each(|f| is_part[f.index()] = true);
        let (regions, count) = self.regions(faces, |e| self.is_hard(e));
        let (mut border, mut sharp, mut hard, mut useless) = (0, 0, 0, 0);
        for h in faces.iter().flat_map(|&f| self.mesh.face_halves(f)) {
            let Some(f) = self.mesh.face(h) else { continue };
            match self.across(h).filter(|other| is_part[other.index()]) {
                // Each edge counts twice, once for each side
                Some(other) if self.is_hard(h.edge()) => {
                    hard += 1;
                    useless += usize::from(regions[f.index()] == regions[other.index()]);
                }
                Some(_) => {}
                None => {
                    border += 1;
                    let is_end = self.across(h).is_none() || self.mesh.is_sharp(h.edge(), 50.0);
                    sharp += usize::from(is_end);
                }
            }
        }
        let is_shattered = 2 * count > faces.len();
        let is_useless = 4 * useless > hard && 10 * useless > faces.len();
        2 * sharp > border && (is_shattered || is_useless)
    }

    /// Whether many hard edges end without meeting another one.
    fn has_loose_ends(&self, faces: &[FaceId]) -> bool {
        let halves = faces.iter().flat_map(|&f| self.mesh.face_halves(f));
        let edges: HashSet<EdgeId> = halves.map(|h| h.edge()).collect();
        let mut hard_at: HashMap<VertId, usize> = HashMap::new();
        let mut hard = 0;
        for &e in edges.iter().filter(|e| self.is_hard(**e)) {
            hard += 1;
            for v in self.mesh.edge_verts(e) {
                *hard_at.entry(v).or_default() += 1;
            }
        }
        let ends = hard_at.values().filter(|&&count| count == 1).count();
        ends > 100 && 4 * ends > hard && 20 * ends > faces.len()
    }

    /// Edges within faces stay hard only if they are sharper than an angle, or were made hard.
    /// The border of rough ground stays as it is.
    fn keep_hard(&mut self, faces: &[FaceId], angle: f64) {
        for &f in faces {
            for h in self.mesh.face_halves(f) {
                let is_ground = |f: FaceId| self.ground[f.index()] != DVec3::ZERO;
                let other = self.across(h);
                if other.is_some_and(|other| is_ground(other) == is_ground(f)) {
                    let e = h.edge();
                    self.is_hard[e.index()] &=
                        self.mesh.look(e) == Look::Hard || self.mesh.is_sharp(e, angle);
                }
            }
        }
    }

    /// The parts between edges that divide the surface, by index of the face, and their number.
    fn regions(&self, faces: &[FaceId], divides: impl Fn(EdgeId) -> bool) -> (Vec<u32>, usize) {
        let mut regions = vec![NONE; self.groups.len()];
        let mut count = 0;
        for &first in faces {
            if regions[first.index()] != NONE {
                continue;
            }
            regions[first.index()] = count;
            let mut open = vec![first];
            while let Some(f) = open.pop() {
                for h in self.mesh.face_halves(f).filter(|h| !divides(h.edge())) {
                    if let Some(next) = self.across(h)
                        && regions[next.index()] == NONE
                    {
                        regions[next.index()] = count;
                        open.push(next);
                    }
                }
            }
            count += 1;
        }
        (regions, count as usize)
    }

    /// If there is rough ground among faces, the direction from which it is seen as a whole. It
    /// has to lie flat like a map, even if it is steep in some places.
    pub fn ground<'f>(&self, faces: impl IntoIterator<Item = &'f FaceId>) -> Option<DVec3> {
        let mut views = faces.into_iter().map(|f| self.ground[f.index()]);
        views.find(|view| *view != DVec3::ZERO)
    }

    /// Whether all faces look about in this direction, so that the surface does not cover itself
    /// as seen from there.
    pub fn is_dome<'f>(&self, faces: impl IntoIterator<Item = &'f FaceId>, up: DVec3) -> bool {
        faces.into_iter().all(|&f| {
            let normal = self.normal(f);
            let is_ground = self.ground[f.index()] != DVec3::ZERO;
            normal == DVec3::ZERO || normal.dot(up) >= if is_ground { GROUND } else { DOME }
        })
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
        self.is_hard[e.index()]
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
