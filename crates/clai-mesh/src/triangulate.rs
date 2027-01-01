//! Splitting faces into triangles.

use crate::id::{FaceId, HalfId};
use crate::mesh::Mesh;
use glam::{DVec2, DVec3};
use std::collections::HashMap;

impl Mesh {
    /// Splits a face into triangles without changing the mesh. Each triangle lists three
    /// corners of the face in the same direction.
    pub fn triangulate(&self, f: FaceId) -> Vec<[HalfId; 3]> {
        let corners: Vec<HalfId> = self.face_halves(f).collect();
        let points: Vec<DVec3> = corners.iter().map(|&h| self.point(self.start(h))).collect();
        let triangles = match points.len() {
            3 => vec![[0, 1, 2]],
            4 => split_quad(&points, self.face_normal(f)),
            _ => clip_ears(&points, self.face_normal(f)),
        };
        triangles
            .into_iter()
            .map(|triangle| triangle.map(|i| corners[i]))
            .collect()
    }
}

/// Uses the shorter diagonal unless it lies outside the quad.
fn split_quad(p: &[DVec3], normal: DVec3) -> Vec<[usize; 3]> {
    let options = [[[0, 1, 2], [0, 2, 3]], [[1, 2, 3], [1, 3, 0]]];
    let lengths = [p[0].distance_squared(p[2]), p[1].distance_squared(p[3])];
    let slack = SLACK * (lengths[0] + lengths[1]);
    let is_inside = |triangles: &[[usize; 3]; 2]| {
        triangles
            .iter()
            .all(|&[a, b, c]| (p[b] - p[a]).cross(p[c] - p[a]).dot(normal) > slack)
    };
    let second = match options.each_ref().map(is_inside) {
        [true, false] => false,
        [false, true] => true,
        _ => lengths[1] < lengths[0],
    };
    options[usize::from(second)].to_vec()
}

/// Points that are closer to a line are on it, relative to the size of the polygon. Without it,
/// rounding errors lead to triangles without an area.
const SLACK: f64 = 1e-10;

fn cross(a: DVec2, b: DVec2, c: DVec2) -> f64 {
    (b - a).perp_dot(c - a)
}

/// Distance of a point from a line, positive to its left.
fn height(a: DVec2, b: DVec2, p: DVec2) -> f64 {
    cross(a, b, p) / a.distance(b).max(f64::MIN_POSITIVE)
}

fn slack(points: &[DVec2]) -> f64 {
    let extent = |p: &DVec2| p.distance(points[0]);
    SLACK * points.iter().map(extent).fold(0.0, f64::max)
}

fn clip_ears(points: &[DVec3], normal: DVec3) -> Vec<[usize; 3]> {
    let right = normal.any_orthonormal_vector();
    let up = normal.cross(right);
    let flat: Vec<DVec2> = points
        .iter()
        .map(|p| DVec2::new((p - points[0]).dot(right), (p - points[0]).dot(up)))
        .collect();

    let slack = slack(&flat);
    let mut rest: Vec<usize> = (0..points.len()).collect();
    let mut triangles = Vec::with_capacity(points.len() - 2);
    let mut i = 0;
    let mut skipped = 0;
    while rest.len() > 3 {
        let n = rest.len();
        let corner = [rest[(i + n - 1) % n], rest[i % n], rest[(i + 1) % n]];
        // After a full round without an ear the polygon is degenerate, then anything goes
        if skipped >= n || is_ear(corner, &rest, &flat, slack) {
            triangles.push(corner);
            rest.remove(i % n);
            // Continuing behind the next corner avoids a fan of thin triangles
            i = i % n + 1;
            skipped = 0;
        } else {
            i += 1;
            skipped += 1;
        }
    }
    triangles.push([rest[0], rest[1], rest[2]]);
    triangles
}

/// Whether the triangle lies inside the polygon and contains none of its other corners.
fn is_ear([a, b, c]: [usize; 3], rest: &[usize], flat: &[DVec2], slack: f64) -> bool {
    let [pa, pb, pc] = [a, b, c].map(|i| flat[i]);
    let sides = [(pa, pb, pc), (pb, pc, pa), (pc, pa, pb)];
    if sides.iter().any(|&(a, b, p)| height(a, b, p) <= slack) {
        return false;
    }
    rest.iter().all(|&i| {
        let p = flat[i];
        // Corners at the same place occur where a hole is connected to the outline
        [pa, pb, pc].contains(&p) || sides.iter().any(|&(a, b, _)| height(a, b, p) < -slack)
    })
}

/// A corner as the number of its outline and its position there.
pub(crate) type Corner = (usize, usize);

/// Turns closed lines on a plane into polygons that face in the direction of the normal.
/// Lines inside others are holes. A surface without holes becomes one polygon, others are
/// divided into quads or triangles.
pub(crate) fn fill_outlines(outlines: &[Vec<DVec3>], normal: DVec3) -> Vec<Vec<Corner>> {
    let right = normal.any_orthonormal_vector();
    let up = normal.cross(right);
    let origin = outlines[0][0];
    let flatten = |p: &DVec3| DVec2::new((p - origin).dot(right), (p - origin).dot(up));
    let flat: Vec<Vec<DVec2>> = outlines
        .iter()
        .map(|outline| outline.iter().map(flatten).collect())
        .collect();
    let mut areas: Vec<f64> = flat.iter().map(|outline| area(outline)).collect();
    // The surface may be inside out
    let side = areas.iter().sum::<f64>().signum();
    areas.iter_mut().for_each(|area| *area *= side);

    // Each hole belongs to the smallest outline around it
    let mut holes: Vec<Vec<usize>> = vec![Vec::new(); flat.len()];
    for hole in (0..flat.len()).filter(|&i| areas[i] < 0.0) {
        let around = (0..flat.len()).filter(|&i| areas[i] > 0.0);
        let around = around.filter(|&i| contains(&flat[i], flat[hole][0]));
        if let Some(outer) = around.min_by(|&a, &b| areas[a].total_cmp(&areas[b])) {
            holes[outer].push(hole);
        }
    }
    let mut polygons = Vec::new();
    for outer in (0..flat.len()).filter(|&i| areas[i] > 0.0) {
        let whole: Vec<Corner> = (0..flat[outer].len()).map(|i| (outer, i)).collect();
        match holes[outer][..] {
            [] => polygons.push(whole),
            [hole] if let Some(quads) = ring(&flat, outer, hole, side) => polygons.extend(quads),
            _ => {
                let merged = cut_to_holes(&flat, whole, &holes[outer], side);
                let points: Vec<DVec3> = merged.iter().map(|&(o, i)| outlines[o][i]).collect();
                let triangles = clip_ears(&points, normal * side);
                polygons.extend(triangles.iter().map(|t| t.map(|i| merged[i]).to_vec()));
            }
        }
    }
    polygons
}

/// Divides a flat shape into as few polygons as possible. The first line runs around it
/// counter-clockwise, the others are its holes and run clockwise.
pub(crate) fn fill_profile(lines: &[Vec<DVec2>]) -> Vec<Vec<Corner>> {
    let raised = lines
        .iter()
        .map(|line| line.iter().map(|p| p.extend(0.0)).collect());
    let raised: Vec<Vec<DVec3>> = raised.collect();
    let polygons = fill_outlines(&raised, DVec3::Z);
    match polygons.iter().all(|polygon| polygon.len() == 3) && polygons.len() > 1 {
        true => joined(polygons, |(line, i): Corner| lines[line][i]),
        false => polygons,
    }
}

/// Joins polygons across their longest common sides. Polygons cannot have holes, so some sides
/// remain around them.
fn joined(mut polygons: Vec<Vec<Corner>>, point: impl Fn(Corner) -> DVec2) -> Vec<Vec<Corner>> {
    let next = |polygon: &[Corner], i: usize| polygon[(i + 1) % polygon.len()];
    // The polygon to the left of each side
    let mut owners: HashMap<(Corner, Corner), usize> = HashMap::new();
    for (p, polygon) in polygons.iter().enumerate() {
        for (i, &corner) in polygon.iter().enumerate() {
            owners.insert((corner, next(polygon, i)), p);
        }
    }
    let is_shared = |&&(a, b): &&(Corner, Corner)| a < b && owners.contains_key(&(b, a));
    let mut sides: Vec<(Corner, Corner)> = owners.keys().filter(is_shared).copied().collect();
    let length = |&(a, b): &(Corner, Corner)| point(a).distance_squared(point(b));
    sides.sort_by(|x, y| length(y).total_cmp(&length(x)).then(x.cmp(y)));
    for (a, b) in sides {
        let (Some(&p), Some(&q)) = (owners.get(&(a, b)), owners.get(&(b, a))) else {
            continue;
        };
        // They must touch along this side only, otherwise the result has a hole
        let common = polygons[p]
            .iter()
            .filter(|corner| polygons[q].contains(corner));
        if p == q || common.count() != 2 {
            continue;
        }
        let mut other = std::mem::take(&mut polygons[q]);
        for (i, &corner) in other.iter().enumerate() {
            owners.insert((corner, next(&other, i)), p);
        }
        // The other one from behind the side to its start
        let first = other.iter().position(|corner| *corner == a).unwrap_or(0);
        other.rotate_left(first);
        let line = &mut polygons[p];
        let at = line.iter().position(|corner| *corner == a).unwrap_or(0);
        line.splice(at..=at, other.into_iter().filter(|corner| *corner != b));
    }
    polygons.retain(|polygon| !polygon.is_empty());
    polygons
}

pub(crate) fn area(outline: &[DVec2]) -> f64 {
    let previous = outline.iter().cycle().skip(outline.len() - 1);
    previous
        .zip(outline)
        .map(|(a, b)| a.perp_dot(*b))
        .sum::<f64>()
        / 2.0
}

pub(crate) fn contains(outline: &[DVec2], p: DVec2) -> bool {
    let previous = outline.iter().cycle().skip(outline.len() - 1);
    let crossings = previous.zip(outline).filter(|(a, b)| {
        (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x)
    });
    crossings.count() % 2 == 1
}

/// Quads between two outlines with the same number of points, as at the end of a pipe.
fn ring(flat: &[Vec<DVec2>], outer: usize, hole: usize, side: f64) -> Option<Vec<Vec<Corner>>> {
    let (a, b) = (&flat[outer], &flat[hole]);
    let n = a.len();
    if b.len() != n {
        return None;
    }
    // They run in opposite directions
    let partner = |i: usize, shift: usize| (shift + 2 * n - i) % n;
    let length =
        |shift: usize| -> f64 { (0..n).map(|i| a[i].distance(b[partner(i, shift)])).sum() };
    let shift = (0..n).min_by(|&x, &y| length(x).total_cmp(&length(y)))?;
    let quads: Vec<Vec<Corner>> = (0..n)
        .map(|i| {
            let next = (i + 1) % n;
            let (near, far) = (partner(i, shift), partner(next, shift));
            vec![(outer, i), (outer, next), (hole, far), (hole, near)]
        })
        .collect();
    let is_convex = |quad: &Vec<Corner>| {
        let p: Vec<DVec2> = quad.iter().map(|&(o, i)| flat[o][i]).collect();
        (0..4).all(|i| cross(p[i], p[(i + 1) % 4], p[(i + 2) % 4]) * side > 0.0)
    };
    quads.iter().all(is_convex).then_some(quads)
}

/// Connects an outline with the holes in it by cuts, so that one line goes around everything.
fn cut_to_holes(
    flat: &[Vec<DVec2>],
    mut line: Vec<Corner>,
    holes: &[usize],
    side: f64,
) -> Vec<Corner> {
    let at = |(outline, i): Corner| flat[outline][i];
    let slack = slack(&line.iter().map(|&corner| at(corner)).collect::<Vec<_>>());
    let mut holes = holes.to_vec();
    while !holes.is_empty() {
        // The shortest cut that crosses nothing
        let mut cuts: Vec<(f64, usize, usize, usize)> = Vec::new();
        for (h, &hole) in holes.iter().enumerate() {
            for (i, &point) in flat[hole].iter().enumerate() {
                for (k, &corner) in line.iter().enumerate() {
                    let length = at(corner).distance_squared(point);
                    cuts.push((length, h, i, k));
                }
            }
        }
        cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let is_free = |&(_, h, i, k): &(f64, usize, usize, usize)| {
            let (from, to) = (at(line[k]), flat[holes[h]][i]);
            let n = line.len();
            let (before, after) = (at(line[(k + n - 1) % n]), at(line[(k + 1) % n]));
            let sides = line.iter().enumerate();
            let sides = sides.map(|(i, &corner)| (at(corner), at(line[(i + 1) % n])));
            let others = holes.iter().flat_map(|&hole| {
                let outline = &flat[hole];
                (0..outline.len()).map(|i| (outline[i], outline[(i + 1) % outline.len()]))
            });
            in_corner(before, from, after, to, side)
                && sides
                    .chain(others)
                    .all(|(a, b)| !crosses(from, to, a, b, slack))
        };
        let (_, h, i, k) = cuts
            .iter()
            .find(|cut| is_free(cut))
            .copied()
            .unwrap_or(cuts[0]);
        let hole = holes.remove(h);
        let n = flat[hole].len();
        let around = (0..=n).map(|step| (hole, (i + step) % n));
        let detour: Vec<Corner> = around.chain([line[k]]).collect();
        line.splice(k + 1..k + 1, detour);
    }
    line
}

/// Whether a point lies in the direction of the inside of a polygon as seen from a corner.
fn in_corner(before: DVec2, corner: DVec2, after: DVec2, point: DVec2, side: f64) -> bool {
    let left_of = |a: DVec2, b: DVec2| cross(a, b, point) * side > 0.0;
    if cross(before, corner, after) * side > 0.0 {
        left_of(before, corner) && left_of(corner, after)
    } else {
        left_of(before, corner) || left_of(corner, after)
    }
}

/// Whether two lines cross or touch, apart from common ends.
fn crosses(a: DVec2, b: DVec2, c: DVec2, d: DVec2, slack: f64) -> bool {
    if [a, b].contains(&c) || [a, b].contains(&d) {
        return false;
    }
    let touches = |a: DVec2, b: DVec2, p: DVec2, q: DVec2| {
        let [p, q] = [p, q].map(|p| height(a, b, p));
        p.min(q) <= slack && p.max(q) >= -slack
    };
    touches(a, b, c, d) && touches(c, d, a, b)
}
