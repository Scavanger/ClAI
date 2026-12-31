//! Splitting faces into triangles.

use crate::id::{FaceId, HalfId};
use crate::mesh::Mesh;
use glam::{DVec2, DVec3};

impl Mesh {
    /// Splits a face into triangles without changing the mesh. Each triangle lists three
    /// corners of the face in the same direction.
    pub fn triangulate(&self, f: FaceId) -> Vec<[HalfId; 3]> {
        let corners: Vec<HalfId> = self.face_halves(f).collect();
        let points: Vec<DVec3> = corners.iter().map(|&h| self.point(self.start(h))).collect();
        let triangles = match points.len() {
            3 => vec![[0, 1, 2]],
            4 => split_quad(&points, self.face_normal(f)),
            _ => clip_ears(&points, self.face_normal(f)),
        };
        triangles
            .into_iter()
            .map(|triangle| triangle.map(|i| corners[i]))
            .collect()
    }
}

/// Uses the shorter diagonal unless it lies outside the quad.
fn split_quad(p: &[DVec3], normal: DVec3) -> Vec<[usize; 3]> {
    let options = [[[0, 1, 2], [0, 2, 3]], [[1, 2, 3], [1, 3, 0]]];
    let is_inside = |triangles: &[[usize; 3]; 2]| {
        triangles
            .iter()
            .all(|&[a, b, c]| (p[b] - p[a]).cross(p[c] - p[a]).dot(normal) > 0.0)
    };
    let lengths = [p[0].distance_squared(p[2]), p[1].distance_squared(p[3])];
    let second = match options.each_ref().map(is_inside) {
        [true, false] => false,
        [false, true] => true,
        _ => lengths[1] < lengths[0],
    };
    options[usize::from(second)].to_vec()
}

fn cross(a: DVec2, b: DVec2, c: DVec2) -> f64 {
    (b - a).perp_dot(c - a)
}

fn clip_ears(points: &[DVec3], normal: DVec3) -> Vec<[usize; 3]> {
    let right = normal.any_orthonormal_vector();
    let up = normal.cross(right);
    let flat: Vec<DVec2> = points
        .iter()
        .map(|p| DVec2::new((p - points[0]).dot(right), (p - points[0]).dot(up)))
        .collect();

    let mut rest: Vec<usize> = (0..points.len()).collect();
    let mut triangles = Vec::with_capacity(points.len() - 2);
    let mut i = 0;
    let mut skipped = 0;
    while rest.len() > 3 {
        let n = rest.len();
        let corner = [rest[(i + n - 1) % n], rest[i % n], rest[(i + 1) % n]];
        // After a full round without an ear the polygon is degenerate, then anything goes
        if skipped >= n || is_ear(corner, &rest, &flat) {
            triangles.push(corner);
            rest.remove(i % n);
            // Continuing behind the next corner avoids a fan of thin triangles
            i = i % n + 1;
            skipped = 0;
        } else {
            i += 1;
            skipped += 1;
        }
    }
    triangles.push([rest[0], rest[1], rest[2]]);
    triangles
}

/// Whether the triangle lies inside the polygon and contains none of its other corners.
fn is_ear([a, b, c]: [usize; 3], rest: &[usize], flat: &[DVec2]) -> bool {
    let [pa, pb, pc] = [a, b, c].map(|i| flat[i]);
    if cross(pa, pb, pc) <= 0.0 {
        return false;
    }
    rest.iter().all(|&i| {
        let p = flat[i];
        // Corners at the same place occur where a hole is connected to the outline
        [pa, pb, pc].contains(&p)
            || cross(pa, pb, p) < 0.0
            || cross(pb, pc, p) < 0.0
            || cross(pc, pa, p) < 0.0
    })
}
