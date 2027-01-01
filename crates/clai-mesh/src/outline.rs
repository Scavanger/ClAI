//! Lines from which shapes are made: circles, rectangles and round corners.

use crate::primitives::{ShapeError, at_least, circle as turn, positive};
use crate::triangulate::{area, contains};
use glam::{DQuat, DVec2, DVec3, dvec2};
use std::f64::consts::FRAC_PI_2;

/// A flat shape in the XY plane that looks to +Z.
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    /// The line around it runs counter-clockwise, those of its holes follow and run clockwise.
    pub(crate) lines: Vec<Vec<DVec2>>,
}

/// A line with round corners.
#[derive(Clone, Debug, PartialEq)]
pub struct Rounded {
    pub points: Vec<DVec3>,
    /// The exact direction of the line at each point of an arc.
    pub tangents: Vec<Option<DVec3>>,
    /// Where a radius did not fit, the one that does and the wanted one, for the corner with the
    /// largest difference.
    pub reduced: Option<[f64; 2]>,
}

/// Points that are closer are in the same place.
const SAME: f64 = 1e-9;

impl Profile {
    /// The lines may run in any direction and may repeat their first point at the end.
    pub fn new(outline: &[DVec2], holes: &[Vec<DVec2>]) -> Result<Self, ShapeError> {
        let mut lines = vec![closed_line(outline, "the outline", 1.0)?];
        for (i, hole) in holes.iter().enumerate() {
            let name = format!("hole {}", i + 1);
            let hole = closed_line(hole, &name, -1.0)?;
            if let Some(other) = lines.iter().position(|line| meet(line, &hole)) {
                return Err(ShapeError(match other {
                    0 => format!("{name} touches the outline"),
                    _ => format!("{name} touches hole {other}"),
                }));
            }
            if !contains(&lines[0], hole[0]) {
                return Err(ShapeError(format!("{name} is not inside the outline")));
            }
            let is_nested =
                |other: &Vec<DVec2>| contains(other, hole[0]) || contains(&hole, other[0]);
            if let Some(other) = lines[1..].iter().position(is_nested) {
                let other = other + 1;
                return Err(ShapeError(format!(
                    "{name} and hole {other} are in each other"
                )));
            }
            lines.push(hole);
        }
        Ok(Self { lines })
    }
}

/// Checks a line around something and lets it run counter-clockwise, or clockwise if the side is
/// negative.
fn closed_line(line: &[DVec2], name: &str, side: f64) -> Result<Vec<DVec2>, ShapeError> {
    let mut line = line.to_vec();
    if let [first, .., last] = line[..]
        && first.distance(last) <= SAME
    {
        line.pop();
    }
    at_least_points(&line, 3, name)?;
    let bounds = |pick: fn(DVec2, DVec2) -> DVec2| line.iter().copied().reduce(pick);
    let size = match (bounds(DVec2::min), bounds(DVec2::max)) {
        (Some(min), Some(max)) => max - min,
        _ => DVec2::ZERO,
    };
    let area = area(&line);
    if area.abs() <= SAME * size.length_squared() {
        return Err(ShapeError(format!("{name} has no area")));
    }
    check_crossing(&line, true, name)?;
    if area * side < 0.0 {
        line.reverse();
    }
    Ok(line)
}

/// Checks that a line has enough points and none of them twice in a row.
pub(crate) fn at_least_points(line: &[DVec2], needed: usize, name: &str) -> Result<(), ShapeError> {
    if line.len() < needed {
        return Err(ShapeError(format!(
            "{name} needs at least {needed} points, got {}",
            line.len()
        )));
    }
    let is_same = |pair: &[DVec2]| pair[0].distance(pair[1]) <= SAME;
    match line.windows(2).position(is_same) {
        Some(i) => Err(ShapeError(format!(
            "point {} of {name} is in the same place as the one before",
            i + 2
        ))),
        None => Ok(()),
    }
}

pub(crate) fn check_crossing(
    line: &[DVec2],
    is_closed: bool,
    name: &str,
) -> Result<(), ShapeError> {
    match crossing(line, is_closed) {
        Some((first, second)) => Err(ShapeError(format!(
            "{name} crosses or touches itself: the lines that start at points {first} and {second}"
        ))),
        None => Ok(()),
    }
}

/// Whether two closed lines have a point in common.
fn meet(a: &[DVec2], b: &[DVec2]) -> bool {
    let sides = |line: &[DVec2]| -> Vec<(DVec2, DVec2)> {
        let next = line.iter().cycle().skip(1);
        line.iter().copied().zip(next.copied()).collect()
    };
    let others = sides(b);
    let meets = |(p, q)| others.iter().any(|&(r, s)| touches(p, q, r, s));
    sides(a).into_iter().any(meets)
}

/// Points on a circle around the origin, counter-clockwise from +X.
pub fn circle(radius: f64, segments: u32) -> Result<Vec<DVec2>, ShapeError> {
    positive("radius", &[radius])?;
    at_least("segments", 3, &[segments])?;
    let point = |i: u32| {
        let (sin, cos) = turn(f64::from(i), f64::from(segments));
        dvec2(cos, sin) * radius
    };
    Ok((0..segments).map(point).collect())
}

/// The corners of a rectangle around the origin, counter-clockwise from the lower right one.
pub fn rectangle(size: DVec2) -> Result<Vec<DVec2>, ShapeError> {
    positive("size", &size.to_array())?;
    let half = size / 2.0;
    let corners = [(1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0)];
    Ok(corners.map(|(x, y)| half * dvec2(x, y)).to_vec())
}

/// Replaces the corners of a line by arcs with these radii, one for each point. `steps` is the
/// number of pieces in an arc of 90 degrees. An arc that does not fit gets a smaller radius.
pub fn round_corners(points: &[DVec3], is_closed: bool, radii: &[f64], steps: u32) -> Rounded {
    let n = points.len();
    let mut rounded = Rounded {
        points: Vec::with_capacity(n),
        tangents: Vec::with_capacity(n),
        reduced: None,
    };
    let side = |i: usize| points[(i + 1) % n] - points[i % n];
    // Angle of each corner, and how much its arc takes away from the sides next to it
    let corner = |i: usize| {
        let radius = radii.get(i).copied().unwrap_or(0.0);
        if radius <= 0.0 || (!is_closed && (i == 0 || i + 1 == n)) {
            return (0.0, 0.0);
        }
        let angle = side(i + n - 1).angle_between(side(i));
        match angle.is_finite() && angle > 1e-6 {
            true => (angle, radius * (angle / 2.0).tan()),
            false => (0.0, 0.0),
        }
    };
    let corners: Vec<(f64, f64)> = (0..n).map(corner).collect();
    let fits = |i: usize| {
        let needed = corners[i % n].1 + corners[(i + 1) % n].1;
        (side(i).length() / needed.max(f64::MIN_POSITIVE)).min(1.0)
    };
    // What would be left of a side between two arcs is not worth a piece of its own
    let is_near = |a: DVec3, b: DVec3, piece: f64| a.distance(b) <= SAME + 0.01 * piece;
    let mut piece = 0.0;
    for (i, &(angle, cut)) in corners.iter().enumerate() {
        if cut == 0.0 {
            let last = rounded.points.last();
            if last.is_some_and(|&last| is_near(last, points[i], piece)) {
                // The end of an open line stays where it is
                rounded.points.pop();
                rounded.tangents.pop();
            }
            rounded.points.push(points[i]);
            rounded.tangents.push(None);
            piece = 0.0;
            continue;
        }
        let part = fits(i + n - 1).min(fits(i));
        let radius = radii[i] * part;
        let worst = rounded
            .reduced
            .map_or(1.0 - 1e-6, |[fits, wanted]| fits / wanted);
        if part < worst {
            rounded.reduced = Some([radius, radii[i]]);
        }
        let (into, out) = (side(i + n - 1).normalize(), side(i).normalize());
        let start = points[i] - into * (cut * part);
        let inward = (out - into).normalize();
        let center = points[i] + inward * (radius / (angle / 2.0).cos());
        let axis = into.cross(out).normalize_or_zero();
        let pieces = (f64::from(steps) * angle / FRAC_PI_2 - 1e-6)
            .ceil()
            .max(1.0) as u32;
        piece = radius * angle / f64::from(pieces);
        for k in 0..=pieces {
            let turn = DQuat::from_axis_angle(axis, angle * f64::from(k) / f64::from(pieces));
            let point = center + turn * (start - center);
            let last = rounded.points.last();
            if k == 0 && last.is_some_and(|&last| is_near(last, point, piece)) {
                continue;
            }
            rounded.points.push(point);
            rounded.tangents.push(Some(turn * into));
        }
    }
    let ends = (rounded.points.first(), rounded.points.last());
    if let (true, (Some(&first), Some(&last))) = (is_closed, ends)
        && rounded.points.len() > 1
        && is_near(first, last, piece)
    {
        rounded.points.pop();
        rounded.tangents.pop();
    }
    rounded
}

/// Two pieces of a line that cross or touch, by the numbers of their first points from 1.
fn crossing(line: &[DVec2], is_closed: bool) -> Option<(usize, usize)> {
    let n = line.len();
    let count = if is_closed { n } else { n.saturating_sub(1) };
    let ends = |i: usize| (line[i], line[(i + 1) % n]);
    for i in 0..count {
        let (a, b) = ends(i);
        let (low, high) = (a.min(b), a.max(b));
        for k in i + 1..count {
            let (c, d) = ends(k);
            if c.min(d).cmpgt(high).any() || c.max(d).cmplt(low).any() {
                continue;
            }
            let is_next = k == i + 1;
            let is_around = is_closed && i == 0 && k + 1 == n;
            let is_wrong = if is_next || is_around {
                // Neighbours share a point, but must not lie on each other
                let (from, corner, to) = if is_next { (a, b, d) } else { (c, a, b) };
                let (into, out) = (corner - from, to - corner);
                let flat = into.perp_dot(out).abs() <= 1e-9 * into.length() * out.length();
                n > 2 && flat && into.dot(out) < 0.0
            } else {
                touches(a, b, c, d)
            };
            if is_wrong {
                return Some((i + 1, k + 1));
            }
        }
    }
    None
}

/// Whether two straight lines have a point in common.
fn touches(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> bool {
    let apart = |a: DVec2, b: DVec2, p: DVec2, q: DVec2| {
        let slack = SAME * a.distance(b);
        let [p, q] = [p, q].map(|p| (b - a).perp_dot(p - a) / a.distance(b).max(f64::MIN_POSITIVE));
        p.min(q) > slack || p.max(q) < -slack
    };
    let is_boxed = a.min(b).cmple(c.max(d)).all() && c.min(d).cmple(a.max(b)).all();
    is_boxed && !apart(a, b, c, d) && !apart(c, d, a, b)
}
