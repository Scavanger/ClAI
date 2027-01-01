//! Operations that only move vertices.

use super::{EditError, refuse};
use crate::geometry::Bounds;
use crate::id::VertId;
use crate::mesh::Mesh;
use crate::select::Selection;
use glam::{DAffine3, DQuat, DVec3};

/// A movement of the selected part of a mesh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    Move(DVec3),
    Rotate { turn: DQuat, around: DVec3 },
    Scale { factor: DVec3, around: DVec3 },
}

/// A change of a whole mesh along one of its axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Deform {
    /// Bends the upper end towards a direction, by an angle in degrees. If it is centred, the
    /// middle of the bend stays where it is and both ends move.
    Bend {
        angle: f64,
        toward: DVec3,
        is_centered: bool,
    },
    /// Turns the upper end around the axis, by an angle in degrees.
    Twist(f64),
    /// Scales the upper end across the axis.
    Taper(f64),
}

impl Motion {
    /// The place of a point after a part of the motion.
    fn apply(&self, p: DVec3, part: f64) -> DVec3 {
        match *self {
            Motion::Move(by) => p + by * part,
            Motion::Rotate { turn, around } => {
                let turn = match part < 1.0 {
                    true => DQuat::from_scaled_axis(turn.to_scaled_axis() * part),
                    false => turn,
                };
                around + turn * (p - around)
            }
            Motion::Scale { factor, around } => {
                around + (p - around) * DVec3::ONE.lerp(factor, part)
            }
        }
    }

    fn to_affine(self) -> DAffine3 {
        let origin = self.apply(DVec3::ZERO, 1.0);
        let [x, y, z] = DVec3::AXES.map(|axis| self.apply(axis, 1.0) - origin);
        DAffine3::from_cols(x, y, z, origin)
    }
}

impl Mesh {
    /// Moves the vertices of the selection. Others follow partly if they are closer to it
    /// than `falloff`, less the farther away they are.
    pub fn move_by(
        &mut self,
        selection: &Selection,
        motion: Motion,
        falloff: f64,
    ) -> Result<(), EditError> {
        if falloff < 0.0 {
            return refuse("the falloff must not be negative");
        }
        let selected = self.verts_of(selection)?;
        let mut parts = vec![0.0; self.points.len()];
        if falloff > 0.0 {
            let nearest = Nearest::new(selected.iter().map(|&v| self.point(v)).collect());
            for v in self.verts() {
                let distance = nearest.distance(self.point(v), falloff) / falloff;
                // Without a kink at both ends
                parts[v.index()] = 1.0 - distance * distance * (3.0 - 2.0 * distance);
            }
        }
        selected.iter().for_each(|v| parts[v.index()] = 1.0);
        let moved: Vec<VertId> = self.verts().filter(|v| parts[v.index()] > 0.0).collect();
        let before = (!self.surfaces.is_empty()).then(|| self.clone());
        for &v in &moved {
            self.points[v.index()] = motion.apply(self.point(v), parts[v.index()]);
        }
        if let Some(before) = before {
            let is_whole: Vec<bool> = parts.iter().map(|&part| part == 1.0).collect();
            self.move_surfaces(&is_whole, &motion.to_affine());
            self.check_surfaces(&before);
        }
        self.reset_normals_at(&moved);
        Ok(())
    }

    /// Bends, twists or tapers the mesh along an axis through its centre. The lower end stays
    /// where it is. The range is the part of the length that changes its shape, from 0 to 1.
    pub fn deform(
        &mut self,
        axis: DVec3,
        range: [f64; 2],
        deform: Deform,
    ) -> Result<(), EditError> {
        let [from, to] = range;
        if !(0.0 <= from && from < to && to <= 1.0) {
            return refuse("the range must be from 0 to 1, with the smaller number first");
        }
        let (Some(bounds), Some(axis)) = (self.bounds(), axis.try_normalize()) else {
            return refuse("there is nothing to change");
        };
        let Bounds { min, max } = bounds;
        let (bottom, top) = self.extent(axis);
        let length = (top - bottom) * (to - from);
        if length <= 1e-9 * min.distance(max) {
            return refuse("the object has no length along this axis");
        }
        let center = bounds.center();
        let base = center + axis * (bottom + (top - bottom) * from - center.dot(axis));

        let place: Box<dyn Fn(DVec3) -> DVec3> = match deform {
            Deform::Bend {
                angle,
                toward,
                is_centered,
            } => {
                let Some(toward) = toward.reject_from_normalized(axis).try_normalize() else {
                    return refuse("the object cannot bend in the direction of its axis");
                };
                let angle = angle.to_radians();
                if angle == 0.0 {
                    return Ok(());
                }
                let radius = length / angle;
                let bend = move |p: DVec3| {
                    let (along, side) = (p.dot(axis), p.dot(toward));
                    let inside = along.clamp(0.0, length);
                    let (sin, cos) = (inside / radius).sin_cos();
                    let line = axis * (radius * sin) + toward * (radius * (1.0 - cos));
                    let (ahead, across) = (axis * cos + toward * sin, toward * cos - axis * sin);
                    let rest = p - axis * along - toward * side;
                    line + ahead * (along - inside) + across * side + rest
                };
                let middle = axis * (length / 2.0);
                let back = DQuat::from_axis_angle(axis.cross(toward), -angle / 2.0);
                Box::new(move |p| match is_centered {
                    true => base + middle + back * (bend(p - base) - bend(middle)),
                    false => base + bend(p - base),
                })
            }
            Deform::Twist(angle) => Box::new(move |p| {
                let part = ((p - base).dot(axis) / length).clamp(0.0, 1.0);
                base + DQuat::from_axis_angle(axis, (angle * part).to_radians()) * (p - base)
            }),
            Deform::Taper(factor) => {
                if factor <= 0.0 {
                    return refuse("the factor must be larger than zero");
                }
                Box::new(move |p| {
                    let along = axis * (p - base).dot(axis);
                    let part = ((p - base).dot(axis) / length).clamp(0.0, 1.0);
                    base + along + (p - base - along) * (1.0 + (factor - 1.0) * part)
                })
            }
        };
        let before = (!self.surfaces.is_empty()).then(|| self.clone());
        let verts: Vec<VertId> = self.verts().collect();
        for &v in &verts {
            self.points[v.index()] = place(self.point(v));
        }
        if let Some(before) = before {
            self.check_surfaces(&before);
        }
        self.reset_normals_at(&verts);
        Ok(())
    }

    /// Whether there are vertices between both ends along an axis. A mesh without them cannot
    /// become round.
    pub fn has_sections(&self, axis: DVec3) -> bool {
        let (bottom, top) = self.extent(axis);
        let slack = 1e-6 * (top - bottom);
        self.verts().any(|v| {
            let along = self.point(v).dot(axis);
            along > bottom + slack && along < top - slack
        })
    }

    fn extent(&self, axis: DVec3) -> (f64, f64) {
        let along = self.verts().map(|v| self.point(v).dot(axis));
        along.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), x| {
            (low.min(x), high.max(x))
        })
    }
}

/// Finds the distance to the closest of many points. They are sorted as a balanced tree: the
/// point in the middle of each part separates the smaller from the larger ones along an axis.
struct Nearest(Vec<DVec3>);

impl Nearest {
    fn new(mut points: Vec<DVec3>) -> Self {
        fn sort(points: &mut [DVec3], axis: usize) {
            if points.len() > 1 {
                let middle = points.len() / 2;
                points.select_nth_unstable_by(middle, |a, b| a[axis].total_cmp(&b[axis]));
                let (low, high) = points.split_at_mut(middle);
                sort(low, (axis + 1) % 3);
                sort(&mut high[1..], (axis + 1) % 3);
            }
        }
        sort(&mut points, 0);
        Self(points)
    }

    /// The distance, or the limit if no point is closer.
    fn distance(&self, p: DVec3, limit: f64) -> f64 {
        fn search(points: &[DVec3], p: DVec3, axis: usize, best: &mut f64) {
            let middle = points.len() / 2;
            let Some(point) = points.get(middle) else {
                return;
            };
            *best = best.min(point.distance(p));
            let (low, high) = (&points[..middle], &points[middle + 1..]);
            let offset = p[axis] - point[axis];
            let (near, far) = if offset < 0.0 {
                (low, high)
            } else {
                (high, low)
            };
            search(near, p, (axis + 1) % 3, best);
            if offset.abs() < *best {
                search(far, p, (axis + 1) % 3, best);
            }
        }
        let mut best = limit;
        search(&self.0, p, 0, &mut best);
        best
    }
}
