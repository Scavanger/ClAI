//! Fewer triangles for the same shape, for engines that show an object at a distance.
//!
//! meshoptimizer decides which vertices disappear. It knows neither polygons nor tags, and it may
//! tear thin parts open. So afterwards every new triangle finds back to its old face, flat areas
//! become single faces again, and parts that did not stay whole are reduced less.

use super::draft::{Draft, DraftCorner, DraftFace, Origin};
use super::join::root;
use super::{EditError, refuse};
use crate::attr::NORMAL;
use crate::geometry::Bounds;
use crate::id::{EdgeId, FaceId, HalfId, NONE, VertId};
use crate::mesh::Mesh;
use crate::normals::Look;
use crate::primitives::is_place_name;
use crate::select::Selection;
use crate::tree::{Tree, Triangle};
use glam::{DAffine3, DVec3, Vec3};
use meshopt::{
    SimplifyOptions, SimplifyVertex, simplify_decoder, simplify_with_attributes_and_locks_decoder,
};
use std::collections::{HashMap, HashSet};

/// Tags of operations. They say how a face came into being, as the names of basic shapes say
/// where it is, so a border between them may disappear. All other tags were given on purpose,
/// for example for a material.
const MADE: [&str; 7] = ["wall", "rim", "fill", "bridge", "bevel", "cut", "inside"];

/// Cosine of the angle between two faces that are in the same plane.
const SAME_PLANE: f64 = 1.0 - 1e-9;

/// Where faces meet at a larger angle in degrees, they do not stand for a round side any more.
const MAX_SMOOTH: f64 = 75.0;

/// Nobody sees a smaller error, relative to the size. The calculation is not more exact either.
const INVISIBLE: f64 = 5e-4;

/// How much it counts if the surface looks into another direction. It keeps the rims of round
/// bodies, where a small change is already visible.
const TURNING: f32 = 0.1;

/// The result of a reduction.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reduced {
    /// How many triangles remain.
    pub triangles: usize,
    /// About how far the surface is away from the old one at most.
    pub error: f64,
}

/// Several meshes that are reduced together, so that the details of all of them that matter least
/// disappear first.
pub struct Reducer<'a> {
    soups: Vec<Soup<'a>>,
    /// How often each of them is visible.
    counts: Vec<usize>,
    size: f64,
    /// Whether something has to remain of every mesh.
    keeps_all: bool,
}

/// The errors that are tried to reach a number of triangles, relative to the size.
const ERRORS: std::ops::Range<f64> = 1e-5..0.5;
/// How often the range of errors is halved.
const ATTEMPTS: u32 = 12;

/// The triangles that remain of each mesh, and the error.
type Remaining = (Vec<Vec<u32>>, f64);

/// A mesh as meshoptimizer needs it.
struct Soup<'a> {
    mesh: &'a Mesh,
    /// For each wedge, which is a vertex with everything that it has in some of its corners: its
    /// place relative to the middle of the mesh.
    points: Vec<[f32; 3]>,
    /// The longest distance between them, or a little more.
    size: f64,
    /// One of these corners.
    corners: Vec<HalfId>,
    /// Three numbers for the direction in which the surface around each wedge looks.
    directions: Vec<f32>,
    /// The normals of all corners of the mesh.
    normals: Vec<DVec3>,
    /// The wedges of all triangles.
    indices: Vec<u32>,
    /// The old face of each triangle.
    faces: Vec<FaceId>,
    /// The same number for all sets of tags that differ only in tags that do not matter.
    regions: Vec<u32>,
    /// The first vertex of the connected part that each vertex belongs to.
    parts: Vec<u32>,
    /// The parts with a border.
    open: HashSet<u32>,
}

impl Mesh {
    pub fn triangle_count(&self) -> usize {
        let corners = self.faces().map(|f| self.face_halves(f).count());
        corners.map(|count| count.saturating_sub(2)).sum()
    }

    /// Removes vertices where they matter least, until only this number of triangles is left or
    /// the surface would move farther than the error. Closed parts stay closed, which may need
    /// more triangles. Small separate parts disappear if they are smaller than the error.
    pub fn reduce(&mut self, triangles: usize, error: f64) -> Result<Reduced, EditError> {
        if error.is_nan() || error < 0.0 {
            return refuse("the error must not be negative");
        }
        let reducer = Reducer::new([(&*self, DAffine3::IDENTITY, 1)]);
        let (mut meshes, error) = reducer.reduce(triangles, error)?;
        if let Some(mesh) = meshes.pop().flatten() {
            *self = mesh;
        }
        Ok(Reduced {
            triangles: self.triangle_count(),
            error,
        })
    }

    /// Joins triangles in the same plane that have the same tags, except where the new face would
    /// have a hole.
    pub(crate) fn join_flat(&mut self, faces: &[FaceId]) -> Result<(), EditError> {
        let mut is_new = vec![false; self.face_half.len()];
        faces.iter().for_each(|f| is_new[f.index()] = true);
        let mut roots: Vec<u32> = (0..is_new.len() as u32).collect();
        let is_flat = |e: &EdgeId| match self.edge_faces(*e) {
            [Some(a), Some(b)] => {
                a != b
                    && is_new[a.index()]
                    && is_new[b.index()]
                    && self.face_tags[a.index()] == self.face_tags[b.index()]
                    && self.edge_tags[e.index()] == 0
                    && self.face_normal(a).dot(self.face_normal(b)) > SAME_PLANE
            }
            _ => false,
        };
        let inner: Vec<EdgeId> = self.edges().filter(is_flat).collect();
        for &e in &inner {
            if let [Some(a), Some(b)] = self.edge_faces(e) {
                let [a, b] = [a, b].map(|f| root(&mut roots, f.0));
                roots[a.max(b) as usize] = a.min(b);
            }
        }
        // Vertices minus edges plus faces is one for everything without a hole
        let mut sums: HashMap<u32, i64> = HashMap::new();
        let mut verts: HashMap<u32, HashSet<VertId>> = HashMap::new();
        for &f in faces {
            let group = root(&mut roots, f.0);
            *sums.entry(group).or_default() += 1 - self.face_halves(f).count() as i64;
            verts.entry(group).or_default().extend(self.face_verts(f));
        }
        let mut edges = vec![false; self.halves.len() / 2];
        let mut groups = Vec::with_capacity(inner.len());
        for &e in &inner {
            let group = self.edge_faces(e)[0].map_or(0, |f| root(&mut roots, f.0));
            // It was counted from both sides
            *sums.entry(group).or_default() += 1;
            groups.push(group);
        }
        for (&e, group) in inner.iter().zip(groups) {
            let count = verts.get(&group).map_or(0, HashSet::len) as i64;
            edges[e.index()] = sums.get(&group).is_some_and(|sum| sum + count == 1);
        }
        if edges.contains(&true) {
            let none = vec![false; self.points.len()];
            *self = self.joined(&edges, &none)?.1.build_loosely()?.mesh;
        }
        Ok(())
    }
}

impl<'a> Reducer<'a> {
    /// Takes each mesh with its place and how often it is there.
    pub fn new(meshes: impl IntoIterator<Item = (&'a Mesh, DAffine3, usize)>) -> Self {
        let (mut soups, mut counts, mut size) = (Vec::new(), Vec::new(), 0.0f64);
        for (mesh, world, count) in meshes {
            let soup = Soup::new(mesh, &world);
            size = size.max(soup.size);
            soups.push(soup);
            counts.push(count);
        }
        Self {
            soups,
            counts,
            size,
            keeps_all: false,
        }
    }

    /// Lets something remain of every mesh, even if it is smaller than the error.
    pub fn keep_all(mut self) -> Self {
        self.keeps_all = true;
        self
    }

    /// The diagonal of the largest mesh.
    pub fn size(&self) -> f64 {
        self.size
    }

    /// The number of triangles of all meshes together.
    pub fn triangles(&self) -> usize {
        let indices = self.soups.iter().map(|soup| &soup.indices);
        self.count(indices)
    }

    fn count<'b>(&self, indices: impl Iterator<Item = &'b Vec<u32>>) -> usize {
        let counts = self.counts.iter().zip(indices);
        counts.map(|(n, indices)| n * indices.len() / 3).sum()
    }

    /// The meshes with not more triangles together than the number, unless the error would become
    /// too large. `None` stands for meshes that are smaller than the error, but at least one
    /// remains. Also returns the error.
    pub fn reduce(
        &self,
        triangles: usize,
        error: f64,
    ) -> Result<(Vec<Option<Mesh>>, f64), EditError> {
        if error.is_nan() || error < 0.0 {
            return refuse("the error must not be negative");
        }
        let (remaining, error) = self.remaining(triangles, error);
        let meshes = self.soups.iter().zip(remaining);
        let meshes = meshes.map(|(soup, indices)| soup.mesh(&indices));
        Ok((meshes.collect::<Result<_, _>>()?, error))
    }

    fn remaining(&self, triangles: usize, error: f64) -> Remaining {
        let all = || self.soups.iter().map(|soup| soup.indices.clone()).collect();
        if self.triangles() <= triangles {
            return (all(), 0.0);
        }
        if let ([soup], [1]) = (&self.soups[..], &self.counts[..]) {
            let (indices, error) = soup.reduce(triangles, error);
            return match indices.is_empty() {
                true => (all(), 0.0),
                false => (vec![indices], error),
            };
        }
        let attempt = |error: f64| -> Remaining {
            let reduced = self.soups.iter().map(|soup| {
                let (indices, reached) = soup.reduce(0, error);
                match self.keeps_all && indices.is_empty() {
                    true => soup.smallest(error),
                    false => (indices, reached),
                }
            });
            let (indices, errors): (Vec<Vec<u32>>, Vec<f64>) = reduced.unzip();
            (indices, errors.into_iter().fold(0.0, f64::max))
        };
        let is_gone = |(indices, _): &Remaining| indices.iter().all(Vec::is_empty);
        // The smallest error that leaves few enough triangles
        let most = attempt(error.min(ERRORS.end * self.size));
        if !is_gone(&most) && self.count(most.0.iter()) >= triangles {
            return most;
        }
        let (mut low, mut high) = (ERRORS.start.ln(), ERRORS.end.ln());
        high = high.min((error / self.size).ln()).max(low);
        let (mut enough, mut too_many) = ((!is_gone(&most)).then_some(most), None);
        for _ in 0..ATTEMPTS {
            let middle = (low + high) / 2.0;
            let next = attempt(middle.exp() * self.size);
            if is_gone(&next) {
                high = middle;
            } else if self.count(next.0.iter()) > triangles {
                (low, too_many) = (middle, Some(next));
            } else {
                (high, enough) = (middle, Some(next));
            }
        }
        let (mut indices, reached) = enough.or(too_many).unwrap_or_else(|| (all(), 0.0));
        // A mesh may lose many triangles at once, and the largest one can have them
        let most = (0..indices.len()).max_by_key(|&i| self.counts[i] * indices[i].len());
        let rest = triangles.saturating_sub(self.count(indices.iter()));
        if let Some(most) = most.filter(|_| 20 * rest > triangles) {
            let own = indices[most].len() / 3 + rest / self.counts[most];
            let (more, _) = self.soups[most].reduce(own, reached);
            if more.len() / 3 <= own {
                indices[most] = more;
            }
        }
        (indices, reached)
    }
}

impl<'a> Soup<'a> {
    fn new(mesh: &'a Mesh, world: &DAffine3) -> Self {
        // Faces with the same tags that matter
        let mut known: HashMap<Vec<&str>, u32> = HashMap::new();
        let names = mesh.tag_sets.names();
        let regions = mesh.tag_sets.sets().iter().map(|set| {
            let names = set.iter().map(|&name| names[name as usize].as_str());
            let given = names.filter(|name| !is_place_name(name) && !MADE.contains(name));
            let next = known.len() as u32;
            *known.entry(given.collect()).or_insert(next)
        });
        let regions: Vec<u32> = regions.collect();
        let region = |f: FaceId| regions[mesh.face_tags[f.index()] as usize];

        let middle = mesh.bounds().map_or(DVec3::ZERO, Bounds::center);
        let (mut points, mut corners) = (Vec::new(), Vec::new());
        let mut wedges = vec![NONE; mesh.halves.len()];
        for v in mesh.verts() {
            let first = corners.len();
            for h in mesh.vert_halves(v) {
                let Some(f) = mesh.face(h) else { continue };
                let same = corners[first..].iter().position(|&other: &HalfId| {
                    mesh.face(other).map(region) == Some(region(f))
                        && mesh.corner_attrs.is_same(h.index(), other.index(), NORMAL)
                });
                let wedge = first + same.unwrap_or(corners.len() - first);
                wedges[h.index()] = wedge as u32;
                if wedge == corners.len() {
                    corners.push(h);
                    let point = world.transform_vector3(mesh.point(v) - middle);
                    points.push(point.as_vec3().to_array());
                }
            }
        }

        let bounds = Bounds::of(points.iter().map(|&p| Vec3::from_array(p).as_dvec3()));
        let normals = mesh.corner_normals();
        let direction = |corner: &HalfId| {
            let corners = mesh.vert_halves(mesh.start(*corner));
            let corners = corners.filter(|&h| mesh.face(h).is_some());
            let sum: DVec3 = corners.map(|h| normals[h.index()]).sum();
            sum.normalize_or_zero().as_vec3().to_array()
        };
        let directions = corners.iter().flat_map(direction).collect();

        let (mut indices, mut faces) = (Vec::new(), Vec::new());
        for f in mesh.faces() {
            for triangle in mesh.triangulate(f) {
                indices.extend(triangle.map(|h| wedges[h.index()]));
                faces.push(f);
            }
        }
        let mut parts: Vec<u32> = (0..mesh.points.len() as u32).collect();
        for e in mesh.edges() {
            let [a, b] = mesh.edge_verts(e).map(|v| root(&mut parts, v.0));
            parts[a.max(b) as usize] = a.min(b);
        }
        for v in 0..parts.len() as u32 {
            parts[v as usize] = root(&mut parts, v);
        }
        let borders = mesh.edges().filter(|&e| mesh.is_border(e));
        let open = borders.map(|e| parts[mesh.edge_verts(e)[0].index()]);
        Self {
            open: open.collect(),
            regions,
            mesh,
            points,
            size: bounds.map_or(0.0, |bounds| bounds.size().length()),
            corners,
            directions,
            normals,
            indices,
            faces,
            parts,
        }
    }

    fn region(&self, f: FaceId) -> u32 {
        self.regions[self.mesh.face_tags[f.index()] as usize]
    }

    fn vert(&self, wedge: u32) -> VertId {
        self.mesh.start(self.corners[wedge as usize])
    }

    fn part(&self, wedge: u32) -> u32 {
        self.parts[self.vert(wedge).index()]
    }

    /// Fewer triangles of a list and the distance from the old surface.
    fn simplify(&self, indices: &[u32], triangles: usize, error: f64) -> (Vec<u32>, f64) {
        // The library stops the program if it has nothing to do
        let is_enough = |indices: &[u32]| indices.len() / 3 <= triangles;
        if is_enough(indices) {
            return (indices.to_vec(), 0.0);
        }
        let options = SimplifyOptions::ErrorAbsolute | SimplifyOptions::Prune;
        let limit = |error: f64| error.min(f64::from(f32::MAX)) as f32;
        let (mut flat, mut reached) = (0.0, 0.0);
        // Next to hard edges, the directions would protect vertices that nobody sees
        let least = limit(error.min(INVISIBLE * self.size));
        let indices = simplify_decoder(
            indices,
            &self.points,
            3 * triangles,
            least,
            options,
            Some(&mut flat),
        );
        if is_enough(&indices) {
            return (indices, f64::from(flat));
        }
        let indices = simplify_with_attributes_and_locks_decoder(
            &indices,
            &self.points,
            &self.directions,
            &[TURNING; 3],
            3 * size_of::<f32>(),
            &vec![SimplifyVertex::None; self.points.len()],
            3 * triangles,
            limit(error),
            options,
            Some(&mut reached),
        );
        (indices, f64::from(flat.max(reached)))
    }

    fn reduce(&self, triangles: usize, error: f64) -> (Vec<u32>, f64) {
        let (mut result, mut reached) = self.simplify(&self.indices, triangles, error);
        let mut torn: Vec<u32> = self.torn(&result).into_iter().collect();
        torn.sort_unstable();
        for part in torn {
            let is_own = |triangle: &&[u32; 3]| self.part(triangle[0]) == part;
            let own = self.indices.as_chunks::<3>().0.iter().filter(is_own);
            let own: Vec<u32> = own.flatten().copied().collect();
            let count = result.as_chunks::<3>().0.iter().filter(is_own).count();
            // The smallest number of triangles with which it stays whole
            let (mut low, mut high, mut best) = (count, own.len() / 3, (own.clone(), 0.0));
            while high - low > 1 + high / 20 {
                let middle = (low + high) / 2;
                let next = self.simplify(&own, middle, error);
                if !next.0.is_empty() && self.torn(&next.0).is_empty() {
                    (high, best) = (middle, next);
                } else {
                    low = middle;
                }
            }
            let others = result.as_chunks::<3>().0.iter();
            let others = others.filter(|triangle| !is_own(triangle));
            result = others.flatten().copied().chain(best.0).collect();
            reached = reached.max(best.1);
        }
        (result, reached)
    }

    /// The fewest triangles with which something remains.
    fn smallest(&self, error: f64) -> (Vec<u32>, f64) {
        let (mut low, mut high) = (0, self.indices.len() / 3);
        let mut best = (self.indices.clone(), 0.0);
        while high - low > 1 {
            let middle = (low + high) / 2;
            let next = self.reduce(middle, error);
            match next.0.is_empty() {
                true => low = middle,
                false => (high, best) = (middle, next),
            }
        }
        best
    }

    /// The parts that are not a proper surface any more or have lost their closed form.
    fn torn(&self, indices: &[u32]) -> HashSet<u32> {
        let mut torn = HashSet::new();
        let mut edges: HashSet<[VertId; 2]> = HashSet::with_capacity(indices.len());
        let mut known: HashSet<[VertId; 3]> = HashSet::with_capacity(indices.len() / 3);
        let triangles = indices.as_chunks::<3>().0;
        let corners = |triangle: &[u32; 3]| triangle.map(|wedge| self.vert(wedge));
        for triangle in triangles {
            let [a, b, c] = corners(triangle);
            let mut sorted = [a, b, c];
            sorted.sort_unstable();
            let is_new = [[a, b], [b, c], [c, a]].map(|edge| edges.insert(edge));
            // Two triangles may also lie on each other
            if !known.insert(sorted) || is_new.contains(&false) {
                torn.insert(self.part(triangle[0]));
            }
        }
        for triangle in triangles {
            let part = self.part(triangle[0]);
            let [a, b, c] = corners(triangle);
            let mut sides = [[b, a], [c, b], [a, c]].into_iter();
            if !self.open.contains(&part) && sides.any(|side| !edges.contains(&side)) {
                torn.insert(part);
            }
        }
        torn
    }

    /// The mesh with these triangles, `None` if there are none.
    fn mesh(&self, indices: &[u32]) -> Result<Option<Mesh>, EditError> {
        if indices.is_empty() {
            return Ok(None);
        }
        if indices.len() == self.indices.len() {
            return Ok(Some(self.mesh.clone()));
        }
        let drafted = self.draft(indices).build_loosely()?;
        let mut mesh = drafted.mesh;
        mesh.join_flat(&drafted.added)?;
        let smooth = Selection::of_edges(&mesh, self.still_smooth(&mesh));
        mesh.set_look(&smooth, Look::Smooth)?;
        Ok(Some(mesh))
    }

    /// Edges that look hard because the faces of a round side are larger now.
    fn still_smooth(&self, mesh: &Mesh) -> Vec<EdgeId> {
        // The old normal of the side that a face belongs to
        let normal = |v: VertId, f: FaceId| {
            let towards = mesh.face_normal(f);
            let corners = self.mesh.has_vert(v).then(|| self.mesh.vert_halves(v));
            let corners = corners.into_iter().flatten();
            let normals = corners.filter(|h| self.mesh.face(*h).is_some());
            let normals = normals.map(|h| self.normals[h.index()]);
            normals.max_by(|a, b| a.dot(towards).total_cmp(&b.dot(towards)))
        };
        let is_smooth = |e: &EdgeId| {
            let [Some(a), Some(b)] = mesh.edge_faces(*e) else {
                return false;
            };
            let is_same = |v: VertId| match (normal(v, a), normal(v, b)) {
                (Some(a), Some(b)) => a.dot(b) > SAME_PLANE,
                _ => false,
            };
            mesh.looks_hard(*e)
                && !mesh.is_sharp(*e, MAX_SMOOTH)
                && mesh.edge_verts(*e).into_iter().all(is_same)
        };
        mesh.edges().filter(is_smooth).collect()
    }

    /// Describes the mesh with these triangles.
    fn draft(&self, indices: &[u32]) -> Draft<'a> {
        let mesh = self.mesh;
        let mut draft = Draft::new(mesh);
        let old_faces = std::mem::take(&mut draft.faces);
        // Each triangle from its first vertex on
        let key = |triangle: &[u32; 3]| {
            let mut verts = triangle.map(|wedge| self.vert(wedge));
            let first = (0..3).min_by_key(|&i| verts[i]).unwrap_or(0);
            verts.rotate_left(first);
            verts
        };
        let triangles = indices.as_chunks::<3>().0;
        let mut remaining: HashMap<[VertId; 3], &[u32; 3]> =
            triangles.iter().map(|t| (key(t), t)).collect();

        // Faces in which nothing has changed
        let mut start = 0;
        let old_triangles = self.indices.as_chunks::<3>().0;
        for face in old_faces {
            let count = self.faces[start..].iter().take_while(|&&f| f == face.like);
            let count = count.count();
            let own = old_triangles[start..start + count].iter().map(key);
            let own: Vec<[VertId; 3]> = own.collect();
            start += count;
            if count > 0 && own.iter().all(|key| remaining.contains_key(key)) {
                for key in &own {
                    remaining.remove(key);
                }
                draft.faces.push(face);
            }
        }

        if remaining.is_empty() {
            return draft;
        }
        let places = old_triangles.iter().zip(&self.faces);
        let places = places.map(|(triangle, f)| Triangle {
            points: triangle.map(|wedge| mesh.point(self.vert(wedge))),
            id: f.0,
        });
        let places = Tree::new(places.collect());
        for triangle in triangles {
            if !remaining.contains_key(&key(triangle)) {
                continue;
            }
            let points = triangle.map(|wedge| mesh.point(self.vert(wedge)));
            let corners = triangle.map(|wedge| self.corners[wedge as usize]);
            let like = self.old_face(&places, points, corners[0]);
            let corners = [0, 1, 2].map(|i| {
                let [a, b] = [i, (i + 1) % 3].map(|i| mesh.start(corners[i]));
                DraftCorner {
                    vert: a.0,
                    like: corners[i],
                    edge: mesh.half_between(a, b).map(HalfId::edge),
                }
            });
            draft.faces.push(DraftFace {
                id: None,
                origin: Origin::Double,
                like,
                tags: mesh.face_tags[like.index()],
                surface: NONE,
                corners: corners.into(),
            });
        }
        draft
    }

    /// The old face in the place of a new triangle. Of the tags that matter, it has the same ones
    /// as the face of a corner.
    fn old_face(&self, places: &Tree, points: [DVec3; 3], corner: HalfId) -> FaceId {
        let mesh = self.mesh;
        let own = mesh.face(corner).unwrap_or(FaceId(0));
        let normal = direction(points);
        let middle = points.iter().sum::<DVec3>() / 3.0;
        // A thin part also has a surface close by that looks to the other side
        let limits = [0.7, 0.0, -2.0].into_iter();
        let mut found = limits.filter_map(|limit| {
            places.nearest(middle, |triangle| {
                self.region(FaceId(triangle.id)) == self.region(own)
                    && direction(triangle.points).dot(normal) >= limit
            })
        });
        found.next().map_or(own, |triangle| FaceId(triangle.id))
    }
}

fn direction([a, b, c]: [DVec3; 3]) -> DVec3 {
    (b - a).cross(c - a).normalize_or_zero()
}
