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
    /// face, but only the given tags and no round surface.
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

    /// Inserts a vertex into an edge, at `t` between the start and the end of the half-edge.
    /// Returns it and the half-edge from there to the end. The given one ends there now.
    pub(crate) fn split_edge(&mut self, h: HalfId, t: f64) -> (VertId, HalfId) {
        let twin = h.twin();
        let (a, b) = (self.start(h), self.end(h));
        let (after, back) = (self.next(h), self.next(twin));
        let middle = self.add_vert(self.point(a).lerp(self.point(b), t));
        self.vert_attrs
            .mix([a.index(), b.index()], t, middle.index());
        let tags = [a, b].map(|v| self.vert_tags[v.index()]);
        self.vert_tags[middle.index()] = self.tag_sets.common(tags[0], tags[1]);

        let rest = self.add_edge_like(middle, b, Some(h.edge()));
        self.halves[rest.index()].face = self.halves[h.index()].face;
        self.halves[rest.twin().index()].face = self.halves[twin.index()].face;
        self.halves[twin.index()].vert = middle.0;
        self.corner_attrs
            .mix([h.index(), after.index()], t, rest.index());
        self.corner_attrs.copy(twin.index(), rest.twin().index());
        self.corner_attrs
            .mix([back.index(), twin.index()], t, twin.index());
        let before = self.prev(twin);
        self.link(rest, after);
        self.link(h, rest);
        self.link(before, rest.twin());
        self.link(rest.twin(), twin);
        if self.vert_half[b.index()] == twin.0 {
            self.vert_half[b.index()] = rest.twin().0;
        }
        self.vert_half[middle.index()] = rest.0;
        self.prefer_border(middle);
        (middle, rest)
    }

    /// Splits one of the faces by an edge between two of its vertices and adds the new face to
    /// the list. Returns `None` if no face has both without an edge between them.
    pub(crate) fn connect(
        &mut self,
        faces: &mut Vec<FaceId>,
        a: VertId,
        b: VertId,
    ) -> Option<EdgeId> {
        let corner = |f: FaceId, v: VertId| self.face_halves(f).find(|&h| self.start(h) == v);
        let (face, at_a, at_b) = faces.iter().find_map(|&f| {
            let (at_a, at_b) = (corner(f, a)?, corner(f, b)?);
            let is_side = self.next(at_a) == at_b || self.next(at_b) == at_a;
            (a != b && !is_side).then_some((f, at_a, at_b))
        })?;
        // Two edges must not connect the same vertices
        if let Some(other) = self.half_between(a, b) {
            self.split_edge(other, 0.5);
        }
        let edge = self.add_edge_like(a, b, None);
        let (before_a, before_b) = (self.prev(at_a), self.prev(at_b));
        self.corner_attrs.copy(at_a.index(), edge.index());
        self.corner_attrs.copy(at_b.index(), edge.twin().index());
        self.link(before_a, edge);
        self.link(edge, at_b);
        self.link(before_b, edge.twin());
        self.link(edge.twin(), at_a);
        self.halves[edge.index()].face = face.0;
        self.face_half[face.index()] = edge.0;

        let part: Vec<HalfId> = self.cycle(edge.twin(), Self::next).collect();
        let new = self.add_face_on(&part, face, self.face_tags[face.index()]);
        self.face_surfaces[new.index()] = self.face_surfaces[face.index()];
        faces.push(new);
        Some(edge.edge())
    }

    /// Forgets what the corners of a new surface have from its neighbours and what does not fit:
    /// normals and texture coordinates.
    pub(crate) fn reset_corners(&mut self, corners: &[HalfId]) {
        self.reset_normals(corners.iter().copied());
        self.unset_uvs(corners);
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
