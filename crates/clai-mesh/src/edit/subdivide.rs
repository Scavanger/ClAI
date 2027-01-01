//! Smooth surfaces from coarse ones: subdivision and creases.

use super::{EditError, refuse};
use crate::attr::{CREASE, NORMAL};
use crate::id::{EdgeId, FaceId, HalfId, NONE, REMOVED, VertId};
use crate::mesh::{Half, Mesh};
use crate::primitives::MAX_FACES;
use crate::select::{Element, Selection};
use glam::DVec3;

/// Each level has four times as many faces, so more would be a mistake.
pub const MAX_SUBDIVISIONS: u32 = 6;

/// How often an edge stays sharp before it gets round. It is infinite for a crease of 1.
fn sharpness(crease: f64) -> f64 {
    match crease >= 1.0 {
        true => f64::INFINITY,
        false => 10.0 * crease.max(0.0).powi(2),
    }
}

/// The opposite of [`sharpness`].
fn crease(sharpness: f64) -> f64 {
    (sharpness.max(0.0) / 10.0).sqrt().min(1.0)
}

/// The parts of a half-edge before and after the new vertex in its middle. The second edge has
/// another index.
fn pieces(h: HalfId, second: &[u32]) -> [HalfId; 2] {
    let rest = 2 * second[h.edge().index()];
    match h.0 & 1 {
        0 => [h, HalfId(rest)],
        _ => [HalfId(rest + 1), h],
    }
}

impl Mesh {
    /// Divides each face into quads around its middle, several times. Smooth surfaces follow the
    /// rules of Catmull and Clark, otherwise the shape stays the same. Borders and edges with a
    /// crease of 1 become smooth lines, those with a smaller one are in between.
    pub fn subdivide(&mut self, levels: u32, is_smooth: bool) -> Result<(), EditError> {
        if !(1..=MAX_SUBDIVISIONS).contains(&levels) {
            return refuse(format!("the level must be from 1 to {MAX_SUBDIVISIONS}"));
        }
        let corners = self.faces().map(|f| self.face_halves(f).count() as u64);
        let count = corners.sum::<u64>() * 4_u64.pow(levels - 1);
        if count > MAX_FACES {
            return refuse(format!(
                "this would create {count} faces, the limit is {MAX_FACES}"
            ));
        }
        self.atomic(|mesh, _| {
            // Without a point that sees all corners, the new faces would overlap
            let hidden = mesh.faces().filter(|&f| !mesh.sees_corners(f));
            let hidden = Selection::of_faces(mesh, hidden.collect::<Vec<_>>());
            if mesh.count(&hidden)? > 0 {
                let triangles = mesh.split_into_triangles(&hidden)?;
                mesh.pair_triangles(&triangles, 1.0)?;
            }
            for _ in 0..levels {
                mesh.subdivide_once(is_smooth);
            }
            Ok(())
        })
    }

    /// Sets how much edges resist a subdivision, from 0 for smooth to 1 for sharp.
    pub fn set_crease(&mut self, edges: &Selection, value: f64) -> Result<(), EditError> {
        edges.check_element(self, Element::Edge)?;
        if !(0.0..=1.0).contains(&value) {
            return refuse("the crease must be from 0 to 1");
        }
        let ids: Vec<usize> = self.existing(edges).collect();
        match self.edge_attrs.ensure::<f64>(CREASE) {
            Ok(layer) => ids.into_iter().for_each(|id| layer[id] = value),
            Err(error) => return refuse(error.to_string()),
        }
        Ok(())
    }

    /// Whether the mean of the corners lies inside of a face, with a free line to each corner.
    fn sees_corners(&self, f: FaceId) -> bool {
        let points: Vec<DVec3> = self.face_verts(f).map(|v| self.point(v)).collect();
        let middle = points.iter().sum::<DVec3>() / points.len() as f64;
        let normal = self.face_normal(f);
        let next = points.iter().cycle().skip(1);
        let mut sides = points.iter().zip(next);
        points.len() == 3
            || normal == DVec3::ZERO
            || sides.all(|(a, b)| (*a - middle).cross(*b - middle).dot(normal) >= 0.0)
    }

    fn subdivide_once(&mut self, is_smooth: bool) {
        // All faces look somewhere else afterwards
        self.corner_attrs.remove(NORMAL);
        let before = self.clone();
        let old_edges = before.halves.len() / 2;
        let edges: Vec<EdgeId> = before.edges().collect();
        let faces: Vec<FaceId> = before.faces().collect();
        let mean = |points: &mut dyn Iterator<Item = DVec3>| {
            let (sum, count) = points.fold((DVec3::ZERO, 0), |(sum, n), p| (sum + p, n + 1));
            sum / f64::from(count.max(1))
        };
        let mut centers = vec![DVec3::ZERO; before.face_half.len()];
        for &f in &faces {
            centers[f.index()] = mean(&mut before.face_verts(f).map(|v| before.point(v)));
        }
        let creases = before.edge_attrs.get::<f64>(CREASE);
        let sharp = |e: EdgeId| match before.is_border(e) {
            true => f64::INFINITY,
            false => creases.map_or(0.0, |creases| sharpness(creases[e.index()])),
        };
        let middle = |e: EdgeId| {
            let [a, b] = before.edge_verts(e).map(|v| before.point(v));
            a.midpoint(b)
        };

        // The old vertices move, then the middles of edges and faces follow as new ones
        if is_smooth {
            for v in before.verts() {
                if before.vert_half[v.index()] != NONE {
                    self.points[v.index()] = before.smooth_point(v, &centers, sharp);
                }
            }
        }
        let mut edge_vert = vec![NONE; old_edges];
        for &e in &edges {
            let halfway = middle(e);
            let point = match before.edge_faces(e) {
                [Some(a), Some(b)] if is_smooth => {
                    let between = centers[a.index()].midpoint(centers[b.index()]);
                    halfway.midpoint(between).lerp(halfway, sharp(e).min(1.0))
                }
                _ => halfway,
            };
            self.points.push(point);
            edge_vert[e.index()] = self.points.len() as u32 - 1;
        }
        let mut face_vert = vec![NONE; before.face_half.len()];
        for &f in &faces {
            self.points.push(centers[f.index()]);
            face_vert[f.index()] = self.points.len() as u32 - 1;
        }

        // Each edge becomes two. The first one keeps the index
        let mut second = vec![NONE; old_edges];
        for (i, &e) in edges.iter().enumerate() {
            second[e.index()] = (old_edges + i) as u32;
        }
        let pieces = |h: HalfId| pieces(h, &second);
        let blank = Half {
            next: NONE,
            prev: NONE,
            vert: REMOVED,
            face: NONE,
        };
        self.halves.resize(2 * (old_edges + edges.len()), blank);
        for h in edges.iter().flat_map(|e| e.halves()) {
            let [near, far] = pieces(h);
            self.halves[near.index()].vert = before.start(h).0;
            self.halves[far.index()].vert = edge_vert[h.edge().index()];
            self.halves[near.index()].face = NONE;
            self.halves[far.index()].face = NONE;
        }
        for h in edges.iter().flat_map(|e| e.halves()) {
            if before.face(h).is_none() {
                let [near, far] = pieces(h);
                self.link(near, far);
                self.link(far, pieces(before.next(h))[0]);
            }
        }
        // One more edge for each corner, from the middle of its edge to that of the face
        let mut parts: Vec<(FaceId, FaceId)> = Vec::new();
        let mut inner_of: Vec<(HalfId, HalfId)> = Vec::new();
        for &f in &faces {
            let corners: Vec<HalfId> = before.face_halves(f).collect();
            let first = self.halves.len() as u32;
            for &h in &corners {
                inner_of.push((h, HalfId(self.halves.len() as u32)));
                for vert in [edge_vert[h.edge().index()], face_vert[f.index()]] {
                    self.halves.push(Half { vert, ..blank });
                }
            }
            let inner = |i: usize| HalfId(first + 2 * i as u32);
            for (i, &h) in corners.iter().enumerate() {
                let last = (i + corners.len() - 1) % corners.len();
                let quad = [
                    pieces(h)[0],
                    inner(i),
                    inner(last).twin(),
                    pieces(corners[last])[1],
                ];
                let face = match i {
                    0 => f,
                    _ => {
                        self.face_half.push(NONE);
                        FaceId(self.face_half.len() as u32 - 1)
                    }
                };
                self.face_half[face.index()] = quad[0].0;
                for (k, &side) in quad.iter().enumerate() {
                    self.halves[side.index()].face = face.0;
                    self.link(side, quad[(k + 1) % 4]);
                }
                if i > 0 {
                    parts.push((face, f));
                }
            }
        }
        self.vert_half.resize(self.points.len(), NONE);
        for v in before
            .verts()
            .filter(|v| before.vert_half[v.index()] != NONE)
        {
            self.vert_half[v.index()] = pieces(HalfId(before.vert_half[v.index()]))[0].0;
        }
        for &e in &edges {
            let [a, b] = e.halves();
            // One without a face if there is any
            let outer = if before.face(a).is_none() { a } else { b };
            self.vert_half[edge_vert[e.index()] as usize] = pieces(outer)[1].0;
        }
        for &(_, inner) in &inner_of {
            let outward = inner.twin();
            let center = self.start(outward);
            self.vert_half[center.index()] = outward.0;
        }
        self.resize_layers();
        self.carry_layers(&before, &edges, &edge_vert, &face_vert, &second, &inner_of);
        for (new, old) in parts {
            self.face_attrs.copy(old.index(), new.index());
            self.face_tags[new.index()] = self.face_tags[old.index()];
            self.inherit_surface(new, &before, old);
        }
    }

    /// Gives the elements of a subdivided mesh the tags and attributes of the old ones, or a
    /// mixture of several.
    fn carry_layers(
        &mut self,
        before: &Self,
        edges: &[EdgeId],
        edge_vert: &[u32],
        face_vert: &[u32],
        second: &[u32],
        inner_of: &[(HalfId, HalfId)],
    ) {
        if let Some(creases) = self.edge_attrs.get_mut::<f64>(CREASE) {
            for value in creases.iter_mut().filter(|value| **value < 1.0) {
                *value = crease(sharpness(*value) - 1.0);
            }
        }
        for &e in edges {
            let [a, b] = before.edge_verts(e);
            let middle = edge_vert[e.index()] as usize;
            self.vert_attrs.mix([a.index(), b.index()], 0.5, middle);
            let tags = [a, b].map(|v| before.vert_tags[v.index()]);
            self.vert_tags[middle] = self.tag_sets.common(tags[0], tags[1]);
            let rest = second[e.index()] as usize;
            self.edge_attrs.copy(e.index(), rest);
            self.edge_tags[rest] = self.edge_tags[e.index()];
        }
        for f in before.faces() {
            let center = face_vert[f.index()] as usize;
            for (i, v) in before.face_verts(f).enumerate() {
                let part = 1.0 / (i as f64 + 1.0);
                self.vert_attrs.mix([center, v.index()], part, center);
            }
        }
        if self.corner_attrs.has_no_layers() {
            return;
        }
        // The new corners are at the old ones, in the middles of the edges and of the faces
        let old = &before.corner_attrs;
        for sides in inner_of.chunk_by(|a, b| before.face(a.0) == before.face(b.0)) {
            let center = sides[0].1.twin().index();
            for (i, &(h, inward)) in sides.iter().enumerate() {
                let (start, end) = (h.index(), before.next(h).index());
                let [near, far] = pieces(h, second).map(HalfId::index);
                self.corner_attrs.copy_from(old, start, near);
                for halfway in [far, inward.index()] {
                    let parts = [0.5, 0.5, 0.0];
                    self.corner_attrs
                        .blend_from(old, [start, end, end], parts, halfway);
                }
                // A running mean
                let part = 1.0 / (i as f64 + 1.0);
                self.corner_attrs.mix([center, near], part, center);
            }
            for &(_, inward) in &sides[1..] {
                self.corner_attrs.copy(center, inward.twin().index());
            }
        }
    }

    /// Where a smooth surface has an old vertex.
    fn smooth_point(&self, v: VertId, centers: &[DVec3], sharp: impl Fn(EdgeId) -> f64) -> DVec3 {
        let point = self.point(v);
        let (mut faces, mut ends, mut count) = (DVec3::ZERO, DVec3::ZERO, 0.0);
        let (mut line, mut sharp_count, mut sum) = (DVec3::ZERO, 0, 0.0);
        for h in self.vert_halves(v) {
            let end = self.point(self.end(h));
            let sharpness = sharp(h.edge());
            if sharpness > 0.0 {
                line += end;
                sharp_count += 1;
                sum += sharpness;
            }
            if let Some(f) = self.face(h) {
                faces += centers[f.index()];
            }
            ends += end;
            count += 1.0;
        }
        let smooth = || {
            let middles = (point + ends / count) / 2.0;
            (faces / count + 2.0 * middles + (count - 3.0) * point) / count
        };
        let held = match sharp_count {
            0 | 1 => return smooth(),
            2 => (6.0 * point + line) / 8.0,
            _ => point,
        };
        let sharpness = sum / f64::from(sharp_count);
        match sharpness >= 1.0 {
            true => held,
            false => smooth().lerp(held, sharpness),
        }
    }
}
