//! Operations that remove, join and connect elements.

use super::draft::{Draft, DraftCorner, DraftFace, Origin};
use super::{EditError, refuse};
use crate::id::{EdgeId, FaceId, HalfId, NONE, VertId};
use crate::mesh::Mesh;
use crate::select::{Element, Selection};
use glam::DVec3;
use std::collections::HashMap;

impl Mesh {
    /// Deletes faces, or all faces that touch the selected edges or vertices.
    pub fn delete(&mut self, selection: &Selection) -> Result<(), EditError> {
        let faces = self.touching(selection, Element::Face)?;
        let faces: Vec<FaceId> = self.existing(&faces).map(|id| FaceId(id as u32)).collect();
        self.remove_faces(faces);
        Ok(())
    }

    /// Joins the faces next to selected edges, around selected vertices or in a selection of
    /// faces. Vertices that are then left on a straight line disappear as well. Returns the
    /// joined faces.
    pub fn dissolve(&mut self, selection: &Selection) -> Result<Selection, EditError> {
        self.atomic(|mesh, before| {
            let mut edges = vec![false; before.halves.len() / 2];
            let mut verts = vec![false; before.points.len()];
            match selection.element() {
                Element::Vert => {
                    for v in before.verts_of(selection)? {
                        verts[v.index()] = true;
                        let halves = before.vert_halves(v);
                        // A vertex on a line does not separate faces
                        if halves.count() > 2 {
                            before
                                .vert_halves(v)
                                .for_each(|h| edges[h.edge().index()] = true);
                        }
                    }
                }
                Element::Edge => before.existing(selection).for_each(|id| edges[id] = true),
                Element::Face => {
                    let inside = before.face_marks(selection);
                    for e in before.edges() {
                        let faces = before.edge_faces(e);
                        edges[e.index()] =
                            faces.iter().all(|f| f.is_some_and(|f| inside[f.index()]));
                    }
                }
            }
            for e in before.edges().filter(|&e| before.is_border(e)) {
                edges[e.index()] = false;
            }
            if !edges.contains(&true) && !verts.contains(&true) {
                return refuse("there are no faces to join on both sides");
            }
            let (joined, draft) = before.joined(&edges, &verts)?;
            *mesh = draft.build()?.mesh;
            Ok(Selection::of_faces(mesh, joined))
        })
    }

    /// The faces without some edges. Also removes vertices that are marked or that remain on a
    /// straight line.
    pub(super) fn joined(
        &self,
        edges: &[bool],
        verts: &[bool],
    ) -> Result<(Vec<FaceId>, Draft<'_>), EditError> {
        // Faces that become one have the same root, the one with the lowest index
        let mut roots: Vec<u32> = (0..self.face_half.len() as u32).collect();
        for e in self.edges().filter(|e| edges[e.index()]) {
            if let [Some(a), Some(b)] = self.edge_faces(e) {
                let (a, b) = (root(&mut roots, a.0), root(&mut roots, b.0));
                roots[a.max(b) as usize] = a.min(b);
            }
        }
        let mut sizes = vec![0; roots.len()];
        for f in self.faces() {
            sizes[root(&mut roots, f.0) as usize] += 1;
        }
        let group = |mesh: &Self, roots: &mut Vec<u32>, h: HalfId| {
            mesh.face(h).map_or(NONE, |f| root(roots, f.0))
        };
        // Edges that stay at each vertex, and edges of each resulting face
        let mut remaining = vec![0; self.points.len()];
        let mut has_lost = vec![false; self.points.len()];
        let mut corners = vec![0; roots.len()];
        for e in self.edges() {
            let [a, b] = e.halves().map(|h| group(self, &mut roots, h));
            for v in self.edge_verts(e) {
                match a == b {
                    true => has_lost[v.index()] = true,
                    false => remaining[v.index()] += 1,
                }
            }
            for side in [a, b].into_iter().filter(|&side| a != b && side != NONE) {
                corners[side as usize] += 1;
            }
        }
        let mut dropped = vec![false; self.points.len()];
        for v in self.verts() {
            let is_marked = verts[v.index()];
            if remaining[v.index()] != 2 || !(is_marked || has_lost[v.index()]) {
                continue;
            }
            let halves = self.vert_halves(v);
            let mut stays = halves.filter(|&h| {
                let [a, b] = [h, h.twin()].map(|h| group(self, &mut roots, h));
                a != b
            });
            let (Some(first), Some(second)) = (stays.next(), stays.next()) else {
                continue;
            };
            drop(stays);
            let [a, b] = [first, second].map(|h| self.end(h));
            // Corners are part of the shape
            let [to_a, to_b] = [a, b].map(|end| self.point(end) - self.point(v));
            let is_corner = to_a.normalize_or_zero().dot(to_b.normalize_or_zero()) > -0.9998;
            let sides = [first, first.twin()].map(|h| group(self, &mut roots, h));
            let sides = sides.into_iter().filter(|&side| side != NONE);
            if (is_marked || !is_corner)
                && sides.clone().all(|side| corners[side as usize] > 3)
                && self.half_between(a, b).is_none()
            {
                dropped[v.index()] = true;
                sides.for_each(|side| corners[side as usize] -= 1);
            }
        }

        let mut draft = Draft::new(self);
        let old_faces = std::mem::take(&mut draft.faces);
        // The outline of each joined face as the half-edge that starts at each vertex
        let mut outlines: HashMap<u32, HashMap<VertId, HalfId>> = HashMap::new();
        let mut tags: HashMap<u32, u32> = HashMap::new();
        let mut surfaces: HashMap<u32, u32> = HashMap::new();
        // The largest face of those whose texture is not continuous
        let mut largest: HashMap<u32, (f64, FaceId)> = HashMap::new();
        for e in self.uv_gaps() {
            for f in self.edge_faces(e).into_iter().flatten() {
                if edges[e.index()] {
                    largest.insert(root(&mut roots, f.0), (0.0, f));
                }
            }
        }
        for face in &old_faces {
            let f = root(&mut roots, face.like.0);
            if sizes[f as usize] < 2 {
                continue;
            }
            let common = tags.get(&f).copied().unwrap_or(face.tags);
            tags.insert(f, draft.tag_sets.common(common, face.tags));
            let surface = surfaces.entry(f).or_insert(face.surface);
            if *surface != face.surface {
                *surface = NONE;
            }
            if let Some(largest) = largest.get_mut(&f) {
                let area = self.face_area(face.like);
                if area > largest.0 {
                    *largest = (area, face.like);
                }
            }
            let outline = outlines.entry(f).or_default();
            for h in face.corners.iter().map(|corner| corner.like) {
                if group(self, &mut roots, h.twin()) != f
                    && outline.insert(self.start(h), h).is_some()
                {
                    return refuse("the joined face would touch itself at a vertex");
                }
            }
        }
        let mut joined = Vec::new();
        for mut face in old_faces {
            let f = root(&mut roots, face.like.0);
            if sizes[f as usize] > 1 {
                if f != face.like.0 {
                    continue;
                }
                face.corners.clear();
                let outline = outlines.remove(&f).unwrap_or_default();
                let Some(&first) = outline.values().min() else {
                    return refuse("the faces are a closed surface, nothing would remain");
                };
                let mut next = Some(first);
                while let Some(h) = next {
                    face.corners.push(self.draft_corner(h));
                    next = outline.get(&self.end(h)).copied().filter(|&h| h != first);
                }
                if face.corners.len() < outline.len() {
                    return refuse("the joined face would have a hole");
                }
                face.tags = tags.get(&f).copied().unwrap_or(0);
                face.surface = surfaces.get(&f).copied().unwrap_or(NONE);
                joined.push(face.like);
                if let Some((_, like)) = largest.get(&f) {
                    face.origin = Origin::Joined;
                    face.like = *like;
                }
            }
            face.corners.retain(|c| !dropped[c.vert as usize]);
            draft.faces.push(face);
        }
        Ok((joined, draft))
    }

    /// Joins selected vertices that are closer than the distance. Returns the remaining ones.
    pub fn merge(&mut self, selection: &Selection, distance: f64) -> Result<Selection, EditError> {
        if distance < 0.0 {
            return refuse("the distance must not be negative");
        }
        let mut cells = Cells::new(distance);
        let mut targets = HashMap::new();
        for v in self.verts_of(selection)? {
            let near = cells.near(self.point(v)).next();
            match near {
                Some((target, _)) => {
                    targets.insert(v, VertId(target));
                }
                None => cells.add(v.0, self.point(v)),
            }
        }
        self.join_verts(&targets)
    }

    /// Shrinks each connected part of the selection to one vertex in its middle. Returns
    /// these vertices.
    pub fn collapse(&mut self, selection: &Selection) -> Result<Selection, EditError> {
        let verts = self.verts_of(selection)?;
        let mut inside = vec![false; self.points.len()];
        for v in &verts {
            inside[v.index()] = true;
        }
        let edges = match selection.element() {
            Element::Vert => None,
            _ => {
                let edges = self.convert(selection, Element::Edge)?;
                let mut marks = vec![false; self.halves.len() / 2];
                self.existing(&edges).for_each(|e| marks[e] = true);
                Some(marks)
            }
        };
        let is_part = |h: &HalfId| match &edges {
            Some(marks) => marks[h.edge().index()],
            None => inside[self.end(*h).index()],
        };
        let mut targets = HashMap::new();
        for first in verts {
            if targets.contains_key(&first) {
                continue;
            }
            let mut open = vec![first];
            while let Some(v) = open.pop() {
                if targets.insert(v, first).is_none() {
                    let halves = self.vert_halves(v).filter(is_part);
                    open.extend(halves.map(|h| self.end(h)));
                }
            }
        }
        self.join_verts(&targets)
    }

    /// Moves vertices to the average place of all that have the same target and joins them.
    fn join_verts(&mut self, targets: &HashMap<VertId, VertId>) -> Result<Selection, EditError> {
        let mut sums: HashMap<VertId, (DVec3, f64)> = HashMap::new();
        for (&v, &target) in targets.iter().filter(|(v, target)| v != target) {
            let own = (self.point(target), 1.0);
            let sum = sums.entry(target).or_insert(own);
            sum.0 += self.point(v);
            sum.1 += 1.0;
        }
        self.atomic(|mesh, before| {
            let mut draft = Draft::new(before);
            for (target, (sum, count)) in &sums {
                draft.points[target.index()] = *sum / *count;
            }
            for face in &mut draft.faces {
                for corner in &mut face.corners {
                    if let Some(target) = targets.get(&VertId(corner.vert)) {
                        corner.vert = target.0;
                    }
                }
                // The edges between joined vertices are gone
                let verts: Vec<u32> = face.corners.iter().map(|c| c.vert).collect();
                let mut i = 0;
                face.corners.retain(|c| {
                    i += 1;
                    c.vert != verts[i % verts.len()]
                });
            }
            draft.faces.retain(|face| face.corners.len() > 2);
            if draft.faces.is_empty() {
                return refuse("nothing would remain");
            }
            cancel_opposite_faces(&mut draft.faces, |i, _| Some(i));
            *mesh = draft.build_loosely()?.mesh;
            let joined = sums.keys().copied().filter(|&v| mesh.has_vert(v));
            let joined: Vec<VertId> = joined.collect();
            mesh.reset_normals_at(&joined);
            Ok(Selection::of_verts(mesh, joined))
        })
    }

    /// Closes the holes that selected border edges belong to. Returns the new faces, tagged
    /// `fill`.
    pub fn fill(&mut self, edges: &Selection) -> Result<Selection, EditError> {
        edges.check_element(self, Element::Edge)?;
        self.atomic(|mesh, before| {
            let mut draft = Draft::new(before);
            let mut done = vec![false; before.halves.len()];
            for id in before.existing(edges) {
                let halves = EdgeId(id as u32).halves().into_iter();
                for border in halves.filter(|&h| before.face(h).is_none()) {
                    if done[border.index()] {
                        continue;
                    }
                    let mut line: Vec<HalfId> = Vec::new();
                    for h in before.cycle(border, Mesh::next) {
                        done[h.index()] = true;
                        // Where the border touches itself, a part of it is complete
                        let start = before.start(h);
                        if let Some(at) = line.iter().position(|&h| before.start(h) == start) {
                            before.fill_line(&mut draft, &line[at..]);
                            line.truncate(at);
                        }
                        line.push(h);
                    }
                    before.fill_line(&mut draft, &line);
                }
            }
            if !done.contains(&true) {
                return refuse(
                    "none of the edges is on an open border, object:edges({border = true}) \
                     selects those",
                );
            }
            let drafted = draft.build()?;
            *mesh = drafted.mesh;
            Ok(Selection::of_faces(mesh, drafted.added))
        })
    }

    fn fill_line(&self, draft: &mut Draft, line: &[HalfId]) {
        if line.len() > 2
            && let Some(like) = self.face(line[0].twin())
        {
            draft.face(
                like,
                "fill",
                line.iter().map(|&h| self.border_corner(h)).collect(),
            );
        }
    }

    /// A corner for a new face at a border. It looks like the face next to it.
    pub(super) fn border_corner(&self, h: HalfId) -> DraftCorner {
        DraftCorner {
            like: self.next(h.twin()),
            ..self.draft_corner(h)
        }
    }

    /// Connects two lines of border edges with new faces, tagged `bridge`. For faces, it
    /// removes two separate groups of them and connects their outlines. With several `rows`,
    /// the space between the lines is divided. Returns the new faces.
    pub fn bridge(&mut self, selection: &Selection, rows: u32) -> Result<Selection, EditError> {
        self.atomic(|mesh, before| {
            let mut draft = Draft::new(before);
            let sides: Vec<HalfId> = match selection.element() {
                Element::Vert => return refuse("select two groups of edges or faces"),
                Element::Edge => {
                    let halves = before.existing(selection);
                    let halves = halves.flat_map(|e| EdgeId(e as u32).halves());
                    halves.filter(|&h| before.face(h).is_none()).collect()
                }
                Element::Face => {
                    let inside = before.face_marks(selection);
                    draft.faces.retain(|face| !inside[face.like.index()]);
                    let is_inside = |h: HalfId| before.face(h).is_some_and(|f| inside[f.index()]);
                    let faces = before.faces().filter(|f| inside[f.index()]);
                    let halves = faces.flat_map(|f| before.face_halves(f));
                    halves
                        .filter(|&h| !is_inside(h.twin()) && before.face(h.twin()).is_some())
                        .collect()
                }
            };
            let lines = before.lines(&sides)?;
            let [a, b] = &lines[..] else {
                return refuse(format!(
                    "needs two separate lines of border edges or two groups of faces, got {}",
                    lines.len()
                ));
            };
            if a.is_closed != b.is_closed {
                return refuse("cannot connect a closed line with an open one");
            }
            let (a, b) = if a.halves.len() < b.halves.len() {
                (b, a)
            } else {
                (a, b)
            };
            if rows > 1 && a.halves.len() != b.halves.len() {
                return refuse(format!(
                    "for several rows both lines need the same number of edges, got {} and {}",
                    a.halves.len(),
                    b.halves.len()
                ));
            }
            before.connect_lines(&mut draft, a, b);
            let drafted = draft.build()?;
            *mesh = drafted.mesh;
            let mut faces = drafted.added;
            if rows > 1 {
                let lines = a.halves.iter().chain(&b.halves).map(|h| h.edge());
                let lines: Vec<EdgeId> = lines.collect();
                faces.extend(mesh.cut_between(&faces, &lines, rows)?);
            }
            Ok(Selection::of_faces(mesh, faces))
        })
    }

    /// Puts half-edges into order.
    pub(super) fn lines(&self, halves: &[HalfId]) -> Result<Vec<Line>, EditError> {
        let mut starts: HashMap<VertId, HalfId> = HashMap::new();
        let mut ends: HashMap<VertId, HalfId> = HashMap::new();
        for &h in halves {
            if starts.insert(self.start(h), h).is_some() || ends.insert(self.end(h), h).is_some() {
                return refuse("the edges branch or touch at a vertex");
            }
        }
        let mut lines = Vec::new();
        let mut done = vec![false; self.halves.len()];
        for &first in halves {
            if done[first.index()] {
                continue;
            }
            // Back to the start of an open line
            let mut h = first;
            while let Some(&before) = ends.get(&self.start(h)) {
                h = before;
                if h == first {
                    break;
                }
            }
            let start = self.start(h);
            let mut line = vec![h];
            while let Some(&next) = starts.get(&self.end(h)) {
                if self.start(next) == start {
                    break;
                }
                h = next;
                line.push(h);
            }
            for h in &line {
                done[h.index()] = true;
            }
            lines.push(Line {
                is_closed: self.end(h) == start,
                halves: line,
            });
        }
        Ok(lines)
    }

    /// Fills the space between two lines. The first one has at least as many edges.
    fn connect_lines(&self, draft: &mut Draft, long: &Line, short: &Line) {
        let (n, m) = (long.halves.len(), short.halves.len());
        // Both borders run in opposite directions, so the short one is followed backwards. Its
        // vertex `i` is where the half-edge `i` ends.
        let short: Vec<HalfId> = short.halves.iter().rev().copied().collect();
        let a = |i: usize| match i < n {
            true => self.point(self.start(long.halves[i])),
            false => self.point(self.end(long.halves[n - 1])),
        };
        let b = |i: usize| match long.is_closed {
            true => self.point(self.end(short[i % m])),
            false if i < m => self.point(self.end(short[i])),
            false => self.point(self.start(short[m - 1])),
        };
        // Vertex of the short line that belongs to a vertex of the long one
        let partner = |i: usize| (2 * i * m + n) / (2 * n);
        let first = if long.is_closed {
            let length =
                |k: usize| -> f64 { (0..n).map(|i| a(i).distance(b(partner(i) + k))).sum() };
            let lengths: Vec<f64> = (0..m).map(length).collect();
            (0..m)
                .min_by(|&x, &y| lengths[x].total_cmp(&lengths[y]))
                .unwrap_or(0)
        } else {
            0
        };
        for (i, &h) in long.halves.iter().enumerate() {
            let Some(like) = self.face(h.twin()) else {
                continue;
            };
            let (near, far) = (partner(i) + first, partner(i + 1) + first);
            let start = self.border_corner(h);
            let end = DraftCorner {
                vert: self.end(h).0,
                like: h.twin(),
                edge: None,
            };
            let mut corners = vec![start, end];
            if far > near {
                let other = short[near % m];
                corners.push(self.border_corner(other));
                corners.push(DraftCorner {
                    vert: self.end(other).0,
                    like: other.twin(),
                    edge: None,
                });
            } else {
                // The short line stays at this vertex
                let vert = if near % m == 0 && near > 0 && !long.is_closed {
                    self.start(short[m - 1])
                } else {
                    self.end(short[near % m])
                };
                corners.push(DraftCorner {
                    vert: vert.0,
                    ..end
                });
            }
            draft.face(like, "bridge", corners);
        }
    }
}

/// Connected half-edges in their order.
pub(super) struct Line {
    pub halves: Vec<HalfId>,
    pub is_closed: bool,
}

/// The first element of the group that an element belongs to.
pub(crate) fn root(roots: &mut [u32], mut f: u32) -> u32 {
    while roots[f as usize] != f {
        roots[f as usize] = roots[roots[f as usize] as usize];
        f = roots[f as usize];
    }
    f
}

/// Points in a grid of cubes, so that close ones are found quickly.
pub(crate) struct Cells {
    distance: f64,
    cells: HashMap<[i64; 3], Vec<(u32, DVec3)>>,
}

impl Cells {
    pub fn new(distance: f64) -> Self {
        Self {
            distance,
            cells: HashMap::new(),
        }
    }

    fn cell(&self, point: DVec3) -> [i64; 3] {
        let place = point / self.distance.max(1e-12);
        [place.x.floor(), place.y.floor(), place.z.floor()].map(|c| c as i64)
    }

    pub fn add(&mut self, id: u32, point: DVec3) {
        let cell = self.cell(point);
        self.cells.entry(cell).or_default().push((id, point));
    }

    /// The points that are not farther away than the distance, and how far they are.
    pub fn near(&self, point: DVec3) -> impl Iterator<Item = (u32, f64)> {
        let [x, y, z] = self.cell(point);
        // Points in neighbouring cells may be close enough
        let around = (0..27).map(move |i| {
            [
                x.saturating_add(i / 9 - 1),
                y.saturating_add(i / 3 % 3 - 1),
                z.saturating_add(i % 3 - 1),
            ]
        });
        let others = around.filter_map(|cell| self.cells.get(&cell)).flatten();
        let others = others.map(move |(id, other)| (*id, other.distance(point)));
        others.filter(|(_, distance)| *distance <= self.distance)
    }
}

/// Removes pairs of faces that lie on each other and look in opposite directions, as where
/// two boxes are joined. Only faces of different groups are compared, and those without a group
/// stay. Returns the old indices of the remaining faces.
pub(super) fn cancel_opposite_faces(
    faces: &mut Vec<DraftFace>,
    group: impl Fn(usize, &DraftFace) -> Option<usize>,
) -> Vec<usize> {
    // The corners from the smallest one on, in one direction
    let key = |face: &DraftFace, forward: bool| {
        let mut verts: Vec<u32> = face.corners.iter().map(|c| c.vert).collect();
        if !forward {
            verts.reverse();
        }
        let first = (0..verts.len()).min_by_key(|&i| verts[i]).unwrap_or(0);
        verts.rotate_left(first);
        verts
    };
    let mut open: HashMap<Vec<u32>, (usize, usize)> = HashMap::new();
    let mut is_gone = vec![false; faces.len()];
    for (i, face) in faces.iter().enumerate() {
        let Some(group) = group(i, face) else {
            continue;
        };
        let opposite = key(face, false);
        match open.get(&opposite) {
            Some(&(other, other_group)) if other_group != group => {
                open.remove(&opposite);
                is_gone[i] = true;
                is_gone[other] = true;
            }
            _ => {
                open.insert(key(face, true), (i, group));
            }
        }
    }
    let mut i = 0;
    faces.retain(|_| {
        i += 1;
        !is_gone[i - 1]
    });
    (0..is_gone.len()).filter(|&i| !is_gone[i]).collect()
}
