//! Lines through points that other things follow.

use crate::edit::{EditError, refuse};
use glam::{DQuat, DVec3};

/// A line through points, straight between them or smooth.
#[derive(Clone, Debug)]
pub struct Curve {
    /// A closed curve ends with its first point.
    points: Vec<DVec3>,
    /// Length of the curve up to each point.
    lengths: Vec<f64>,
    /// Direction between each point and the next one.
    directions: Vec<DVec3>,
    /// Direction at each point, in the middle between those on both sides.
    tangents: Vec<DVec3>,
    is_closed: bool,
    is_smooth: bool,
}

/// How things turn that follow a curve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Follow {
    /// Their front looks along the curve. They only lean to the side if the curve is so steep
    /// that up and down have no meaning.
    Path,
    /// The same, but they only turn around the Y axis.
    Upright,
    Never,
}

/// Points that are closer are in the same place.
const SAME: f64 = 1e-9;

/// Straight pieces between two points of a smooth curve.
const STEPS: u32 = 16;

/// Largest Y of a direction that is not steep, about 80 degrees.
const STEEP: f64 = 0.985;

impl Curve {
    pub fn new(points: &[DVec3], is_closed: bool, is_smooth: bool) -> Result<Self, EditError> {
        let mut points = points.to_vec();
        if let (true, [first, .., last]) = (is_closed, &points[..])
            && first.distance(*last) < SAME
        {
            points.pop();
        }
        let needed = if is_closed { 3 } else { 2 };
        if points.len() < needed {
            return refuse(format!("the path needs at least {needed} points"));
        }
        if is_closed {
            points.push(points[0]);
        }
        let is_same = |pair: &[DVec3]| pair[0].distance(pair[1]) < SAME;
        if let Some(i) = points.windows(2).position(is_same) {
            let number = i + 2;
            return refuse(format!(
                "point {number} is in the same place as the one before"
            ));
        }
        if is_smooth {
            points = smooth(&points, is_closed);
        }

        let pairs = || points.windows(2).map(|pair| pair[1] - pair[0]);
        let mut lengths = vec![0.0];
        for line in pairs() {
            lengths.push(lengths[lengths.len() - 1] + line.length());
        }
        let directions: Vec<DVec3> = pairs().map(DVec3::normalize_or_zero).collect();
        let last = directions.len() - 1;
        let tangent = |i: usize| {
            let (before, after) = match i {
                0 if is_closed => (last, 0),
                i if i > last && is_closed => (last, 0),
                i => (i.saturating_sub(1), i.min(last)),
            };
            let middle = directions[before] + directions[after];
            // Where the curve turns back there is no middle
            middle.try_normalize().unwrap_or(directions[after])
        };
        let tangents = (0..points.len()).map(tangent).collect();
        Ok(Self {
            points,
            lengths,
            directions,
            tangents,
            is_closed,
            is_smooth,
        })
    }

    pub fn length(&self) -> f64 {
        self.lengths[self.lengths.len() - 1]
    }

    /// How many things fit on the curve at about this distance, both ends included.
    pub fn count_for(&self, distance: f64) -> u32 {
        let gaps = (self.length() / distance).round().max(1.0) as u32;
        gaps.saturating_add(u32::from(!self.is_closed))
    }

    /// Places at equal distances from the start to the end, and how something that looks to +Z
    /// has to turn there.
    pub fn spread(&self, count: u32, follow: Follow) -> Vec<(DVec3, DQuat)> {
        let gaps = if self.is_closed {
            count
        } else {
            count.saturating_sub(1)
        };
        let turns = self.turns();
        let place = |i: u32| {
            let along = self.length() * f64::from(i) / f64::from(gaps.max(1));
            let ends = &self.lengths[1..];
            let at = ends.partition_point(|&end| end < along).min(ends.len() - 1);
            let (start, end) = (self.lengths[at], self.lengths[at + 1]);
            let t = ((along - start) / (end - start)).clamp(0.0, 1.0);
            let slack = 1e-6 * self.length();
            let direction = if self.is_smooth {
                self.tangents[at].lerp(self.tangents[at + 1], t)
            } else if along - start <= slack {
                self.tangents[at]
            } else if end - along <= slack {
                self.tangents[at + 1]
            } else {
                self.directions[at]
            };
            let direction = direction.try_normalize().unwrap_or(self.directions[at]);
            let turn = match (follow, &turns) {
                (Follow::Never, _) => DQuat::IDENTITY,
                (Follow::Upright, _) => heading(direction),
                (Follow::Path, None) => upright(direction),
                (Follow::Path, Some(turns)) => {
                    DQuat::from_rotation_arc(self.directions[at], direction) * turns[at]
                }
            };
            (self.points[at].lerp(self.points[at + 1], t), turn)
        };
        (0..count).map(place).collect()
    }

    /// The turn for each straight piece if the curve is steep somewhere. Each follows from the
    /// one before without rolling to the side. Otherwise everything can stay upright.
    fn turns(&self) -> Option<Vec<DQuat>> {
        let is_steep = |d: &DVec3| d.y.abs() > STEEP;
        // Over the top of an arch, upright things would suddenly look the other way
        let turns_back = |pair: &[DVec3]| pair[0].x * pair[1].x + pair[0].z * pair[1].z < 0.0;
        if !self.directions.iter().any(is_steep) && !self.directions.windows(2).any(turns_back) {
            return None;
        }
        let mut turns = vec![upright(self.directions[0])];
        for pair in self.directions.windows(2) {
            turns.push(DQuat::from_rotation_arc(pair[0], pair[1]) * turns[turns.len() - 1]);
        }
        Some(turns)
    }
}

/// Turns +Z around the Y axis towards a direction.
fn heading(direction: DVec3) -> DQuat {
    match direction.x.hypot(direction.z) < 1e-9 {
        true => DQuat::IDENTITY,
        false => DQuat::from_rotation_y(direction.x.atan2(direction.z)),
    }
}

/// Turns +Z into a direction and keeps +X horizontal.
fn upright(direction: DVec3) -> DQuat {
    heading(direction) * DQuat::from_rotation_x(-direction.y.clamp(-1.0, 1.0).asin())
}

/// A Catmull-Rom spline through the points. It is centripetal, so that it has no loops where
/// the points are close together.
fn smooth(points: &[DVec3], is_closed: bool) -> Vec<DVec3> {
    let last = points.len() - 1;
    let mut result = vec![points[0]];
    for i in 0..last {
        let (b, c) = (points[i], points[i + 1]);
        let a = match i {
            0 if is_closed => points[last - 1],
            0 => 2.0 * b - c,
            i => points[i - 1],
        };
        let d = match i + 2 {
            next if next <= last => points[next],
            _ if is_closed => points[1],
            _ => 2.0 * c - b,
        };
        let gap = |p: DVec3, q: DVec3| p.distance(q).sqrt();
        let t1 = gap(a, b);
        let t2 = t1 + gap(b, c);
        let t3 = t2 + gap(c, d);
        let between =
            |p: DVec3, q: DVec3, [from, to]: [f64; 2], t: f64| p.lerp(q, (t - from) / (to - from));
        for step in 1..STEPS {
            let t = t1 + (t2 - t1) * f64::from(step) / f64::from(STEPS);
            let ab = between(a, b, [0.0, t1], t);
            let bc = between(b, c, [t1, t2], t);
            let cd = between(c, d, [t2, t3], t);
            let abc = between(ab, bc, [0.0, t2], t);
            let bcd = between(bc, cd, [t1, t3], t);
            result.push(between(abc, bcd, [t1, t2], t));
        }
        result.push(c);
    }
    result
}
