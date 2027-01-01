//! Operations that divide faces: loop cuts, plane cuts, triangles and quads.

use super::draft::{Draft, DraftCorner};
use super::{EditError, refuse};
use crate::id::{EdgeId, FaceId, HalfId, VertId};
use crate::mesh::Mesh;
use crate::primitives::MAX_FACES;
use crate::select::{Element, Selection};
use crate::triangulate::fill_outlines;
use glam::DVec3;

/// What stays after a plane cut. The front is the side the normal points to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    Both,
    Front,
    Back,
}

/// The result of a plane cut.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaneCut {
    /// The edges on the plane.
    pub edges: Selection,
    /// The faces that close the cut.
    pub caps: Selection,
}

/// A row of quads as the edges between them. All half-edges start on the same side.
struct Row {
    halves: Vec<HalfId>,
    is_closed: bool,
}

impl Mesh {
    /// Cuts across the edges and along the rows of quads on both sides of them. Every edge of
    /// a row is divided at the given positions between 0 and 1, which count in the direction
    /// of the positive axis that a selected edge follows most. Returns the new edges.
    pub fn loop_cut(&mut self, edges: &Selection, at: &[f64]) -> Result<Selection, EditError> {
        edges.check_element(self, Element::Edge)?;
        self.atomic(|mesh, before| {
            let mut done = vec![false; before.halves.len() / 2];
            let mut created = Vec::new();
            for id in before.existing(edges).map(|id| id as u32) {
                if done[id as usize] {
                    continue;
                }
                let [forward, backward] = EdgeId(id).halves();
                let line = mesh.point(mesh.end(forward)) - mesh.point(mesh.start(forward));
                let is_forward = line[line.abs().max_position()] >= 0.0;
                let row = mesh.row(if is_forward { forward } else { backward })?;
                for h in &row.halves {
                    if let Some(done) = done.get_mut(h.edge().index()) {
                        *done = true;
                    }
                }
                created.extend(mesh.cut_row(&row, at)?.0);
            }
            Ok(Selection::of_edges(mesh, created))
        })
    }

    /// The row of quads that an edge belongs to.
    fn row(&self, start: HalfId) -> Result<Row, EditError> {
        let follow = |start: HalfId| {
            let step = |h: &HalfId| self.opposite(*h).map(HalfId::twin);
            let mut is_closed = false;
            let mut halves = Vec::new();
            let mut current = step(&start);
            while let Some(h) = current {
                // Coming back in the other direction means that the row crosses itself
                if h == start || halves.len() > self.edge_count() {
                    is_closed = h == start;
                    break;
                }
                halves.push(h);
                current = step(&h);
            }
            (halves, is_closed)
        };
        let (after, is_closed) = follow(start);
        let mut halves = Vec::new();
        if !is_closed {
            let before = follow(start.twin()).0;
            halves.extend(before.into_iter().rev().map(HalfId::twin));
        }
        halves.push(start);
        halves.extend(after);
        if halves.len() < 2 {
            return refuse("there is no quad next to the edge");
        }
        let mut faces: Vec<_> = halves.iter().filter_map(|&h| self.face(h)).collect();
        faces.sort_unstable();
        if faces.windows(2).any(|pair| pair[0] == pair[1]) {
            return refuse("the row of quads crosses itself");
        }
        Ok(Row { halves, is_closed })
    }

    /// Returns the new edges and faces.
    fn cut_row(&mut self, row: &Row, at: &[f64]) -> Result<(Vec<EdgeId>, Vec<FaceId>), EditError> {
        let is_valid = at.iter().all(|&t| t > 0.0 && t < 1.0);
        if !is_valid || at.is_empty() || !at.is_sorted_by(|a, b| a < b) {
            return refuse("the positions must be between 0 and 1 and in ascending order");
        }
        if (row.halves.len() * at.len() + self.face_count()) as u64 > MAX_FACES {
            return refuse(format!("this would create more than {MAX_FACES} faces"));
        }
        let faces: Vec<Option<FaceId>> = row.halves.iter().map(|&h| self.face(h)).collect();
        let points: Vec<Vec<VertId>> = row
            .halves
            .iter()
            .map(|&h| {
                let (mut rest, mut from) = (h, 0.0);
                let mut points = Vec::with_capacity(at.len());
                for &t in at {
                    let (point, next) = self.split_edge(rest, (t - from) / (1.0 - from));
                    points.push(point);
                    (rest, from) = (next, t);
                }
                points
            })
            .collect();
        let (mut edges, mut added) = (Vec::new(), Vec::new());
        let count = row.halves.len();
        for i in 0..count - usize::from(!row.is_closed) {
            let Some(face) = faces[i] else { continue };
            // The last part is the one that still has to be cut
            let mut parts = vec![face];
            for (&a, &b) in points[i].iter().zip(&points[(i + 1) % count]) {
                edges.extend(self.connect(&mut parts, a, b));
            }
            added.extend_from_slice(&parts[1..]);
        }
        Ok((edges, added))
    }

    /// Divides new faces between two lines of edges into several rows. Returns the faces that
    /// were added.
    pub(super) fn cut_between(
        &mut self,
        faces: &[FaceId],
        lines: &[EdgeId],
        rows: u32,
    ) -> Result<Vec<FaceId>, EditError> {
        let at: Vec<f64> = (1..rows).map(|i| f64::from(i) / f64::from(rows)).collect();
        let mut halves = faces.iter().flat_map(|&f| self.face_halves(f));
        let Some(start) = halves.find(|h| !lines.contains(&h.edge())) else {
            return refuse("there is nothing between the lines");
        };
        drop(halves);
        let row = self.row(start)?;
        Ok(self.cut_row(&row, &at)?.1)
    }

    /// Cuts faces where they cross a plane. If only one side is kept, the cut can be closed by
    /// new faces, tagged `fill`.
    pub fn plane_cut(
        &mut self,
        faces: &Selection,
        point: DVec3,
        normal: DVec3,
        keep: Keep,
        close: bool,
    ) -> Result<PlaneCut, EditError> {
        faces.check_element(self, Element::Face)?;
        let Some(normal) = normal.try_normalize() else {
            return refuse("the normal must not be zero");
        };
        self.atomic(|mesh, _| {
            let (mut parts, heights) = mesh.divide(faces, point, normal)?;
            let on_plane = |h: &HalfId| {
                [mesh.start(*h), mesh.end(*h)]
                    .iter()
                    .all(|v| heights.get(v.index()) == Some(&0.0))
            };
            let halves = parts.iter().flat_map(|&f| mesh.face_halves(f));
            let cut: Vec<EdgeId> = halves.filter(on_plane).map(|h| h.edge()).collect();
            if cut.is_empty() {
                return refuse("the plane does not cut any of the faces");
            }

            let mut caps = Vec::new();
            if keep != Keep::Both {
                let side = if keep == Keep::Front { 1.0 } else { -1.0 };
                parts.retain(|&f| {
                    let mut heights = mesh.face_verts(f).map(|v| heights[v.index()] * side);
                    match heights.find(|&height| height != 0.0) {
                        Some(height) => height < 0.0,
                        // A face on the plane belongs to the side behind it
                        None => mesh.face_normal(f).dot(normal) * side > 0.0,
                    }
                });
                if parts.len() == mesh.face_count() {
                    return refuse("nothing would remain");
                }
                mesh.remove_faces(parts);
                if close {
                    caps = mesh.close_cut(&heights, normal * -side)?;
                }
            }
            let cut = cut.into_iter().filter(|&e| mesh.has_edge(e));
            Ok(PlaneCut {
                edges: Selection::of_edges(mesh, cut),
                caps: Selection::of_faces(mesh, caps),
            })
        })
    }

    /// Adds edges where faces cross a plane. Returns all parts of these faces and the distance
    /// of each vertex from the plane, which is exactly zero for vertices on it and not a number
    /// for those of other faces.
    pub(super) fn divide(
        &mut self,
        faces: &Selection,
        point: DVec3,
        normal: DVec3,
    ) -> Result<(Vec<FaceId>, Vec<f64>), EditError> {
        let selected: Vec<FaceId> = self.existing(faces).map(|id| FaceId(id as u32)).collect();
        let verts = self.verts_of(faces)?;
        let extent = |v: &VertId| self.point(*v).distance(point);
        let slack = 1e-10 * verts.iter().map(extent).fold(0.0, f64::max);
        let mut heights = vec![f64::NAN; self.points.len()];
        for &v in &verts {
            let height = (self.point(v) - point).dot(normal);
            heights[v.index()] = if height.abs() <= slack { 0.0 } else { height };
        }

        let edges = self.convert(faces, Element::Edge)?;
        let edges: Vec<usize> = self.existing(&edges).collect();
        for id in edges {
            let h = EdgeId(id as u32).halves()[0];
            let [a, b] = [self.start(h), self.end(h)].map(|v| heights[v.index()]);
            if a * b < 0.0 {
                self.split_edge(h, a / (a - b));
                heights.push(0.0);
            }
        }
        let mut parts = Vec::with_capacity(selected.len());
        for f in selected {
            parts.extend(self.cut_face(f, normal, &heights));
            // Vertices that were added on an edge between two others on the plane
            heights.resize(self.points.len(), 0.0);
        }
        Ok((parts, heights))
    }

    /// Connects the vertices of a face that lie on a plane. Returns all parts of the face.
    fn cut_face(&mut self, f: FaceId, plane: DVec3, heights: &[f64]) -> Vec<FaceId> {
        let mut parts = vec![f];
        let outline: Vec<VertId> = self.face_verts(f).collect();
        let on_plane = |v: &VertId| heights.get(v.index()) == Some(&0.0);
        let mut on_line: Vec<VertId> = outline.iter().copied().filter(on_plane).collect();
        let normal = self.face_normal(f);
        let line = plane.cross(normal).normalize_or_zero();
        if on_line.len() < 2 || line == DVec3::ZERO {
            return parts;
        }
        let points: Vec<DVec3> = outline.iter().map(|&v| self.point(v)).collect();
        on_line.sort_by(|&a, &b| self.point(a).dot(line).total_cmp(&self.point(b).dot(line)));
        for pair in on_line.windows(2) {
            // Between two points of a concave face there may be a gap
            let middle = self.point(pair[0]).midpoint(self.point(pair[1]));
            if is_inside(middle, &points, line, plane) {
                self.connect(&mut parts, pair[0], pair[1]);
            }
        }
        parts
    }

    /// Fills the open border on a plane. The new faces look in the direction of the normal.
    fn close_cut(&mut self, heights: &[f64], normal: DVec3) -> Result<Vec<FaceId>, EditError> {
        let before = self.clone();
        let is_cut = |h: HalfId| {
            before.face(h).is_none()
                && [before.start(h), before.end(h)]
                    .iter()
                    .all(|v| heights.get(v.index()) == Some(&0.0))
        };
        let halves = before
            .edges()
            .flat_map(EdgeId::halves)
            .filter(|&h| is_cut(h));
        let mut outlines = Vec::new();
        for line in before.lines(&halves.collect::<Vec<_>>())? {
            if line.is_closed && line.halves.len() > 2 {
                outlines.push(line.halves);
            }
        }
        if outlines.is_empty() {
            return Ok(Vec::new());
        }
        let point = |h: &HalfId| before.point(before.start(*h));
        let points: Vec<Vec<DVec3>> = outlines
            .iter()
            .map(|outline| outline.iter().map(point).collect())
            .collect();
        let mut draft = Draft::new(&before);
        let mut has_holes = false;
        for polygon in fill_outlines(&points, normal) {
            has_holes |= polygon.len() == 3;
            let halves: Vec<HalfId> = polygon.into_iter().map(|(o, i)| outlines[o][i]).collect();
            let corners = halves.iter().enumerate().map(|(i, &h)| {
                let corner = before.border_corner(h);
                // Edges between two outlines are new
                let is_border = before.end(h) == before.start(halves[(i + 1) % halves.len()]);
                DraftCorner {
                    edge: corner.edge.filter(|_| is_border),
                    ..corner
                }
            });
            if let Some(like) = before.face(halves[0].twin()) {
                draft.face(like, "fill", corners.collect());
            }
        }
        let drafted = draft.build()?;
        *self = drafted.mesh;
        if !has_holes {
            return Ok(drafted.added);
        }
        // Faces with holes were divided into triangles
        let triangles = Selection::of_faces(self, drafted.added);
        let quads = self.pair_triangles(&triangles, 1.0)?;
        Ok(self.existing(&quads).map(|id| FaceId(id as u32)).collect())
    }

    /// Splits faces with more than three edges into triangles. Returns all triangles.
    pub fn split_into_triangles(&mut self, faces: &Selection) -> Result<Selection, EditError> {
        faces.check_element(self, Element::Face)?;
        self.atomic(|mesh, before| {
            let mut parts: Vec<FaceId> =
                before.existing(faces).map(|id| FaceId(id as u32)).collect();
            // Usually one pass, more only if a new edge had to avoid an existing one
            for _ in 0..8 {
                let before = parts.len();
                for i in 0..before {
                    let mut pieces = vec![parts[i]];
                    mesh.split_face(&mut pieces);
                    parts.extend_from_slice(&pieces[1..]);
                }
                if parts.len() == before {
                    break;
                }
            }
            Ok(Selection::of_faces(mesh, parts))
        })
    }

    fn split_face(&mut self, pieces: &mut Vec<FaceId>) {
        let corners: Vec<HalfId> = self.face_halves(pieces[0]).collect();
        let verts: Vec<VertId> = corners.iter().map(|&h| self.start(h)).collect();
        if let [a, b, c, d] = verts[..] {
            // The other diagonal if there is already an edge along the better one
            let triangles = self.triangulate(pieces[0]);
            let uses_a = triangles
                .iter()
                .all(|t| t.iter().any(|&h| self.start(h) == a));
            let options = if uses_a {
                [(a, c), (b, d)]
            } else {
                [(b, d), (a, c)]
            };
            let is_free = |&(a, b): &(VertId, VertId)| self.half_between(a, b).is_none();
            let (a, b) = options.into_iter().find(is_free).unwrap_or(options[0]);
            self.connect(pieces, a, b);
            return;
        }
        for triangle in self.triangulate(pieces[0]) {
            let [a, b, c] = triangle.map(|h| self.start(h));
            for (a, b) in [(a, b), (b, c), (c, a)] {
                // Does nothing if the edge exists
                self.connect(pieces, a, b);
            }
        }
    }

    /// Joins pairs of triangles to quads if their directions differ by at most `max_angle`
    /// degrees and they have the same tags. Returns the quads and the remaining triangles.
    pub fn join_triangles(
        &mut self,
        faces: &Selection,
        max_angle: f64,
    ) -> Result<Selection, EditError> {
        faces.check_element(self, Element::Face)?;
        self.atomic(|mesh, _| mesh.pair_triangles(faces, max_angle))
    }

    pub(super) fn pair_triangles(
        &mut self,
        faces: &Selection,
        max_angle: f64,
    ) -> Result<Selection, EditError> {
        let inside = self.face_marks(faces);
        let mut candidates: Vec<(f64, EdgeId, [FaceId; 2])> = Vec::new();
        for e in self.edges() {
            let [Some(a), Some(b)] = self.edge_faces(e) else {
                continue;
            };
            let is_triangle = |f: FaceId| inside[f.index()] && self.face_halves(f).count() == 3;
            if a != b
                && is_triangle(a)
                && is_triangle(b)
                && self.face_tags[a.index()] == self.face_tags[b.index()]
                && !self.is_sharp(e, max_angle)
                && let Some(score) = self.quad_score(e)
            {
                candidates.push((score, e, [a, b]));
            }
        }
        candidates.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut is_used = vec![false; self.face_half.len()];
        let mut edges = vec![false; self.halves.len() / 2];
        for (_, e, pair) in candidates {
            if pair.iter().all(|f| !is_used[f.index()]) {
                pair.iter().for_each(|f| is_used[f.index()] = true);
                edges[e.index()] = true;
            }
        }
        if edges.contains(&true) {
            let before = self.clone();
            let (_, draft) = before.joined(&edges, &vec![false; before.points.len()])?;
            *self = draft.build()?.mesh;
        }
        Ok(faces.clone())
    }

    /// How far the corners of the two triangles at an edge together are from right angles, from
    /// 0 to 1. `None` if they do not form a convex quad.
    fn quad_score(&self, e: EdgeId) -> Option<f64> {
        let [h, twin] = e.halves();
        let corners = [h, self.prev(twin), twin, self.prev(h)].map(|h| self.point(self.start(h)));
        let normal = [h, twin]
            .iter()
            .filter_map(|&h| self.face(h))
            .map(|f| self.face_area_vector(f))
            .sum::<DVec3>();
        let mut score: f64 = 0.0;
        for i in 0..4 {
            let point = corners[i];
            let next = (corners[(i + 1) % 4] - point).normalize_or_zero();
            let previous = (corners[(i + 3) % 4] - point).normalize_or_zero();
            if next.cross(previous).dot(normal) <= 0.0 {
                return None;
            }
            score = score.max(next.dot(previous).abs());
        }
        // Corners that are almost straight are no better than two triangles
        (score < 0.99).then_some(score)
    }

    /// Cuts the mesh open along edges, or separates faces from the others. Their points stay
    /// where they are.
    pub fn split(&mut self, selection: &Selection) -> Result<(), EditError> {
        let edges = match selection.element() {
            Element::Vert => return refuse("select edges or faces"),
            Element::Edge => selection.clone(),
            Element::Face => self.outline(selection)?,
        };
        self.atomic(|mesh, before| {
            let mut is_cut = vec![false; before.halves.len() / 2];
            before.existing(&edges).for_each(|e| is_cut[e] = true);
            let mut draft = Draft::new(before);
            let mut vert_of: Vec<u32> = before.halves.iter().map(|half| half.vert).collect();
            let mut has_changed = false;
            for v in before.verts_of(&edges)? {
                // Corners stay together if no cut is between them
                let mut done: Vec<HalfId> = Vec::new();
                for first in before.vert_halves(v).filter(|&h| before.face(h).is_some()) {
                    if done.contains(&first) {
                        continue;
                    }
                    let is_first = done.is_empty();
                    let passes =
                        |h: HalfId| !is_cut[h.edge().index()] && before.face(h.twin()).is_some();
                    let mut group = vec![first];
                    let mut h = first;
                    while passes(h) && before.next(h.twin()) != first {
                        h = before.next(h.twin());
                        group.push(h);
                    }
                    if !passes(h) {
                        let mut h = first;
                        while passes(before.prev(h)) {
                            h = before.prev(h).twin();
                            group.push(h);
                        }
                    }
                    if !is_first {
                        let copy = draft.point(before.point(v), v);
                        group.iter().for_each(|h| vert_of[h.index()] = copy);
                        has_changed = true;
                    }
                    done.extend(group);
                }
            }
            if !has_changed {
                return refuse(
                    "the edges do not separate anything, they have to form a closed line or \
                     reach from border to border",
                );
            }
            for corner in draft.faces.iter_mut().flat_map(|face| &mut face.corners) {
                corner.vert = vert_of[corner.like.index()];
            }
            *mesh = draft.build()?.mesh;
            Ok(())
        })
    }
}

/// Whether a point on a line through a polygon is inside. `line` is the direction of the line
/// and `plane` the normal of the plane that cuts the polygon there.
fn is_inside(point: DVec3, polygon: &[DVec3], line: DVec3, plane: DVec3) -> bool {
    let mut is_inside = false;
    for (i, &b) in polygon.iter().enumerate() {
        let a = polygon[(i + polygon.len() - 1) % polygon.len()];
        let [from, to] = [a, b].map(|p| (p - point).dot(plane));
        if (from > 0.0) != (to > 0.0) {
            let crossing = a.lerp(b, from / (from - to));
            is_inside ^= (crossing - point).dot(line) > 0.0;
        }
    }
    is_inside
}
