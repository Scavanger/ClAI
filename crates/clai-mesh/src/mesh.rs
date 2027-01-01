//! The half-edge mesh.

use crate::attr::{Domain, Layers};
use crate::id::{EdgeId, FaceId, HalfId, MAX_SLOTS, NONE, REMOVED, VertId};
use crate::surface::CurvedSurface;
use crate::tags::TagSets;
use glam::DVec3;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Half {
    /// Following half-edge around the face, or along the border if there is no face.
    pub next: u32,
    pub prev: u32,
    /// Vertex where the half-edge starts.
    pub vert: u32,
    pub face: u32,
}

/// A polygon mesh with faces of any size.
///
/// Every edge has two half-edges in opposite directions, so at most two faces meet at an
/// edge. Half-edges without a face form the border of the mesh. A vertex may touch several
/// separate borders, but not several closed surfaces.
///
/// Removing elements leaves gaps, so indices of the remaining elements stay valid until
/// [`Mesh::compact`] is called.
#[derive(Clone, Debug)]
pub struct Mesh {
    pub(crate) points: Vec<DVec3>,
    /// A half-edge that starts at the vertex, one without a face if there is any.
    pub(crate) vert_half: Vec<u32>,
    pub(crate) halves: Vec<Half>,
    pub(crate) face_half: Vec<u32>,
    pub(crate) removed_verts: usize,
    pub(crate) removed_edges: usize,
    pub(crate) removed_faces: usize,
    pub(crate) vert_attrs: Layers,
    pub(crate) corner_attrs: Layers,
    pub(crate) edge_attrs: Layers,
    pub(crate) face_attrs: Layers,
    pub(crate) tag_sets: TagSets,
    /// Index of the tag set of each element.
    pub(crate) vert_tags: Vec<u32>,
    pub(crate) edge_tags: Vec<u32>,
    pub(crate) face_tags: Vec<u32>,
    /// Round surfaces that faces stand for.
    pub(crate) surfaces: Vec<CurvedSurface>,
    /// Index of the round surface of each face, `NONE` for all others.
    pub(crate) face_surfaces: Vec<u32>,
    /// Changes when indices get a new meaning. Selections remember it.
    pub(crate) layout: u64,
}

/// Why [`Mesh::add_face`] refused a face.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AddFaceError {
    #[error("a face needs at least three vertices")]
    TooFewVerts,
    #[error("the face uses a vertex twice")]
    RepeatedVert,
    #[error("vertex {0} is already surrounded by faces")]
    ClosedVert(VertId),
    #[error("the edge between vertices {0} and {1} already has a face on this side")]
    UsedEdge(VertId, VertId),
    /// The face would close the surface around a vertex that other faces still touch.
    #[error("faces that only touch vertex {0} would be cut off")]
    Entangled(VertId),
}

fn new_layout() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Default for Mesh {
    fn default() -> Self {
        Self {
            points: Vec::new(),
            vert_half: Vec::new(),
            halves: Vec::new(),
            face_half: Vec::new(),
            removed_verts: 0,
            removed_edges: 0,
            removed_faces: 0,
            vert_attrs: Layers::default(),
            corner_attrs: Layers::default(),
            edge_attrs: Layers::default(),
            face_attrs: Layers::default(),
            tag_sets: TagSets::default(),
            vert_tags: Vec::new(),
            edge_tags: Vec::new(),
            face_tags: Vec::new(),
            surfaces: Vec::new(),
            face_surfaces: Vec::new(),
            layout: new_layout(),
        }
    }
}

impl Mesh {
    /// A mesh without elements.
    pub fn new() -> Self {
        Self::default()
    }

    pub fn vert_count(&self) -> usize {
        self.vert_half.len() - self.removed_verts
    }

    pub fn edge_count(&self) -> usize {
        self.halves.len() / 2 - self.removed_edges
    }

    pub fn face_count(&self) -> usize {
        self.face_half.len() - self.removed_faces
    }

    /// All vertices in ascending order.
    pub fn verts(&self) -> impl Iterator<Item = VertId> + '_ {
        (0..self.vert_half.len() as u32)
            .map(VertId)
            .filter(|&v| self.has_vert(v))
    }

    /// All edges in ascending order.
    pub fn edges(&self) -> impl Iterator<Item = EdgeId> + '_ {
        (0..self.halves.len() as u32 / 2)
            .map(EdgeId)
            .filter(|&e| self.has_edge(e))
    }

    /// All faces in ascending order.
    pub fn faces(&self) -> impl Iterator<Item = FaceId> + '_ {
        (0..self.face_half.len() as u32)
            .map(FaceId)
            .filter(|&f| self.has_face(f))
    }

    pub fn has_vert(&self, v: VertId) -> bool {
        self.vert_half.get(v.index()).is_some_and(|&h| h != REMOVED)
    }

    pub fn has_edge(&self, e: EdgeId) -> bool {
        self.halves
            .get(e.index() * 2)
            .is_some_and(|h| h.vert != REMOVED)
    }

    pub fn has_face(&self, f: FaceId) -> bool {
        self.face_half.get(f.index()).is_some_and(|&h| h != REMOVED)
    }

    pub fn point(&self, v: VertId) -> DVec3 {
        self.points[v.index()]
    }

    pub fn set_point(&mut self, v: VertId, point: DVec3) {
        self.points[v.index()] = point;
    }

    pub fn attrs(&self, domain: Domain) -> &Layers {
        match domain {
            Domain::Vert => &self.vert_attrs,
            Domain::Corner => &self.corner_attrs,
            Domain::Edge => &self.edge_attrs,
            Domain::Face => &self.face_attrs,
        }
    }

    pub fn attrs_mut(&mut self, domain: Domain) -> &mut Layers {
        match domain {
            Domain::Vert => &mut self.vert_attrs,
            Domain::Corner => &mut self.corner_attrs,
            Domain::Edge => &mut self.edge_attrs,
            Domain::Face => &mut self.face_attrs,
        }
    }

    pub fn next(&self, h: HalfId) -> HalfId {
        HalfId(self.halves[h.index()].next)
    }

    pub fn prev(&self, h: HalfId) -> HalfId {
        HalfId(self.halves[h.index()].prev)
    }

    /// Vertex where the half-edge starts.
    pub fn start(&self, h: HalfId) -> VertId {
        VertId(self.halves[h.index()].vert)
    }

    /// Vertex where the half-edge ends.
    pub fn end(&self, h: HalfId) -> VertId {
        self.start(h.twin())
    }

    /// Face to the left of the half-edge, `None` on the border.
    pub fn face(&self, h: HalfId) -> Option<FaceId> {
        let face = self.halves[h.index()].face;
        (face != NONE).then_some(FaceId(face))
    }

    pub fn edge_verts(&self, e: EdgeId) -> [VertId; 2] {
        e.halves().map(|h| self.start(h))
    }

    /// The faces on both sides of an edge.
    pub fn edge_faces(&self, e: EdgeId) -> [Option<FaceId>; 2] {
        e.halves().map(|h| self.face(h))
    }

    /// Whether the edge has a face on one side only.
    pub fn is_border(&self, e: EdgeId) -> bool {
        self.edge_faces(e).contains(&None)
    }

    /// Whether the mesh has faces and no border.
    pub fn is_closed(&self) -> bool {
        self.face_count() > 0 && self.edges().all(|e| !self.is_border(e))
    }

    /// The half-edges of a face in counter-clockwise order.
    pub fn face_halves(&self, f: FaceId) -> impl Iterator<Item = HalfId> + '_ {
        let first = HalfId(self.face_half[f.index()]);
        self.cycle(first, |mesh, h| mesh.next(h))
    }

    /// The corners of a face in counter-clockwise order.
    pub fn face_verts(&self, f: FaceId) -> impl Iterator<Item = VertId> + '_ {
        self.face_halves(f).map(|h| self.start(h))
    }

    /// The half-edges that start at a vertex.
    pub fn vert_halves(&self, v: VertId) -> impl Iterator<Item = HalfId> + '_ {
        let first = self.vert_half[v.index()];
        (first != NONE)
            .then(|| self.cycle(HalfId(first), |mesh, h| mesh.next(h.twin())))
            .into_iter()
            .flatten()
    }

    /// The half-edge from `a` to `b`, if there is such an edge.
    pub fn half_between(&self, a: VertId, b: VertId) -> Option<HalfId> {
        self.vert_halves(a).find(|&h| self.end(h) == b)
    }

    pub(crate) fn cycle(
        &self,
        first: HalfId,
        step: impl Fn(&Self, HalfId) -> HalfId,
    ) -> impl Iterator<Item = HalfId> {
        let mut current = Some(first);
        std::iter::from_fn(move || {
            let h = current?;
            let next = step(self, h);
            current = (next != first).then_some(next);
            Some(h)
        })
    }

    /// Adds a vertex without edges.
    ///
    /// # Panics
    /// If the mesh is full, at more than four billion vertices.
    pub fn add_vert(&mut self, point: DVec3) -> VertId {
        assert!(self.points.len() < MAX_SLOTS, "too many vertices");
        self.points.push(point);
        self.vert_half.push(NONE);
        self.resize_layers();
        VertId(self.points.len() as u32 - 1)
    }

    /// Adds a face with corners in counter-clockwise order and connects it to its
    /// neighbours. On an error the mesh stays unchanged.
    pub fn add_face(&mut self, verts: &[VertId]) -> Result<FaceId, AddFaceError> {
        let n = verts.len();
        if n < 3 {
            return Err(AddFaceError::TooFewVerts);
        }
        let mut sorted = verts.to_vec();
        sorted.sort_unstable();
        if sorted.windows(2).any(|w| w[0] == w[1]) {
            return Err(AddFaceError::RepeatedVert);
        }

        let mut edges: Vec<Option<HalfId>> = Vec::with_capacity(n);
        for i in 0..n {
            let (a, b) = (verts[i], verts[(i + 1) % n]);
            let half = self.vert_half[a.index()];
            if half != NONE && self.face(HalfId(half)).is_some() {
                return Err(AddFaceError::ClosedVert(a));
            }
            let existing = self.half_between(a, b);
            if existing.is_some_and(|h| self.face(h).is_some()) {
                return Err(AddFaceError::UsedEdge(a, b));
            }
            edges.push(existing);
        }

        // Where two existing edges meet that do not follow each other yet, the faces between
        // them move to another gap of the vertex. Links are only collected here.
        let mut links = Vec::with_capacity(3 * n);
        for i in 0..n {
            let (Some(into), Some(out)) = (edges[i], edges[(i + 1) % n]) else {
                continue;
            };
            if self.next(into) == out {
                continue;
            }
            // The other end of the faces that `out` belongs to
            let mut gap = self.next(out.twin()).twin();
            while self.face(gap).is_some() {
                gap = self.next(gap).twin();
            }
            if gap == into {
                // The new face would close them, but the vertex has other faces as well
                return Err(AddFaceError::Entangled(verts[(i + 1) % n]));
            }
            links.push((gap, self.next(into)));
            links.push((self.prev(out), self.next(gap)));
            links.push((into, out));
        }

        let is_new: Vec<bool> = edges.iter().map(Option::is_none).collect();
        let halves: Vec<HalfId> = (0..n)
            .map(|i| edges[i].unwrap_or_else(|| self.push_edge(verts[i], verts[(i + 1) % n])))
            .collect();
        assert!(self.face_half.len() < MAX_SLOTS, "too many faces");
        let face = FaceId(self.face_half.len() as u32);
        self.face_half.push(halves[0].0);
        self.resize_layers();

        for i in 0..n {
            let j = (i + 1) % n;
            let (into, out, v) = (halves[i], halves[j], verts[j]);
            let (outer_in, outer_out) = (out.twin(), into.twin());
            match (is_new[i], is_new[j]) {
                (false, false) => {}
                (true, false) => {
                    links.push((self.prev(out), outer_out));
                    links.push((into, out));
                }
                (false, true) => {
                    links.push((outer_in, self.next(into)));
                    links.push((into, out));
                }
                (true, true) => {
                    let start = self.vert_half[v.index()];
                    if start == NONE {
                        links.push((outer_in, outer_out));
                    } else {
                        links.push((self.prev(HalfId(start)), outer_out));
                        links.push((outer_in, HalfId(start)));
                    }
                    links.push((into, out));
                }
            }
        }
        for (from, to) in links {
            self.link(from, to);
        }
        for (&h, &v) in halves.iter().zip(verts) {
            self.halves[h.index()].face = face.0;
            if self.vert_half[v.index()] == NONE {
                self.vert_half[v.index()] = h.0;
            }
        }
        for &v in verts {
            self.prefer_border(v);
        }
        Ok(face)
    }

    /// Removes faces together with the edges and vertices that only they used.
    pub fn remove_faces(&mut self, faces: impl IntoIterator<Item = FaceId>) {
        let mut touched = Vec::new();
        for f in faces {
            if !self.has_face(f) {
                continue;
            }
            let halves: Vec<HalfId> = self.face_halves(f).collect();
            for &h in &halves {
                self.halves[h.index()].face = NONE;
                touched.push(self.start(h));
            }
            self.face_half[f.index()] = REMOVED;
            self.removed_faces += 1;
            for h in halves {
                if self.face(h.twin()).is_none() {
                    self.remove_edge(h.edge());
                }
            }
        }
        touched.sort_unstable();
        touched.dedup();
        for v in touched {
            if self.vert_half[v.index()] == NONE {
                self.vert_half[v.index()] = REMOVED;
                self.removed_verts += 1;
            } else {
                self.prefer_border(v);
            }
        }
    }

    /// Used memory in bytes, without small parts of constant size.
    pub fn byte_size(&self) -> usize {
        let layers = [
            &self.vert_attrs,
            &self.corner_attrs,
            &self.edge_attrs,
            &self.face_attrs,
        ];
        let numbers = self.vert_half.len()
            + self.face_half.len()
            + self.vert_tags.len()
            + self.edge_tags.len()
            + self.face_tags.len()
            + self.face_surfaces.len();
        size_of_val(&self.points[..])
            + size_of_val(&self.halves[..])
            + numbers * size_of::<u32>()
            + layers.iter().map(|l| l.byte_size()).sum::<usize>()
    }

    /// Whether elements were removed since the mesh was built or compacted.
    pub fn has_gaps(&self) -> bool {
        self.removed_verts + self.removed_edges + self.removed_faces > 0
    }

    /// Closes the gaps left by removed elements. All indices become invalid.
    pub fn compact(&mut self) {
        if !self.has_gaps() {
            return;
        }
        let verts: Vec<u32> = self.verts().map(|v| v.0).collect();
        let halves: Vec<u32> = self.edges().flat_map(|e| e.halves()).map(|h| h.0).collect();
        let edges: Vec<u32> = self.edges().map(|e| e.0).collect();
        let faces: Vec<u32> = self.faces().map(|f| f.0).collect();

        // From old to new indices, NONE stays NONE
        let invert = |kept: &[u32], slots: usize| {
            let mut map = vec![NONE; slots];
            for (new, &old) in kept.iter().enumerate() {
                map[old as usize] = new as u32;
            }
            move |old: u32| if old == NONE { NONE } else { map[old as usize] }
        };
        let new_vert = invert(&verts, self.points.len());
        let new_half = invert(&halves, self.halves.len());
        let new_face = invert(&faces, self.face_half.len());

        self.points = verts.iter().map(|&v| self.points[v as usize]).collect();
        self.vert_half = verts
            .iter()
            .map(|&v| new_half(self.vert_half[v as usize]))
            .collect();
        self.halves = halves
            .iter()
            .map(|&h| {
                let half = self.halves[h as usize];
                Half {
                    next: new_half(half.next),
                    prev: new_half(half.prev),
                    vert: new_vert(half.vert),
                    face: new_face(half.face),
                }
            })
            .collect();
        self.face_half = faces
            .iter()
            .map(|&f| new_half(self.face_half[f as usize]))
            .collect();
        self.vert_attrs.gather(&verts);
        self.corner_attrs.gather(&halves);
        self.edge_attrs.gather(&edges);
        self.face_attrs.gather(&faces);
        let gather = |list: &mut Vec<u32>, kept: &[u32]| {
            *list = kept.iter().map(|&i| list[i as usize]).collect();
        };
        gather(&mut self.vert_tags, &verts);
        gather(&mut self.edge_tags, &edges);
        gather(&mut self.face_tags, &faces);
        gather(&mut self.face_surfaces, &faces);
        self.compact_surfaces();
        self.layout = new_layout();
        self.removed_verts = 0;
        self.removed_edges = 0;
        self.removed_faces = 0;
    }

    /// Reverses the corner order of all faces. Corner attributes stay at their vertices.
    pub(crate) fn reverse_faces(&mut self) {
        let old = self.halves.clone();
        for (i, half) in self.halves.iter_mut().enumerate() {
            if half.vert != REMOVED {
                half.vert = old[i ^ 1].vert;
                (half.next, half.prev) = (half.prev, half.next);
            }
        }
        for h in &mut self.vert_half {
            if *h < REMOVED {
                *h = old[*h as usize].prev;
            }
        }
        // The half-edge that starts at a corner is now the former previous one
        let sources: Vec<u32> = old
            .iter()
            .enumerate()
            .map(|(i, half)| match half.vert {
                REMOVED => i as u32,
                _ => half.next,
            })
            .collect();
        self.corner_attrs.gather(&sources);
    }

    pub(crate) fn link(&mut self, from: HalfId, to: HalfId) {
        self.halves[from.index()].next = to.0;
        self.halves[to.index()].prev = from.0;
    }

    pub(crate) fn push_edge(&mut self, a: VertId, b: VertId) -> HalfId {
        assert!(self.halves.len() + 2 < MAX_SLOTS, "too many edges");
        let h = HalfId(self.halves.len() as u32);
        for vert in [a, b] {
            self.halves.push(Half {
                next: NONE,
                prev: NONE,
                vert: vert.0,
                face: NONE,
            });
        }
        self.resize_layers();
        h
    }

    /// Adds entries for new elements to the attribute layers and tag lists.
    pub(crate) fn resize_layers(&mut self) {
        let (verts, halves, faces) = (self.points.len(), self.halves.len(), self.face_half.len());
        self.vert_attrs.resize(verts);
        self.corner_attrs.resize(halves);
        self.edge_attrs.resize(halves / 2);
        self.face_attrs.resize(faces);
        self.vert_tags.resize(verts, 0);
        self.edge_tags.resize(halves / 2, 0);
        self.face_tags.resize(faces, 0);
        self.face_surfaces.resize(faces, NONE);
    }

    /// Unlinks an edge that has no faces. Its vertices may end up without edges.
    fn remove_edge(&mut self, e: EdgeId) {
        for h in e.halves() {
            let v = self.start(h);
            let after = self.next(h.twin());
            if self.vert_half[v.index()] == h.0 {
                self.vert_half[v.index()] = if after == h { NONE } else { after.0 };
            }
        }
        let [a, b] = e.halves();
        let (before_a, after_a) = (self.prev(a), self.next(a));
        let (before_b, after_b) = (self.prev(b), self.next(b));
        self.link(before_a, after_b);
        self.link(before_b, after_a);
        for h in [a, b] {
            self.halves[h.index()].vert = REMOVED;
        }
        self.removed_edges += 1;
    }

    /// Lets the vertex refer to a half-edge without a face, if it has one.
    pub(crate) fn prefer_border(&mut self, v: VertId) {
        let border = self.vert_halves(v).find(|&h| self.face(h).is_none());
        if let Some(h) = border {
            self.vert_half[v.index()] = h.0;
        }
    }
}
