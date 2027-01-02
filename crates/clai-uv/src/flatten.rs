//! Laying a chart flat.

use crate::grid::Grid;
use crate::relax::Triangles;
use crate::surface::Surface;
use clai_mesh::glam::{DVec2, DVec3, dvec2};
use clai_mesh::{EdgeId, FaceId, HalfId, VertId};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::f64::consts::PI;

/// A length that changes by more than this factor looks wrong.
const MUCH: f64 = 1.5;

/// Corners of faces with their places in a plane.
pub(crate) type Places = Vec<(HalfId, DVec2)>;

/// Why a chart cannot lie flat.
pub(crate) enum Fault {
    /// It is closed, or has a handle.
    Shape,
    /// These faces are at borders that cross each other.
    Crossing(Vec<[FaceId; 2]>),
    /// These faces would be distorted too much.
    Distorted(Vec<FaceId>),
}

/// By how much borders turn: a full turn to the right around a hole in a flat surface, and not at
/// all around the end of a tube. These are the limits for both.
const HOLE: f64 = -1.9 * PI;
const TUBE: f64 = -PI;

/// Largest distortion of a chart, on average and of nearly everything, as factor.
pub(crate) const USUAL: [f64; 2] = [1.4, 2.0];

/// The same for rough ground.
const ROUGH: [f64; 2] = [2.0, 5.0];

/// Lays a connected chart flat in its real size. Cuts it open first if that is necessary, and
/// closes these cuts again if it fails.
pub(crate) fn flatten(
    surface: &mut Surface,
    faces: &[FaceId],
    straighten: bool,
    mut limits: [f64; 2],
) -> Result<Places, Fault> {
    if surface.ground(faces).is_some() {
        limits = ROUGH;
    }
    // A hole with a bevel around it only needs a cut if nearly everything is part of a cone
    let borders = borders(surface, faces);
    let is_unclear = |border: &Border| (HOLE..TUBE).contains(&border.turn);
    if borders.iter().any(is_unclear)
        && let Ok(places) = attempt(surface, faces, straighten, [1.05, 2.0], TUBE)
    {
        return Ok(places);
    }
    attempt(surface, faces, straighten, limits, HOLE)
}

/// Borders that turn less to the right are the ends of a tube.
fn attempt(
    surface: &mut Surface,
    faces: &[FaceId],
    straighten: bool,
    limits: [f64; 2],
    least_turn: f64,
) -> Result<Places, Fault> {
    let cuts = open_up(surface, faces, least_turn).ok_or(Fault::Shape)?;
    let result = lay_flat(surface, faces, straighten, limits);
    if result.is_err() {
        cuts.iter().for_each(|e| surface.is_cut[e.index()] = false);
    }
    result
}

fn lay_flat(
    surface: &Surface,
    faces: &[FaceId],
    straighten: bool,
    limits: [f64; 2],
) -> Result<Places, Fault> {
    let sheet = Sheet::new(surface, faces);
    if !sheet.is_simple(surface, faces) {
        return Err(Fault::Shape);
    }
    let (mut places, gap) = sheet.unfold(surface, faces);
    let size = places
        .iter()
        .fold(0.0, |size: f64, p| size.max(p.distance(places[0])));
    let is_exact = gap <= 1e-5 * size && sheet.distortion(&places).is_fine(1.05, 1.1);
    if is_exact {
        sheet.check(surface, faces, &places, [1.05, 1.1])?;
        return Ok(sheet.corners_at(&places));
    }
    if straighten && let Some(straight) = sheet.straight(surface, faces, limits) {
        return Ok(straight);
    }
    let is_dome = is_dome(surface, faces);
    if is_dome {
        sheet.project(surface, faces, &mut places);
    }
    sheet.triangles().relax(&mut places);
    let result = sheet.check(surface, faces, &places, limits);
    if result.is_err() && is_dome && surface.ground(faces).is_some() {
        // Steep places are stretched, but nothing overlaps
        sheet.project(surface, faces, &mut places);
        sheet.triangles().resize(&mut places);
        sheet.check(surface, faces, &places, [f64::INFINITY; 2])?;
        return Ok(sheet.corners_at(&places));
    }
    if matches!(result, Err(Fault::Crossing(_)))
        && let Some((sheet, mut places)) = sheet.pinned(surface, &places)
    {
        sheet.triangles().relax(&mut places);
        if sheet.check(surface, faces, &places, limits).is_ok() {
            return Ok(sheet.corners_at(&places));
        }
    }
    result.map(|()| sheet.corners_at(&places))
}

/// The mean direction of faces.
fn up(surface: &Surface, faces: &[FaceId]) -> DVec3 {
    let normals = faces.iter().map(|&f| surface.mesh.face_area_vector(f));
    let sum: DVec3 = normals.sum();
    surface.ground(faces).unwrap_or(sum.normalize_or_zero())
}

fn is_dome(surface: &Surface, faces: &[FaceId]) -> bool {
    surface.is_dome(faces, up(surface, faces))
}

/// A border of a chart.
struct Border {
    verts: Vec<VertId>,
    /// By how much it turns, as seen from inside of the surface: a full turn to the left around
    /// a disk, one to the right around a hole and none at the ends of a tube.
    turn: f64,
}

fn borders(surface: &Surface, faces: &[FaceId]) -> Vec<Border> {
    let mesh = surface.mesh;
    let mut done: HashSet<HalfId> = HashSet::new();
    let mut borders = Vec::new();
    for first in faces.iter().flat_map(|&f| mesh.face_halves(f)) {
        if surface.joined(first).is_some() || done.contains(&first) {
            continue;
        }
        let mut border = Border {
            verts: Vec::new(),
            turn: 0.0,
        };
        let mut h = first;
        while done.insert(h) {
            border.verts.push(mesh.start(h));
            h = mesh.next(h);
            let mut angle = surface.corner_angle(h);
            while surface.joined(h).is_some() {
                h = mesh.next(h.twin());
                angle += surface.corner_angle(h);
            }
            border.turn += PI - angle;
        }
        borders.push(border);
    }
    borders
}

/// Places that cannot lie flat, because much is missing around them, such as the tip of a cone.
fn tips(surface: &Surface, faces: &[FaceId]) -> Vec<VertId> {
    let mut angles: HashMap<VertId, f64> = HashMap::new();
    let mut is_inside: HashMap<VertId, bool> = HashMap::new();
    for h in faces.iter().flat_map(|&f| surface.mesh.face_halves(f)) {
        let v = surface.mesh.start(h);
        *angles.entry(v).or_default() += surface.corner_angle(h);
        let sides = [h, surface.mesh.prev(h)];
        let is_joined = sides.iter().all(|&h| surface.joined(h).is_some());
        *is_inside.entry(v).or_insert(true) &= is_joined;
    }
    let is_tip =
        |(v, angle): (VertId, f64)| ((2.0 * PI - angle).abs() > 1.0 && is_inside[&v]).then_some(v);
    let mut tips: Vec<VertId> = angles.into_iter().filter_map(is_tip).collect();
    tips.sort_unstable();
    tips
}

/// Cuts a chart so that it can be laid flat: a tube from one end to the other, a cone from its
/// tip to the border. Returns the new cuts, `None` if it has no border.
fn open_up(surface: &mut Surface, faces: &[FaceId], least_turn: f64) -> Option<Vec<EdgeId>> {
    let mut borders = borders(surface, faces);
    borders.sort_by(|a, b| b.turn.total_cmp(&a.turn));
    let is_dome = is_dome(surface, faces);
    let mut borders = borders.into_iter();
    let outer = borders.next()?;
    let others = borders.filter(|border| !is_dome && border.turn > least_turn);
    let mut goals: Vec<Vec<VertId>> = others.map(|border| border.verts).collect();
    // Rough ground has tips everywhere
    if !is_dome || surface.ground(faces).is_none() {
        goals.extend(tips(surface, faces).into_iter().map(|v| vec![v]));
    }
    let mut reached: HashSet<VertId> = outer.verts.into_iter().collect();
    let mut cuts = Vec::new();
    while !goals.is_empty() {
        let goal_of: HashMap<VertId, usize> = goals
            .iter()
            .enumerate()
            .flat_map(|(i, goal)| goal.iter().map(move |&v| (v, i)))
            .collect();
        let way = cheapest_way(surface, faces[0], &reached, |v| goal_of.contains_key(&v));
        let Some((end, way)) = way else {
            cuts.iter()
                .for_each(|e: &EdgeId| surface.is_cut[e.index()] = false);
            return None;
        };
        for h in way {
            reached.insert(surface.mesh.end(h));
            surface.is_cut[h.edge().index()] = true;
            cuts.push(h.edge());
        }
        reached.extend(goals.swap_remove(goal_of[&end]));
    }
    Some(cuts)
}

/// The goal that is reached with the least costs, and the edges to cut up to there. They are
/// within the chart of the face.
fn cheapest_way(
    surface: &Surface,
    chart: FaceId,
    starts: &HashSet<VertId>,
    is_goal: impl Fn(VertId) -> bool,
) -> Option<(VertId, Vec<HalfId>)> {
    let mesh = surface.mesh;
    let group = surface.groups[chart.index()];
    let mut costs: HashMap<VertId, f64> = starts.iter().map(|&v| (v, 0.0)).collect();
    let mut ways: HashMap<VertId, HalfId> = HashMap::new();
    let mut open: BinaryHeap<Reverse<(u64, VertId)>> = BinaryHeap::new();
    open.extend(starts.iter().map(|&v| Reverse((0f64.to_bits(), v))));
    while let Some(Reverse((cost, v))) = open.pop() {
        let cost = f64::from_bits(cost);
        if cost > costs[&v] {
            continue;
        }
        if is_goal(v) {
            let mut way = Vec::new();
            let mut at = v;
            while let Some(&h) = ways.get(&at) {
                way.push(h);
                at = mesh.start(h);
            }
            way.reverse();
            return Some((v, way));
        }
        for h in mesh.vert_halves(v) {
            let is_inside = mesh
                .face(h)
                .is_some_and(|f| surface.groups[f.index()] == group);
            if !is_inside || surface.joined(h).is_none() {
                continue;
            }
            let (next, cost) = (mesh.end(h), cost + surface.cut_cost(h));
            if costs.get(&next).is_none_or(|&known| cost < known) {
                costs.insert(next, cost);
                ways.insert(next, h);
                open.push(Reverse((cost.to_bits(), next)));
            }
        }
    }
    None
}

/// A chart with its own vertices: where it is cut there is one on each side.
struct Sheet {
    corners: Vec<HalfId>,
    vert_of: HashMap<HalfId, u32>,
    points: Vec<DVec3>,
    triangles: Vec<[u32; 3]>,
    /// The face of each triangle.
    owners: Vec<FaceId>,
}

/// How much the sizes and angles of triangles change.
struct Distortion {
    /// Part of the area that is upside down.
    flipped: f64,
    /// Mean of the largest change of a length in each triangle, as factor.
    mean: f64,
    /// Only a twentieth of the area is changed more.
    most: f64,
    /// The faces that are changed much.
    worst: Vec<FaceId>,
}

impl Distortion {
    fn is_fine(&self, mean: f64, most: f64) -> bool {
        self.flipped < 1e-4 && self.mean <= mean && self.most <= most
    }
}

impl Sheet {
    fn new(surface: &Surface, faces: &[FaceId]) -> Self {
        let mesh = surface.mesh;
        let corners: Vec<HalfId> = faces.iter().flat_map(|&f| mesh.face_halves(f)).collect();
        let index_of: HashMap<HalfId, usize> =
            corners.iter().enumerate().map(|(i, &h)| (h, i)).collect();
        let mut verts = vec![u32::MAX; corners.len()];
        let mut points = Vec::new();
        for (i, &first) in corners.iter().enumerate() {
            if verts[i] != u32::MAX {
                continue;
            }
            let vert = points.len() as u32;
            points.push(mesh.point(mesh.start(first)));
            // All corners around the vertex in both directions, up to a cut
            let mut h = first;
            loop {
                verts[index_of[&h]] = vert;
                if surface.joined(h).is_none() {
                    break;
                }
                h = mesh.next(h.twin());
                if h == first {
                    break;
                }
            }
            let mut h = mesh.prev(first);
            while surface.joined(h).is_some() && verts[index_of[&h.twin()]] == u32::MAX {
                h = h.twin();
                verts[index_of[&h]] = vert;
                h = mesh.prev(h);
            }
        }
        let vert_of: HashMap<HalfId, u32> = corners.iter().copied().zip(verts).collect();
        let mut owners = Vec::new();
        let mut triangles = Vec::new();
        for &f in faces {
            for corners in mesh.triangulate(f) {
                owners.push(f);
                triangles.push(corners.map(|h| vert_of[&h]));
            }
        }
        Self {
            corners,
            vert_of,
            points,
            triangles,
            owners,
        }
    }

    fn triangles(&self) -> Triangles<'_> {
        Triangles {
            points: &self.points,
            corners: &self.triangles,
        }
    }

    fn corners_at(&self, places: &[DVec2]) -> Places {
        let place = |&h: &HalfId| (h, places[self.vert_of[&h] as usize]);
        self.corners.iter().map(place).collect()
    }

    /// Whether it is a disk, maybe with holes.
    fn is_simple(&self, surface: &Surface, faces: &[FaceId]) -> bool {
        let joined = self
            .corners
            .iter()
            .filter(|&&h| surface.joined(h).is_some());
        let edges = self.corners.len() - joined.count() / 2;
        let borders = borders(surface, faces).len();
        borders > 0 && self.points.len() + faces.len() + borders == edges + 2
    }

    /// Lays one face after the other next to its neighbour. Returns the places and the largest
    /// distance between the places that two faces want for the same corner.
    fn unfold(&self, surface: &Surface, faces: &[FaceId]) -> (Vec<DVec2>, f64) {
        let mesh = surface.mesh;
        let mut places = vec![DVec2::NAN; self.points.len()];
        let mut gap = 0.0f64;
        let mut done: HashSet<FaceId> = HashSet::new();
        // The longest edges first, as they keep the direction best
        let mut open: BinaryHeap<(u64, Reverse<HalfId>)> = BinaryHeap::new();
        let own_places = |f: FaceId, first: HalfId| -> Vec<(HalfId, DVec2)> {
            let origin = mesh.point(mesh.start(first));
            let normal = surface.normal(f);
            let along = surface.way(first);
            let along = (along - normal * normal.dot(along)).normalize_or_zero();
            let across = normal.cross(along);
            let place = |h: HalfId| {
                let way = mesh.point(mesh.start(h)) - origin;
                (h, dvec2(way.dot(along), way.dot(across)))
            };
            mesh.face_halves(f).map(place).collect()
        };
        let area = |f: &FaceId| mesh.face_area(*f);
        let largest = faces.iter().max_by(|a, b| area(a).total_cmp(&area(b)));
        let mut next = largest.and_then(|&f| {
            let longest = mesh.face_halves(f);
            let length = |h: &HalfId| surface.way(*h).length();
            let longest = longest.max_by(|a, b| length(a).total_cmp(&length(b)))?;
            Some((f, longest, DVec2::ZERO, DVec2::X))
        });
        while let Some((f, first, origin, along)) = next.take() {
            done.insert(f);
            for (h, place) in own_places(f, first) {
                let place = origin + along.rotate(place);
                let known = &mut places[self.vert_of[&h] as usize];
                match known.is_nan() {
                    true => *known = place,
                    false => gap = gap.max(known.distance(place)),
                }
                if surface
                    .joined(h)
                    .is_some_and(|other| !done.contains(&other))
                {
                    let length = mesh.edge_length(h.edge());
                    open.push((length.to_bits(), Reverse(h)));
                }
            }
            while let Some((_, Reverse(h))) = open.pop() {
                let Some(other) = surface.joined(h).filter(|f| !done.contains(f)) else {
                    continue;
                };
                let twin = h.twin();
                let [start, end] =
                    [twin, mesh.next(twin)].map(|h| places[self.vert_of[&h] as usize]);
                let along = (end - start).normalize_or(DVec2::X);
                next = Some((other, twin, start, along));
                break;
            }
        }
        (places, gap)
    }

    /// Looks at the chart from above.
    fn project(&self, surface: &Surface, faces: &[FaceId], places: &mut [DVec2]) {
        let up = up(surface, faces);
        let right = up.any_orthonormal_vector();
        let above = up.cross(right);
        for (place, point) in places.iter_mut().zip(&self.points) {
            *place = dvec2(point.dot(right), point.dot(above));
        }
    }

    /// A rectangle, if the chart is a grid of quads and can become one without much distortion.
    fn straight(
        &self,
        surface: &Surface,
        faces: &[FaceId],
        [mean, most]: [f64; 2],
    ) -> Option<Places> {
        let (grid, quads) = Grid::around(surface, faces[0], |h| surface.joined(h));
        let grid = grid.filter(|grid| quads.len() == faces.len() && grid.period == [0, 0])?;
        let corners = grid.straight(surface);
        let mut places = vec![DVec2::ZERO; self.points.len()];
        for (h, place) in &corners {
            places[self.vert_of[h] as usize] = *place;
        }
        self.distortion(&places)
            .is_fine(mean.min(1.25), most)
            .then_some(corners)
    }

    /// The same sheet with only one vertex at each point where it touches itself, if there are
    /// such points. Otherwise the borders on both sides of them could cross each other.
    fn pinned(&self, surface: &Surface, places: &[DVec2]) -> Option<(Self, Vec<DVec2>)> {
        let mesh = surface.mesh;
        let mut first_of: HashMap<VertId, u32> = HashMap::new();
        let mut same: Vec<u32> = (0..self.points.len() as u32).collect();
        for h in &self.corners {
            let (v, own) = (mesh.start(*h), self.vert_of[h]);
            let first = *first_of.entry(v).or_insert(own);
            let mut halves = mesh.vert_halves(v);
            if first != own && !halves.any(|h| surface.is_cut[h.edge().index()]) {
                same[own as usize] = first;
            }
        }
        // Without gaps in the numbers
        let mut new = vec![0; same.len()];
        let (mut points, mut new_places) = (Vec::new(), Vec::new());
        for (i, &first) in same.iter().enumerate() {
            if first as usize == i {
                new[i] = points.len() as u32;
                points.push(self.points[i]);
                new_places.push(places[i]);
            }
        }
        let number = |i: u32| new[same[i as usize] as usize];
        let sheet = Self {
            corners: self.corners.clone(),
            vert_of: self.vert_of.iter().map(|(&h, &i)| (h, number(i))).collect(),
            triangles: self.triangles.iter().map(|t| t.map(number)).collect(),
            owners: self.owners.clone(),
            points,
        };
        (sheet.points.len() < self.points.len()).then_some((sheet, new_places))
    }

    /// Whether the places are not too distorted, on average and nearly everywhere, and no borders
    /// cross.
    fn check(
        &self,
        surface: &Surface,
        faces: &[FaceId],
        places: &[DVec2],
        [mean, most]: [f64; 2],
    ) -> Result<(), Fault> {
        let distortion = self.distortion(places);
        if !distortion.is_fine(mean, most) {
            return Err(Fault::Distorted(distortion.worst));
        }
        let crossing = match faces.len() {
            1 => Vec::new(),
            _ => self.crossing(surface, faces, places),
        };
        match crossing.is_empty() {
            true => Ok(()),
            false => Err(Fault::Crossing(crossing)),
        }
    }

    fn distortion(&self, places: &[DVec2]) -> Distortion {
        let mut parts: Vec<(f64, f64)> = Vec::with_capacity(self.triangles.len());
        let (mut area, mut flipped, mut sum) = (0.0, 0.0, 0.0);
        let mut worst = Vec::new();
        for (corners, owner) in self.triangles.iter().zip(&self.owners) {
            let [a, b, c] = corners.map(|i| self.points[i as usize]);
            let (along, rest) = (b - a, c - a);
            let normal = along.cross(rest);
            let own = normal.length();
            let length = along.length();
            if own <= 1e-9 * (length * length + rest.length_squared()) {
                continue;
            }
            let [a, b, c] = corners.map(|i| places[i as usize]);
            // Where steps of one along the first side and perpendicular to it lead
            let right = (b - a) / length;
            let part = rest.dot(along) / length;
            let up = ((c - a) - right * part) * (length / own);
            let (uu, vv) = (right.length_squared(), up.length_squared());
            let spread = ((uu - vv) / 2.0).hypot(right.dot(up));
            let most = ((uu + vv) / 2.0 + spread).sqrt();
            let least = ((uu + vv) / 2.0 - spread).max(1e-12).sqrt();
            let change = most.max(1.0 / least);
            area += own;
            sum += own * change;
            let is_flipped = right.perp_dot(up) <= 0.0;
            if is_flipped {
                flipped += own;
            }
            if is_flipped || change > MUCH {
                worst.push(*owner);
            }
            parts.push((change, own));
        }
        parts.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut rest = 0.05 * area;
        let most = parts.iter().find(|(_, own)| {
            rest -= own;
            rest <= 0.0
        });
        Distortion {
            flipped: flipped / area.max(f64::MIN_POSITIVE),
            mean: sum / area.max(f64::MIN_POSITIVE),
            most: most.map_or(1.0, |part| part.0),
            worst,
        }
    }

    /// The faces at borders of the chart that cross each other in the plane.
    fn crossing(&self, surface: &Surface, faces: &[FaceId], places: &[DVec2]) -> Vec<[FaceId; 2]> {
        let mesh = surface.mesh;
        let mut owners: Vec<FaceId> = Vec::new();
        let mut sides: Vec<[u32; 2]> = Vec::new();
        for &f in faces {
            for h in mesh.face_halves(f).filter(|&h| surface.joined(h).is_none()) {
                owners.push(f);
                sides.push([self.vert_of[&h], self.vert_of[&mesh.next(h)]]);
            }
        }
        let at = |i: u32| places[i as usize];
        // Cells about as large as the sides
        let total: f64 = sides.iter().map(|[a, b]| at(*a).distance(at(*b))).sum();
        let cell = (total / sides.len() as f64).max(f64::MIN_POSITIVE);
        let mut cells: HashMap<[i64; 2], Vec<usize>> = HashMap::new();
        let mut crossing = Vec::new();
        for (i, side) in sides.iter().enumerate() {
            let [a, b] = side.map(|i| at(i) / cell);
            let (min, max) = (a.min(b).floor(), a.max(b).floor());
            for x in min.x as i64..=max.x as i64 {
                for y in min.y as i64..=max.y as i64 {
                    // A long side does not touch all cells of its box
                    let middle = dvec2(x as f64 + 0.5, y as f64 + 0.5);
                    let along = (b - a).normalize_or_zero();
                    if along.perp_dot(middle - a).abs() > 0.8 {
                        continue;
                    }
                    let others = cells.entry([x, y]).or_default();
                    let crossed = others
                        .iter()
                        .filter(|&&other| cross(side, &sides[other], &at));
                    crossing.extend(crossed.map(|&other| [owners[i], owners[other]]));
                    others.push(i);
                }
            }
        }
        crossing
    }
}

/// Whether two sides without a common end cross each other.
fn cross(a: &[u32; 2], b: &[u32; 2], at: &impl Fn(u32) -> DVec2) -> bool {
    if a.iter().any(|end| b.contains(end)) {
        return false;
    }
    let sides = |line: &[u32; 2], ends: &[u32; 2]| {
        let (start, way) = (at(line[0]), at(line[1]) - at(line[0]));
        let slack = 1e-6 * way.length_squared();
        let [a, b] = ends.map(|end| way.perp_dot(at(end) - start));
        (a > slack && b < -slack) || (a < -slack && b > slack)
    };
    sides(a, b) && sides(b, a)
}
