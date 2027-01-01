//! Putting several meshes into one.

use crate::edit::{EditError, refuse};
use crate::id::{FaceId, MAX_SLOTS, REMOVED};
use crate::mesh::{Half, Mesh};
use crate::select::Selection;

/// Where the elements of an added mesh are. An element has its old index plus this number.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Offsets {
    pub verts: usize,
    pub faces: usize,
}

impl Mesh {
    /// Adds another mesh without connecting it with this one or cutting anything. Returns its faces.
    pub fn join(&mut self, other: &Mesh) -> Result<Selection, EditError> {
        let Some(offsets) = self.append(other) else {
            return refuse("the mesh would become too large");
        };
        let faces = self.faces().filter(|f| f.index() >= offsets.faces);
        let faces: Vec<FaceId> = faces.collect();
        Ok(Selection::of_faces(self, faces))
    }

    /// Adds the elements of another mesh with their tags, attributes and surfaces. Nothing is
    /// connected. `None` if the mesh would become too large.
    pub(crate) fn append(&mut self, other: &Mesh) -> Option<Offsets> {
        let offsets = Offsets {
            verts: self.points.len(),
            faces: self.face_half.len(),
        };
        let is_too_large = offsets.verts + other.points.len() > MAX_SLOTS
            || self.halves.len() + other.halves.len() > MAX_SLOTS
            || offsets.faces + other.face_half.len() > MAX_SLOTS;
        if is_too_large {
            return None;
        }
        // Gaps stay gaps
        let shift = |index: u32, by: usize| match index < REMOVED {
            true => index + by as u32,
            false => index,
        };
        let halves = self.halves.len();
        let half = |h: &u32| shift(*h, halves);
        self.points.extend_from_slice(&other.points);
        self.vert_half.extend(other.vert_half.iter().map(half));
        self.face_half.extend(other.face_half.iter().map(half));
        self.halves.extend(other.halves.iter().map(|h| Half {
            next: half(&h.next),
            prev: half(&h.prev),
            vert: shift(h.vert, offsets.verts),
            face: shift(h.face, offsets.faces),
        }));
        self.removed_verts += other.removed_verts;
        self.removed_edges += other.removed_edges;
        self.removed_faces += other.removed_faces;

        self.vert_attrs.append(&other.vert_attrs);
        self.corner_attrs.append(&other.corner_attrs);
        self.edge_attrs.append(&other.edge_attrs);
        self.face_attrs.append(&other.face_attrs);
        let sets = self.tag_sets.append(&other.tag_sets);
        for (list, added) in [
            (&mut self.vert_tags, &other.vert_tags),
            (&mut self.edge_tags, &other.edge_tags),
            (&mut self.face_tags, &other.face_tags),
        ] {
            list.extend(added.iter().map(|&set| sets[set as usize]));
        }
        let surfaces = self.surfaces.len();
        let indices = other.face_surfaces.iter();
        self.face_surfaces
            .extend(indices.map(|&index| shift(index, surfaces)));
        self.surfaces.extend_from_slice(&other.surfaces);
        Some(offsets)
    }
}
