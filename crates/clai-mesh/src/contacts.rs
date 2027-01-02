//! Which parts of a model touch, hang in the air or reach into each other.

use crate::edit::{Boolean, root};
use crate::geometry::Bounds;
use crate::mesh::Mesh;
use crate::tree::{Tree, Triangle, apart, crossing};
use glam::{DAffine3, DVec3};
use std::collections::BTreeMap;

/// Parts that are closer touch each other, relative to the size of both together.
const TOUCHING: f64 = 1.5e-3;
/// Parts that reach less far into each other only touch, relative to the size of both together.
const REACHING: f64 = 1e-5;
/// Points of each part that are tested if their surfaces do not cross.
const SAMPLES: usize = 16;
/// Searching the closest part for each of more would take too long.
const MAX_SEARCHED: usize = 100;
/// More pieces, such as blades of grass, are not compared.
const MAX_PIECES: usize = 20_000;

/// Meshes in scene coordinates, each divided into the pieces that are not connected.
#[derive(Default)]
pub struct Bodies {
    pieces: Vec<Piece>,
    /// Number of pieces of each mesh.
    counts: Vec<usize>,
}

struct Piece {
    /// The number of its mesh.
    body: usize,
    tree: Tree,
    bounds: Bounds,
    /// A point on its surface.
    point: DVec3,
    is_closed: bool,
}

/// Pieces that touch each other, but nothing that stands on the ground.
#[derive(Clone, Debug, PartialEq)]
pub struct Floating {
    /// The numbers of their meshes, without repetitions.
    pub bodies: Vec<usize>,
    /// Whether all pieces of these meshes belong to it.
    pub is_whole: bool,
    /// Diagonal of the box around it.
    pub size: f64,
    /// The closest other mesh and the distance to it.
    pub nearest: Option<(usize, f64)>,
}

impl Bodies {
    /// Adds a mesh. Its number is how many were added before.
    pub fn add(&mut self, mesh: &Mesh, world: &DAffine3) {
        let body = self.counts.len();
        let shells = mesh.shells(0.0).of_faces;
        let mut open = vec![false; shells.len()];
        for e in mesh.edges().filter(|&e| mesh.is_border(e)) {
            let faces = mesh.edge_faces(e).into_iter().flatten();
            faces.for_each(|f| open[shells[f.index()] as usize] = true);
        }
        let mut pieces: BTreeMap<u32, Vec<Triangle>> = BTreeMap::new();
        for f in mesh.faces() {
            let triangles = mesh.triangulate(f).into_iter().map(|corners| Triangle {
                points: corners.map(|h| world.transform_point3(mesh.point(mesh.start(h)))),
                id: f.0,
            });
            pieces
                .entry(shells[f.index()])
                .or_default()
                .extend(triangles);
        }
        let count = self.pieces.len();
        for (shell, triangles) in pieces {
            let points = triangles.iter().flat_map(|t| t.points);
            let Some(bounds) = Bounds::of(points) else {
                continue;
            };
            self.pieces.push(Piece {
                body,
                bounds,
                point: triangles[0].points[0],
                is_closed: !open[shell as usize],
                tree: Tree::new(triangles),
            });
        }
        self.counts.push(self.pieces.len() - count);
    }

    /// Searches for pieces that have no contact with the others. Parts that reach down to the
    /// lowest point or stand on a height of zero do not float.
    pub fn floating(&self) -> Vec<Floating> {
        if self.pieces.len() > MAX_PIECES {
            return Vec::new();
        }
        let mut roots = self.connected();
        let bounds = self.pieces.iter().map(|piece| piece.bounds);
        let Some(all) = bounds.reduce(Bounds::union) else {
            return Vec::new();
        };
        let slack = TOUCHING * all.size().length();
        let mut groups: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
        for i in 0..self.pieces.len() {
            groups
                .entry(root(&mut roots, i as u32))
                .or_default()
                .push(i);
        }
        let stands = |i: &usize| {
            let low = self.pieces[*i].bounds.min.y;
            low <= all.min.y + slack || low.abs() <= slack
        };
        let floating = groups.values().filter(|group| !group.iter().any(stands));
        let floating = floating.enumerate().map(|(i, group)| {
            let mut bodies: Vec<usize> = group.iter().map(|&i| self.pieces[i].body).collect();
            bodies.dedup();
            let pieces: usize = bodies.iter().map(|&body| self.counts[body]).sum();
            let bounds = group.iter().map(|&i| self.pieces[i].bounds);
            let bounds = bounds.reduce(Bounds::union);
            Floating {
                bodies,
                size: bounds.map_or(0.0, |bounds| bounds.size().length()),
                is_whole: pieces == group.len(),
                nearest: (i < MAX_SEARCHED)
                    .then(|| self.nearest(group, &roots))
                    .flatten(),
            }
        });
        floating.collect()
    }

    /// Gives pieces that touch each other, directly or through others, the same root.
    fn connected(&self) -> Vec<u32> {
        let mut roots: Vec<u32> = (0..self.pieces.len() as u32).collect();
        let bounds = self.pieces.iter().map(|piece| piece.bounds);
        for (i, k) in close_pairs(&bounds.collect::<Vec<_>>(), TOUCHING) {
            let [a, b] = [i, k].map(|i| root(&mut roots, i as u32));
            if a != b && self.touch(&self.pieces[i], &self.pieces[k]) {
                roots[a.max(b) as usize] = a.min(b);
            }
        }
        roots
    }

    fn touch(&self, a: &Piece, b: &Piece) -> bool {
        let slack = TOUCHING * a.bounds.union(b.bounds).size().length();
        let is_in = |piece: &Piece, point: DVec3| piece.is_closed && piece.tree.encloses(point);
        // A part in the cavity of another mesh is not inside of its material
        let is_in_body = |body: usize, point: DVec3| {
            let pieces = self.pieces.iter().filter(|piece| piece.body == body);
            pieces.filter(|piece| is_in(piece, point)).count() % 2 == 1
        };
        a.tree.distance(&b.tree, slack).is_some()
            || match a.body == b.body {
                true => is_in(a, b.point) || is_in(b, a.point),
                false => is_in_body(a.body, b.point) || is_in_body(b.body, a.point),
            }
    }

    fn nearest(&self, group: &[usize], roots: &[u32]) -> Option<(usize, f64)> {
        let mut roots = roots.to_vec();
        let own = root(&mut roots, group[0] as u32);
        let others = (0..self.pieces.len()).filter(|&i| root(&mut roots, i as u32) != own);
        let others: Vec<usize> = others.collect();
        let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
        for &i in group {
            let gap = |k: usize| apart(&self.pieces[i].bounds, &self.pieces[k].bounds);
            pairs.extend(others.iter().map(|&k| (gap(k), i, k)));
        }
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut best: Option<(usize, f64)> = None;
        for (least, i, k) in pairs {
            let limit = best.map_or(f64::INFINITY, |(_, distance)| distance);
            if least >= limit {
                break;
            }
            let (piece, other) = (&self.pieces[i], &self.pieces[k]);
            if let Some(distance) = piece.tree.distance(&other.tree, limit)
                && distance < limit
            {
                best = Some((other.body, distance));
            }
        }
        best
    }
}

/// Pairs of boxes that are not farther apart than a part of their common size.
fn close_pairs(bounds: &[Bounds], part: f64) -> Vec<(usize, usize)> {
    let all = bounds.iter().copied().reduce(Bounds::union);
    let most = part * all.map_or(0.0, |all| all.size().length());
    let mut order: Vec<usize> = (0..bounds.len()).collect();
    order.sort_by(|&a, &b| bounds[a].min.x.total_cmp(&bounds[b].min.x));
    let mut pairs = Vec::new();
    for (i, &a) in order.iter().enumerate() {
        let next = order[i + 1..].iter();
        for &b in next.take_while(|&&b| bounds[b].min.x <= bounds[a].max.x + most) {
            let slack = part * bounds[a].union(bounds[b]).size().length();
            if apart(&bounds[a], &bounds[b]) <= slack {
                pairs.push((a.min(b), a.max(b)));
            }
        }
    }
    pairs.sort_unstable();
    pairs
}

/// Meshes in scene coordinates that are compared with each other.
#[derive(Default)]
pub struct Volumes {
    volumes: Vec<Volume>,
}

struct Volume {
    mesh: Mesh,
    tree: Tree,
    bounds: Bounds,
    /// The number of its mesh.
    body: usize,
}

/// Two meshes that reach into each other.
#[derive(Clone, Debug, PartialEq)]
pub struct Overlap {
    /// The numbers of the meshes.
    pub bodies: [usize; 2],
    /// The smallest side of the box around the common space. `None` if one of them is open.
    pub depth: Option<f64>,
    /// The middle of the common space, or of the lines in which they cross.
    pub center: DVec3,
}

impl Volumes {
    /// Adds a mesh with its number.
    pub fn add(&mut self, body: usize, mesh: &Mesh, world: &DAffine3) {
        let mut mesh = mesh.clone();
        mesh.transform(world);
        if let Some(bounds) = mesh.bounds().filter(|_| mesh.face_count() > 0) {
            self.volumes.push(Volume {
                tree: mesh.tree_of(mesh.faces()),
                mesh,
                bounds,
                body,
            });
        }
    }

    /// The meshes that reach into each other, in the order in which they were added.
    pub fn overlaps(&self) -> Vec<Overlap> {
        let bounds: Vec<Bounds> = self.volumes.iter().map(|volume| volume.bounds).collect();
        let pairs = close_pairs(&bounds, 0.0).into_iter();
        pairs
            .filter_map(|(i, k)| self.volumes[i].overlap(&self.volumes[k]))
            .collect()
    }
}

impl Volume {
    fn overlap(&self, other: &Self) -> Option<Overlap> {
        let slack = REACHING * self.bounds.union(other.bounds).size().length();
        let mut lines: Vec<DVec3> = Vec::new();
        let is_closed = self.mesh.is_closed() && other.mesh.is_closed();
        self.tree.pairs(&other.tree, 0.0, |a, b| {
            lines.extend(crossing(&a.points, &b.points, slack).into_iter().flatten());
            // The lines are only needed to find the middle of open meshes
            !is_closed || lines.is_empty()
        });
        if lines.is_empty() && !self.reaches_into(other, slack) && !other.reaches_into(self, slack)
        {
            return None;
        }
        let bodies = [self.body, other.body];
        if is_closed {
            let mut common = self.mesh.clone();
            let cutter = [other.mesh.clone()];
            if common.boolean(&cutter, Boolean::Intersect).is_ok() {
                let bounds = common.bounds()?;
                let depth = bounds.size().min_element();
                return (depth > slack).then(|| Overlap {
                    bodies,
                    depth: Some(depth),
                    center: bounds.center(),
                });
            }
        }
        let inner = || match self.bounds.size().length() < other.bounds.size().length() {
            true => self.bounds,
            false => other.bounds,
        };
        Some(Overlap {
            bodies,
            depth: None,
            center: Bounds::of(lines).unwrap_or_else(inner).center(),
        })
    }

    /// Whether a point just below the surface is inside the other mesh.
    fn reaches_into(&self, other: &Self, slack: f64) -> bool {
        if !other.mesh.is_closed() {
            return false;
        }
        let step = self.mesh.face_count().div_ceil(SAMPLES);
        let mut faces = self.mesh.faces().step_by(step);
        faces.any(|f| {
            let inwards = self.mesh.face_normal(f) * -2.0 * slack;
            let triangles = self.mesh.triangulate(f);
            triangles.first().is_some_and(|corners| {
                let points = corners.map(|h| self.mesh.point(self.mesh.start(h)));
                let center = points.iter().sum::<DVec3>() / 3.0;
                other.tree.encloses(center + inwards)
            })
        })
    }
}
