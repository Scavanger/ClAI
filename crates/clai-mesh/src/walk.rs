//! Selections that follow the structure of the mesh.

use crate::id::{EdgeId, FaceId, HalfId, VertId};
use crate::mesh::Mesh;
use crate::select::{Element, Selection, SelectionError};

impl Mesh {
    /// Continues each selected edge in both directions, straight across vertices with four
    /// edges. Border edges follow the border.
    pub fn edge_loops(&self, selection: &Selection) -> Result<Selection, SelectionError> {
        self.follow(selection, |mesh, h| {
            if mesh.face(h).is_none() {
                return Some(mesh.next(h));
            }
            if mesh.face(h.twin()).is_none() {
                return Some(mesh.prev(h.twin()).twin());
            }
            let end = mesh.end(h);
            let mut halves = mesh.vert_halves(end);
            let is_inner = halves.all(|h| mesh.face(h).is_some());
            (is_inner && mesh.vert_halves(end).count() == 4).then(|| mesh.next(mesh.next(h).twin()))
        })
    }

    /// Continues each selected edge to the opposite edges of the quads next to it.
    pub fn edge_rings(&self, selection: &Selection) -> Result<Selection, SelectionError> {
        self.follow(selection, |mesh, h| mesh.opposite(h).map(HalfId::twin))
    }

    /// The half-edge on the other side of a quad. It runs in the opposite direction.
    pub(crate) fn opposite(&self, h: HalfId) -> Option<HalfId> {
        let f = self.face(h)?;
        (self.face_halves(f).count() == 4).then(|| self.next(self.next(h)))
    }

    fn follow(
        &self,
        selection: &Selection,
        step: impl Fn(&Self, HalfId) -> Option<HalfId>,
    ) -> Result<Selection, SelectionError> {
        selection.check_element(self, Element::Edge)?;
        let mut found = vec![false; self.halves.len() / 2];
        for id in self.existing(selection) {
            let starts = EdgeId(id as u32).halves();
            if std::mem::replace(&mut found[id], true) {
                continue;
            }
            for start in starts {
                let mut current = start;
                while let Some(next) = step(self, current) {
                    if std::mem::replace(&mut found[next.edge().index()], true) {
                        break;
                    }
                    current = next;
                }
            }
        }
        let edges = self.edges().filter(|e| found[e.index()]);
        Ok(Selection::of_edges(self, edges))
    }

    /// Other elements that touch at least one of the selected ones.
    pub fn touching(
        &self,
        selection: &Selection,
        element: Element,
    ) -> Result<Selection, SelectionError> {
        selection.check_mesh(self)?;
        let ids = self.existing(selection).map(|id| id as u32);
        Ok(match (selection.element(), element) {
            (Element::Vert, Element::Edge) => {
                let halves = ids.flat_map(|v| self.vert_halves(VertId(v)));
                Selection::of_edges(self, halves.map(|h| h.edge()))
            }
            (Element::Vert, Element::Face) => {
                let halves = ids.flat_map(|v| self.vert_halves(VertId(v)));
                Selection::of_faces(self, halves.filter_map(|h| self.face(h)))
            }
            (Element::Edge, Element::Face) => {
                let faces = ids.flat_map(|e| self.edge_faces(EdgeId(e)));
                Selection::of_faces(self, faces.flatten())
            }
            _ => return self.convert(selection, element),
        })
    }

    /// Adds everything that shares a vertex with the selection, several times.
    pub fn grow(&self, selection: &Selection, steps: u32) -> Result<Selection, SelectionError> {
        let element = selection.element();
        let mut grown = self.convert(selection, element)?;
        for _ in 0..steps {
            let verts = match element {
                Element::Vert => self.convert(&self.touching(&grown, Element::Edge)?, element)?,
                _ => self.convert(&grown, Element::Vert)?,
            };
            let next = self.touching(&verts, element)?;
            if next == grown {
                break;
            }
            grown = next;
        }
        Ok(grown)
    }

    /// Removes everything that shares a vertex with elements outside, several times.
    pub fn shrink(&self, selection: &Selection, steps: u32) -> Result<Selection, SelectionError> {
        let all = self.select_all(selection.element());
        let outside = all.difference(selection)?;
        self.convert(selection, selection.element())?
            .difference(&self.grow(&outside, steps)?)
    }

    /// The edges around selected faces: those with a selected face on one side only.
    pub fn outline(&self, selection: &Selection) -> Result<Selection, SelectionError> {
        selection.check_element(self, Element::Face)?;
        let inside = self.face_marks(selection);
        let is_outline = |e: &EdgeId| {
            let [a, b] = self
                .edge_faces(*e)
                .map(|f| f.is_some_and(|f| inside[f.index()]));
            a != b
        };
        Ok(Selection::of_edges(self, self.edges().filter(is_outline)))
    }

    /// Whether each face is selected, by index.
    pub(crate) fn face_marks(&self, selection: &Selection) -> Vec<bool> {
        let mut marks = vec![false; self.face_half.len()];
        for id in self.existing(selection) {
            marks[id] = true;
        }
        marks
    }

    /// Adds everything that is connected with the selection. Faces only spread across edges
    /// at which they meet at no more than `max_angle` degrees.
    pub fn connected(
        &self,
        selection: &Selection,
        max_angle: f64,
    ) -> Result<Selection, SelectionError> {
        let element = selection.element();
        if element != Element::Face {
            let verts = self.convert(selection, Element::Vert)?;
            let mut found = vec![false; self.points.len()];
            let mut open: Vec<VertId> = self.verts_of(&verts)?;
            while let Some(v) = open.pop() {
                if !std::mem::replace(&mut found[v.index()], true) {
                    open.extend(self.vert_halves(v).map(|h| self.end(h)));
                }
            }
            let verts = Selection::of_verts(self, self.verts().filter(|v| found[v.index()]));
            return self.convert(&verts, element);
        }
        selection.check_mesh(self)?;
        let mut found = vec![false; self.face_half.len()];
        let mut open: Vec<FaceId> = self
            .existing(selection)
            .map(|id| FaceId(id as u32))
            .collect();
        while let Some(f) = open.pop() {
            if std::mem::replace(&mut found[f.index()], true) {
                continue;
            }
            for h in self.face_halves(f) {
                if let Some(other) = self.face(h.twin())
                    && !found[other.index()]
                    && !self.is_sharp(h.edge(), max_angle)
                {
                    open.push(other);
                }
            }
        }
        let faces = self.faces().filter(|f| found[f.index()]);
        Ok(Selection::of_faces(self, faces))
    }
}
