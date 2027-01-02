//! Simple projections, for textures with a real size that repeat, and for pictures on a part.

use crate::set_uvs;
use clai_mesh::glam::{DVec2, DVec3, dvec2};
use clai_mesh::{Bounds, EditError, FaceId, HalfId, Mesh, Selection};
use std::f64::consts::{PI, TAU};

/// The shape from which a texture is projected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// From six sides. Each face gets the one that it looks to.
    Box,
    Plane,
    Cylinder,
    Sphere,
}

/// A projection in the coordinates of the mesh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Projection {
    pub shape: Shape,
    /// The axis of a cylinder or sphere, or the direction that a plane looks to. Without it a plane
    /// looks where the faces look, and the others stand upright.
    pub axis: Option<DVec3>,
    /// Length of one repetition of the texture. Without it the texture fits once.
    pub size: Option<f64>,
}

/// Right and up on a surface, as seen by someone who looks at it.
fn directions(normal: DVec3) -> [DVec3; 2] {
    let up = match normal.y.abs() > 0.8 {
        true => DVec3::NEG_Z * normal.y.signum(),
        false => DVec3::Y,
    };
    let up = (up - normal * normal.dot(up)).normalize();
    [up.cross(normal), up]
}

/// Gives faces texture coordinates by a projection.
pub fn project(
    mesh: &mut Mesh,
    faces: &Selection,
    projection: &Projection,
) -> Result<(), EditError> {
    let faces = mesh.faces_of(faces)?;
    let axis = match projection.axis.map(DVec3::try_normalize) {
        Some(None) => {
            let reason = "the axis must not be zero";
            return Err(EditError::Refused(reason.to_owned()));
        }
        axis => axis.flatten(),
    };
    let verts = faces.iter().flat_map(|&f| mesh.face_verts(f));
    let Some(bounds) = Bounds::of(verts.map(|v| mesh.point(v))) else {
        return Ok(());
    };
    let places = match projection.shape {
        Shape::Box => on_box(mesh, &faces, bounds, projection.size),
        Shape::Plane => {
            let normals = faces.iter().map(|&f| mesh.face_area_vector(f));
            let normal = axis.or_else(|| normals.sum::<DVec3>().try_normalize());
            on_plane(mesh, &faces, normal.unwrap_or(DVec3::Z), projection.size)
        }
        shape => {
            let round = Round::new(mesh, &faces, axis.unwrap_or(DVec3::Y), bounds);
            round.places(mesh, &faces, shape == Shape::Sphere, projection.size)
        }
    };
    set_uvs(mesh, places)
}

/// A change of texture coordinates, in this order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Adjust {
    /// Size of the faces in the image compared with before.
    pub scale: DVec2,
    /// To the left, in degrees.
    pub turn: f64,
    pub shift: DVec2,
}

/// Scales, turns and moves faces in the image around their middle.
pub fn adjust(mesh: &mut Mesh, faces: &Selection, change: &Adjust) -> Result<(), EditError> {
    let faces = mesh.faces_of(faces)?;
    if change.scale.min_element() <= 0.0 {
        return crate::refuse("the scale must be larger than zero");
    }
    let Some(uvs) = mesh.uvs() else {
        return crate::refuse("there are no texture coordinates yet, use unwrap or project first");
    };
    let halves = faces.iter().flat_map(|&f| mesh.face_halves(f));
    let places: Vec<(HalfId, DVec2)> = halves.map(|h| (h, uvs[h.index()])).collect();
    let [min, max] = crate::pack::bounds(places.iter().map(|(_, place)| *place));
    let (center, turn) = (
        (min + max) / 2.0,
        DVec2::from_angle(change.turn.to_radians()),
    );
    let moved = |p: DVec2| turn.rotate((p - center) * change.scale) + center + change.shift;
    set_uvs(mesh, places.into_iter().map(|(h, place)| (h, moved(place))))
}

fn corners(mesh: &Mesh, faces: &[FaceId]) -> Vec<(FaceId, HalfId, DVec3)> {
    let corners = |&f: &FaceId| mesh.face_halves(f).map(move |h| (f, h));
    let corners = faces.iter().flat_map(corners);
    corners
        .map(|(f, h)| (f, h, mesh.point(mesh.start(h))))
        .collect()
}

fn on_box(
    mesh: &Mesh,
    faces: &[FaceId],
    bounds: Bounds,
    size: Option<f64>,
) -> Vec<(HalfId, DVec2)> {
    // Without a size the longest side fits once. Then all sides start at the same corner
    let scale = size.unwrap_or(bounds.size().max_element());
    let place = |(f, h, p): (FaceId, HalfId, DVec3)| {
        let normal = mesh.face_normal(f);
        let parts = normal.abs();
        // A slope of exactly 45 degrees is rather a side than a top
        let side = if parts.y > parts.x.max(parts.z) + 1e-6 {
            DVec3::Y * normal.y.signum()
        } else if parts.x > parts.z + 1e-6 {
            DVec3::X * normal.x.signum()
        } else {
            DVec3::Z * normal.z.signum()
        };
        let [right, up] = directions(side);
        let origin = match size {
            Some(_) => DVec2::ZERO,
            None => {
                let ends = [bounds.min, bounds.max].map(|p| dvec2(p.dot(right), p.dot(up)));
                ends[0].min(ends[1])
            }
        };
        (h, (dvec2(p.dot(right), p.dot(up)) - origin) / scale)
    };
    corners(mesh, faces).into_iter().map(place).collect()
}

fn on_plane(
    mesh: &Mesh,
    faces: &[FaceId],
    normal: DVec3,
    size: Option<f64>,
) -> Vec<(HalfId, DVec2)> {
    let [right, up] = directions(normal);
    let corners = corners(mesh, faces).into_iter();
    let mut places: Vec<(HalfId, DVec2)> = corners
        .map(|(_, h, p)| (h, dvec2(p.dot(right), p.dot(up))))
        .collect();
    let [min, max] = crate::pack::bounds(places.iter().map(|(_, place)| *place));
    for (_, place) in &mut places {
        *place = match size {
            Some(size) => *place / size,
            // In the middle of the other direction
            None => (*place - (min + max) / 2.0) / (max - min).max_element() + 0.5,
        };
    }
    places
}

/// A cylinder or sphere around the middle of faces.
struct Round {
    center: DVec3,
    /// Right and front for someone who looks at the front, and the axis.
    axes: [DVec3; 3],
    /// Lowest and highest place along the axis, from the centre.
    ends: [f64; 2],
    /// Mean distance of the sides from the axis.
    radius: f64,
}

/// Faces that look more along the axis of a cylinder are its ends.
const END: f64 = 0.75;

impl Round {
    fn new(mesh: &Mesh, faces: &[FaceId], up: DVec3, bounds: Bounds) -> Self {
        let front = if up.z.abs() < 0.9 { DVec3::Z } else { DVec3::Y };
        let front = (front - up * up.dot(front)).normalize();
        let center = bounds.center();
        let (mut sum, mut area) = (0.0, 0.0);
        let mut ends = [f64::INFINITY, f64::NEG_INFINITY];
        for &f in faces {
            for v in mesh.face_verts(f) {
                let height = (mesh.point(v) - center).dot(up);
                ends = [ends[0].min(height), ends[1].max(height)];
            }
            if mesh.face_normal(f).dot(up).abs() < END {
                let corners = mesh.face_verts(f).map(|v| mesh.point(v) - center);
                let distances = corners.map(|p| (p - up * p.dot(up)).length());
                let count = mesh.face_verts(f).count() as f64;
                let own = mesh.face_area(f);
                sum += own * distances.sum::<f64>() / count;
                area += own;
            }
        }
        let radius = if area > 0.0 { sum / area } else { 0.0 };
        Self {
            center,
            axes: [up.cross(front), front, up],
            ends,
            radius: match radius > 0.0 {
                true => radius,
                false => bounds.size().max_element() / 2.0,
            },
        }
    }

    fn places(
        &self,
        mesh: &Mesh,
        faces: &[FaceId],
        is_sphere: bool,
        size: Option<f64>,
    ) -> Vec<(HalfId, DVec2)> {
        let [right, front, up] = self.axes;
        let around = TAU * self.radius;
        // A whole number of repetitions, so that they meet at the back
        let count = size.map_or(1.0, |size| (around / size).round().max(1.0));
        // Without a size nothing is distorted, and the longer direction fits
        let height = self.ends[1] - self.ends[0];
        let fit = if is_sphere {
            around
        } else {
            around.max(height)
        };
        let scale = size.unwrap_or(fit);
        let angle = |p: DVec3| p.dot(right).atan2(p.dot(front));
        let mut places = Vec::new();
        for &f in faces {
            let middle = mesh.face_center(f) - self.center;
            let is_end = !is_sphere && mesh.face_normal(f).dot(up).abs() >= END;
            let from = angle(middle);
            for h in mesh.face_halves(f) {
                let p = mesh.point(mesh.start(h)) - self.center;
                let distance = p.dot(right).hypot(p.dot(front));
                let place = if is_end {
                    let above = front * -mesh.face_normal(f).dot(up).signum();
                    dvec2(p.dot(right), p.dot(above)) / scale + 0.5
                } else {
                    // On the axis there is no angle. At the back it must not jump
                    let angle = match distance > 1e-9 * self.radius {
                        true => from + (angle(p) - from + PI).rem_euclid(TAU) - PI,
                        false => from,
                    };
                    let along = angle / TAU;
                    let along = match size {
                        Some(_) => along * count,
                        None => along * around / scale + 0.5,
                    };
                    let high = match is_sphere {
                        true => 0.5 + p.dot(up).atan2(distance) / PI,
                        false => (p.dot(up) - self.ends[0]) / scale,
                    };
                    let high = match is_sphere && size.is_some() {
                        true => high * (count / 2.0),
                        false => high,
                    };
                    dvec2(along, high)
                };
                places.push((h, place));
            }
        }
        places
    }
}
