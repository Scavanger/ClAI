//! New edges next to others, which hold a subdivided surface close to them.
//!
//! All new points move away from an old vertex in proportion to the width. So the shape is
//! planned for a width of one first, then the largest width that fits is known.

use super::draft::{Draft, DraftCorner, DraftFace};
use super::extrude::between;
use super::{EditError, refuse};
use crate::id::{EdgeId, FaceId, HalfId, VertId};
use crate::mesh::Mesh;
use crate::select::{Element, Selection};
use glam::DVec3;

/// The part of the largest possible width that is used at most, so that all faces remain.
const LARGEST_PART: f64 = 0.99;

/// Farthest distance of a point from the vertex, for edges that meet at a small angle.
const FARTHEST: f64 = 3.0;

impl Mesh {
    /// Adds edges in the faces on both sides of the selected ones. They keep these edges tight
    /// when the mesh is subdivided. The shape stays the same. Returns the faces between the new
    /// edges and the old ones, and the width, which is smaller than wanted if there was not
    /// enough space.
    pub fn support(
        &mut self,
        edges: &Selection,
        width: f64,
    ) -> Result<(Selection, f64), EditError> {
        edges.check_element(self, Element::Edge)?;
        if width <= 0.0 {
            return refuse("the width must be larger than zero");
        }
        self.atomic(|mesh, before| {
            let mut plan = Plan::new(before, edges);
            let faces: Vec<Parts> = before.faces().filter_map(|f| plan.divide(f)).collect();
            let width = width.min(plan.limit * LARGEST_PART);
            let (draft, added) = plan.draft(&faces, width);
            let drafted = draft.build()?;
            *mesh = drafted.mesh;
            let added = added.filter_map(|i| drafted.faces[i]);
            Ok((Selection::of_faces(mesh, added), width))
        })
    }

    /// The direction of a half-edge.
    fn heading(&self, h: HalfId) -> DVec3 {
        (self.point(self.end(h)) - self.point(self.start(h))).normalize_or_zero()
    }
}

/// A new vertex.
struct Spot {
    /// The old vertex it comes from, and the way from there for a width of one.
    from: VertId,
    offset: DVec3,
    /// The old edge on which it lies, if it is not inside of a face.
    edge: Option<EdgeId>,
}

struct Plan<'a> {
    mesh: &'a Mesh,
    is_selected: Vec<bool>,
    /// New vertices. Their index follows those of the old ones.
    spots: Vec<Spot>,
    /// The new vertex on an edge, by the half-edge that starts at the vertex next to it.
    near: Vec<Option<u32>>,
    /// The largest possible width.
    limit: f64,
}

/// What becomes of a face.
struct Parts {
    face: FaceId,
    /// The part in the middle.
    main: Vec<u32>,
    /// The parts next to the selected edges.
    others: Vec<Vec<u32>>,
}

/// What becomes of the corner of a face.
#[derive(Default)]
struct Corner {
    /// The corners of the part in the middle.
    main: Vec<u32>,
    /// Where the part along the edge before the corner ends: on the edge and inside.
    end: Vec<u32>,
    /// Where the part along the edge after the corner starts: on the edge and inside.
    start: Vec<u32>,
    others: Vec<Vec<u32>>,
}

impl<'a> Plan<'a> {
    fn new(mesh: &'a Mesh, edges: &Selection) -> Self {
        let mut is_selected = vec![false; mesh.halves.len() / 2];
        for id in mesh.existing(edges) {
            is_selected[id] = true;
        }
        let mut plan = Self {
            mesh,
            is_selected,
            spots: Vec::new(),
            near: vec![None; mesh.halves.len()],
            limit: f64::INFINITY,
        };
        for v in mesh.verts() {
            let count = mesh.vert_halves(v).filter(|h| plan.has(*h)).count();
            if count == 0 {
                continue;
            }
            for h in mesh.vert_halves(v) {
                let distance = match plan.has(h) {
                    // At a corner of several edges, the new edges cross each other
                    true => (count > 2).then_some(1.0),
                    false => plan.crossing(h),
                };
                if let Some(distance) = distance {
                    let offset = mesh.heading(h) * distance;
                    plan.near[h.index()] = Some(plan.add(v, offset, Some(h.edge())));
                }
            }
        }
        plan
    }

    fn has(&self, h: HalfId) -> bool {
        self.is_selected[h.edge().index()]
    }

    /// Where the new edges next to selected ones at the start of a half-edge meet it.
    fn crossing(&self, h: HalfId) -> Option<f64> {
        let mesh = self.mesh;
        let left = mesh.face(h).map(|_| mesh.prev(h).twin());
        let right = mesh.face(h.twin()).map(|_| mesh.next(h.twin()));
        let sides = [left, right].into_iter().flatten();
        let distance = |side: HalfId| {
            let sine = mesh.heading(h).cross(mesh.heading(side)).length();
            (1.0 / sine).min(FARTHEST)
        };
        let distances = sides.filter(|&side| self.has(side)).map(distance);
        distances.max_by(f64::total_cmp)
    }

    fn add(&mut self, from: VertId, offset: DVec3, edge: Option<EdgeId>) -> u32 {
        self.spots.push(Spot { from, offset, edge });
        (self.mesh.points.len() + self.spots.len() - 1) as u32
    }

    fn spot(&self, vert: u32) -> Option<&Spot> {
        let index = (vert as usize).checked_sub(self.mesh.points.len())?;
        self.spots.get(index)
    }

    fn offset(&self, vert: u32) -> DVec3 {
        self.spot(vert).map_or(DVec3::ZERO, |spot| spot.offset)
    }

    /// The old edge on which the line between two neighbours lies.
    fn edge_between(&self, a: u32, b: u32) -> Option<EdgeId> {
        let has_end = |e: EdgeId, v: u32| self.mesh.edge_verts(e).contains(&VertId(v));
        match [a, b].map(|v| self.spot(v)) {
            [None, None] => Some(self.mesh.half_between(VertId(a), VertId(b))?.edge()),
            [Some(spot), None] => spot.edge.filter(|&e| has_end(e, b)),
            [None, Some(spot)] => spot.edge.filter(|&e| has_end(e, a)),
            [Some(a), Some(b)] => a.edge.filter(|_| a.edge == b.edge),
        }
    }

    /// `None` if the face stays as it is.
    fn divide(&mut self, face: FaceId) -> Option<Parts> {
        let mesh = self.mesh;
        let sides: Vec<HalfId> = mesh.face_halves(face).collect();
        let is_touched = |h: &HalfId| {
            let near = [*h, h.twin()].map(|h| self.near[h.index()]);
            self.has(*h) || near != [None, None]
        };
        if !sides.iter().any(is_touched) {
            return None;
        }
        let corners: Vec<Corner> = sides.iter().map(|&h| self.corner(h)).collect();
        let mut others = Vec::new();
        for (i, &h) in sides.iter().enumerate() {
            let next = &corners[(i + 1) % corners.len()];
            others.extend(corners[i].others.iter().cloned());
            let inner = [corners[i].main.last(), next.main.first()];
            self.limit_width(h, inner.map(|vert| vert.copied()));
            if self.has(h) {
                self.limit_width(h, [h, h.twin()].map(|h| self.near[h.index()]));
                let ends = next.end.iter().chain(corners[i].start.iter().rev());
                others.push(ends.copied().collect());
            }
        }
        Some(Parts {
            face,
            main: corners.into_iter().flat_map(|corner| corner.main).collect(),
            others,
        })
    }

    /// Notes down the width at which two vertices next to the ends of an edge would meet.
    fn limit_width(&mut self, h: HalfId, verts: [Option<u32>; 2]) {
        let [start, end] = verts.map(|vert| vert.map_or(DVec3::ZERO, |vert| self.offset(vert)));
        let growth = (end - start).dot(self.mesh.heading(h));
        if growth < -1e-9 {
            self.limit = self.limit.min(self.mesh.edge_length(h.edge()) / -growth);
        }
    }

    /// Divides the corner where a half-edge starts.
    fn corner(&mut self, out: HalfId) -> Corner {
        let mesh = self.mesh;
        let into = mesh.prev(out);
        let v = mesh.start(out);
        let (before, after) = (self.near[into.twin().index()], self.near[out.index()]);
        // A new vertex inside of the face, next to one on an edge
        let inside = |plan: &mut Self, near: u32, side: HalfId| {
            plan.add(v, plan.offset(near) + mesh.inward(side), None)
        };
        let old = v.0;
        match (self.has(into), self.has(out), before, after) {
            (true, true, Some(before), Some(after)) => {
                let inner = self.add(v, between([into, out].map(|h| mesh.inward(h))), None);
                let [a, b] = [into, out].map(|h| mesh.heading(h));
                let normal = mesh.face(out).map_or(DVec3::ZERO, |f| mesh.face_normal(f));
                if a.dot(b) < 0.5 && a.cross(b).dot(normal) > 0.0 {
                    return Corner {
                        main: vec![inner],
                        end: vec![before, inner],
                        start: vec![after, inner],
                        others: vec![vec![old, after, inner, before]],
                    };
                }
                // There is more space in a corner that is almost straight or points inwards
                let sides = [(before, into), (after, out)];
                let [left, right] = sides.map(|(near, side)| inside(self, near, side));
                Corner {
                    main: vec![left, inner, right],
                    end: vec![before, left],
                    start: vec![after, right],
                    others: vec![
                        vec![old, after, right, inner],
                        vec![before, old, inner, left],
                    ],
                }
            }
            (true, true, ..) => {
                let inner = self.add(v, between([into, out].map(|h| mesh.inward(h))), None);
                Corner {
                    main: vec![inner],
                    end: vec![old, inner],
                    start: vec![old, inner],
                    others: Vec::new(),
                }
            }
            (false, true, Some(inner), Some(after)) => {
                let right = inside(self, after, out);
                Corner {
                    main: vec![inner, right],
                    start: vec![after, right],
                    others: vec![vec![old, after, right, inner]],
                    ..Corner::default()
                }
            }
            (false, true, Some(inner), None) => Corner {
                main: vec![inner],
                start: vec![old, inner],
                ..Corner::default()
            },
            (true, false, Some(before), Some(inner)) => {
                let left = inside(self, before, into);
                Corner {
                    main: vec![left, inner],
                    end: vec![before, left],
                    others: vec![vec![before, old, inner, left]],
                    ..Corner::default()
                }
            }
            (true, false, None, Some(inner)) => Corner {
                main: vec![inner],
                end: vec![old, inner],
                ..Corner::default()
            },
            _ => Corner {
                main: [before, Some(old), after].into_iter().flatten().collect(),
                ..Corner::default()
            },
        }
    }

    /// Returns the faces, and which of them are new.
    fn draft(self, faces: &[Parts], width: f64) -> (Draft<'a>, std::ops::Range<usize>) {
        let mesh = self.mesh;
        let mut draft = Draft::new(mesh);
        for spot in &self.spots {
            draft.point(mesh.point(spot.from) + spot.offset * width, spot.from);
        }
        let mut index = vec![0; mesh.face_half.len()];
        for (i, face) in draft.faces.iter().enumerate() {
            index[face.like.index()] = i;
        }
        let first = draft.faces.len();
        for parts in faces {
            let f = parts.face;
            if !mesh.corner_attrs.has_no_layers() {
                let triangles = mesh.triangulate(f);
                let verts = parts.others.iter().flatten().chain(&parts.main);
                for &vert in verts.filter(|&&vert| self.spot(vert).is_some()) {
                    let place = mesh.place(&triangles, draft.points[vert as usize]);
                    draft.places.insert((f, vert), place);
                }
            }
            let corner = |verts: &[u32], i: usize| {
                let from = self
                    .spot(verts[i])
                    .map_or(VertId(verts[i]), |spot| spot.from);
                let own = mesh.face_halves(f).find(|&h| mesh.start(h) == from);
                DraftCorner {
                    vert: verts[i],
                    like: own.unwrap_or(HalfId(mesh.face_half[f.index()])),
                    edge: self.edge_between(verts[i], verts[(i + 1) % verts.len()]),
                }
            };
            let corners = |verts: &[u32]| (0..verts.len()).map(|i| corner(verts, i)).collect();
            let main = &mut draft.faces[index[f.index()]];
            main.corners = corners(&parts.main);
            let like = main.clone();
            draft
                .faces
                .extend(parts.others.iter().map(|verts| DraftFace {
                    id: None,
                    corners: corners(verts),
                    ..like.clone()
                }));
        }
        let added = first..draft.faces.len();
        (draft, added)
    }
}
