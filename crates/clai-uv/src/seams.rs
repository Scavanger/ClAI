//! Dividing a surface into charts.
//!
//! Textures are cut where nobody notices it: at hard edges, because the light changes there
//! anyway, and on the back of round bodies. Faces in one plane and round surfaces stay whole.
//! Narrow faces such as bevels join their neighbours, so that there are few islands.

use crate::grid::{CONE, DOME, Grid};
use crate::surface::{NONE, Normals, Surface};
use clai_mesh::glam::DVec3;
use clai_mesh::{FaceId, HalfId, Seam, SurfaceKind};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap, HashSet};
use std::f64::consts::PI;

/// Largest distance of the normals of faces in one plane.
const FLAT: f64 = 0.9998;

/// Part of a chart's outline that has to be shared with a neighbour before both become one.
const SHARED: f64 = 0.12;
const SHARED_HARD: f64 = 0.3;

/// Largest angle between the middle of a chart and narrow faces at its border, as cosine.
const RIM: f64 = 0.1;

/// Directions in which long bodies are searched.
const AXES: usize = 6;

/// Faces that certainly belong together.
pub(crate) struct Parts {
    /// The part of each face by index.
    pub of_face: Vec<u32>,
    /// Charts up to this width are narrow.
    pub narrow: f64,
}

impl Parts {
    fn new(surface: &Surface, of_face: Vec<u32>) -> Self {
        let area: f64 = surface.faces().map(|f| surface.mesh.face_area(f)).sum();
        Self {
            of_face,
            narrow: 0.12 * (area / 6.0).sqrt(),
        }
    }

    /// Divides only these faces into charts. Returns the chart of each face by index.
    pub fn join(&self, surface: &Surface, faces: &[FaceId]) -> Vec<u32> {
        let charts = Charts::new(surface, &self.of_face, faces, self.narrow);
        charts.join().of_face()
    }
}

/// Gives each chart its own group and cuts tubes open.
pub(crate) fn divide(surface: &mut Surface) -> Parts {
    let mut faces: Vec<FaceId> = surface.faces().collect();
    faces.iter().for_each(|f| surface.groups[f.index()] = 0);
    // The largest faces first, because they decide what is one plane
    let mesh = surface.mesh;
    faces.sort_by(|a, b| mesh.face_area(*b).total_cmp(&mesh.face_area(*a)));
    let (parts, belts, cuts) = Groups::of(surface, &faces);
    for h in cuts {
        // Without the other half of a tube it is open anyway
        surface.is_cut[h.edge().index()] = true;
    }
    let belts = Parts::new(surface, belts);
    surface.groups = belts.join(surface, &faces);
    Parts {
        of_face: parts,
        ..belts
    }
}

/// Lets each part between the given seams become a chart.
pub(crate) fn divide_at_seams(surface: &mut Surface) -> Parts {
    let faces: Vec<FaceId> = surface.faces().collect();
    let mut groups = Groups::new(surface);
    for &f in &faces {
        if groups.of_face[f.index()] == NONE {
            groups.start(f, |_, _, _| true);
        }
    }
    let parts = Parts::new(surface, groups.of_face);
    surface.groups.clone_from(&parts.of_face);
    parts
}

/// Whether the faces on both sides belong to the same cylinder or cone.
fn is_same_tube(surface: &Surface, h: HalfId) -> bool {
    let faces = surface.mesh.edge_faces(h.edge()).into_iter().flatten();
    let mut surfaces = faces.map(|f| surface.mesh.surface(f));
    match (surfaces.next().flatten(), surfaces.next().flatten()) {
        (Some(clai_mesh::Surface::Curved(a)), Some(clai_mesh::Surface::Curved(b))) => {
            a == b && matches!(a.kind, SurfaceKind::Cylinder | SurfaceKind::Cone)
        }
        _ => false,
    }
}

/// Faces that certainly belong together.
struct Groups<'a> {
    surface: &'a Surface<'a>,
    of_face: Vec<u32>,
    count: u32,
}

impl<'a> Groups<'a> {
    fn new(surface: &'a Surface<'a>) -> Self {
        Self {
            surface,
            of_face: vec![NONE; surface.groups.len()],
            count: 0,
        }
    }

    /// A new group with a face and everything that is connected with it.
    fn start(&mut self, f: FaceId, belongs: impl Fn(&Surface, HalfId, FaceId) -> bool) {
        let group = self.count;
        self.count += 1;
        self.of_face[f.index()] = group;
        let mut open = vec![f];
        while let Some(f) = open.pop() {
            for h in self.surface.mesh.face_halves(f) {
                if let Some(next) = self.surface.across(h)
                    && self.of_face[next.index()] == NONE
                    && belongs(self.surface, h, next)
                {
                    self.of_face[next.index()] = group;
                    open.push(next);
                }
            }
        }
    }

    /// The part of each face, the same with long bodies as one part, and the edges where tubes
    /// are cut open.
    fn of(surface: &'a Surface<'a>, faces: &[FaceId]) -> (Vec<u32>, Vec<u32>, Vec<HalfId>) {
        let mut groups = Self::new(surface);
        for &f in faces {
            if groups.of_face[f.index()] == NONE {
                groups.start(f, |surface, h, next| {
                    let same = surface.normal(f).dot(surface.normal(next)) > FLAT;
                    same || is_same_tube(surface, h) || surface.mesh.seam(h.edge()) == Seam::Whole
                });
            }
        }
        let mut cuts: Vec<HalfId> = Vec::new();
        // Whether a face is done, and whether it belongs to a tube
        let mut done = vec![false; surface.groups.len()];
        let mut is_tube = vec![false; surface.groups.len()];
        for &f in faces {
            if !done[f.index()] {
                groups.join_tube(f, &mut done, &mut is_tube, &mut cuts);
            }
        }
        let mut regions = groups.regions(faces);
        regions.retain(|region| !groups.join_smooth(region));
        let parts = groups.of_face.clone();
        for region in regions {
            groups.join_belts(&region, &mut is_tube);
        }
        (parts, groups.of_face, cuts)
    }

    fn is_soft(&self, h: HalfId) -> bool {
        !self.surface.is_hard(h.edge()) || is_same_tube(self.surface, h)
    }

    /// Finds the tube that a face belongs to and divides it into parts that can lie flat.
    fn join_tube(
        &mut self,
        f: FaceId,
        done: &mut [bool],
        is_tube: &mut [bool],
        cuts: &mut Vec<HalfId>,
    ) {
        let next = |h| self.surface.across(h).filter(|_| self.is_soft(h));
        let (grid, faces) = Grid::around(self.surface, f, next);
        faces.iter().for_each(|f| done[f.index()] = true);
        let Some(mut grid) = grid.filter(|grid| grid.period != [0, 0]) else {
            return;
        };
        let rounds = grid.lengths(self.surface);
        let is_ring = !grid.period.contains(&0);
        if grid.period[0] == 0 || (is_ring && rounds[1] < rounds[0]) {
            grid = grid.turned(self.surface);
        }
        faces.iter().for_each(|f| is_tube[f.index()] = true);
        let bands = grid.bands(self.surface);
        for band in &bands {
            self.join(&band.faces);
            if !band.is_open {
                cuts.extend(grid.cheapest_cut(self.surface, band.rows));
            }
        }
        // A ring has no ends, so it is cut before its first row
        if is_ring && bands.len() == 1 {
            let first = bands[0].rows[0];
            let bottoms = grid.cells.iter().filter(|([_, y], _)| *y == first);
            cuts.extend(bottoms.map(|(_, h)| *h));
        }
    }

    /// Makes one group of these faces.
    fn join(&mut self, faces: &[FaceId]) {
        for f in faces {
            self.of_face[f.index()] = self.count;
        }
        self.count += 1;
    }

    /// Everything that is connected without hard edges, as far as it is allowed.
    fn region(&self, first: FaceId, is_allowed: impl Fn(FaceId) -> bool) -> Vec<FaceId> {
        let mut found: HashSet<FaceId> = HashSet::from([first]);
        let mut region = vec![first];
        let mut i = 0;
        while let Some(&f) = region.get(i) {
            i += 1;
            for h in self.surface.mesh.face_halves(f) {
                let next = self.surface.across(h).filter(|_| self.is_soft(h));
                region.extend(next.filter(|&next| is_allowed(next) && found.insert(next)));
            }
        }
        region
    }

    /// Divides faces at hard edges.
    fn regions(&self, faces: &[FaceId]) -> Vec<Vec<FaceId>> {
        let mut done: HashSet<FaceId> = HashSet::new();
        let mut regions = Vec::new();
        for &first in faces {
            if !done.contains(&first) {
                let region = self.region(first, |_| true);
                done.extend(&region);
                regions.push(region);
            }
        }
        regions
    }

    /// Makes one group of a region without hard edges if it can lie flat as a whole.
    fn join_smooth(&mut self, region: &[FaceId]) -> bool {
        let surface = self.surface;
        let normals = region.iter().map(|&f| surface.mesh.face_area_vector(f));
        let up = normals.sum::<DVec3>().normalize_or_zero();
        let is_dome = region.iter().all(|f| {
            let normal = surface.normal(*f);
            normal == DVec3::ZERO || normal.dot(up) >= DOME
        });
        let is_strip = || {
            let next = |h| surface.across(h).filter(|_| self.is_soft(h));
            let (grid, quads) = Grid::around(surface, region[0], next);
            let is_even = |grid: &Grid| grid.period == [0, 0] && grid.is_even(surface);
            quads.len() == region.len() && grid.as_ref().is_some_and(is_even)
        };
        let is_flat = is_dome || is_strip();
        if is_flat {
            self.join(region);
        }
        is_flat
    }

    /// Makes one group of each part of a region that goes around a long body.
    fn join_belts(&mut self, region: &[FaceId], is_tube: &mut [bool]) {
        while let Some(belt) = self.belt(region, is_tube) {
            self.join(&belt);
            belt.iter().for_each(|f| is_tube[f.index()] = true);
        }
    }

    /// The largest part of a region that goes around a long body, such as the sides of a beam
    /// with round edges. It can be unrolled.
    fn belt(&self, region: &[FaceId], is_tube: &[bool]) -> Option<Vec<FaceId>> {
        let surface = self.surface;
        let mut planes: BTreeMap<u32, (f64, DVec3)> = BTreeMap::new();
        for &f in region.iter().filter(|f| !is_tube[f.index()]) {
            let plane = planes.entry(self.of_face[f.index()]).or_default();
            plane.0 += surface.mesh.face_area(f);
            plane.1 = surface.normal(f);
        }
        let mut planes: Vec<(f64, DVec3)> = planes.into_values().collect();
        planes.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut axes: Vec<DVec3> = Vec::new();
        for (_, normal) in planes {
            if axes.iter().all(|axis| axis.dot(normal).abs() < FLAT) {
                axes.push(normal);
            }
            if axes.len() == AXES {
                break;
            }
        }
        let mut best: Option<(f64, Vec<FaceId>)> = None;
        for axis in axes {
            let is_side =
                |f: FaceId| !is_tube[f.index()] && surface.normal(f).dot(axis).abs() <= CONE;
            let mut done: HashSet<FaceId> = HashSet::new();
            for &first in region.iter().filter(|f| is_side(**f)) {
                if done.contains(&first) {
                    continue;
                }
                let belt = self.region(first, is_side);
                done.extend(&belt);
                let area: f64 = belt.iter().map(|&f| surface.mesh.face_area(f)).sum();
                if best.as_ref().is_none_or(|best| area > best.0) && self.is_belt(&belt, axis) {
                    best = Some((area, belt));
                }
            }
        }
        best.map(|best| best.1)
    }

    /// Whether faces along an axis go all around it and are longer than wide.
    fn is_belt(&self, faces: &[FaceId], axis: DVec3) -> bool {
        let mesh = self.surface.mesh;
        let right = axis.any_orthonormal_vector();
        let up = axis.cross(right);
        let mut angles: Vec<f64> = Vec::new();
        let (mut low, mut high, mut area) = (f64::INFINITY, f64::NEG_INFINITY, 0.0);
        for &f in faces {
            let normal = self.surface.normal(f);
            angles.push(normal.dot(up).atan2(normal.dot(right)));
            area += mesh.face_area(f);
            for h in mesh.face_halves(f) {
                let along = mesh.point(mesh.start(h)).dot(axis);
                (low, high) = (low.min(along), high.max(along));
            }
        }
        angles.sort_by(f64::total_cmp);
        let gaps = angles.windows(2).map(|pair| pair[1] - pair[0]);
        let last = angles[0] + 2.0 * PI - angles[angles.len() - 1];
        let length = high - low;
        gaps.fold(last, f64::max) < 0.6 * PI && area < 2.0 * length * length
    }
}

/// What two neighbouring charts have in common.
#[derive(Clone, Copy, Debug, Default)]
struct Link {
    /// Length of the edges between them.
    length: f64,
    /// The part of them that is hard.
    hard: f64,
    /// How much they bend there: 0 is flat, 1 a right angle.
    bend: f64,
}

struct Chart {
    faces: Vec<FaceId>,
    normals: Normals,
    /// Length of all borders.
    around: f64,
    links: BTreeMap<u32, Link>,
    /// Grows with each change.
    version: u32,
}

impl Chart {
    /// The width if it is long and narrow.
    fn width(&self) -> f64 {
        2.0 * self.normals.area / self.around
    }
}

/// Charts that become one as long as this brings no distortion.
struct Charts<'a> {
    surface: &'a Surface<'a>,
    charts: Vec<Chart>,
    /// Charts up to this width are narrow.
    narrow: f64,
}

impl<'a> Charts<'a> {
    fn new(surface: &'a Surface<'a>, parts: &[u32], faces: &[FaceId], narrow: f64) -> Self {
        let mut index_of: HashMap<u32, usize> = HashMap::new();
        let mut charts: Vec<Chart> = Vec::new();
        let mut chart_of: HashMap<FaceId, usize> = HashMap::with_capacity(faces.len());
        for &f in faces {
            let index = *index_of.entry(parts[f.index()]).or_insert(charts.len());
            if index == charts.len() {
                charts.push(Chart {
                    faces: Vec::new(),
                    normals: Normals::default(),
                    around: 0.0,
                    links: BTreeMap::new(),
                    version: 0,
                });
            }
            let own = Normals::of(surface.normal(f), surface.mesh.face_area(f));
            charts[index].faces.push(f);
            charts[index].normals = charts[index].normals.and(own);
            chart_of.insert(f, index);
        }
        for &f in faces {
            let own = chart_of[&f];
            for h in surface.mesh.face_halves(f) {
                let length = surface.mesh.edge_length(h.edge());
                let other = surface.across(h);
                match other.and_then(|other| Some((other, *chart_of.get(&other)?))) {
                    Some((_, chart)) if chart == own => {}
                    Some((other, chart)) => {
                        charts[own].around += length;
                        let link = charts[own].links.entry(chart as u32).or_default();
                        link.length += length;
                        if surface.is_hard(h.edge()) {
                            link.hard += length;
                        }
                        let bend = 1.0 - surface.normal(f).dot(surface.normal(other));
                        link.bend += length * bend;
                    }
                    None => charts[own].around += length,
                }
            }
        }
        Self {
            surface,
            charts,
            narrow,
        }
    }

    /// How well two charts fit together, `None` if they have to stay apart.
    fn rate(&self, a: u32, b: u32) -> Option<f64> {
        let link = self.charts[a as usize].links.get(&b)?;
        let [a, b] = [a, b].map(|i| &self.charts[i as usize]);
        let (small, large) = match a.normals.area <= b.normals.area {
            true => (a, b),
            false => (b, a),
        };
        let shared = link.length / small.around.max(f64::MIN_POSITIVE);
        let is_hard = link.hard > 0.5 * link.length;
        if shared < SHARED || (is_hard && (shared < SHARED_HARD || small.width() > self.narrow)) {
            return None;
        }
        let normals = small.normals.and(large.normals);
        // Checking all faces of the large one each time would take too long
        let sample = large.faces.len().div_ceil(64);
        let faces = small.faces.iter().chain(large.faces.iter().step_by(sample));
        let mut directions = faces.map(|&f| self.surface.normal(f));
        let up = normals.sum.normalize_or_zero();
        let fit = if directions
            .clone()
            .all(|d| d == DVec3::ZERO || d.dot(up) >= DOME)
        {
            1.0
        } else {
            let (axis, cos, spread) = normals.axis();
            let is_cone = spread <= CONE
                && cos.abs() < 0.5
                && directions.all(|d| (d.dot(axis) - cos).abs() <= 3.0 * CONE);
            let above = large.normals.sum.normalize_or_zero();
            let is_rim = || {
                let mut directions = small.faces.iter().map(|&f| self.surface.normal(f));
                small.width() <= self.narrow && directions.all(|d| d.dot(above) >= RIM)
            };
            match is_cone {
                true => 0.6,
                false if is_rim() => 0.4,
                false => return None,
            }
        };
        let bend = link.bend / link.length.max(f64::MIN_POSITIVE);
        let hard = if is_hard { 0.7 } else { 1.0 };
        Some(shared.min(1.0) * fit * hard * (1.0 - 0.5 * bend.clamp(0.0, 1.0)))
    }

    /// Joins charts, the best pairs first.
    fn join(mut self) -> Self {
        let mut open = BinaryHeap::new();
        for a in 0..self.charts.len() as u32 {
            for &b in self.charts[a as usize].links.keys().filter(|&&b| a < b) {
                open.extend(self.entry(a, b));
            }
        }
        while let Some((_, Reverse((a, b)), versions)) = open.pop() {
            let now = [a, b].map(|i| self.charts[i as usize].version);
            if now != versions {
                continue;
            }
            self.merge(a, b);
            let links = self.charts[a as usize].links.keys();
            let entries = links.filter_map(|&other| self.entry(a, other));
            open.extend(entries);
        }
        self
    }

    #[expect(clippy::type_complexity)]
    fn entry(&self, a: u32, b: u32) -> Option<(u64, Reverse<(u32, u32)>, [u32; 2])> {
        let rate = self.rate(a, b)?;
        let versions = [a, b].map(|i| self.charts[i as usize].version);
        // Positive numbers have the same order as their bits
        Some((rate.to_bits(), Reverse((a, b)), versions))
    }

    fn merge(&mut self, a: u32, b: u32) {
        let empty = Chart {
            faces: Vec::new(),
            normals: Normals::default(),
            around: 0.0,
            links: BTreeMap::new(),
            version: u32::MAX,
        };
        let mut other = std::mem::replace(&mut self.charts[b as usize], empty);
        let own = &mut self.charts[a as usize];
        own.version += 1;
        own.normals = own.normals.and(other.normals);
        own.faces.append(&mut other.faces);
        let shared = own.links.remove(&b).map_or(0.0, |link| link.length);
        own.around += other.around - 2.0 * shared;
        for (next, link) in other.links {
            if next == a {
                continue;
            }
            for (from, to) in [(a, next), (next, a)] {
                let sum = self.charts[from as usize].links.entry(to).or_default();
                sum.length += link.length;
                sum.hard += link.hard;
                sum.bend += link.bend;
            }
            self.charts[next as usize].links.remove(&b);
        }
    }

    fn of_face(&self) -> Vec<u32> {
        let mut of_face = vec![NONE; self.surface.groups.len()];
        for (i, chart) in self.charts.iter().enumerate() {
            for f in &chart.faces {
                of_face[f.index()] = i as u32;
            }
        }
        of_face
    }
}
