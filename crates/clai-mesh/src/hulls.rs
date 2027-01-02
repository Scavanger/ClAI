//! Convex hulls around a shape, for collisions in engines.
//!
//! Engines calculate fast with convex shapes only. So a shape is cut with planes until the hulls
//! of its pieces are not much larger than the shape itself, always where this removes the most
//! empty space. Afterwards hulls are joined again where this adds the least.

use crate::build::Polygons;
use crate::edit::{EditError, refuse, root};
use crate::geometry::Bounds;
use crate::id::{FaceId, VertId};
use crate::mesh::Mesh;
use glam::DVec3;
use manifold3d::{Manifold, MeshGL64};
use std::collections::HashMap;

/// Pieces with more triangles are reduced first. Nobody notices it in a hull.
const MAX_TRIANGLES: usize = 1000;
/// More hulls are not compared with each other.
const MAX_COMPARED: usize = 100;
/// Planes at regular distances that are tried on each axis.
const STEPS: u32 = 8;
/// Planes through the most points that are tried on each axis.
const LEVELS: usize = 8;
/// What is thinner has no volume, relative to its size.
const FLAT: f64 = 1e-3;
/// A cut has to remove at least this part of the empty space, otherwise halves are better.
const WORTH: f64 = 0.02;

/// What stands out less from another hull does not need its own one, relative to the size of that.
const DETAIL: f64 = 0.02;
/// The largest hulls, which may carry such details.
const MAX_CARRIERS: usize = 16;

/// How closely hulls follow a shape.
#[derive(Clone, Copy, Debug)]
pub struct Hulls {
    /// The largest number of hulls.
    pub max: usize,
    /// How much larger than the shape they may be together, as a part of its volume.
    pub error: f64,
    /// The largest number of vertices of each hull.
    pub verts: usize,
}

/// A part of the shape and the hull around it.
struct Piece {
    /// `None` if it is not solid, so that it cannot be cut.
    solid: Option<Manifold>,
    hull: Hull,
    /// Volume of the hull outside of the solid.
    excess: f64,
}

#[derive(Clone)]
struct Hull {
    points: Vec<DVec3>,
    volume: f64,
}

impl Hulls {
    /// Hulls around everything in the meshes, which have to be in the same coordinates.
    pub fn around(self, meshes: &[Mesh]) -> Result<Vec<Mesh>, EditError> {
        if self.max == 0 || self.verts < 4 {
            return refuse("needs at least one hull with four vertices");
        }
        if self.error.is_nan() || self.error < 0.0 {
            return refuse("the error must not be negative");
        }
        let mut pieces: Vec<Piece> = Vec::new();
        for mesh in meshes {
            pieces.extend(solids(mesh)?);
        }
        let sizes = pieces.iter().filter_map(|piece| piece.hull.bounds());
        let Some(size) = sizes.reduce(Bounds::union).map(|all| all.size().length()) else {
            return refuse("there are no faces");
        };
        for piece in &mut pieces {
            if piece.hull.volume <= 0.0 {
                piece.hull = Hull::thick(&piece.hull.points, FLAT * size);
            }
        }
        pieces.retain(|piece| piece.hull.volume > 0.0);
        if pieces.is_empty() {
            return refuse("the shape has no size");
        }

        let volume: f64 = pieces.iter().map(|p| p.hull.volume - p.excess).sum();
        let allowed = self.error * volume;
        // Some of the cuts turn out to be useless
        let cuts = if self.max > 1 { 2 * self.max } else { 0 };
        for _ in 0..cuts {
            let excess = pieces.iter().map(|piece| piece.excess);
            if excess.clone().sum::<f64>() <= allowed {
                break;
            }
            let worst = excess.enumerate().max_by(|a, b| a.1.total_cmp(&b.1));
            let Some(worst) = worst.map(|(i, _)| i) else {
                break;
            };
            match pieces[worst].cut() {
                Some(parts) => {
                    pieces.swap_remove(worst);
                    pieces.extend(parts);
                }
                // Look at the next one
                None => pieces[worst].excess = 0.0,
            }
        }
        let hulls: Vec<Hull> = pieces.into_iter().map(|piece| piece.hull).collect();
        let hulls = without_details(hulls);
        let total: f64 = hulls.iter().map(|hull| hull.volume).sum();
        let hulls = join(hulls, self.max, (volume + allowed - total).max(0.0));
        let meshes = hulls.iter().map(|hull| hull.mesh(self.verts));
        meshes.collect()
    }
}

/// The separate pieces of a mesh.
fn solids(mesh: &Mesh) -> Result<Vec<Piece>, EditError> {
    let mut roots: Vec<u32> = (0..mesh.points.len() as u32).collect();
    for e in mesh.edges() {
        let [a, b] = mesh.edge_verts(e).map(|v| root(&mut roots, v.0));
        roots[a.max(b) as usize] = a.min(b);
    }
    let mut parts: Vec<(Vec<FaceId>, bool)> = Vec::new();
    let mut part_of: HashMap<u32, usize> = HashMap::new();
    for f in mesh.faces() {
        let Some(v) = mesh.face_verts(f).next() else {
            continue;
        };
        let part = *part_of.entry(root(&mut roots, v.0)).or_insert(parts.len());
        if part == parts.len() {
            parts.push((Vec::new(), true));
        }
        parts[part].0.push(f);
        let mut edges = mesh.face_halves(f).map(|h| h.edge());
        parts[part].1 &= !edges.any(|e| mesh.is_border(e));
    }

    let mut pieces: Vec<Piece> = Vec::new();
    let mut cavities: Vec<Hull> = Vec::new();
    for (faces, is_closed) in parts {
        let mut own = None;
        let count = |f: &FaceId| mesh.face_halves(*f).count() - 2;
        if faces.iter().map(count).sum::<usize>() > MAX_TRIANGLES {
            let mut part = Mesh::from_polygons(&outlines(mesh, &faces));
            if let Ok(part) = &mut part {
                part.mesh.reduce(MAX_TRIANGLES, f64::INFINITY)?;
            }
            own = part.ok().map(|part| part.mesh);
        }
        let (source, faces) = match &own {
            Some(own) => (own, own.faces().collect()),
            None => (mesh, faces),
        };
        let triangles = faces.iter().flat_map(|&f| source.triangulate(f));
        let triangles = triangles.map(|triangle| triangle.map(|h| source.start(h)));
        let triangles: Vec<[VertId; 3]> = triangles.collect();
        let (points, indices) = packed(source, &triangles);
        let hull = Hull::around(&points);
        let solid = is_closed.then(|| solid(&points, &indices)).flatten();
        match solid.map(|solid| (solid.volume(), solid)) {
            Some((volume, solid)) if volume > 0.0 => pieces.push(Piece {
                excess: (hull.volume - volume).max(0.0),
                solid: Some(solid),
                hull,
            }),
            // A space inside of another piece, or a mesh that is inside out
            Some(_) => cavities.push(hull),
            None => pieces.push(Piece {
                solid: None,
                hull,
                excess: 0.0,
            }),
        }
    }
    for hull in cavities {
        let is_around = |outer: &Bounds, inner: &Bounds| {
            outer.min.cmple(inner.min).all() && outer.max.cmpge(inner.max).all()
        };
        let Some(bounds) = hull.bounds() else {
            continue;
        };
        let mut others = pieces.iter().filter_map(|piece| piece.hull.bounds());
        if !others.any(|other| is_around(&other, &bounds)) {
            pieces.push(Piece {
                solid: None,
                hull,
                excess: 0.0,
            });
        }
    }
    Ok(pieces)
}

fn outlines(mesh: &Mesh, faces: &[FaceId]) -> Polygons {
    let mut polygons = Polygons {
        points: mesh.points.clone(),
        ..Polygons::default()
    };
    for &f in faces {
        polygons.face(mesh.face_verts(f).map(|v| v.0));
    }
    polygons
}

/// The points that triangles need and their indices.
fn packed(mesh: &Mesh, triangles: &[[VertId; 3]]) -> (Vec<DVec3>, Vec<u64>) {
    let mut index_of: HashMap<VertId, u64> = HashMap::new();
    let mut points = Vec::new();
    let mut index = |v: VertId| {
        *index_of.entry(v).or_insert_with(|| {
            points.push(mesh.point(v));
            points.len() as u64 - 1
        })
    };
    let indices = triangles.iter().flatten().map(|&v| index(v)).collect();
    (points, indices)
}

fn solid(points: &[DVec3], indices: &[u64]) -> Option<Manifold> {
    let points: Vec<f64> = points.iter().flat_map(DVec3::to_array).collect();
    let mesh = MeshGL64::new(&points, 3, indices).ok()?;
    let solid = Manifold::from_meshgl64(&mesh).ok()?;
    (solid.status().is_ok() && !solid.is_empty()).then_some(solid)
}

fn points(solid: &Manifold) -> Vec<DVec3> {
    let mesh = solid.to_meshgl64();
    let points = mesh.vert_properties();
    let points = points.chunks_exact(mesh.num_prop().max(3));
    points.map(DVec3::from_slice).collect()
}

impl Piece {
    fn new(solid: Manifold) -> Self {
        let hull = Hull::around(&points(&solid));
        Self {
            excess: (hull.volume - solid.volume()).max(0.0),
            solid: Some(solid),
            hull,
        }
    }

    /// Divides it where the hulls of the pieces become smallest.
    fn cut(&self) -> Option<Vec<Self>> {
        let solid = self.solid.as_ref()?;
        let bounds = self.hull.bounds()?;
        let size = bounds.size();
        let points = points(solid);
        let mut best: Option<(f64, Vec<Self>)> = None;
        let mut try_plane = |axis: usize, at: f64| {
            let (above, below) = solid.split_by_plane(DVec3::AXES[axis].to_array(), at);
            if above.is_empty() || below.is_empty() {
                return;
            }
            let parts = [above, below].into_iter().flat_map(|half| half.decompose());
            let parts: Vec<Self> = parts.map(Self::new).collect();
            let excess = parts.iter().map(|part| part.excess).sum();
            if best.as_ref().is_none_or(|(least, _)| excess < *least) {
                best = Some((excess, parts));
            }
        };
        for axis in 0..3 {
            let steps = (1..STEPS).map(|i| f64::from(i) / f64::from(STEPS));
            let steps = steps.map(|part| bounds.min[axis] + part * size[axis]);
            let margin = 0.01 * size[axis];
            let inside = bounds.min[axis] + margin..bounds.max[axis] - margin;
            let levels = levels(points.iter().map(|p| p[axis]), size.length() * 1e-6);
            let levels = levels.into_iter().filter(|level| inside.contains(level));
            for at in steps.chain(levels.take(LEVELS)) {
                try_plane(axis, at);
            }
        }
        // A ring or a cup has to be divided before smaller pieces can fit better
        if best
            .as_ref()
            .is_none_or(|(least, _)| *least > (1.0 - WORTH) * self.excess)
        {
            best = None;
            let axis = (0..3).max_by(|&a, &b| size[a].total_cmp(&size[b]))?;
            let mut try_plane = |at: f64| {
                let (above, below) = solid.split_by_plane(DVec3::AXES[axis].to_array(), at);
                let parts = [above, below].into_iter().flat_map(|half| half.decompose());
                best = Some((0.0, parts.map(Self::new).collect()));
            };
            try_plane(bounds.center()[axis]);
        }
        best.map(|(_, parts)| parts).filter(|parts| parts.len() > 1)
    }
}

/// Heights that many points have in common, the most frequent first.
fn levels(heights: impl Iterator<Item = f64>, slack: f64) -> Vec<f64> {
    let mut heights: Vec<f64> = heights.collect();
    heights.sort_unstable_by(f64::total_cmp);
    let groups = heights.chunk_by(|a, b| b - a <= slack);
    let mut groups: Vec<(usize, f64)> = groups.map(|group| (group.len(), group[0])).collect();
    groups.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.total_cmp(&b.1)));
    groups.into_iter().map(|(_, height)| height).collect()
}

/// Leaves out small hulls, such as bolts, that hardly stand out from a larger one.
fn without_details(mut hulls: Vec<Hull>) -> Vec<Hull> {
    hulls.sort_by(|a, b| b.volume.total_cmp(&a.volume));
    // The planes of each of them, and how far something may be outside
    let mut carriers: Vec<(Vec<(DVec3, f64)>, f64)> = Vec::new();
    hulls.retain(|hull| {
        let is_on = |(planes, height): &(Vec<(DVec3, f64)>, f64)| {
            let mut planes = planes.iter();
            planes.all(|(normal, at)| hull.points.iter().all(|p| normal.dot(*p) - at <= *height))
        };
        let is_detail = carriers.iter().any(is_on);
        if !is_detail && carriers.len() < MAX_CARRIERS {
            let size = hull.bounds().map_or(0.0, |bounds| bounds.size().length());
            carriers.push((planes(&hull_of(&hull.points)), DETAIL * size));
        }
        !is_detail
    });
    hulls
}

/// The normals of all sides of a hull, and how far away they are from the origin.
fn planes(hull: &Manifold) -> Vec<(DVec3, f64)> {
    let corners = points(hull);
    let triangles = hull.to_meshgl64().tri_verts();
    let triangles = triangles.as_chunks::<3>().0.iter();
    let triangles = triangles.map(|triangle| triangle.map(|v| corners[v as usize]));
    let plane = |[a, b, c]: [DVec3; 3]| {
        let normal = (b - a).cross(c - a).normalize_or_zero();
        (normal, normal.dot(a))
    };
    triangles.map(plane).collect()
}

/// Joins hulls until there are not more than the maximum, and while this adds less volume than
/// allowed.
fn join(hulls: Vec<Hull>, max: usize, mut allowed: f64) -> Vec<Hull> {
    let mut hulls = match hulls.len() > max.max(MAX_COMPARED) {
        true => grouped(hulls, max.max(MAX_COMPARED)),
        false => hulls,
    };
    let added = |a: &Hull, b: &Hull| {
        let both = a.with(b);
        (both.volume - a.volume - b.volume, both)
    };
    // The volume that joining each pair would add, for the second one larger than the first
    let mut costs: Vec<Vec<f64>> = Vec::new();
    for (i, hull) in hulls.iter().enumerate() {
        costs.push(
            hulls[..i]
                .iter()
                .map(|other| added(hull, other).0)
                .collect(),
        );
    }
    loop {
        let all = costs.iter().enumerate();
        let all =
            all.flat_map(|(a, row)| row.iter().enumerate().map(move |(b, cost)| (*cost, a, b)));
        let Some((cost, a, b)) = all.min_by(|x, y| x.0.total_cmp(&y.0)) else {
            return hulls;
        };
        if hulls.len() <= max && cost > allowed {
            return hulls;
        }
        allowed -= cost.max(0.0);
        // The later one disappears
        let both = added(&hulls[a], &hulls[b]).1;
        hulls.remove(a);
        costs.remove(a);
        for row in &mut costs[a..] {
            row.remove(a);
        }
        hulls[b] = both;
        for i in 0..hulls.len() {
            match i.cmp(&b) {
                std::cmp::Ordering::Less => costs[b][i] = added(&hulls[b], &hulls[i]).0,
                std::cmp::Ordering::Equal => {}
                std::cmp::Ordering::Greater => costs[i][b] = added(&hulls[i], &hulls[b]).0,
            }
        }
    }
}

/// Hulls around groups of hulls that are close to each other.
fn grouped(hulls: Vec<Hull>, count: usize) -> Vec<Hull> {
    if count <= 1 || hulls.len() <= 1 {
        let all = hulls.into_iter().reduce(|a, b| a.with(&b));
        return all.into_iter().collect();
    }
    let middle = |hull: &Hull| hull.bounds().map_or(DVec3::ZERO, Bounds::center);
    let size = Bounds::of(hulls.iter().map(middle)).map_or(DVec3::ZERO, Bounds::size);
    let axis = (0..3).max_by(|&a, &b| size[a].total_cmp(&size[b]));
    let axis = axis.unwrap_or(0);
    let mut first = hulls;
    first.sort_by(|a, b| middle(a)[axis].total_cmp(&middle(b)[axis]));
    let second = first.split_off(first.len() / 2);
    let mut all = grouped(first, count / 2);
    all.extend(grouped(second, count - count / 2));
    all
}

impl Hull {
    /// The volume is zero if the points are in a plane.
    fn around(all: &[DVec3]) -> Self {
        let solid = hull_of(all);
        match solid.is_empty() {
            true => Self {
                points: all.to_vec(),
                volume: 0.0,
            },
            false => Self {
                points: points(&solid),
                volume: solid.volume(),
            },
        }
    }

    /// A hull around points in a plane, on both sides of it.
    fn thick(points: &[DVec3], thickness: f64) -> Self {
        let Some(&start) = points.first() else {
            return Self::around(points);
        };
        let far = |from: DVec3| {
            let farthest = points.iter().max_by(|a, b| {
                let [a, b] = [a, b].map(|p| p.distance_squared(from));
                a.total_cmp(&b)
            });
            *farthest.unwrap_or(&start)
        };
        let end = far(start);
        let normals = points.iter().map(|&p| (end - start).cross(p - start));
        let normal = normals.max_by(|a, b| a.length().total_cmp(&b.length()));
        let normal = normal.unwrap_or(DVec3::ZERO).normalize_or_zero() * thickness / 2.0;
        let both = points.iter().flat_map(|&p| [p - normal, p + normal]);
        Self::around(&both.collect::<Vec<DVec3>>())
    }

    fn with(&self, other: &Self) -> Self {
        let points = self.points.iter().chain(&other.points);
        Self::around(&points.copied().collect::<Vec<DVec3>>())
    }

    fn bounds(&self) -> Option<Bounds> {
        Bounds::of(self.points.iter().copied())
    }

    /// The points that matter most, if there are more than allowed.
    fn fewer(&self, count: usize) -> Vec<DVec3> {
        if self.points.len() <= count {
            return self.points.clone();
        }
        // Four points in all directions, then always the one that is farthest outside
        let along = |direction: DVec3| {
            let points = self.points.iter().copied();
            points.max_by(|a, b| a.dot(direction).total_cmp(&b.dot(direction)))
        };
        let directions = [
            DVec3::ONE,
            DVec3::new(-1.0, -1.0, 1.0),
            DVec3::new(-1.0, 1.0, -1.0),
            DVec3::new(1.0, -1.0, -1.0),
        ];
        let mut kept: Vec<DVec3> = directions.into_iter().filter_map(along).collect();
        kept.dedup();
        while kept.len() < count {
            let solid = hull_of(&kept);
            let planes = match solid.is_empty() {
                true => Vec::new(),
                false => planes(&solid),
            };
            let outside = |p: DVec3| {
                let distances = planes.iter().map(|(normal, at)| normal.dot(p) - at);
                match planes.is_empty() {
                    true => kept
                        .iter()
                        .map(|k| k.distance(p))
                        .fold(f64::INFINITY, f64::min),
                    false => distances.fold(f64::NEG_INFINITY, f64::max),
                }
            };
            let next = self.points.iter().map(|&p| (outside(p), p));
            match next.max_by(|a, b| a.0.total_cmp(&b.0)) {
                Some((distance, p)) if distance > 0.0 && !kept.contains(&p) => kept.push(p),
                _ => break,
            }
        }
        kept
    }

    fn mesh(&self, verts: usize) -> Result<Mesh, EditError> {
        let solid = hull_of(&self.fewer(verts));
        let mut polygons = Polygons {
            points: points(&solid),
            ..Polygons::default()
        };
        for triangle in solid.to_meshgl64().tri_verts().as_chunks::<3>().0 {
            polygons.face(triangle.iter().map(|&v| v as u32));
        }
        let built = Mesh::from_polygons(&polygons);
        let mut mesh = built.map_err(|e| EditError::Refused(e.to_string()))?.mesh;
        let faces: Vec<FaceId> = mesh.faces().collect();
        mesh.join_flat(&faces)?;
        mesh.compact();
        Ok(mesh)
    }
}

fn hull_of(points: &[DVec3]) -> Manifold {
    let points: Vec<[f64; 3]> = points.iter().map(DVec3::to_array).collect();
    Manifold::hull_pts(&points)
}
