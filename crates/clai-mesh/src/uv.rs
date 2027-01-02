//! Texture coordinates: seams, islands, and how operations keep them.
//!
//! The parts of a face get their coordinates from the place in the old face. A new surface has no
//! such place. It continues the coordinates of the neighbour with which it shares the longest
//! edge, as if both were unfolded there, so that a texture keeps its size.

use crate::append::Offsets;
use crate::attr::{SEAM, UV0};
use crate::edit::draft::Place;
use crate::edit::{EditError, refuse, root};
use crate::id::{EdgeId, FaceId, HalfId};
use crate::mesh::Mesh;
use crate::select::{Element, Selection};
use glam::{DVec2, DVec3, dvec2};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};

/// Coordinates of new corners until the operation is complete.
const UNSET: DVec2 = DVec2::INFINITY;

/// Whether a texture is cut at an edge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Seam {
    /// The unwrapping decides.
    #[default]
    Auto,
    Cut,
    /// The faces on both sides stay together.
    Whole,
}

/// The directions in which the texture coordinates of a face grow. Their lengths say by how much
/// for each unit of length.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slope {
    pub u: DVec3,
    pub v: DVec3,
}

impl Slope {
    /// The change of the coordinates on a way along the face.
    fn along(&self, way: DVec3) -> DVec2 {
        dvec2(self.u.dot(way), self.v.dot(way))
    }

    /// The largest and the smallest change for each unit of length. They are the same if the
    /// texture is not distorted.
    pub fn stretch(&self) -> [f64; 2] {
        let (uu, uv, vv) = (
            self.u.length_squared(),
            self.u.dot(self.v),
            self.v.length_squared(),
        );
        let (middle, spread) = ((uu + vv) / 2.0, ((uu - vv) / 2.0).hypot(uv));
        [middle + spread, (middle - spread).max(0.0)].map(f64::sqrt)
    }

    /// Whether the face has an area in the texture.
    pub fn is_usable(&self) -> bool {
        let [most, least] = self.stretch();
        least.is_finite() && least > 1e-6 * most
    }
}

/// Whether two corners are in the same place of a texture.
fn is_same(a: DVec2, b: DVec2) -> bool {
    a == b || a.distance(b) <= 1e-6 * a.abs().max(b.abs()).max_element() + 1e-9
}

impl Mesh {
    /// The texture coordinates of each corner, indexed by half-edge.
    pub fn uvs(&self) -> Option<&[DVec2]> {
        self.corner_attrs.get(UV0)
    }

    /// Replaces the texture coordinates of all corners, indexed by half-edge.
    pub fn set_uvs(&mut self, uvs: &[DVec2]) -> Result<(), EditError> {
        match self.corner_attrs.ensure::<DVec2>(UV0) {
            Ok(layer) if layer.len() == uvs.len() => layer.copy_from_slice(uvs),
            Ok(_) => return refuse("the texture coordinates belong to another mesh"),
            Err(error) => return refuse(error.to_string()),
        }
        Ok(())
    }

    pub(crate) fn uvs_are_missing(&self) -> bool {
        self.corner_attrs.uv_names().is_empty()
    }

    /// Whether a texture is cut at an edge, as far as it was decided.
    pub fn seam(&self, e: EdgeId) -> Seam {
        let seams = self.edge_attrs.get::<i32>(SEAM);
        match seams.map_or(0, |seams| seams[e.index()]) {
            1.. => Seam::Cut,
            0 => Seam::Auto,
            _ => Seam::Whole,
        }
    }

    /// Decides for edges, or for the outline of faces, whether a texture is cut there. It matters
    /// for the next unwrapping.
    pub fn set_seam(&mut self, selection: &Selection, seam: Seam) -> Result<(), EditError> {
        let edges = match selection.element() {
            Element::Vert => return refuse("select edges or faces"),
            Element::Edge => selection.clone(),
            Element::Face => self.outline(selection)?,
        };
        edges.check_element(self, Element::Edge)?;
        let ids: Vec<usize> = self.existing(&edges).collect();
        let value = match seam {
            Seam::Auto => 0,
            Seam::Cut => 1,
            Seam::Whole => -1,
        };
        match self.edge_attrs.ensure::<i32>(SEAM) {
            Ok(layer) => ids.into_iter().for_each(|id| layer[id] = value),
            Err(error) => return refuse(error.to_string()),
        }
        Ok(())
    }

    /// Whether the texture coordinates on both sides of an edge differ. Borders are seams too.
    pub fn is_uv_seam(&self, e: EdgeId) -> bool {
        self.uvs().is_none_or(|uvs| self.is_cut(e, uvs))
    }

    fn is_cut(&self, e: EdgeId, uvs: &[DVec2]) -> bool {
        let [h, twin] = e.halves();
        if self.is_border(e) {
            return true;
        }
        let pairs = [(h, self.next(twin)), (self.next(h), twin)];
        let mut pairs = pairs.iter().map(|(a, b)| [uvs[a.index()], uvs[b.index()]]);
        !pairs.all(|[a, b]| is_same(a, b))
    }

    /// The edges between two faces at which any layer of texture coordinates is cut.
    pub(crate) fn uv_gaps(&self) -> Vec<EdgeId> {
        let layers = self.corner_attrs.uv_names();
        let layers = layers.iter().filter_map(|name| self.corner_attrs.get(name));
        let gaps = layers.flat_map(|uvs| {
            self.edges()
                .filter(|&e| !self.is_border(e) && self.is_cut(e, uvs))
        });
        gaps.collect()
    }

    /// The faces that are connected in the texture. Faces without an area there are missing.
    pub fn uv_islands(&self) -> Vec<Vec<FaceId>> {
        let Some(uvs) = self.uvs() else {
            return Vec::new();
        };
        let mut is_mapped = vec![false; self.face_half.len()];
        for f in self.faces() {
            is_mapped[f.index()] = self.slope(f, uvs).is_some_and(|slope| slope.is_usable());
        }
        let mut roots: Vec<u32> = (0..is_mapped.len() as u32).collect();
        for e in self.edges() {
            if let [Some(a), Some(b)] = self.edge_faces(e)
                && is_mapped[a.index()]
                && is_mapped[b.index()]
                && !self.is_cut(e, uvs)
            {
                let [a, b] = [a, b].map(|f| root(&mut roots, f.0));
                roots[a.max(b) as usize] = a.min(b);
            }
        }
        let mut islands: BTreeMap<u32, Vec<FaceId>> = BTreeMap::new();
        for f in self.faces().filter(|f| is_mapped[f.index()]) {
            islands.entry(root(&mut roots, f.0)).or_default().push(f);
        }
        islands.into_values().collect()
    }

    /// How a texture lies on a face, for coordinates of each corner. `None` if the face has no
    /// area.
    pub fn slope(&self, f: FaceId, uvs: &[DVec2]) -> Option<Slope> {
        let (mut u, mut v, mut areas) = (DVec3::ZERO, DVec3::ZERO, 0.0);
        for corners in self.triangulate(f) {
            let [a, b, c] = corners.map(|h| self.point(self.start(h)));
            let [at_a, at_b, at_c] = corners.map(|h| uvs[h.index()]);
            let (to_b, to_c) = (b - a, c - a);
            let normal = to_b.cross(to_c);
            let area = normal.length();
            if area == 0.0 {
                continue;
            }
            // One step along the first side is none along the second one, and the other way round
            let [first, second] = [to_c.cross(normal), normal.cross(to_b)].map(|way| way / area);
            let (by_b, by_c) = (at_b - at_a, at_c - at_a);
            u += first * by_b.x + second * by_c.x;
            v += first * by_b.y + second * by_c.y;
            areas += area;
        }
        (areas > 0.0).then(|| Slope {
            u: u / areas,
            v: v / areas,
        })
    }

    /// Marks corners of new surfaces. They get coordinates when the operation is complete.
    pub(crate) fn unset_uvs(&mut self, corners: &[HalfId]) {
        for name in self.corner_attrs.uv_names() {
            if let Some(uvs) = self.corner_attrs.get_mut::<DVec2>(&name) {
                corners.iter().for_each(|h| uvs[h.index()] = UNSET);
            }
        }
    }

    /// Adds another mesh. If only this one has texture coordinates, its texture continues on what
    /// becomes connected with it.
    pub(crate) fn append_to_textured(&mut self, other: &Mesh) -> Option<Offsets> {
        let layers = self.corner_attrs.uv_names();
        let start = self.halves.len();
        let offsets = self.append(other)?;
        for name in layers {
            if other.corner_attrs.get::<DVec2>(&name).is_none()
                && let Some(uvs) = self.corner_attrs.get_mut::<DVec2>(&name)
            {
                uvs[start..].fill(UNSET);
            }
        }
        Some(offsets)
    }

    /// Gives a corner the texture coordinates at a place of an older state of the mesh.
    pub(crate) fn place_uvs(&mut self, corner: HalfId, before: &Mesh, place: &Place) {
        for name in self.corner_attrs.uv_names() {
            if let Some(old) = before.corner_attrs.get::<DVec2>(&name)
                && let Some(uvs) = self.corner_attrs.get_mut::<DVec2>(&name)
            {
                let parts = place.corners.iter().zip(place.parts);
                uvs[corner.index()] = parts.map(|(h, part)| old[h.index()] * part).sum();
            }
        }
    }

    /// Lets new surfaces continue the texture of their neighbours.
    pub(crate) fn continue_uvs(&mut self) {
        for name in self.corner_attrs.uv_names() {
            let Some(uvs) = self.corner_attrs.get::<DVec2>(&name) else {
                continue;
            };
            if uvs.iter().all(|uv| uv.is_finite()) {
                continue;
            }
            let mut uvs = uvs.to_vec();
            let mut is_open = vec![false; self.face_half.len()];
            for f in self.faces() {
                is_open[f.index()] = self.face_halves(f).any(|h| !uvs[h.index()].is_finite());
            }
            // The edge that matters most first. Weights are positive, so their bits have the same
            // order
            let was_open = is_open.clone();
            let mut next: BinaryHeap<(u64, Reverse<HalfId>)> = BinaryHeap::new();
            let entry = |h: HalfId| (self.weight(h.edge(), &was_open).to_bits(), Reverse(h));
            let leads_on = |h: HalfId, is_open: &[bool]| {
                let [own, other] = [h, h.twin()].map(|h| self.face(h));
                own.is_some_and(|f| !is_open[f.index()])
                    && other.is_some_and(|f| is_open[f.index()])
            };
            let halves = self.edges().flat_map(EdgeId::halves);
            next.extend(halves.filter(|&h| leads_on(h, &is_open)).map(entry));
            while let Some((_, Reverse(h))) = next.pop() {
                if !leads_on(h, &is_open) {
                    continue;
                }
                let Some(f) = self.face(h.twin()) else {
                    continue;
                };
                if self.unfold(h, &mut uvs) {
                    is_open[f.index()] = false;
                    let sides = self.face_halves(f);
                    next.extend(sides.filter(|&h| leads_on(h, &is_open)).map(entry));
                }
            }
            for uv in uvs.iter_mut().filter(|uv| !uv.is_finite()) {
                *uv = DVec2::ZERO;
            }
            if let Some(layer) = self.corner_attrs.get_mut::<DVec2>(&name) {
                layer.copy_from_slice(&uvs);
            }
        }
    }

    /// How much it matters that the texture is continuous at an edge. New faces rather stay
    /// together than each with its old neighbour.
    fn weight(&self, e: EdgeId, is_new: &[bool]) -> f64 {
        let [Some(a), Some(b)] = self.edge_faces(e) else {
            return 0.0;
        };
        let bend = self.face_normal(a).dot(self.face_normal(b));
        let factor = match is_new[a.index()] && is_new[b.index()] {
            _ if bend > 0.9998 => 1e3,
            true if bend > 0.6 => 1.5,
            _ => 1.0,
        };
        self.edge_length(e) * factor
    }

    /// Gives the face on the other side of an edge the coordinates that it has if it is turned
    /// into the plane of the face on this side. Returns whether that is possible.
    fn unfold(&self, h: HalfId, uvs: &mut [DVec2]) -> bool {
        let (Some(own), Some(other)) = (self.face(h), self.face(h.twin())) else {
            return false;
        };
        let Some(slope) = self.slope(own, uvs).filter(Slope::is_usable) else {
            return false;
        };
        let (start, end) = (self.start(h), self.end(h));
        let [at_start, at_end] = [h, self.next(h)].map(|h| uvs[h.index()]);
        let origin = self.point(start);
        let edge = self.point(end) - origin;
        let length = edge.length_squared();
        let (across, rise) = (self.inward(h.twin()), slope.along(-self.inward(h)));
        for corner in self.face_halves(other) {
            let v = self.start(corner);
            let way = self.point(v) - origin;
            let part = if length > 0.0 {
                way.dot(edge) / length
            } else {
                0.0
            };
            uvs[corner.index()] = match v {
                // Without rounding, so that both faces are connected
                v if v == start => at_start,
                v if v == end => at_end,
                _ => at_start + (at_end - at_start) * part + rise * way.dot(across),
            };
        }
        true
    }

    /// Gives a face that consists of several old ones the coordinates of one of them, continued
    /// beyond its border.
    pub(crate) fn extend_uvs(&mut self, f: FaceId, before: &Mesh, like: FaceId) {
        let corners: Vec<HalfId> = self.face_halves(f).collect();
        for name in self.corner_attrs.uv_names() {
            let old = before.corner_attrs.get::<DVec2>(&name);
            let Some((old, slope)) = old.and_then(|old| Some((old, before.slope(like, old)?)))
            else {
                continue;
            };
            let first = HalfId(before.face_half[like.index()]);
            let (origin, at) = (before.point(before.start(first)), old[first.index()]);
            let places: Vec<DVec2> = corners
                .iter()
                .map(|&h| at + slope.along(self.point(self.start(h)) - origin))
                .collect();
            if let Some(uvs) = self.corner_attrs.get_mut::<DVec2>(&name) {
                for (h, uv) in corners.iter().zip(places) {
                    uvs[h.index()] = uv;
                }
            }
        }
    }
}
