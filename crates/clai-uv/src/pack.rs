//! Turning islands upright, and placing them where the scene has them.

use crate::flatten::Places;
use crate::surface::Surface;
use clai_mesh::glam::{DVec2, DVec3, dvec2};
use clai_mesh::{FaceId, HalfId, Mesh};
use std::collections::HashMap;

/// Directions that are tried at most for one island.
const MAX_TURNS: usize = 200;
/// Cosine of the angle between two directions that should be the same.
const NEARLY: f64 = 0.996;

/// Turns an island so that up in the scene is up in the texture. Seen from above, the back is up.
/// What lies there in all directions, such as a ring, gets its longest side horizontally. With
/// `saves_space`, islands that lie askew are aligned with the image instead.
pub(crate) fn upright(surface: &Surface, faces: &[FaceId], island: &mut Places, saves_space: bool) {
    let mesh = surface.mesh;
    let at: HashMap<HalfId, DVec2> = island.iter().copied().collect();
    // Of walls and of floors
    let (mut ways, mut areas) = ([DVec2::ZERO; 2], [0.0; 2]);
    for &f in faces {
        let normal = surface.normal(f);
        let is_floor = normal.y.abs() > 0.8;
        let up = match is_floor {
            true => DVec3::NEG_Z * normal.y.signum(),
            false => DVec3::Y,
        };
        for corners in mesh.triangulate(f) {
            let [a, b, c] = corners.map(|h| mesh.point(mesh.start(h)));
            let area = (b - a).cross(c - a).length();
            let places = corners.map(|h| at[&h]);
            if let Some(way) = lead([a, b, c], places, up) {
                ways[usize::from(is_floor)] += way * area;
                areas[usize::from(is_floor)] += area;
            }
        }
    }
    let total = areas[0] + areas[1];
    let clear = |i: usize| {
        let is_clear = ways[i].length() > 0.3 * areas[i] && areas[i] > 0.3 * total;
        is_clear.then_some(ways[i])
    };
    let up = clear(0).or_else(|| clear(1)).and_then(DVec2::try_normalize);
    let turn = match up {
        // The turn that brings this direction to (0, 1)
        Some(up) if saves_space => straight(island, dvec2(up.y, up.x)),
        Some(up) => dvec2(up.y, up.x),
        None => widest(island),
    };
    for (_, place) in island.iter_mut() {
        *place = turn.rotate(*place);
    }
}

/// Where a direction in space leads to in the plane, for a triangle.
fn lead([a, b, c]: [DVec3; 3], places: [DVec2; 3], way: DVec3) -> Option<DVec2> {
    let (first, second) = (b - a, c - a);
    let normal = first.cross(second);
    let square = normal.length_squared();
    if square <= 0.0 {
        return None;
    }
    let part = [second.cross(normal), normal.cross(first)].map(|side| side.dot(way) / square);
    Some((places[1] - places[0]) * part[0] + (places[2] - places[0]) * part[1])
}

/// The corners of the smallest convex outline around an island.
fn hull(island: &Places) -> Vec<DVec2> {
    let mut points: Vec<DVec2> = island.iter().map(|(_, place)| *place).collect();
    points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    points.dedup();
    let mut hull: Vec<DVec2> = Vec::new();
    // Its lower side from left to right, then the upper one back
    for _ in 0..2 {
        let start = hull.len();
        for &p in &points {
            while let [.., a, b] = hull[start..]
                && (b - a).perp_dot(p - b) <= 0.0
            {
                hull.pop();
            }
            hull.push(p);
        }
        hull.pop();
        points.reverse();
    }
    hull
}

/// The size of the box around points after a turn.
fn size(points: &[DVec2], turn: DVec2) -> DVec2 {
    let [min, max] = bounds(points.iter().map(|point| turn.rotate(*point)));
    max - min
}

/// The turn after which the box around a convex outline is smallest.
fn smallest(hull: &[DVec2]) -> DVec2 {
    let area = |turn: DVec2| size(hull, turn).element_product();
    // One side of this box touches a side of the outline
    let sides = hull.iter().zip(hull.iter().cycle().skip(1));
    let turns = sides.filter_map(|(a, b)| Some((*b - *a).try_normalize()? * dvec2(1.0, -1.0)));
    let step = hull.len().div_ceil(MAX_TURNS);
    turns.step_by(step.max(1)).fold(DVec2::X, |best, turn| {
        // Almost the same is not worth a turn
        match area(turn) < (1.0 - 1e-6) * area(best) {
            true => turn,
            false => best,
        }
    })
}

/// The area of the smallest box around an island.
pub(crate) fn smallest_box(island: &Places) -> f64 {
    let hull = hull(island);
    size(&hull, smallest(&hull)).element_product()
}

/// A turn like the given one, but without much empty space around an island that lies askew.
fn straight(island: &Places, turn: DVec2) -> DVec2 {
    let hull = hull(island);
    let best = smallest(&hull);
    let near = |a: &DVec2, b: &DVec2| a.dot(turn).total_cmp(&b.dot(turn));
    let quarters = [best, best.perp(), -best, -best.perp()];
    let best = quarters.into_iter().max_by(near).unwrap_or(best);
    let area = |turn: DVec2| size(&hull, turn).element_product();
    let is_askew = area(turn) > 1.5 * area(best);
    match is_askew || best.dot(turn) > NEARLY {
        true => best,
        false => turn,
    }
}

/// The turn after which the box around an island is smallest and not higher than wide.
fn widest(island: &Places) -> DVec2 {
    let hull = hull(island);
    let best = smallest(&hull);
    let size = size(&hull, best);
    match size.y > 1.01 * size.x {
        true => best.perp(),
        false => best,
    }
}

pub(crate) fn bounds(places: impl Iterator<Item = DVec2>) -> [DVec2; 2] {
    places.fold([DVec2::INFINITY, DVec2::NEG_INFINITY], |[min, max], p| {
        [min.min(p), max.max(p)]
    })
}

/// Moves an island so that a texture with a real size continues on neighbours in the same plane,
/// and sets this size.
pub(crate) fn tile(mesh: &Mesh, island: &mut Places, normal: DVec3, size: f64) {
    let up = match normal.y.abs() > 0.8 {
        true => DVec3::NEG_Z * normal.y.signum(),
        false => DVec3::Y,
    };
    let up = (up - normal * normal.dot(up)).normalize_or_zero();
    let right = up.cross(normal);
    let Some(&(first, at)) = island.first() else {
        return;
    };
    let point = mesh.point(mesh.start(first));
    let shift = dvec2(point.dot(right), point.dot(up)) - at;
    for (_, place) in island {
        *place = (*place + shift) / size;
    }
}
