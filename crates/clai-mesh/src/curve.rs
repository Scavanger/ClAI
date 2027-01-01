//! Lines through points that other things follow.

use crate::edit::{EditError, refuse, short};
use crate::outline::round_corners;
use glam::{DAffine3, DMat3, DQuat, DVec3};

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
    /// Whether the curve is a part of a circle at each point. Otherwise it has a corner there.
    is_round: Vec<bool>,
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

/// Straight pieces between two points of a smooth curve that only carries other things.
const STEPS: u32 = 16;

/// Two directions with a smaller product have a bend between them that is too sharp for a profile.
const TURNS_BACK: f64 = -0.95;

/// Largest Y of a direction that is not steep, about 80 degrees.
const STEEP: f64 = 0.985;

impl Curve {
    pub fn new(points: &[DVec3], is_closed: bool, is_smooth: bool) -> Result<Self, EditError> {
        Self::with_steps(points, is_closed, if is_smooth { STEPS } else { 1 })
    }

    /// A smooth curve with a number of straight pieces between two points. With only one, it
    /// goes straight from point to point.
    pub fn with_steps(points: &[DVec3], is_closed: bool, steps: u32) -> Result<Self, EditError> {
        let is_smooth = steps > 1;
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
            points = smooth(&points, is_closed, steps);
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
            is_round: vec![false; points.len()],
            points,
            lengths,
            directions,
            tangents,
            is_closed,
            is_smooth,
        })
    }

    /// Straight lines with arcs of this radius at the points. `steps` is the number of pieces in
    /// an arc of 90 degrees. Also returns what [`Rounded::reduced`](crate::outline::Rounded) says.
    pub fn with_bends(
        points: &[DVec3],
        is_closed: bool,
        radius: f64,
        steps: u32,
    ) -> Result<(Self, Option<[f64; 2]>), EditError> {
        // Explains problems with the original points, and drops a repeated first one
        let straight = Self::new(points, is_closed, false)?;
        let points = &straight.points[..straight.points.len() - usize::from(is_closed)];
        let rounded = round_corners(points, is_closed, &vec![radius; points.len()], steps);
        let mut curve = Self::new(&rounded.points, is_closed, false)?;
        let count = rounded.tangents.len();
        for i in 0..curve.points.len() {
            if let Some(tangent) = rounded.tangents[i % count] {
                curve.tangents[i] = tangent;
                curve.is_round[i] = true;
            }
        }
        Ok((curve, rounded.reduced))
    }

    /// The ends of its straight pieces. A closed curve ends with its first point.
    pub fn points(&self) -> &[DVec3] {
        &self.points
    }

    pub fn is_closed(&self) -> bool {
        self.is_closed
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

    /// The place of a profile at each point, which lies in the XY plane and looks along the curve.
    /// It is turned by `twist` degrees and scaled by `scale` at the end. In a bend it lies
    /// between both directions and is wider, so that it has its shape before and after the bend.
    /// For a closed curve, the first place follows the last one.
    pub(crate) fn sections(&self, twist: f64, scale: f64) -> Result<Vec<DAffine3>, EditError> {
        let pieces = self.directions.len();
        let turns = self.turns();
        // Along a closed curve, the turns may not lead back to the first one
        let gap = match &turns {
            Some(turns) if self.is_closed => {
                let [first, last] = [self.directions[0], self.directions[pieces - 1]];
                let around = DQuat::from_rotation_arc(last, first) * turns[pieces - 1];
                let [from, to] = [around, turns[0]].map(|turn| turn * DVec3::X);
                from.cross(to).dot(first).atan2(from.dot(to))
            }
            _ => 0.0,
        };
        let count = if self.is_closed { pieces } else { pieces + 1 };
        let section = |i: usize| {
            let into = match i {
                0 if self.is_closed => pieces - 1,
                i => i.saturating_sub(1),
            };
            let (from, to) = (self.directions[into], self.directions[i.min(pieces - 1)]);
            if from.dot(to) < TURNS_BACK {
                return refuse(format!(
                    "the path turns back too sharply at {}",
                    place(self.points[i])
                ));
            }
            let tangent = self.tangents[i];
            let turn = match &turns {
                Some(turns) if i == 0 => DQuat::from_rotation_arc(to, tangent) * turns[0],
                Some(turns) => DQuat::from_rotation_arc(from, tangent) * turns[into],
                None => upright(tangent),
            };
            let part = self.lengths[i] / self.length();
            let roll = DQuat::from_rotation_z(part * (twist.to_radians() + gap));
            let across = (to - from).normalize_or_zero();
            let wider = match self.is_round[i] {
                true => 0.0,
                false => 1.0 / from.dot(tangent) - 1.0,
            };
            let [x, y, z] = across.to_array().map(|value| across * value * wider);
            let stretch = DMat3::IDENTITY + DMat3::from_cols(x, y, z);
            let size = 1.0 + (scale - 1.0) * part;
            let matrix = stretch * DMat3::from_quat(turn * roll) * size;
            Ok(DAffine3::from_mat3_translation(matrix, self.points[i]))
        };
        (0..count).map(section).collect()
    }

    /// Checks that lines along the curve never run backwards, as they would inside of a bend
    /// that is too tight. Takes the points of each section.
    pub(crate) fn check_bends(&self, sections: &[Vec<DVec3>]) -> Result<(), EditError> {
        let slack = 1e-9 * self.length();
        for (i, direction) in self.directions.iter().enumerate() {
            let next = (i + 1) % sections.len();
            let mut pairs = sections[i].iter().zip(&sections[next]);
            if pairs.all(|(a, b)| (*b - *a).dot(*direction) >= -slack) {
                continue;
            }
            // The sharper one of both ends
            let bend = |i: usize| self.tangents[i].dot(*direction);
            let at = if bend(i) < bend(i + 1) { i } else { i + 1 };
            return refuse(format!(
                "the bend near {} is too tight for this width, use a larger radius, more distance \
                 between the points or a smaller profile",
                place(self.points[at])
            ));
        }
        Ok(())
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

/// A position for messages.
fn place(point: DVec3) -> String {
    let [x, y, z] = point.to_array().map(|value| match value < 0.0 {
        true if short(-value) != "0" => format!("-{}", short(-value)),
        true => "0".to_owned(),
        false => short(value),
    });
    format!("{{{x}, {y}, {z}}}")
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

/// A smooth curve through points. A closed one ends with its first point.
fn smooth(points: &[DVec3], is_closed: bool, steps: u32) -> Vec<DVec3> {
    let gaps: Vec<f64> = points
        .windows(2)
        .map(|pair| pair[0].distance(pair[1]))
        .collect();
    spline(points, &gaps, is_closed, steps)
}

/// A Catmull-Rom spline through points with these distances. It is centripetal, so that it has
/// no loops where the points are close together.
pub(crate) fn spline(points: &[DVec3], gaps: &[f64], is_closed: bool, steps: u32) -> Vec<DVec3> {
    let last = points.len() - 1;
    let mut result = vec![points[0]];
    for i in 0..last {
        let (b, c) = (points[i], points[i + 1]);
        let (a, before) = match i {
            0 if is_closed => (points[last - 1], gaps[last - 1]),
            0 => (2.0 * b - c, gaps[0]),
            i => (points[i - 1], gaps[i - 1]),
        };
        let (d, after) = match i + 2 {
            next if next <= last => (points[next], gaps[i + 1]),
            _ if is_closed => (points[1], gaps[0]),
            _ => (2.0 * c - b, gaps[i]),
        };
        let t1 = before.sqrt();
        let t2 = t1 + gaps[i].sqrt();
        let t3 = t2 + after.sqrt();
        let between =
            |p: DVec3, q: DVec3, [from, to]: [f64; 2], t: f64| p.lerp(q, (t - from) / (to - from));
        for step in 1..steps {
            let t = t1 + (t2 - t1) * f64::from(step) / f64::from(steps);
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
