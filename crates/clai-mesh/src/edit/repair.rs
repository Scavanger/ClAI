//! Removing faults that have only one sensible solution.

use super::EditError;
use super::draft::{Draft, DraftCorner, DraftFace};
use super::join::{Cells, root};
use crate::attr::{Domain, NORMAL};
use crate::id::{EdgeId, FaceId, HalfId, REMOVED, VertId};
use crate::lint::{NO_LENGTH, SAME_PLACE};
use crate::mesh::Mesh;
use crate::select::Selection;
use glam::DVec3;
use std::collections::{HashMap, HashSet};
use std::ops::AddAssign;

/// How many faults were removed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Repaired {
    /// Vertices without faces.
    pub loose: usize,
    /// Edges that are connected now.
    pub seams: usize,
    /// Faces that look to the other side now.
    pub turned: usize,
    /// Faces of complete copies in the same place.
    pub copies: usize,
    /// Faces without an area.
    pub degenerate: usize,
    /// Faces that were divided because they were not flat.
    pub bent: usize,
    /// Faces that got new normals.
    pub shaded: usize,
}

impl AddAssign for Repaired {
    fn add_assign(&mut self, other: Self) {
        self.loose += other.loose;
        self.seams += other.seams;
        self.turned += other.turned;
        self.copies += other.copies;
        self.degenerate += other.degenerate;
        self.bent += other.bent;
        self.shaded += other.shaded;
    }
}

impl Mesh {
    /// Connects borders that are not farther apart than the distance, turns faces outwards,
    /// removes faces without an area, copies and loose vertices, divides bent faces and
    /// calculates wrong normals again. Without a distance, only borders in the same place are
    /// connected.
    pub fn repair(&mut self, distance: Option<f64>) -> Result<Repaired, EditError> {
        if distance.is_some_and(|distance| distance < 0.0) {
            return super::refuse("the distance must not be negative");
        }
        let Some(bounds) = self.bounds() else {
            return Ok(Repaired::default());
        };
        let size = bounds.size().length();
        let distance = distance.unwrap_or(SAME_PLACE * size);
        self.atomic(|mesh, before| {
            let mut done = Repaired::default();
            for v in before.loose_verts() {
                mesh.vert_half[v.index()] = REMOVED;
                mesh.removed_verts += 1;
                done.loose += 1;
            }
            if mesh.face_count() == 0 {
                return Ok(done);
            }
            mesh.remove_copies(distance, &mut done)?;
            mesh.reconnect(distance, size, &mut done)?;
            mesh.remove_degenerate(size, &mut done);

            let bent = mesh.bent_faces(size);
            done.bent = bent.len();
            if !bent.is_empty() {
                let bent = Selection::of_faces(mesh, bent);
                mesh.split_into_triangles(&bent)?;
            }
            if mesh.corner_attrs.get::<DVec3>(NORMAL).is_some() {
                let faces = mesh.badly_shaded_faces();
                done.shaded = faces.len();
                let corners = faces.iter().flat_map(|&f| mesh.face_halves(f));
                let corners: Vec<HalfId> = corners.collect();
                mesh.reset_normals(corners);
            }
            Ok(done)
        })
    }

    /// Removes parts that are complete copies of others. If their borders were joined first, the
    /// copy of an open part would close the original.
    fn remove_copies(&mut self, distance: f64, done: &mut Repaired) -> Result<(), EditError> {
        let copies = self.copied_faces(&self.face_groups(), |_| false, distance);
        if copies.is_empty() {
            return Ok(());
        }
        done.copies += copies.len();
        let mut draft = Draft::new(self);
        draft.faces.retain(|face| !copies.contains(&face.like));
        *self = draft.build_loosely()?.mesh;
        Ok(())
    }

    /// Joins seams and the ends of edges without length, turns faces and removes copies that
    /// looked to the other side.
    fn reconnect(
        &mut self,
        distance: f64,
        size: f64,
        done: &mut Repaired,
    ) -> Result<(), EditError> {
        let shells = self.shells(distance);
        let mut roots: Vec<u32> = (0..self.points.len() as u32).collect();
        let mut join = |[a, b]: [VertId; 2]| {
            let [a, b] = [a, b].map(|v| root(&mut roots, v.0));
            roots[a.max(b) as usize] = a.min(b);
        };
        for seam in &shells.seams {
            self.seam_verts(seam).into_iter().for_each(&mut join);
        }
        let mut is_short = false;
        for e in self.edges() {
            if self.edge_length(e) <= NO_LENGTH * size {
                is_short = true;
                join(self.edge_verts(e));
            }
        }
        let is_inverted = |f: FaceId| shells.inverted.binary_search(&f).is_ok();
        let copies = self.copied_faces(&shells.of_faces, is_inverted, distance);
        done.seams = shells.seams.len();
        done.turned = shells.inverted.len();
        done.copies += copies.len();
        if shells.seams.is_empty() && shells.inverted.is_empty() && copies.is_empty() && !is_short {
            return Ok(());
        }

        let before = self.clone();
        let mut draft = Draft::new(&before);
        draft.faces.retain(|face| !copies.contains(&face.like));
        for face in &mut draft.faces {
            if is_inverted(face.like) {
                before.turn(face);
            }
            for corner in &mut face.corners {
                corner.vert = root(&mut roots, corner.vert);
            }
            let verts: Vec<u32> = face.corners.iter().map(|corner| corner.vert).collect();
            let mut i = 0;
            face.corners.retain(|corner| {
                i += 1;
                corner.vert != verts[i % verts.len()]
            });
        }
        let count = draft.faces.len();
        draft.faces.retain(|face| face.corners.len() > 2);
        done.degenerate += count - draft.faces.len();
        if draft.faces.is_empty() {
            return super::refuse("nothing would remain");
        }
        *self = draft.build_loosely()?.mesh;

        if let Some(normals) = self.corner_attrs.get::<DVec3>(NORMAL) {
            debug_assert_eq!(normals.len(), self.halves.len());
            let turned = shells.inverted.iter().filter(|&&f| self.has_face(f));
            let corners: Vec<HalfId> = turned.flat_map(|&f| self.face_halves(f)).collect();
            self.reset_normals(corners);
            let joined = shells.seams.iter().flat_map(|seam| before.seam_verts(seam));
            let joined: Vec<VertId> = joined.flatten().filter(|&v| self.has_vert(v)).collect();
            self.reset_normals_at(&joined);
        }
        Ok(())
    }

    /// Lets a face of a draft look to the other side.
    fn turn(&self, face: &mut DraftFace) {
        let corners = face.corners.iter().rev().map(|corner| DraftCorner {
            // The edge to the next corner was the one from there
            edge: Some(self.prev(corner.like).edge()),
            ..*corner
        });
        face.corners = corners.collect();
    }

    /// The faces of shells that are completely covered by the same faces of earlier shells, once
    /// the inverted ones are turned.
    fn copied_faces(
        &self,
        shells: &[u32],
        is_inverted: impl Fn(FaceId) -> bool,
        distance: f64,
    ) -> HashSet<FaceId> {
        let mut cells = Cells::new(distance);
        let places: HashMap<VertId, u32> = self
            .verts()
            .map(|v| {
                let near = cells.near(self.point(v)).next().map(|(other, _)| other);
                let place = near.unwrap_or_else(|| {
                    cells.add(v.0, self.point(v));
                    v.0
                });
                (v, place)
            })
            .collect();
        // Most meshes have no vertices in the same place
        if places.iter().all(|(v, place)| v.0 == *place) {
            return HashSet::new();
        }
        let key = |f: FaceId| {
            let mut corners: Vec<u32> = self.face_verts(f).map(|v| places[&v]).collect();
            if is_inverted(f) {
                corners.reverse();
            }
            let first = (0..corners.len()).min_by_key(|&i| corners[i]);
            corners.rotate_left(first.unwrap_or(0));
            corners
        };
        let mut firsts: HashMap<Vec<u32>, u32> = HashMap::new();
        let mut is_own = vec![false; shells.len()];
        for f in self.faces() {
            let shell = shells[f.index()];
            if *firsts.entry(key(f)).or_insert(shell) == shell {
                is_own[shell as usize] = true;
            }
        }
        let faces = self.faces();
        faces
            .filter(|f| !is_own[shells[f.index()] as usize])
            .collect()
    }

    /// Joins faces without an area with the neighbour at their longest side. Deleting them would
    /// leave a gap.
    fn remove_degenerate(&mut self, size: f64, done: &mut Repaired) {
        // Joining one of them may already remove others
        for f in self.degenerate_faces(size) {
            if !self.has_face(f) {
                continue;
            }
            let sides = self.face_halves(f).filter_map(|h| {
                let other = self.face(h.twin())?;
                Some((self.edge_length(h.edge()), h.edge(), other))
            });
            let Some((_, edge, other)) = sides.max_by(|a, b| a.0.total_cmp(&b.0)) else {
                self.remove_faces([f]);
                done.degenerate += 1;
                continue;
            };
            if let Ok(mesh) = self.absorb(f, edge, other) {
                *self = mesh;
                done.degenerate += 1;
            }
        }
        debug_assert!(self.attrs(Domain::Face).is_consistent(self.face_half.len()));
    }

    /// The mesh without an edge, where the face on one side becomes a part of the other.
    fn absorb(&self, f: FaceId, edge: EdgeId, other: FaceId) -> Result<Self, EditError> {
        let mut edges = vec![false; self.halves.len() / 2];
        edges[edge.index()] = true;
        let (joined, mut draft) = self.joined(&edges, &vec![false; self.points.len()])?;
        // The other face keeps its index and everything else
        for face in draft.faces.iter_mut().filter(|face| joined == [face.like]) {
            face.id = Some(other);
            face.like = other;
            face.tags = self.face_tags[other.index()];
            face.surface = self.face_surfaces[other.index()];
        }
        debug_assert!(joined == [f.min(other)]);
        Ok(draft.build()?.mesh)
    }
}
