//! Measurements and transforms.

use crate::attr::{Domain, NORMAL};
use crate::id::{EdgeId, FaceId};
use crate::mesh::Mesh;
use glam::{DAffine3, DVec3};

/// An axis-aligned box around points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub min: DVec3,
    pub max: DVec3,
}

impl Bounds {
    /// `None` if there are no points.
    pub fn of(points: impl IntoIterator<Item = DVec3>) -> Option<Self> {
        points.into_iter().fold(None, |bounds, p| {
            Some(match bounds {
                None => Bounds { min: p, max: p },
                Some(b) => Bounds {
                    min: b.min.min(p),
                    max: b.max.max(p),
                },
            })
        })
    }

    pub fn union(self, other: Self) -> Self {
        Bounds {
            min: self.min.min(other.min),
            max: self.max.max(other.max),
        }
    }

    pub fn size(self) -> DVec3 {
        self.max - self.min
    }

    pub fn center(self) -> DVec3 {
        (self.min + self.max) / 2.0
    }
}

/// Area vector (see [`Mesh::face_area_vector`]) and centre of the surface of a polygon.
pub(crate) fn polygon_center(points: &[DVec3]) -> (DVec3, DVec3) {
    let origin = points[0];
    let triangles = || {
        points[1..].windows(2).map(|w| {
            let (a, b) = (w[0] - origin, w[1] - origin);
            (a.cross(b) / 2.0, (a + b) / 3.0)
        })
    };
    let area_vector: DVec3 = triangles().map(|t| t.0).sum();
    let normal = area_vector.normalize_or_zero();
    let area = area_vector.length();
    let center = if area > 0.0 {
        // Triangles outside a concave polygon count negatively
        origin + triangles().map(|(v, c)| c * v.dot(normal)).sum::<DVec3>() / area
    } else {
        points.iter().sum::<DVec3>() / points.len() as f64
    };
    (area_vector, center)
}

impl Mesh {
    /// `None` if the mesh has no vertices.
    pub fn bounds(&self) -> Option<Bounds> {
        Bounds::of(self.verts().map(|v| self.point(v)))
    }

    /// Normal scaled by the area. For bent faces both are averages.
    pub fn face_area_vector(&self, f: FaceId) -> DVec3 {
        let mut points = self.face_verts(f).map(|v| self.point(v));
        let (Some(origin), Some(mut last)) = (points.next(), points.next()) else {
            return DVec3::ZERO;
        };
        let mut sum = DVec3::ZERO;
        for p in points {
            sum += (last - origin).cross(p - origin);
            last = p;
        }
        sum / 2.0
    }

    /// Unit normal, zero if the face has no area.
    pub fn face_normal(&self, f: FaceId) -> DVec3 {
        self.face_area_vector(f).normalize_or_zero()
    }

    pub fn face_area(&self, f: FaceId) -> f64 {
        self.face_area_vector(f).length()
    }

    /// Centre of the surface.
    pub fn face_center(&self, f: FaceId) -> DVec3 {
        let points: Vec<DVec3> = self.face_verts(f).map(|v| self.point(v)).collect();
        polygon_center(&points).1
    }

    pub fn edge_length(&self, e: EdgeId) -> f64 {
        let [a, b] = self.edge_verts(e);
        self.point(a).distance(self.point(b))
    }

    /// Surface area.
    pub fn area(&self) -> f64 {
        self.faces().map(|f| self.face_area(f)).sum()
    }

    /// Enclosed volume, negative if the faces point inwards. Only meaningful for closed
    /// meshes.
    pub fn volume(&self) -> f64 {
        let Some(bounds) = self.bounds() else {
            return 0.0;
        };
        let origin = bounds.center();
        self.faces()
            .map(|f| {
                let corner = self.point(self.start(crate::HalfId(self.face_half[f.index()])));
                (corner - origin).dot(self.face_area_vector(f))
            })
            .sum::<f64>()
            / 3.0
    }

    /// Moves all points and stored normals. A mirroring transform also reverses the corner
    /// order, so faces keep pointing outwards.
    pub fn transform(&mut self, transform: &DAffine3) {
        for p in &mut self.points {
            *p = transform.transform_point3(*p);
        }
        for surface in &mut self.surfaces {
            surface.frame = *transform * surface.frame;
        }
        if let Some(normals) = self.attrs_mut(Domain::Corner).get_mut::<DVec3>(NORMAL) {
            let matrix = transform.matrix3.inverse().transpose();
            for n in normals {
                *n = (matrix * *n).normalize_or_zero();
            }
        }
        if transform.matrix3.determinant() < 0.0 {
            self.reverse_faces();
        }
    }

    /// Turns all faces inside out.
    pub fn flip(&mut self) {
        if let Some(normals) = self.attrs_mut(Domain::Corner).get_mut::<DVec3>(NORMAL) {
            for n in normals {
                *n = -*n;
            }
        }
        self.reverse_faces();
    }
}
