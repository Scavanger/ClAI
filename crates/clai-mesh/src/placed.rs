//! A mesh seen through a transform, for measuring in scene coordinates.

use crate::geometry::polygon_center;
use crate::id::{EdgeId, FaceId, VertId};
use crate::mesh::Mesh;
use crate::select::Element;
use glam::{DAffine3, DVec3};

pub(crate) struct Placed<'a> {
    mesh: &'a Mesh,
    transform: &'a DAffine3,
    /// Mirroring turns the calculated normals around.
    side: f64,
}

/// Size, place and direction of one element.
pub(crate) struct Part {
    /// Area of a face, length of an edge, zero for a vertex.
    pub size: f64,
    pub center: DVec3,
    /// Area vector of a face. For other elements the sum of the normals next to them.
    pub normal: DVec3,
}

impl Part {
    /// Unit normal, `None` if the normals next to the element cancel each other out.
    pub fn direction(&self, element: Element) -> Option<DVec3> {
        let is_noise = element != Element::Face && self.normal.length() < 1e-9;
        self.normal.try_normalize().filter(|_| !is_noise)
    }
}

impl<'a> Placed<'a> {
    pub fn new(mesh: &'a Mesh, transform: &'a DAffine3) -> Self {
        Self {
            mesh,
            transform,
            side: transform.matrix3.determinant().signum(),
        }
    }

    pub fn point(&self, v: VertId) -> DVec3 {
        self.transform.transform_point3(self.mesh.point(v))
    }

    /// Area vector and centre of a face.
    pub fn face(&self, f: FaceId) -> (DVec3, DVec3) {
        let points: Vec<DVec3> = self.mesh.face_verts(f).map(|v| self.point(v)).collect();
        let (area_vector, center) = polygon_center(&points);
        (area_vector * self.side, center)
    }

    /// Unit normal, zero if the face has no area.
    pub fn face_normal(&self, f: FaceId) -> DVec3 {
        self.face(f).0.normalize_or_zero()
    }

    pub fn part(&self, element: Element, id: usize) -> Part {
        let id = id as u32;
        match element {
            Element::Face => {
                let (normal, center) = self.face(FaceId(id));
                Part {
                    size: normal.length(),
                    center,
                    normal,
                }
            }
            Element::Edge => {
                let e = EdgeId(id);
                let [a, b] = self.mesh.edge_verts(e).map(|v| self.point(v));
                let faces = self.mesh.edge_faces(e).into_iter().flatten();
                Part {
                    size: a.distance(b),
                    center: (a + b) / 2.0,
                    normal: faces.map(|f| self.face_normal(f)).sum(),
                }
            }
            Element::Vert => {
                let v = VertId(id);
                let faces = self.mesh.vert_halves(v).filter_map(|h| self.mesh.face(h));
                Part {
                    size: 0.0,
                    center: self.point(v),
                    normal: faces.map(|f| self.face_normal(f)).sum(),
                }
            }
        }
    }

    pub fn points(&self, element: Element, id: usize) -> Vec<DVec3> {
        let id = id as u32;
        match element {
            Element::Face => {
                let verts = self.mesh.face_verts(FaceId(id));
                verts.map(|v| self.point(v)).collect()
            }
            Element::Edge => {
                let verts = self.mesh.edge_verts(EdgeId(id));
                verts.map(|v| self.point(v)).to_vec()
            }
            Element::Vert => vec![self.point(VertId(id))],
        }
    }

    /// The triangles of a face.
    pub fn triangles(&self, f: FaceId) -> impl Iterator<Item = [DVec3; 3]> {
        let triangles = self.mesh.triangulate(f).into_iter();
        triangles.map(|t| t.map(|h| self.point(self.mesh.start(h))))
    }
}
