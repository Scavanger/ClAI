//! Sets of vertices, edges or faces.

use crate::geometry::Bounds;
use crate::id::{EdgeId, FaceId, VertId};
use crate::mesh::Mesh;
use crate::placed::{Part, Placed};
use glam::{DAffine3, DVec3};
use std::fmt;

/// The elements a selection can contain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Element {
    Vert,
    Edge,
    Face,
}

impl Element {
    pub fn plural(self) -> &'static str {
        match self {
            Element::Vert => "verts",
            Element::Edge => "edges",
            Element::Face => "faces",
        }
    }
}

impl fmt::Display for Element {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Element::Vert => "vertex",
            Element::Edge => "edge",
            Element::Face => "face",
        })
    }
}

/// Elements of one kind from one mesh.
///
/// It stays usable while the mesh is edited; elements that were removed are skipped. It
/// becomes outdated when the mesh is rebuilt or compacted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    element: Element,
    /// Ascending, without duplicates.
    ids: Vec<u32>,
    layout: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SelectionError {
    #[error("the selection is outdated because the mesh was rebuilt, select again by tag")]
    Outdated,
    #[error("the selections belong to different meshes")]
    DifferentMeshes,
    #[error("cannot combine {} with {}", .0.plural(), .1.plural())]
    DifferentElements(Element, Element),
    /// The element that is needed and the one that was given.
    #[error("this works on {}, not on {}", .0.plural(), .1.plural())]
    WrongElement(Element, Element),
}

/// Position, direction and size of a selection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measurement {
    /// Centre of the surface for faces, of the lines for edges, of the points for vertices.
    pub center: DVec3,
    /// Average normal of the faces or of the faces next to the elements. Zero if they
    /// cancel each other out.
    pub normal: DVec3,
    /// Area of faces, length of edges, zero for vertices.
    pub size: f64,
    pub bounds: Bounds,
}

impl Selection {
    pub(crate) fn new(mesh: &Mesh, element: Element, ids: impl IntoIterator<Item = usize>) -> Self {
        let mut ids: Vec<u32> = ids.into_iter().map(|id| id as u32).collect();
        ids.sort_unstable();
        ids.dedup();
        Self {
            element,
            ids,
            layout: mesh.layout,
        }
    }

    pub fn of_verts(mesh: &Mesh, verts: impl IntoIterator<Item = VertId>) -> Self {
        Self::new(mesh, Element::Vert, verts.into_iter().map(VertId::index))
    }

    pub fn of_edges(mesh: &Mesh, edges: impl IntoIterator<Item = EdgeId>) -> Self {
        Self::new(mesh, Element::Edge, edges.into_iter().map(EdgeId::index))
    }

    pub fn of_faces(mesh: &Mesh, faces: impl IntoIterator<Item = FaceId>) -> Self {
        Self::new(mesh, Element::Face, faces.into_iter().map(FaceId::index))
    }

    pub fn element(&self) -> Element {
        self.element
    }

    /// Elements in either selection.
    pub fn union(&self, other: &Self) -> Result<Self, SelectionError> {
        self.combine(other, |a, b| a || b)
    }

    /// Elements in both selections.
    pub fn intersection(&self, other: &Self) -> Result<Self, SelectionError> {
        self.combine(other, |a, b| a && b)
    }

    /// Elements of this selection that are not in the other one.
    pub fn difference(&self, other: &Self) -> Result<Self, SelectionError> {
        self.combine(other, |a, b| a && !b)
    }

    fn combine(
        &self,
        other: &Self,
        keep: impl Fn(bool, bool) -> bool,
    ) -> Result<Self, SelectionError> {
        if self.layout != other.layout {
            return Err(SelectionError::DifferentMeshes);
        }
        if self.element != other.element {
            return Err(SelectionError::DifferentElements(
                self.element,
                other.element,
            ));
        }
        let (mut a, mut b) = (self.ids.iter().peekable(), other.ids.iter().peekable());
        let mut ids = Vec::new();
        while let Some(&id) = match (a.peek(), b.peek()) {
            (Some(&x), Some(&y)) => Some(x.min(y)),
            (x, y) => x.or(y).copied(),
        } {
            let in_a = a.next_if_eq(&&id).is_some();
            let in_b = b.next_if_eq(&&id).is_some();
            if keep(in_a, in_b) {
                ids.push(id);
            }
        }
        Ok(Self {
            element: self.element,
            ids,
            layout: self.layout,
        })
    }

    /// The elements at those positions of the list for which `keep` is true.
    pub fn pick(&self, keep: impl Fn(usize) -> bool) -> Self {
        let ids = self.ids.iter().enumerate();
        Self {
            element: self.element,
            ids: ids.filter(|(i, _)| keep(*i)).map(|(_, &id)| id).collect(),
            layout: self.layout,
        }
    }

    /// One selection for each element.
    pub fn each(&self) -> impl Iterator<Item = Self> {
        self.ids.iter().map(|&id| Self {
            element: self.element,
            ids: vec![id],
            layout: self.layout,
        })
    }

    pub(crate) fn check_element(&self, mesh: &Mesh, needed: Element) -> Result<(), SelectionError> {
        self.check_mesh(mesh)?;
        if self.element == needed {
            Ok(())
        } else {
            Err(SelectionError::WrongElement(needed, self.element))
        }
    }

    pub(crate) fn check_mesh(&self, mesh: &Mesh) -> Result<(), SelectionError> {
        if self.layout == mesh.layout {
            Ok(())
        } else {
            Err(SelectionError::Outdated)
        }
    }
}

impl Mesh {
    pub fn select_all(&self, element: Element) -> Selection {
        Selection::new(self, element, self.all(element))
    }

    /// Number of selected elements that still exist.
    pub fn count(&self, selection: &Selection) -> Result<usize, SelectionError> {
        selection.check_mesh(self)?;
        Ok(self.existing(selection).count())
    }

    /// The vertices of the selected elements in ascending order.
    pub fn verts_of(&self, selection: &Selection) -> Result<Vec<VertId>, SelectionError> {
        let verts = self.convert(selection, Element::Vert)?;
        Ok(verts.ids.into_iter().map(VertId).collect())
    }

    /// The faces of the selection, or the faces that are completely selected.
    pub fn faces_of(&self, selection: &Selection) -> Result<Vec<FaceId>, SelectionError> {
        let faces = self.convert(selection, Element::Face)?;
        Ok(self.existing(&faces).map(|id| FaceId(id as u32)).collect())
    }

    /// Selects other elements that belong to the selected ones: the edges and vertices of
    /// selected faces, or the edges and faces whose vertices are all selected.
    pub fn convert(
        &self,
        selection: &Selection,
        element: Element,
    ) -> Result<Selection, SelectionError> {
        use Element::{Edge, Face, Vert};

        selection.check_mesh(self)?;
        let ids = self.existing(selection).map(|id| id as u32);
        let mut marked = Vec::new();
        let mut mark = |id: usize| {
            if marked.len() <= id {
                marked.resize(id + 1, false);
            }
            marked[id] = true;
        };
        Ok(match (selection.element, element) {
            (from, to) if from == to => Selection::new(self, to, self.existing(selection)),
            (Face, Edge) => {
                let halves = ids.flat_map(|f| self.face_halves(FaceId(f)));
                Selection::of_edges(self, halves.map(|h| h.edge()))
            }
            (Face, _) => {
                let verts = ids.flat_map(|f| self.face_verts(FaceId(f)));
                Selection::of_verts(self, verts)
            }
            (Edge, Vert) => {
                let verts = ids.flat_map(|e| self.edge_verts(EdgeId(e)));
                Selection::of_verts(self, verts)
            }
            (Edge, _) => {
                ids.for_each(|e| mark(e as usize));
                let is_marked = |e: EdgeId| marked.get(e.index()) == Some(&true);
                let all_marked = |&f: &FaceId| self.face_halves(f).all(|h| is_marked(h.edge()));
                Selection::of_faces(self, self.faces().filter(all_marked))
            }
            (Vert, to) => {
                ids.for_each(|v| mark(v as usize));
                let is_marked = |v: VertId| marked.get(v.index()) == Some(&true);
                if to == Edge {
                    let all_marked = |&e: &EdgeId| self.edge_verts(e).into_iter().all(is_marked);
                    Selection::of_edges(self, self.edges().filter(all_marked))
                } else {
                    let all_marked = |&f: &FaceId| self.face_verts(f).all(is_marked);
                    Selection::of_faces(self, self.faces().filter(all_marked))
                }
            }
        })
    }

    /// Measures the selection after applying a transform. `None` if it is empty.
    pub fn measure(
        &self,
        selection: &Selection,
        transform: &DAffine3,
    ) -> Result<Option<Measurement>, SelectionError> {
        selection.check_mesh(self)?;
        let placed = Placed::new(self, transform);
        let ids = self.existing(selection);
        let parts: Vec<Part> = ids.map(|id| placed.part(selection.element, id)).collect();
        let verts = self.verts_of(selection)?;
        let Some(bounds) = Bounds::of(verts.into_iter().map(|v| placed.point(v))) else {
            return Ok(None);
        };
        let size: f64 = parts.iter().map(|p| p.size).sum();
        let center = if size > 0.0 {
            parts.iter().map(|p| p.center * p.size).sum::<DVec3>() / size
        } else {
            parts.iter().map(|p| p.center).sum::<DVec3>() / parts.len() as f64
        };
        let normal: DVec3 = parts.iter().map(|p| p.normal).sum();
        // What remains of a closed surface is only rounding
        let scale: f64 = parts.iter().map(|p| p.normal.length()).sum();
        let normal = if normal.length() > 1e-9 * scale {
            normal.normalize_or_zero()
        } else {
            DVec3::ZERO
        };
        Ok(Some(Measurement {
            center,
            normal,
            size,
            bounds,
        }))
    }

    pub(crate) fn all(&self, element: Element) -> Box<dyn Iterator<Item = usize> + '_> {
        match element {
            Element::Vert => Box::new(self.verts().map(VertId::index)),
            Element::Edge => Box::new(self.edges().map(EdgeId::index)),
            Element::Face => Box::new(self.faces().map(FaceId::index)),
        }
    }

    pub(crate) fn existing(&self, selection: &Selection) -> impl Iterator<Item = usize> {
        let element = selection.element;
        selection
            .ids
            .iter()
            .filter(move |&&id| match element {
                Element::Vert => self.has_vert(VertId(id)),
                Element::Edge => self.has_edge(EdgeId(id)),
                Element::Face => self.has_face(FaceId(id)),
            })
            .map(|&id| id as usize)
    }
}
