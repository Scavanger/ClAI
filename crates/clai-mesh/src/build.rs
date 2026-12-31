//! Building a mesh from a plain list of polygons.

use crate::id::{FaceId, HalfId, MAX_SLOTS, NONE};
use crate::mesh::{Half, Mesh};
use glam::DVec3;
use std::f64::consts::TAU;

/// Points and faces without any connectivity.
#[derive(Clone, Debug, Default)]
pub struct Polygons {
    pub points: Vec<DVec3>,
    /// Point indices of all faces, one face after the other.
    pub(crate) corners: Vec<u32>,
    /// Number of corners of each face.
    pub(crate) sizes: Vec<u32>,
}

impl Polygons {
    /// Adds a point and returns its index.
    pub fn point(&mut self, point: DVec3) -> u32 {
        self.points.push(point);
        self.points.len() as u32 - 1
    }

    /// Adds a face with point indices in counter-clockwise order and returns its index.
    pub fn face(&mut self, corners: impl IntoIterator<Item = u32>) -> usize {
        let before = self.corners.len();
        self.corners.extend(corners);
        self.sizes.push((self.corners.len() - before) as u32);
        self.sizes.len() - 1
    }
}

/// A mesh and how the input maps to it.
#[derive(Clone, Debug)]
pub struct Built {
    pub mesh: Mesh,
    /// The mesh face of each input face, `None` if it was dropped.
    pub faces: Vec<Option<FaceId>>,
    /// The mesh corner of each input corner, `None` if it was dropped.
    pub corners: Vec<Option<HalfId>>,
    pub repairs: Repairs,
}

/// What had to be changed to turn the polygons into a valid mesh.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Repairs {
    /// Faces with fewer than three different vertices.
    pub dropped_faces: usize,
    /// Edges shared by more than two faces, or by two faces with opposite orientation.
    pub split_edges: usize,
    /// Copies of vertices added to separate surfaces that only touch.
    pub added_verts: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BuildError {
    #[error("face {face} refers to point {point}, but there are only {count} points")]
    UnknownPoint {
        face: usize,
        point: u32,
        count: usize,
    },
    #[error("point {0} has a coordinate that is not a finite number")]
    NotFinite(usize),
    #[error("the mesh has too many elements")]
    TooLarge,
}

/// Faces while their edges are being matched. All lists are indexed by corner.
struct Corners {
    /// Working vertex where the corner is.
    vert: Vec<u32>,
    next: Vec<u32>,
    prev: Vec<u32>,
    face: Vec<u32>,
    /// Corner whose edge runs in the opposite direction, `NONE` on the border.
    twin: Vec<u32>,
}

/// Neighbouring corners around one vertex.
struct Fan {
    vert: u32,
    first: u32,
    /// Corner whose edge has no twin, `NONE` if the fan is closed.
    border_out: u32,
    /// Corner that follows an edge without a twin, `NONE` if the fan is closed.
    border_in: u32,
}

impl Mesh {
    /// Connects polygons to a mesh.
    ///
    /// Places where the surface is not manifold are cut open, so the result is always valid.
    /// Points that no face uses are left out.
    pub fn from_polygons(input: &Polygons) -> Result<Built, BuildError> {
        check(input)?;
        let mut repairs = Repairs::default();

        // Point of each working vertex. Corners that must not be connected to other faces
        // get a working vertex of their own.
        let mut source: Vec<u32> = (0..input.points.len() as u32).collect();
        let mut corners = Corners {
            vert: Vec::with_capacity(input.corners.len()),
            next: Vec::with_capacity(input.corners.len()),
            prev: Vec::with_capacity(input.corners.len()),
            face: Vec::with_capacity(input.corners.len()),
            twin: Vec::new(),
        };
        let mut corner_map = vec![NONE; input.corners.len()];
        let mut face_map = vec![None; input.sizes.len()];
        let mut face_first = Vec::with_capacity(input.sizes.len());
        let mut start = 0;
        let mut seen = Vec::new();
        for (f, &size) in input.sizes.iter().enumerate() {
            let range = start..start + size as usize;
            start = range.end;
            let points = &input.corners[range.clone()];
            // Without corners that repeat the one before them
            let kept: Vec<usize> = (0..points.len())
                .filter(|&i| points[i] != points[(i + points.len() - 1) % points.len()])
                .collect();
            seen.clear();
            seen.extend(kept.iter().map(|&i| points[i]));
            seen.sort_unstable();
            seen.dedup();
            if seen.len() < 3 {
                repairs.dropped_faces += 1;
                continue;
            }
            let face = face_first.len() as u32;
            let first = corners.vert.len() as u32;
            let count = kept.len() as u32;
            face_map[f] = Some(FaceId(face));
            face_first.push(first);
            for (i, &k) in kept.iter().enumerate() {
                let i = i as u32;
                let mut vert = points[k];
                if seen.len() < kept.len() && kept[..i as usize].iter().any(|&j| points[j] == vert)
                {
                    source.push(vert);
                    vert = source.len() as u32 - 1;
                }
                corner_map[range.start + k] = first + i;
                corners.vert.push(vert);
                corners.next.push(first + (i + 1) % count);
                corners.prev.push(first + (i + count - 1) % count);
                corners.face.push(face);
            }
        }

        let used_points = {
            let mut used: Vec<u32> = corners.vert.iter().map(|&v| source[v as usize]).collect();
            used.sort_unstable();
            used.dedup();
            used.len()
        };

        // Usually one pass. Another one follows only if two edges would still connect the
        // same vertices; one of the faces is then cut out completely.
        let (fans, fan_vert, points) = loop {
            let (split_edges, touches_split) = corners.match_edges(&source, &input.points);
            let fans = corners.fans();
            let (fan_vert, points) = assign_verts(&fans, &touches_split, &source, &input.points);
            let conflicts = corners.parallel_edges(&fans, &fan_vert);
            if conflicts.is_empty() {
                repairs.split_edges = split_edges;
                repairs.added_verts = points.len() - used_points;
                break (fans, fan_vert, points);
            }
            for face in conflicts {
                let first = face_first[face as usize];
                let mut c = first;
                loop {
                    source.push(source[corners.vert[c as usize] as usize]);
                    corners.vert[c as usize] = source.len() as u32 - 1;
                    c = corners.next[c as usize];
                    if c == first {
                        break;
                    }
                }
            }
        };
        if points.len() > MAX_SLOTS || corners.vert.len() * 2 > MAX_SLOTS {
            return Err(BuildError::TooLarge);
        }

        let (mesh, half_of) = corners.into_mesh(&fans, &fan_vert, points, &face_first);
        Ok(Built {
            mesh,
            faces: face_map,
            corners: corner_map
                .into_iter()
                .map(|c| (c != NONE).then(|| HalfId(half_of[c as usize])))
                .collect(),
            repairs,
        })
    }
}

fn check(input: &Polygons) -> Result<(), BuildError> {
    if input.points.len() > MAX_SLOTS || input.corners.len() > MAX_SLOTS / 2 {
        return Err(BuildError::TooLarge);
    }
    if let Some(i) = input.points.iter().position(|p| !p.is_finite()) {
        return Err(BuildError::NotFinite(i));
    }
    let mut start = 0;
    for (face, &size) in input.sizes.iter().enumerate() {
        let end = start + size as usize;
        for &point in &input.corners[start..end] {
            if point as usize >= input.points.len() {
                return Err(BuildError::UnknownPoint {
                    face,
                    point,
                    count: input.points.len(),
                });
            }
        }
        start = end;
    }
    Ok(())
}

impl Corners {
    fn end(&self, c: u32) -> u32 {
        self.vert[self.next[c as usize] as usize]
    }

    /// Finds the twin of each corner. Returns the number of edges that had to be split and
    /// marks the working vertices at their ends.
    fn match_edges(&mut self, source: &[u32], points: &[DVec3]) -> (usize, Vec<bool>) {
        let count = self.vert.len() as u32;
        let key = |c: u32| {
            let (a, b) = (self.vert[c as usize], self.end(c));
            (a.min(b), a.max(b))
        };
        let mut order: Vec<(u32, u32, u32)> = (0..count)
            .map(|c| {
                let (a, b) = key(c);
                (a, b, c)
            })
            .collect();
        order.sort_unstable();

        let mut twin = vec![NONE; count as usize];
        let mut touches_split = vec![false; source.len()];
        let mut split_edges = 0;
        for group in order.chunk_by(|x, y| (x.0, x.1) == (y.0, y.1)) {
            let (a, b, first) = group[0];
            match group {
                [_] => {}
                [_, (_, _, second)] if self.vert[first as usize] != self.vert[*second as usize] => {
                    twin[first as usize] = *second;
                    twin[*second as usize] = first;
                }
                _ => {
                    split_edges += 1;
                    touches_split[a as usize] = true;
                    touches_split[b as usize] = true;
                    for (x, y) in self.pair_by_angle(group, source, points) {
                        twin[x as usize] = y;
                        twin[y as usize] = x;
                    }
                }
            }
        }
        self.twin = twin;
        (split_edges, touches_split)
    }

    /// Pairs the faces around an edge so that each pair encloses solid material. Two boxes
    /// that touch along an edge therefore stay two boxes.
    fn pair_by_angle(
        &self,
        group: &[(u32, u32, u32)],
        source: &[u32],
        points: &[DVec3],
    ) -> Vec<(u32, u32)> {
        let point = |c: u32| points[source[self.vert[c as usize] as usize] as usize];
        // Normal of the face and the direction from the edge into the face
        let frame = |c: u32| {
            let origin = point(c);
            let mut normal = DVec3::ZERO;
            let mut current = self.next[c as usize];
            loop {
                let next = self.next[current as usize];
                if next == c {
                    break;
                }
                normal += (point(current) - origin).cross(point(next) - origin);
                current = next;
            }
            let normal = normal.normalize_or_zero();
            let along = (point(self.next[c as usize]) - origin).normalize_or_zero();
            (normal, normal.cross(along))
        };
        let (forward, mut backward): (Vec<u32>, Vec<u32>) = group
            .iter()
            .map(|g| g.2)
            .partition(|&c| self.vert[c as usize] == group[0].0);
        let mut pairs = Vec::new();
        for f in forward {
            let (normal, inward) = frame(f);
            let angle = |c: u32| {
                let (_, other) = frame(c);
                let angle = other.dot(-normal).atan2(other.dot(inward));
                // Faces that lie on each other enclose nothing
                if angle < 1e-9 { angle + TAU } else { angle }
            };
            let best = (0..backward.len())
                .min_by(|&x, &y| angle(backward[x]).total_cmp(&angle(backward[y])));
            if let Some(best) = best {
                pairs.push((f, backward.remove(best)));
            }
        }
        pairs
    }

    fn fans(&self) -> Vec<Fan> {
        let mut fans = Vec::new();
        let mut visited = vec![false; self.vert.len()];
        for first in 0..self.vert.len() as u32 {
            if visited[first as usize] {
                continue;
            }
            visited[first as usize] = true;
            let mut fan = Fan {
                vert: self.vert[first as usize],
                first,
                border_out: NONE,
                border_in: NONE,
            };
            let mut c = first;
            loop {
                let twin = self.twin[c as usize];
                if twin == NONE {
                    fan.border_out = c;
                    break;
                }
                c = self.next[twin as usize];
                if c == first {
                    break;
                }
                visited[c as usize] = true;
            }
            if fan.border_out != NONE {
                c = first;
                loop {
                    let twin = self.twin[self.prev[c as usize] as usize];
                    if twin == NONE {
                        fan.border_in = c;
                        break;
                    }
                    c = twin;
                    visited[c as usize] = true;
                }
            }
            fans.push(fan);
        }
        fans
    }

    /// The final vertex of each corner.
    fn final_verts(&self, fans: &[Fan], fan_vert: &[u32]) -> Vec<u32> {
        let mut verts = vec![NONE; self.vert.len()];
        for (fan, &vert) in fans.iter().zip(fan_vert) {
            let start = if fan.border_in == NONE {
                fan.first
            } else {
                fan.border_in
            };
            let mut c = start;
            loop {
                verts[c as usize] = vert;
                let twin = self.twin[c as usize];
                if twin == NONE {
                    break;
                }
                c = self.next[twin as usize];
                if c == start {
                    break;
                }
            }
        }
        verts
    }

    /// Faces that have to be cut out because another edge connects the same vertices.
    fn parallel_edges(&self, fans: &[Fan], fan_vert: &[u32]) -> Vec<u32> {
        let verts = self.final_verts(fans, fan_vert);
        let mut edges: Vec<(u32, u32, u32)> = (0..self.vert.len() as u32)
            .filter(|&c| self.twin[c as usize] == NONE || self.twin[c as usize] > c)
            .map(|c| {
                let (a, b) = (verts[c as usize], verts[self.next[c as usize] as usize]);
                (a.min(b), a.max(b), c)
            })
            .collect();
        edges.sort_unstable();
        let mut faces: Vec<u32> = edges
            .windows(2)
            .filter(|w| (w[0].0, w[0].1) == (w[1].0, w[1].1))
            .map(|w| self.face[w[1].2 as usize])
            .collect();
        faces.sort_unstable();
        faces.dedup();
        faces
    }

    /// Creates the mesh and returns the half-edge of each corner as well.
    fn into_mesh(
        self,
        fans: &[Fan],
        fan_vert: &[u32],
        points: Vec<DVec3>,
        face_first: &[u32],
    ) -> (Mesh, Vec<u32>) {
        let verts = self.final_verts(fans, fan_vert);
        let mut half_of = vec![NONE; verts.len()];
        let mut halves = Vec::with_capacity(verts.len() + verts.len() / 8);
        for c in 0..verts.len() {
            if half_of[c] != NONE {
                continue;
            }
            half_of[c] = halves.len() as u32;
            if self.twin[c] != NONE {
                half_of[self.twin[c] as usize] = halves.len() as u32 + 1;
            }
            for vert in [verts[c], verts[self.next[c] as usize]] {
                halves.push(Half {
                    next: NONE,
                    prev: NONE,
                    vert,
                    face: NONE,
                });
            }
        }
        for c in 0..verts.len() {
            let half = &mut halves[half_of[c] as usize];
            half.next = half_of[self.next[c] as usize];
            half.prev = half_of[self.prev[c] as usize];
            half.face = self.face[c];
        }

        // Link the border. If several fans share a vertex, each border continues at the next.
        let mut vert_half = vec![NONE; points.len()];
        let mut open: Vec<(u32, u32, u32)> = Vec::new();
        for (fan, &vert) in fans.iter().zip(fan_vert) {
            if fan.border_out == NONE {
                vert_half[vert as usize] = half_of[fan.first as usize];
            } else {
                let into = half_of[fan.border_out as usize] ^ 1;
                let out = half_of[self.prev[fan.border_in as usize] as usize] ^ 1;
                open.push((vert, out, into));
            }
        }
        open.sort_unstable();
        for group in open.chunk_by(|x, y| x.0 == y.0) {
            vert_half[group[0].0 as usize] = group[0].1;
            for (i, &(_, _, into)) in group.iter().enumerate() {
                let out = group[(i + 1) % group.len()].1;
                halves[into as usize].next = out;
                halves[out as usize].prev = into;
            }
        }

        let mut mesh = Mesh {
            face_half: face_first.iter().map(|&c| half_of[c as usize]).collect(),
            points,
            vert_half,
            halves,
            ..Mesh::default()
        };
        mesh.vert_attrs.resize(mesh.points.len());
        mesh.corner_attrs.resize(mesh.halves.len());
        mesh.edge_attrs.resize(mesh.halves.len() / 2);
        mesh.face_attrs.resize(mesh.face_half.len());
        (mesh, half_of)
    }
}

/// Decides which fans share a vertex. Returns the vertex of each fan and all points.
fn assign_verts(
    fans: &[Fan],
    touches_split: &[bool],
    source: &[u32],
    points: &[DVec3],
) -> (Vec<u32>, Vec<DVec3>) {
    let mut order: Vec<u32> = (0..fans.len() as u32).collect();
    order.sort_by_key(|&i| (fans[i as usize].vert, i));
    let mut fan_vert = vec![NONE; fans.len()];
    let mut result = Vec::with_capacity(source.len());
    let mut copies = Vec::new();
    for group in order.chunk_by(|&x, &y| fans[x as usize].vert == fans[y as usize].vert) {
        let vert = fans[group[0] as usize].vert as usize;
        let point = points[source[vert] as usize];
        let kept = result.len() as u32;
        result.push(point);
        let mut kept_is_open = None;
        for &i in group {
            let is_open = fans[i as usize].border_out != NONE;
            let shares = match kept_is_open {
                None => true,
                Some(kept_is_open) => kept_is_open && is_open && !touches_split[vert],
            };
            if shares {
                kept_is_open = Some(is_open);
                fan_vert[i as usize] = kept;
            } else {
                copies.push((i, point));
            }
        }
    }
    // Copies come last, so vertices keep the order of the input points
    for (i, point) in copies {
        fan_vert[i as usize] = result.len() as u32;
        result.push(point);
    }
    (fan_vert, result)
}
