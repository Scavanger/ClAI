//! Bevels: edges and vertices become narrow faces.
//!
//! All new points move away from an old vertex in proportion to the width. So the shape is
//! planned for a width of one first, then the largest width that fits is known.

use super::draft::{Draft, DraftCorner, DraftFace, Origin};
use super::extrude::between;
use super::{EditError, refuse};
use crate::attr::{Domain, SEAM};
use crate::id::{EdgeId, FaceId, HalfId, NONE, VertId};
use crate::mesh::Mesh;
use crate::primitives::MAX_FACES;
use crate::select::{Element, Selection};
use crate::uv::Seam;
use glam::{DMat3, DVec3, DVec4};
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI};

/// Most faces across a bevel.
pub const MAX_BEVEL_SEGMENTS: u32 = 64;

/// The shape of a bevel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bevel {
    /// Distance of the new edges from the old ones.
    pub width: f64,
    /// Number of faces from one side to the other.
    pub segments: u32,
    /// 0.5 is round, 0.25 flat, 1 keeps the old corner and less than 0.25 is hollow.
    pub profile: f64,
}

/// The result of a bevel.
#[derive(Clone, Debug, PartialEq)]
pub struct Bevelled {
    /// The new faces.
    pub faces: Selection,
    /// The width that was used. It is smaller than wanted if there was not enough space.
    pub width: f64,
}

/// Superellipses with a larger exponent are the same as a square corner.
const SQUARE: f64 = 200.0;

/// The part of the largest possible width that is used at most, so that all faces remain.
const LARGEST_PART: f64 = 0.99;

impl Mesh {
    /// Replaces edges or vertices by narrow faces, tagged `bevel`. Faces along an edge also
    /// get the tags of the edge. Edges at a border stay as they are.
    pub fn bevel(&mut self, selection: &Selection, bevel: Bevel) -> Result<Bevelled, EditError> {
        let Bevel {
            width,
            segments,
            profile,
        } = bevel;
        let is_edges = match selection.element() {
            Element::Face => return refuse("select edges or vertices"),
            element => element == Element::Edge,
        };
        if width <= 0.0 {
            return refuse("the width must be larger than zero");
        }
        if !(1..=MAX_BEVEL_SEGMENTS).contains(&segments) {
            return refuse(format!(
                "the number of segments must be from 1 to {MAX_BEVEL_SEGMENTS}"
            ));
        }
        if profile <= 0.0 || profile > 1.0 || (profile == 1.0 && !is_edges) {
            return refuse(match is_edges {
                true => "the profile must be larger than 0 and at most 1",
                false => "the profile must be larger than 0 and smaller than 1 for vertices",
            });
        }
        self.atomic(|mesh, before| {
            let mut plan = Plan::new(before, segments as usize, profile);
            if is_edges {
                plan.bevel_edges(selection)?;
            } else {
                plan.bevel_verts(selection)?;
            }
            let count = plan.patches.len() + plan.edges.len() * plan.segments;
            if (count + before.face_count()) as u64 > MAX_FACES {
                return refuse(format!("this would create more than {MAX_FACES} faces"));
            }
            let width = width.min(plan.limit() * LARGEST_PART);
            let rims = plan.seams();
            let origins: Vec<VertId> = plan.added.iter().map(|&(v, _)| v).collect();
            let drafted = plan.draft(width).build()?;
            *mesh = drafted.mesh;
            mesh.cut_rims(before, rims, &origins);
            Ok(Bevelled {
                faces: Selection::of_faces(mesh, drafted.added),
                width,
            })
        })
    }

    /// Cuts the texture on one side of bevelled seams and connects these cuts where seams meet.
    /// `origins` are the old vertices that new ones come from.
    fn cut_rims(&mut self, before: &Mesh, rims: Vec<(EdgeId, [u32; 2])>, origins: &[VertId]) {
        if rims.is_empty() {
            return;
        }
        let old = before.points.len();
        let origin = |v: VertId| match v.index().checked_sub(old) {
            Some(i) => origins[i],
            None => v,
        };
        let mut cuts = Vec::new();
        let mut ends: BTreeMap<VertId, Vec<VertId>> = BTreeMap::new();
        for &(_, rim) in &rims {
            let rim = rim.map(VertId);
            rim.iter()
                .for_each(|&v| ends.entry(origin(v)).or_default().push(v));
            cuts.extend(self.half_between(rim[0], rim[1]));
        }
        for e in before.edges().filter(|&e| before.seam(e) == Seam::Cut) {
            if self.has_edge(e) && rims.iter().all(|(rim, _)| *rim != e) {
                for v in self.edge_verts(e) {
                    ends.entry(origin(v)).and_modify(|ends| ends.push(v));
                }
            }
        }
        for (v, ends) in ends {
            // The ways from the first end, without leaving the place of the old vertex
            let mut ways: HashMap<VertId, HalfId> = HashMap::new();
            let mut open = vec![ends[0]];
            let mut i = 0;
            while let Some(&at) = open.get(i) {
                i += 1;
                for h in self.vert_halves(at) {
                    let next = self.end(h);
                    if next != ends[0] && origin(next) == v && !ways.contains_key(&next) {
                        ways.insert(next, h);
                        open.push(next);
                    }
                }
            }
            for mut at in ends {
                while let Some(h) = ways.remove(&at) {
                    cuts.push(h);
                    at = self.start(h);
                }
            }
        }
        if let Some(seams) = self.edge_attrs.get_mut::<i32>(SEAM) {
            cuts.iter().for_each(|h| seams[h.edge().index()] = 1);
        }
    }

    /// The half-edges that start at a vertex, counterclockwise. At a border the last one has no
    /// face. `None` if the vertex has no faces.
    fn ring(&self, v: VertId) -> Option<Vec<HalfId>> {
        let start = self.vert_halves(v).next()?;
        let mut ring: Vec<HalfId> = self.cycle(start, |mesh, h| mesh.prev(h).twin()).collect();
        if let Some(border) = ring.iter().position(|&h| self.face(h).is_none()) {
            ring.rotate_left(border + 1);
        }
        Some(ring)
    }

    fn direction(&self, h: HalfId) -> DVec3 {
        (self.point(self.end(h)) - self.point(self.start(h))).normalize_or_zero()
    }
}

/// A new face at a vertex.
struct Patch {
    /// A half-edge from the vertex whose corner has the attributes for the face.
    like: HalfId,
    verts: Vec<u32>,
}

/// Everything that changes, for a width of one.
struct Plan<'a> {
    mesh: &'a Mesh,
    segments: usize,
    curve: Curve,
    /// New vertices as the old vertex they come from and the way from there. Their index
    /// follows those of the old ones.
    added: Vec<(VertId, DVec3)>,
    /// What takes the place of the corner of a face, by the half-edge that starts there. The
    /// last vertex is on the side of this half-edge. Empty for corners that stay.
    corners: Vec<Vec<u32>>,
    /// The end of a bevelled edge by the half-edge that starts there, from its left to its
    /// right side.
    arcs: Vec<Vec<u32>>,
    is_bevelled: Vec<bool>,
    edges: Vec<EdgeId>,
    patches: Vec<Patch>,
    /// Patches with the same number of sides have the same structure.
    grids: BTreeMap<usize, Grid>,
}

impl<'a> Plan<'a> {
    fn new(mesh: &'a Mesh, segments: usize, profile: f64) -> Self {
        Self {
            mesh,
            segments,
            curve: Curve::new(profile),
            added: Vec::new(),
            corners: vec![Vec::new(); mesh.halves.len()],
            arcs: vec![Vec::new(); mesh.halves.len()],
            is_bevelled: vec![false; mesh.halves.len() / 2],
            edges: Vec::new(),
            patches: Vec::new(),
            grids: BTreeMap::new(),
        }
    }

    fn bevel_edges(&mut self, selection: &Selection) -> Result<(), EditError> {
        let mesh = self.mesh;
        for id in mesh.existing(selection) {
            let e = EdgeId(id as u32);
            // An edge between two vertices without other edges has nothing to become narrower
            let is_loose = |v: VertId| mesh.vert_halves(v).count() < 3;
            if !mesh.is_border(e) && !mesh.edge_verts(e).into_iter().all(is_loose) {
                self.is_bevelled[id] = true;
                self.edges.push(e);
            }
        }
        if self.edges.is_empty() {
            return refuse("edges at a border cannot be bevelled");
        }
        let mut verts: Vec<VertId> = self
            .edges
            .iter()
            .flat_map(|&e| mesh.edge_verts(e))
            .collect();
        verts.sort_unstable();
        verts.dedup();
        for v in verts {
            let Some(ring) = mesh.ring(v) else { continue };
            let is_open = ring.last().is_some_and(|&h| mesh.face(h).is_none());
            let chosen = (0..ring.len()).filter(|&i| self.is_bevelled[ring[i].edge().index()]);
            let chosen: Vec<usize> = chosen.collect();
            if chosen.len() > 1 && !is_open {
                self.join_edges(v, &ring, &chosen);
            } else {
                self.end_edges(v, &ring, &chosen, is_open);
            }
        }
        Ok(())
    }

    /// Several edges meet and the old vertex disappears.
    fn join_edges(&mut self, v: VertId, ring: &[HalfId], chosen: &[usize]) {
        let k = chosen.len();
        let mut points = Vec::with_capacity(k);
        for (i, &from) in chosen.iter().enumerate() {
            let to = chosen[(i + 1) % k];
            let point = self.point(v, self.meet(ring, from, to));
            for corner in sector(ring, from, to) {
                self.corners[corner.index()] = vec![point];
            }
            points.push(point);
        }
        let halves: Vec<HalfId> = chosen.iter().map(|&i| ring[i]).collect();
        if let [a, b] = halves[..] {
            let arc = self.arc(v, points[0], points[1], DVec3::ZERO);
            self.arcs[b.index()] = arc.iter().rev().copied().collect();
            self.arcs[a.index()] = arc;
            return;
        }
        if let ([a, b, c], [p, q, r]) = (&halves[..], &points[..])
            && let Some(odd) = self.odd_one([*a, *b, *c])
        {
            self.saddle(v, [*p, *q, *r], [*a, *b, *c], odd);
            return;
        }
        let mut sides = Vec::with_capacity(k);
        let mut centers = Vec::with_capacity(k);
        for i in 0..k {
            // From the point on the right of the next edge to the one on its left
            let h = halves[(i + 1) % k];
            let (right, left) = (points[i], points[(i + 1) % k]);
            let ends = [left, right].map(|p| self.offset(p));
            let direction = self.mesh.direction(h);
            let apex = direction * ((ends[0] + ends[1]).dot(direction) / 2.0);
            let arc = self.arc(v, left, right, apex);
            sides.push(arc.iter().rev().copied().collect());
            centers.push(ends[0] + ends[1] - apex);
            self.arcs[h.index()] = arc;
        }
        self.patch(v, &sides, &centers, &halves);
    }

    /// The edge that is hollow while two others are not, or the other way round.
    fn odd_one(&self, halves: [HalfId; 3]) -> Option<usize> {
        let mesh = self.mesh;
        let bends = halves.map(|h| {
            let normal = mesh.face(h.twin()).map(|f| mesh.face_normal(f));
            mesh.inward(h).dot(normal.unwrap_or_default())
        });
        if bends.iter().any(|bend| bend.abs() < 0.1) {
            return None;
        }
        (0..3).find(|&i| (0..3).all(|other| other == i || bends[other] * bends[i] < 0.0))
    }

    /// The corner between two edges and one that bends the other way, as at the rim of a
    /// recess. The arc of the odd edge gets smaller towards the point opposite to it.
    fn saddle(&mut self, v: VertId, points: [u32; 3], halves: [HalfId; 3], odd: usize) {
        let mesh = self.mesh;
        // The patch as seen from the point opposite to the odd edge
        let order = [odd + 1, odd + 2, odd].map(|i| i % 3);
        let points = order.map(|i| points[i]);
        let [tip, a, b] = points.map(|p| self.offset(p));
        let [edge_b, edge_a, edge_odd] = order.map(|i| halves[i]);

        // The arcs of the two edges reach the odd one in the direction of that edge
        let rim = |h: HalfId, end: DVec3| {
            let direction = mesh.direction(h);
            move |[x, y]: [f64; 2]| {
                let [from, to] = [tip, end].map(|p| p.dot(direction));
                let across = |p: DVec3, along: f64| p - direction * along;
                across(tip, from) * x + across(end, to) * y + direction * (to + (from - to) * x)
            }
        };
        let (rim_a, rim_b) = (rim(edge_a, a), rim(edge_b, b));
        let direction = mesh.direction(edge_odd);
        let apex = direction * ((a + b).dot(direction) / 2.0);
        let hollow = move |[x, y]: [f64; 2]| apex + (a - apex) * x + (b - apex) * y;

        let steps = (1..self.segments).map(|i| i as f64 / self.segments as f64);
        let steps: Vec<[f64; 2]> = steps.map(|t| self.curve.at(t)).collect();
        let mut line = |from: u32, to: u32, shape: &dyn Fn([f64; 2]) -> DVec3| {
            let inner = steps.iter().map(|&step| self.point(v, shape(step)));
            let mut line = vec![from];
            line.extend(inner);
            line.push(to);
            line
        };
        let side_a = line(points[0], points[1], &rim_a);
        let side_odd = line(points[1], points[2], &hollow);
        let side_b = line(points[0], points[2], &rim_b);
        let reversed = |line: &[u32]| line.iter().rev().copied().collect::<Vec<u32>>();
        self.arcs[edge_a.index()] = reversed(&side_a);
        self.arcs[edge_odd.index()] = reversed(&side_odd);
        self.arcs[edge_b.index()] = side_b.clone();

        let curve = self.curve.clone();
        let surface = |grid: &Grid, _: &[DVec3]| -> Vec<DVec3> {
            let corners = [DVec4::X, DVec4::Y, DVec4::Z];
            let border = (0..3).flat_map(|c| {
                let ends = [corners[c], corners[(c + 1) % 3]];
                (0..grid.segments)
                    .map(move |i| ends[0].lerp(ends[1], i as f64 / grid.segments as f64))
            });
            let places = grid.relax(border.collect());
            let place = |place: DVec4| {
                let t = place.z / (place.y + place.z);
                let down = curve.at(1.0 - place.x);
                let (start, end) = (rim_a(down), rim_b(down));
                let size = start.distance(end) / a.distance(b);
                start.lerp(end, t) + (hollow(curve.at(t)) - a.lerp(b, t)) * size
            };
            places.into_iter().map(place).collect()
        };
        let sides = [side_a, side_odd, reversed(&side_b)];
        self.fill(v, &sides, &order.map(|i| halves[i]), surface);
    }

    /// Edges end at a vertex or at a border. The new points move along the edges next to them.
    fn end_edges(&mut self, v: VertId, ring: &[HalfId], chosen: &[usize], is_open: bool) {
        let n = ring.len();
        for &h in ring {
            self.corners[h.index()] = vec![v.0];
        }
        let (first, last) = (chosen[0], chosen[chosen.len() - 1]);
        if n == 2 {
            self.arcs[ring[first].index()] = vec![v.0; self.segments + 1];
            return;
        }
        let slide = |e: HalfId, side: HalfId| {
            let direction = self.mesh.direction(e);
            let speed = direction.dot(self.mesh.inward(side));
            direction * if speed > 0.3 { 1.0 / speed } else { 1.0 }
        };
        let before = ring[(first + n - 1) % n];
        let after = ring[(last + 1) % n];
        let right = slide(before, ring[first].twin());
        let left = slide(after, ring[last]);
        let (right, left) = (self.point(v, right), self.point(v, left));
        // The points on the way from the right side of the first edge to the left of the last
        let mut points = vec![right];
        for pair in chosen.windows(2) {
            let point = self.point(v, self.meet(ring, pair[0], pair[1]));
            for corner in sector(ring, pair[0], pair[1]) {
                self.corners[corner.index()] = vec![point];
            }
            points.push(point);
        }
        points.push(left);
        for (i, &at) in chosen.iter().enumerate() {
            self.arcs[ring[at].index()] = self.arc(v, points[i + 1], points[i], DVec3::ZERO);
        }
        self.corners[before.index()] = vec![right];
        self.corners[ring[last].index()] = vec![left];
        if n == 3 && !is_open {
            // The face at the end gets the arc as its outline
            let arc = self.arcs[ring[last].index()].iter().rev().copied();
            self.corners[after.index()] = arc.collect();
            return;
        }
        if n == 3 && chosen.len() == 1 {
            return;
        }
        if !is_open && self.is_hollow(ring, first) {
            // The gap would lie on the wrong side of the vertex, which moves onto the arc instead
            let arc = self.arcs[ring[first].index()].clone();
            let middle = self.segments / 2;
            let place = |i: usize| ring[(first + i) % n].index();
            for i in 2..n - 2 {
                self.corners[place(i)] = vec![arc[middle]];
            }
            self.corners[place(1)] = arc[..=middle].iter().rev().copied().collect();
            self.corners[place(n - 2)] = arc[middle..].iter().rev().copied().collect();
            return;
        }
        // The vertex stays, and the gap between it and the arcs is closed
        if !is_open || first >= 2 {
            self.corners[ring[(first + n - 2) % n].index()].insert(0, right);
        }
        self.corners[after.index()].push(left);
        for &at in chosen {
            // An arc through the old corner has a point at the vertex
            for i in 1..self.segments {
                let point = self.arcs[ring[at].index()][i];
                if self.offset(point).length() < 1e-9 {
                    self.arcs[ring[at].index()][i] = v.0;
                }
            }
            let arc = &self.arcs[ring[at].index()];
            let triangles = arc.windows(2).filter(|pair| !pair.contains(&v.0));
            self.patches.extend(triangles.map(|pair| Patch {
                like: ring[at],
                verts: vec![v.0, pair[1], pair[0]],
            }));
        }
    }

    /// Whether the faces at the end of an edge surround its arc, as at an inner corner of a
    /// recess. Otherwise they end in front of it.
    fn is_hollow(&self, ring: &[HalfId], first: usize) -> bool {
        let n = ring.len();
        let opposite = (1..n - 1).map(|i| ring[(first + i) % n]);
        let normals = opposite.filter_map(|h| self.mesh.face(h));
        let normal: DVec3 = normals.map(|f| self.mesh.face_normal(f)).sum();
        let arc = &self.arcs[ring[first].index()];
        let triangles = arc.windows(2);
        let gap: DVec3 = triangles
            .map(|pair| self.offset(pair[1]).cross(self.offset(pair[0])))
            .sum();
        // Close to a right angle neither way is wrong
        gap.dot(normal) < -0.1 * gap.length() * normal.length()
    }

    fn bevel_verts(&mut self, selection: &Selection) -> Result<(), EditError> {
        let mesh = self.mesh;
        let mut has_any = false;
        for id in mesh.existing(selection) {
            let v = VertId(id as u32);
            let Some(ring) = mesh.ring(v) else { continue };
            let is_open = ring.last().is_some_and(|&h| mesh.face(h).is_none());
            if is_open && ring.len() > 2 {
                continue;
            }
            has_any = true;
            let k = ring.len();
            let directions = ring.iter().map(|&h| mesh.direction(h));
            let points: Vec<u32> = directions.map(|d| self.point(v, d)).collect();
            if k == 2 {
                let arc = self.arc(v, points[1], points[0], DVec3::ZERO);
                self.corners[ring[1].index()] = arc.iter().rev().copied().collect();
                self.corners[ring[0].index()] = arc;
                continue;
            }
            let mut sides = Vec::with_capacity(k);
            let mut centers = Vec::with_capacity(k);
            for i in 0..k {
                let ends = [points[(i + 1) % k], points[i]];
                let arc = self.arc(v, ends[0], ends[1], DVec3::ZERO);
                sides.push(arc.iter().rev().copied().collect());
                centers.push(self.offset(ends[0]) + self.offset(ends[1]));
                self.corners[ring[i].index()] = arc;
            }
            self.patch(v, &sides, &centers, &ring);
        }
        match has_any {
            true => Ok(()),
            false => refuse("vertices at a border can only be bevelled at a corner of one face"),
        }
    }

    fn point(&mut self, v: VertId, offset: DVec3) -> u32 {
        self.added.push((v, offset));
        (self.mesh.points.len() + self.added.len()) as u32 - 1
    }

    /// The way from the old vertex to a point.
    fn offset(&self, point: u32) -> DVec3 {
        let added = (point as usize).checked_sub(self.mesh.points.len());
        added.map_or(DVec3::ZERO, |i| self.added[i].1)
    }

    /// The point between two bevelled edges that has the distance one from both.
    fn meet(&self, ring: &[HalfId], from: usize, to: usize) -> DVec3 {
        let mesh = self.mesh;
        let sides = [ring[from], ring[to].twin()].map(|h| mesh.inward(h));
        let corners: Vec<HalfId> = sector(ring, from, to).collect();
        let normals = corners.iter().filter_map(|&h| mesh.face(h));
        let normals: Vec<DVec3> = normals.map(|f| mesh.face_normal(f)).collect();
        if normals.iter().all(|n| n.dot(normals[0]) > 1.0 - 1e-12) {
            return between(sides);
        }
        // On an edge between two faces the point does not change their planes
        if let [_, e] = corners[..] {
            let direction = mesh.direction(e);
            let speeds = sides.map(|side| direction.dot(side));
            if speeds.iter().all(|&speed| speed > 0.3) {
                return direction * (1.0 / speeds[0] + 1.0 / speeds[1]) / 2.0;
            }
        }
        // As close as possible to all planes
        let outer = |n: DVec3| DMat3::from_cols(n * n.x, n * n.y, n * n.z);
        let start = DMat3::from_diagonal(DVec3::splat(1e-8));
        let vectors = normals.iter().chain(&sides);
        let matrix = vectors.fold(start, |sum, &n| sum + outer(n));
        (matrix.inverse() * (sides[0] + sides[1])).clamp_length_max(4.0)
    }

    /// Adds the points of an arc between two others. The apex is the corner that it rounds.
    fn arc(&mut self, v: VertId, from: u32, to: u32, apex: DVec3) -> Vec<u32> {
        let [a, b] = [from, to].map(|end| self.offset(end) - apex);
        let mut arc = vec![from];
        for i in 1..self.segments {
            let [x, y] = self.curve.at(i as f64 / self.segments as f64);
            arc.push(self.point(v, apex + a * x + b * y));
        }
        arc.push(to);
        arc
    }

    /// Fills the gap between at least three arcs, each from one corner to the next one,
    /// counterclockwise.
    fn patch(&mut self, v: VertId, sides: &[Vec<u32>], centers: &[DVec3], likes: &[HalfId]) {
        let exponent = self.curve.exponent;
        self.fill(v, sides, likes, |grid, border| {
            grid.surface(border, centers, exponent)
        });
    }

    /// Adds the faces between arcs. The surface gives the points inside for those around it.
    fn fill(
        &mut self,
        v: VertId,
        sides: &[Vec<u32>],
        likes: &[HalfId],
        surface: impl FnOnce(&Grid, &[DVec3]) -> Vec<DVec3>,
    ) {
        let k = sides.len();
        let segments = self.segments;
        let mut verts: Vec<u32> = sides
            .iter()
            .flat_map(|side| side[..segments].iter().copied())
            .collect();
        let border: Vec<DVec3> = verts.iter().map(|&p| self.offset(p)).collect();
        let grid = self
            .grids
            .entry(k)
            .or_insert_with(|| Grid::new(k, segments));
        let inner = surface(grid, &border);
        let faces = grid.faces.clone();
        verts.extend(inner.into_iter().map(|offset| self.point(v, offset)));
        self.patches
            .extend(faces.into_iter().map(|(corner, face)| Patch {
                like: likes[corner],
                verts: face.into_iter().map(|i| verts[i]).collect(),
            }));
    }

    /// The width at which the first edge would disappear.
    fn limit(&self) -> f64 {
        let mesh = self.mesh;
        let mut limit = f64::INFINITY;
        for h in mesh.faces().flat_map(|f| mesh.face_halves(f)) {
            let start = self.corners[h.index()].last();
            let end = self.corners[mesh.next(h).index()].first();
            let [start, end] = [start, end].map(|p| p.map_or(DVec3::ZERO, |&p| self.offset(p)));
            let growth = (end - start).dot(mesh.direction(h));
            if growth < -1e-9 {
                limit = limit.min(mesh.edge_length(h.edge()) / -growth);
            }
        }
        limit
    }

    /// The bevelled edges where the texture is cut, each with the ends of the new edge that takes
    /// its place. All edges around a face have it on the side of this face.
    fn seams(&self) -> Vec<(EdgeId, [u32; 2])> {
        let mesh = self.mesh;
        let edges = self.edges.iter().copied();
        let seams: Vec<EdgeId> = edges.filter(|&e| mesh.seam(e) == Seam::Cut).collect();
        let mut counts: HashMap<u32, usize> = HashMap::new();
        for f in seams.iter().flat_map(|&e| mesh.edge_faces(e)).flatten() {
            *counts.entry(f.0).or_default() += 1;
        }
        let n = self.segments;
        let rim = |e: EdgeId| {
            let [near, far] = e.halves().map(|h| &self.arcs[h.index()]);
            let sides = [[near[0], far[n]], [near[n], far[0]]];
            let score = |f: Option<FaceId>| f.map(|f| (counts[&f.0], Reverse(f.0)));
            let [left, right] = mesh.edge_faces(e).map(score);
            (e, sides[usize::from(right > left)])
        };
        seams.into_iter().map(rim).collect()
    }

    fn draft(self, width: f64) -> Draft<'a> {
        let mesh = self.mesh;
        let mut draft = Draft::new(mesh);
        for &(v, offset) in &self.added {
            draft.point(mesh.point(v) + offset * width, v);
        }
        let has_layers = !mesh.attrs(Domain::Corner).has_no_layers();
        for face in &mut draft.faces {
            let triangles = match has_layers {
                true => mesh.triangulate(face.like),
                false => Vec::new(),
            };
            let mut corners = Vec::with_capacity(face.corners.len());
            for corner in &face.corners {
                let new = &self.corners[corner.like.index()];
                let is_bevelled = self.is_bevelled[corner.like.edge().index()];
                let edge = corner.edge.filter(|_| !is_bevelled);
                if new.is_empty() {
                    corners.push(*corner);
                }
                for &vert in new.iter().filter(|_| has_layers) {
                    let place = mesh.place(&triangles, draft.points[vert as usize]);
                    draft.places.insert((face.like, vert), place);
                }
                corners.extend(new.iter().enumerate().map(|(i, &vert)| DraftCorner {
                    vert,
                    like: corner.like,
                    edge: edge.filter(|_| i + 1 == new.len()),
                }));
            }
            face.corners = corners;
        }
        for patch in &self.patches {
            if let Some(like) = mesh.face(patch.like) {
                let corners = patch.verts.iter().map(|&vert| DraftCorner {
                    vert,
                    like: patch.like,
                    edge: None,
                });
                draft.face(like, "bevel", corners.collect());
            }
        }
        for &e in &self.edges {
            let [h, twin] = e.halves();
            let tags = draft.tag_sets.with(mesh.edge_tags[e.index()], "bevel");
            let (near, far) = (&self.arcs[h.index()], &self.arcs[twin.index()]);
            let n = self.segments;
            for i in 0..n {
                // The first half looks like the face on the left
                let is_left = |i: usize| 2 * i <= n;
                let at_start = |i: usize| DraftCorner {
                    vert: near[i],
                    like: if is_left(i) { h } else { mesh.next(twin) },
                    edge: None,
                };
                let at_end = |i: usize| DraftCorner {
                    vert: far[n - i],
                    like: if is_left(i) { mesh.next(h) } else { twin },
                    edge: None,
                };
                let mut corners = vec![at_end(i), at_start(i), at_start(i + 1), at_end(i + 1)];
                corners.dedup_by_key(|corner| corner.vert);
                let like = if 2 * i < n { h } else { twin };
                if let Some(like) = mesh.face(like) {
                    draft.faces.push(DraftFace {
                        id: None,
                        origin: Origin::New,
                        like,
                        tags,
                        surface: NONE,
                        corners,
                    });
                }
            }
        }
        draft
    }
}

/// The half-edges from one place in a ring to the one before another. Their corners are the
/// ones between both.
fn sector(ring: &[HalfId], from: usize, to: usize) -> impl Iterator<Item = HalfId> + '_ {
    let n = ring.len();
    let count = (to + n - from - 1) % n + 1;
    (0..count).map(move |i| ring[(from + i) % n])
}

/// A superellipse from (1, 0) to (0, 1) that rounds the corner at zero. A place on it says which
/// parts of the vectors from the corner to both ends of an arc lead to a point.
#[derive(Clone)]
struct Curve {
    /// 2 is a circle, 1 a straight line.
    exponent: f64,
    /// The first half as many points and the distance of each from the start. The second half
    /// is the same the other way round.
    line: Vec<([f64; 2], f64)>,
}

impl Curve {
    fn new(profile: f64) -> Self {
        // A profile of 1 leads to infinity
        let exponent = (-2.0 * 2f64.ln() / profile.ln()).abs();
        let part = |x: f64| 1.0 - x.powf(2.0 / exponent);
        const STEPS: u32 = 2000;
        let angles = (0..=STEPS).map(|i| f64::from(i) / f64::from(STEPS) * FRAC_PI_4);
        let points: Vec<[f64; 2]> = match exponent < SQUARE {
            true => angles.map(|a| [part(a.sin()), part(a.cos())]).collect(),
            false => vec![[1.0, 0.0], [0.0, 0.0]],
        };
        let mut length = 0.0;
        let mut last = points[0];
        let line = points.into_iter().map(|point| {
            length += (point[0] - last[0]).hypot(point[1] - last[1]);
            last = point;
            (point, length)
        });
        Self {
            exponent,
            line: line.collect(),
        }
    }

    /// The place at a part of the length, from 0 to 1.
    fn at(&self, t: f64) -> [f64; 2] {
        if (self.exponent - 2.0).abs() < 1e-9 {
            let angle = t * FRAC_PI_2;
            return [1.0 - angle.sin(), 1.0 - angle.cos()];
        }
        if t > 0.5 {
            let [x, y] = self.at(1.0 - t);
            return [y, x];
        }
        let line = &self.line;
        let length = t * 2.0 * line[line.len() - 1].1;
        let i = line.partition_point(|&(_, l)| l < length);
        let i = i.clamp(1, line.len() - 1);
        let [(a, from), (b, to)] = [line[i - 1], line[i]];
        let t = (length - from) / (to - from);
        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
    }
}

/// The structure of a patch between arcs: a grid of quads at each corner. With an even number
/// of segments they meet in a point, otherwise there is a face in the middle.
struct Grid {
    corners: usize,
    segments: usize,
    /// The corner that each face belongs to and its vertices. The outline comes first, starting
    /// at the first corner, then the vertices inside.
    faces: Vec<(usize, Vec<usize>)>,
    /// The vertices next to each one inside.
    neighbors: Vec<Vec<usize>>,
}

impl Grid {
    fn new(corners: usize, segments: usize) -> Self {
        let outline = corners * segments;
        let half = segments / 2;
        let is_even = segments.is_multiple_of(2);
        // Number of rows inside that belong to one corner only
        let rows = if is_even { half.max(1) - 1 } else { half };
        let count = corners * half * rows + usize::from(is_even);
        let vert = |corner: usize, x: usize, y: usize| {
            let corner = corner % corners;
            let inner = |corner: usize, x: usize, y: usize| {
                outline + corner * half * rows + (x - 1) * rows + y - 1
            };
            match (x, y) {
                (x, 0) => (corner * segments + x) % outline,
                (0, y) => (corner * segments + outline - y) % outline,
                (x, y) if is_even && x == half && y == half => outline + count - 1,
                // The line in the middle belongs to the corner before
                (x, y) if is_even && y == half => inner((corner + corners - 1) % corners, half, x),
                (x, y) => inner(corner, x, y),
            }
        };
        let mut faces = Vec::new();
        for c in 0..corners {
            for (x, y) in (0..half).flat_map(|x| (0..half).map(move |y| (x, y))) {
                let quad = [(x, y), (x + 1, y), (x + 1, y + 1), (x, y + 1)];
                faces.push((c, quad.map(|(x, y)| vert(c, x, y)).to_vec()));
            }
            if !is_even {
                faces.extend((0..half).map(|y| {
                    let quad = [
                        vert(c, half, y),
                        vert(c + 1, y, half),
                        vert(c + 1, y + 1, half),
                        vert(c, half, y + 1),
                    ];
                    (c, quad.to_vec())
                }));
            }
        }
        if !is_even {
            faces.push((0, (0..corners).map(|c| vert(c, half, half)).collect()));
        }
        // Each edge inside occurs twice, which makes no difference for an average
        let mut neighbors = vec![Vec::new(); count];
        for (_, face) in &faces {
            for (i, &a) in face.iter().enumerate() {
                let b = face[(i + 1) % face.len()];
                for (a, b) in [(a, b), (b, a)] {
                    if a >= outline {
                        neighbors[a - outline].push(b);
                    }
                }
            }
        }
        Self {
            corners,
            segments,
            faces,
            neighbors,
        }
    }

    /// Finds values inside, each the average of its neighbours, for given ones on the outline.
    fn relax(&self, outline: Vec<DVec4>) -> Vec<DVec4> {
        let border = outline.len();
        let average = outline.iter().sum::<DVec4>() / border as f64;
        let size = outline
            .iter()
            .map(|v| v.distance(average))
            .fold(0.0, f64::max);
        let mut values = outline;
        values.resize(border + self.neighbors.len(), average);
        // Going a bit too far each time converges much faster
        let factor = 2.0 / (1.0 + (PI / (self.segments + 1) as f64).sin());
        for _ in 0..5000 {
            let mut change: f64 = 0.0;
            for (i, neighbors) in self.neighbors.iter().enumerate() {
                let sum: DVec4 = neighbors.iter().map(|&n| values[n]).sum();
                let step = sum / neighbors.len() as f64 - values[border + i];
                values[border + i] += step * factor;
                change = change.max(step.length());
            }
            if change <= 1e-13 * size {
                break;
            }
        }
        values.split_off(border)
    }

    /// The points inside. If the arcs belong to a corner like that of a box, they lie on the
    /// matching part of a sphere, or its counterpart for other profiles.
    fn surface(&self, outline: &[DVec3], centers: &[DVec3], exponent: f64) -> Vec<DVec3> {
        let center = centers.iter().sum::<DVec3>() / centers.len() as f64;
        let rounded = match self.corners {
            3 => self.octant(outline, center, exponent),
            _ if exponent > 1.0 + 1e-9 => self.dome(outline, center),
            _ => None,
        };
        rounded.unwrap_or_else(|| {
            let points = outline.iter().map(|p| p.extend(0.0)).collect();
            self.relax(points).iter().map(|p| p.truncate()).collect()
        })
    }

    /// Part of a superellipsoid whose axes go through three corners.
    fn octant(&self, outline: &[DVec3], center: DVec3, exponent: f64) -> Option<Vec<DVec3>> {
        let axes = [0, 1, 2].map(|i| outline[i * self.segments] - center);
        let matrix = DMat3::from_cols(axes[0], axes[1], axes[2]);
        let volume: f64 = axes.iter().map(|axis| axis.length()).product();
        if matrix.determinant().abs() <= 0.05 * volume {
            return None;
        }
        // One for points on the surface
        let measure = |p: DVec3| {
            let p = p.abs();
            let largest = p.max_element();
            if exponent > SQUARE || largest == 0.0 {
                return largest;
            }
            let sum: f64 = (p / largest)
                .to_array()
                .iter()
                .map(|x| x.powf(exponent))
                .sum();
            largest * sum.powf(1.0 / exponent)
        };
        let inverse = matrix.inverse();
        let mut values = Vec::with_capacity(outline.len());
        for &point in outline {
            let place = inverse * (point - center);
            let size = measure(place);
            if place.min_element() < -0.2 || !(0.4..2.5).contains(&size) {
                return None;
            }
            values.push((place / size).extend(size));
        }
        let inner = self.relax(values).into_iter().map(|value| {
            let place = value.truncate();
            center + matrix * (place * (value.w / measure(place)))
        });
        Some(inner.collect())
    }

    /// A surface whose distance from the centre changes evenly.
    fn dome(&self, outline: &[DVec3], center: DVec3) -> Option<Vec<DVec3>> {
        let polar = |&point: &DVec3| {
            let distance = point.distance(center);
            ((point - center).normalize_or_zero()).extend(distance)
        };
        let inner = self.relax(outline.iter().map(polar).collect());
        let place = |value: &DVec4| {
            let direction = value.truncate();
            // The centre is not on one side of the surface
            (direction.length() > 0.3).then(|| center + direction.normalize() * value.w)
        };
        inner.iter().map(place).collect()
    }
}
