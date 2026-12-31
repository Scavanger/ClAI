//! Small steps that several operations have in common.

use crate::attr::{Domain, NORMAL};
use crate::id::{EdgeId, FaceId, HalfId, VertId};
use crate::mesh::Mesh;
use glam::DVec3;

impl Mesh {
    /// Adds a vertex with the tags and attributes of another one.
    pub(crate) fn add_vert_like(&mut self, point: DVec3, like: VertId) -> VertId {
        let v = self.add_vert(point);
        self.vert_attrs.copy(like.index(), v.index());
        self.vert_tags[v.index()] = self.vert_tags[like.index()];
        v
    }

    /// Adds an edge with the tags and attributes of another one. It is not linked yet.
    pub(crate) fn add_edge_like(&mut self, a: VertId, b: VertId, like: Option<EdgeId>) -> HalfId {
        let h = self.push_edge(a, b);
        if let Some(like) = like {
            self.edge_attrs.copy(like.index(), h.edge().index());
            self.edge_tags[h.edge().index()] = self.edge_tags[like.index()];
        }
        h
    }

    /// Adds a face to half-edges that form a closed line. It has the attributes of another
    /// face, but only the given tags.
    pub(crate) fn add_face_on(&mut self, halves: &[HalfId], like: FaceId, tags: u32) -> FaceId {
        let f = FaceId(self.face_half.len() as u32);
        self.face_half.push(halves[0].0);
        self.resize_layers();
        self.face_attrs.copy(like.index(), f.index());
        self.face_tags[f.index()] = tags;
        for (i, &h) in halves.iter().enumerate() {
            self.halves[h.index()].face = f.0;
            self.link(h, halves[(i + 1) % halves.len()]);
        }
        f
    }

    /// Forgets the stored normals of corners, so that they are calculated again.
    pub(crate) fn reset_normals(&mut self, corners: impl IntoIterator<Item = HalfId>) {
        if let Some(normals) = self.attrs_mut(Domain::Corner).get_mut::<DVec3>(NORMAL) {
            for h in corners {
                normals[h.index()] = DVec3::ZERO;
            }
        }
    }

    /// Forgets the stored normals of all faces that touch the vertices.
    pub(crate) fn reset_normals_at(&mut self, verts: &[VertId]) {
        if self.corner_attrs.get::<DVec3>(NORMAL).is_none() {
            return;
        }
        let faces = verts.iter().flat_map(|&v| self.vert_halves(v));
        let faces: Vec<FaceId> = faces.filter_map(|h| self.face(h)).collect();
        let corners: Vec<HalfId> = faces.iter().flat_map(|&f| self.face_halves(f)).collect();
        self.reset_normals(corners);
    }
}
