//! The exact surfaces that faces stand for.
//!
//! The side of a cylinder consists of flat faces, but they stand for a round surface. Basic
//! shapes note it down, and operations keep it as long as it is true.

use crate::id::{FaceId, NONE};
use crate::mesh::Mesh;
use crate::select::{Element, Selection, SelectionError};
use glam::{DAffine3, DMat3, DVec2, DVec3, dvec3};
use std::f64::consts::TAU;

/// The surface of a face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Surface {
    Plane { point: DVec3, normal: DVec3 },
    Curved(CurvedSurface),
}

/// A round surface as a simple shape and the way from there into the mesh.
///
/// The transform may contain any scale, so that a surface survives everything that happens to a
/// whole object. A cylinder can therefore be oval.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CurvedSurface {
    pub kind: SurfaceKind,
    pub frame: DAffine3,
}

/// A shape around the Y axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SurfaceKind {
    /// Radius 1.
    Cylinder,
    /// Tip at the origin. The radius is the same as Y, which is positive.
    Cone,
    /// Radius 1 around the origin.
    Sphere,
    /// A ring of radius 1 around the origin. The number is the radius of its tube.
    Torus(f64),
}

/// Measures the distance from a surface in the units of its simple shape.
struct Gauge {
    kind: SurfaceKind,
    inverse: DAffine3,
}

/// Distances from a surface that are only rounding.
const SLACK: f64 = 1e-7;

/// Steps along the sides of a triangle when its distance from a surface is measured.
const STEPS: u32 = 4;

impl CurvedSurface {
    /// The cylinder or cone that a line around the Y axis describes. Takes the radius and the
    /// height of both ends, which must not have the same height.
    pub(crate) fn around_y(low: DVec2, high: DVec2) -> Self {
        if low.x == high.x {
            return Self {
                kind: SurfaceKind::Cylinder,
                frame: DAffine3::from_scale(dvec3(low.x, 1.0, low.x)),
            };
        }
        // From the tip, where the radius would be zero, to the wide end
        let wide = if low.x > high.x { low } else { high };
        let length = wide.x * (high.y - low.y) / (high.x - low.x);
        let scale = DMat3::from_diagonal(dvec3(wide.x, length, wide.x));
        let tip = dvec3(0.0, wide.y - length, 0.0);
        Self {
            kind: SurfaceKind::Cone,
            frame: DAffine3::from_mat3_translation(scale, tip),
        }
    }

    /// Whether the transform can be reversed.
    pub(crate) fn is_valid(&self) -> bool {
        let has_kind = match self.kind {
            SurfaceKind::Torus(tube) => tube.is_finite() && tube > 0.0,
            _ => true,
        };
        has_kind && self.frame.is_finite() && self.frame.inverse().is_finite()
    }

    /// Whether both describe the same shape in the same place, as after a turn of a cylinder
    /// around its axis.
    fn is_same(&self, other: &Self) -> bool {
        let gauge = self.gauge();
        let is_same_kind = match (self.kind, other.kind) {
            (SurfaceKind::Torus(a), SurfaceKind::Torus(b)) => (a - b).abs() <= SLACK,
            (a, b) => a == b,
        };
        let angle = |i: i32, count: i32| (TAU * f64::from(i) / f64::from(count)).sin_cos();
        // More points than are needed to tell these shapes apart
        let mut points = (0..8 * 5).map(|i| {
            let ((x, z), (sin, cos)) = (angle(i % 8, 8), angle(i / 8, 5));
            let (radius, y) = match other.kind {
                SurfaceKind::Cylinder => (1.0, sin),
                SurfaceKind::Cone => (2.0 + sin, 2.0 + sin),
                SurfaceKind::Sphere => (cos, sin),
                SurfaceKind::Torus(tube) => (1.0 + tube * cos, tube * sin),
            };
            other
                .frame
                .transform_point3(dvec3(radius * x, y, radius * z))
        });
        is_same_kind && points.all(|p| gauge.distance(p).abs() <= SLACK)
    }

    fn gauge(&self) -> Gauge {
        Gauge {
            kind: self.kind,
            inverse: self.frame.inverse(),
        }
    }
}

impl Gauge {
    fn distance(&self, point: DVec3) -> f64 {
        let p = self.inverse.transform_point3(point);
        let around = p.x.hypot(p.z);
        match self.kind {
            SurfaceKind::Cylinder => around - 1.0,
            SurfaceKind::Cone => around - p.y,
            SurfaceKind::Sphere => p.length() - 1.0,
            SurfaceKind::Torus(tube) => (around - 1.0).hypot(p.y) - tube,
        }
    }

    /// The smallest and largest distance of a face. Its middle is farther away than its corners.
    fn range(&self, mesh: &Mesh, f: FaceId) -> [f64; 2] {
        let mut range = [f64::INFINITY, f64::NEG_INFINITY];
        for triangle in mesh.triangulate(f) {
            let [a, b, c] = triangle.map(|h| mesh.point(mesh.start(h)));
            for i in 0..=STEPS {
                for j in 0..=STEPS - i {
                    let [u, v] = [i, j].map(|step| f64::from(step) / f64::from(STEPS));
                    let distance = self.distance(a + (b - a) * u + (c - a) * v);
                    range = [range[0].min(distance), range[1].max(distance)];
                }
            }
        }
        range
    }

    /// Whether all corners of a face are as close to the surface as another face.
    fn is_within(&self, mesh: &Mesh, f: FaceId, [low, high]: [f64; 2]) -> bool {
        // The extremes are between the measured points
        let slack = 0.1 * (high - low) + SLACK;
        let mut distances = mesh.face_verts(f).map(|v| self.distance(mesh.point(v)));
        distances.all(|d| d >= low - slack && d <= high + slack)
    }
}

impl Mesh {
    /// The surface that a face stands for: the one it was made for, otherwise its plane. `None`
    /// if the face is bent and nothing is known about it.
    pub fn surface(&self, f: FaceId) -> Option<Surface> {
        if let Some(surface) = self.surfaces.get(self.face_surfaces[f.index()] as usize) {
            return Some(Surface::Curved(*surface));
        }
        let (point, normal) = (self.face_center(f), self.face_normal(f));
        (self.unevenness(f) <= 1e-6).then_some(Surface::Plane { point, normal })
    }

    /// The largest distance of a corner from the plane of its face, relative to the size of the
    /// face. Infinite if it has no area.
    pub(crate) fn unevenness(&self, f: FaceId) -> f64 {
        let (point, normal) = (self.face_center(f), self.face_normal(f));
        if normal == DVec3::ZERO {
            return f64::INFINITY;
        }
        let offsets = self.face_verts(f).map(|v| self.point(v) - point);
        let (height, size) = offsets.fold((0.0, 0.0), |(height, size): (f64, f64), offset| {
            (
                height.max(offset.dot(normal).abs()),
                size.max(offset.length()),
            )
        });
        height / size
    }

    /// Notes down which round surface faces stand for.
    pub fn set_surface(
        &mut self,
        faces: &Selection,
        surface: CurvedSurface,
    ) -> Result<(), SelectionError> {
        faces.check_element(self, Element::Face)?;
        let index = self.add_surface(surface);
        let ids: Vec<usize> = self.existing(faces).collect();
        for id in ids {
            self.face_surfaces[id] = index;
        }
        Ok(())
    }

    /// Returns the index of the surface, `NONE` if it is flat or too small.
    fn add_surface(&mut self, surface: CurvedSurface) -> u32 {
        if !surface.is_valid() {
            return NONE;
        }
        self.surfaces.push(surface);
        self.surfaces.len() as u32 - 1
    }

    /// Lets the surfaces of faces move with them if all of their vertices are marked.
    pub(crate) fn move_surfaces(&mut self, is_moved: &[bool], motion: &DAffine3) {
        let mut moved = vec![None; self.surfaces.len()];
        let faces: Vec<FaceId> = self.faces().collect();
        for f in faces {
            let old = self.face_surfaces[f.index()];
            if old != NONE && self.face_verts(f).all(|v| is_moved[v.index()]) {
                let new = match moved[old as usize] {
                    Some(new) => new,
                    None => {
                        let surface = self.surfaces[old as usize];
                        self.add_surface(CurvedSurface {
                            frame: *motion * surface.frame,
                            ..surface
                        })
                    }
                };
                moved[old as usize] = Some(new);
                self.face_surfaces[f.index()] = new;
            }
        }
    }

    /// Gives faces that were copied with a transform the surfaces of the old ones. Each pair
    /// has the new and the old face.
    pub(crate) fn copy_surfaces(
        &mut self,
        faces: &[(FaceId, FaceId)],
        before: &Mesh,
        place: &DAffine3,
    ) {
        let mut copied = vec![None; before.surfaces.len()];
        for &(f, like) in faces {
            let old = before.face_surfaces[like.index()];
            let Some(surface) = before.surfaces.get(old as usize) else {
                continue;
            };
            let new = copied[old as usize].unwrap_or_else(|| {
                let moved = CurvedSurface {
                    frame: *place * surface.frame,
                    ..*surface
                };
                match surface.is_same(&moved) {
                    true => old,
                    false => self.add_surface(moved),
                }
            });
            copied[old as usize] = Some(new);
            self.face_surfaces[f.index()] = new;
        }
    }

    /// Forgets the surfaces of faces that an operation has moved away from them.
    pub(crate) fn check_surfaces(&mut self, before: &Mesh) {
        if self.surfaces.is_empty() {
            return;
        }
        let gauges: Vec<Gauge> = self.surfaces.iter().map(CurvedSurface::gauge).collect();
        let is_wrong = |&f: &FaceId| {
            let surface = self.face_surfaces[f.index()];
            // New faces are parts of others, or the operation has checked them
            let is_old =
                surface != NONE && before.has_face(f) && before.face_surfaces[f.index()] == surface;
            if !is_old {
                return false;
            }
            let places = self.face_verts(f).map(|v| (v, self.point(v)));
            if places.eq(before.face_verts(f).map(|v| (v, before.point(v)))) {
                return false;
            }
            let gauge = &gauges[surface as usize];
            !gauge.is_within(self, f, gauge.range(before, f))
        };
        let wrong: Vec<FaceId> = self.faces().filter(is_wrong).collect();
        for f in wrong {
            self.face_surfaces[f.index()] = NONE;
        }
    }

    /// Gives a new face the surface of an old one if it lies there as well.
    pub(crate) fn inherit_surface(&mut self, f: FaceId, before: &Mesh, like: FaceId) {
        let index = before.face_surfaces[like.index()];
        if let Some(surface) = before.surfaces.get(index as usize) {
            let gauge = surface.gauge();
            if gauge.is_within(self, f, gauge.range(before, like)) {
                self.face_surfaces[f.index()] = index;
            }
        }
    }

    /// Removes surfaces that no face uses any more.
    pub(crate) fn compact_surfaces(&mut self) {
        let mut new = vec![NONE; self.surfaces.len()];
        let mut kept = Vec::new();
        for index in self
            .face_surfaces
            .iter_mut()
            .filter(|index| **index != NONE)
        {
            let old = *index as usize;
            if new[old] == NONE {
                new[old] = kept.len() as u32;
                kept.push(self.surfaces[old]);
            }
            *index = new[old];
        }
        self.surfaces = kept;
    }
}
