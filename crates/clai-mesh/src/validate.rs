//! Consistency check of the mesh structure.

use crate::id::{EdgeId, FaceId, HalfId, NONE, VertId};
use crate::mesh::Mesh;

impl Mesh {
    /// Checks everything other code relies on and describes the first problem found. An
    /// error means that an operation of this crate is broken, not that a model is bad.
    pub fn validate(&self) -> Result<(), String> {
        self.check_layers()?;
        self.check_halves()?;
        self.check_faces()?;
        self.check_verts()?;
        self.check_parallel_edges()
    }

    fn check_layers(&self) -> Result<(), String> {
        let edges = self.halves.len() / 2;
        ensure(self.halves.len().is_multiple_of(2), || {
            "odd number of half-edges".to_owned()
        })?;
        ensure(
            self.points.len() == self.vert_half.len()
                && self.vert_attrs.is_consistent(self.points.len())
                && self.corner_attrs.is_consistent(self.halves.len())
                && self.edge_attrs.is_consistent(edges)
                && self.face_attrs.is_consistent(self.face_half.len())
                && self.vert_tags.len() == self.points.len()
                && self.edge_tags.len() == edges
                && self.face_tags.len() == self.face_half.len()
                && self.face_surfaces.len() == self.face_half.len(),
            || "a layer or tag list has the wrong length".to_owned(),
        )?;
        ensure(
            self.face_surfaces
                .iter()
                .all(|&s| s == NONE || (s as usize) < self.surfaces.len()),
            || "a face refers to a missing surface".to_owned(),
        )?;
        ensure(
            self.verts().count() == self.vert_count()
                && self.edges().count() == self.edge_count()
                && self.faces().count() == self.face_count(),
            || "an element counter is wrong".to_owned(),
        )
    }

    fn check_halves(&self) -> Result<(), String> {
        for h in self.edges().flat_map(EdgeId::halves) {
            let half = self.halves[h.index()];
            let name = || format!("half-edge {h}");
            ensure(self.has_vert(VertId(half.vert)), || {
                format!("{} starts at a missing vertex", name())
            })?;
            for other in [half.next, half.prev].map(HalfId) {
                ensure(self.has_edge(other.edge()), || {
                    format!("{} is linked to a missing half-edge", name())
                })?;
                ensure(self.face(other) == self.face(h), || {
                    format!("{} is linked to another face", name())
                })?;
            }
            ensure(self.prev(self.next(h)) == h, || {
                format!("the links of {} do not match", name())
            })?;
            ensure(self.start(self.next(h)) == self.end(h), || {
                format!("{} is not connected to the next one", name())
            })?;
            ensure(self.start(h) != self.end(h), || {
                format!("{} starts and ends at the same vertex", name())
            })?;
            ensure(half.face != NONE || self.face(h.twin()).is_some(), || {
                format!("{} belongs to an edge without faces", name())
            })?;
            ensure(
                half.face == NONE || self.has_face(FaceId(half.face)),
                || format!("{} belongs to a missing face", name()),
            )?;
        }
        Ok(())
    }

    fn check_faces(&self) -> Result<(), String> {
        let mut used = 0;
        for f in self.faces() {
            let first = HalfId(self.face_half[f.index()]);
            ensure(
                self.has_edge(first.edge()) && self.face(first) == Some(f),
                || format!("face {f} refers to a half-edge of another face"),
            )?;
            let mut verts: Vec<VertId> = self.face_verts(f).collect();
            let count = verts.len();
            used += count;
            verts.sort_unstable();
            verts.dedup();
            ensure(count >= 3 && verts.len() == count, || {
                format!("face {f} has too few or repeated vertices")
            })?;
        }
        let with_face = self
            .edges()
            .flat_map(EdgeId::halves)
            .filter(|&h| self.face(h).is_some())
            .count();
        ensure(used == with_face, || {
            "a face consists of several loops".to_owned()
        })
    }

    fn check_verts(&self) -> Result<(), String> {
        let mut used = 0;
        for v in self.verts() {
            ensure(self.point(v).is_finite(), || {
                format!("vertex {v} has a coordinate that is not a finite number")
            })?;
            let mut has_border = false;
            for (i, h) in self.vert_halves(v).enumerate() {
                ensure(self.has_edge(h.edge()) && self.start(h) == v, || {
                    format!("vertex {v} refers to a half-edge that starts elsewhere")
                })?;
                ensure(i == 0 || has_border || self.face(h).is_some(), || {
                    format!("vertex {v} does not refer to its border")
                })?;
                has_border |= self.face(h).is_none();
                used += 1;
            }
        }
        ensure(used == self.edge_count() * 2, || {
            "several closed surfaces share a vertex".to_owned()
        })
    }

    fn check_parallel_edges(&self) -> Result<(), String> {
        let mut edges: Vec<[VertId; 2]> = self
            .edges()
            .map(|e| {
                let mut verts = self.edge_verts(e);
                verts.sort_unstable();
                verts
            })
            .collect();
        edges.sort_unstable();
        match edges.windows(2).find(|w| w[0] == w[1]) {
            Some(w) => Err(format!(
                "several edges connect vertices {} and {}",
                w[0][0], w[0][1]
            )),
            None => Ok(()),
        }
    }
}

fn ensure(condition: bool, message: impl FnOnce() -> String) -> Result<(), String> {
    if condition { Ok(()) } else { Err(message()) }
}
