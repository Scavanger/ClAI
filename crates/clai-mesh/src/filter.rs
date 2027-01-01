//! Selecting elements by place and direction.

use crate::id::EdgeId;
use crate::mesh::Mesh;
use crate::placed::Placed;
use crate::select::{Element, Selection, SelectionError};
use crate::{FaceId, VertId};
use glam::{DAffine3, DVec3};

/// Conditions that all have to be met.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Filter {
    /// A direction and the largest angle between it and the normal, in degrees.
    pub normal: Option<(DVec3, f64)>,
    /// Lowest and highest coordinate on each axis. All points of an element have to be in
    /// between.
    pub ranges: [Option<[f64; 2]>; 3],
    /// Smallest angle between the two faces of an edge, in degrees.
    pub sharp: Option<f64>,
    /// Whether the element is part of a border.
    pub border: Option<bool>,
    /// Of the elements that meet all other conditions, only the one closest to this point.
    pub near: Option<DVec3>,
}

/// The first face on a ray.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub face: FaceId,
    pub point: DVec3,
    /// Unit normal of the face, whichever side was hit.
    pub normal: DVec3,
    pub distance: f64,
}

impl Mesh {
    /// The elements that meet the conditions after applying a transform.
    pub fn filter(
        &self,
        selection: &Selection,
        filter: &Filter,
        transform: &DAffine3,
    ) -> Result<Selection, SelectionError> {
        let element = selection.element();
        match filter.sharp {
            Some(_) => selection.check_element(self, Element::Edge)?,
            None => selection.check_mesh(self)?,
        }
        let placed = Placed::new(self, transform);
        let matches = |&id: &usize| {
            filter
                .border
                .is_none_or(|b| self.on_border(element, id) == b)
                && filter.sharp.is_none_or(|angle| {
                    let faces = self.edge_faces(EdgeId(id as u32));
                    let [Some(a), Some(b)] = faces.map(|f| f.map(|f| placed.face_normal(f))) else {
                        return false;
                    };
                    a.angle_between(b).to_degrees() > angle
                })
                && in_ranges(&placed.points(element, id), &filter.ranges)
                && filter.normal.is_none_or(|(direction, angle)| {
                    let normal = placed.part(element, id).direction(element);
                    normal.is_some_and(|n| n.angle_between(direction).to_degrees() <= angle + 1e-6)
                })
        };
        let mut ids: Vec<usize> = self.existing(selection).filter(matches).collect();
        if let Some(point) = filter.near {
            let distance = |id: &usize| distance(&placed, element, *id, point);
            let nearest = ids.iter().copied().min_by(|a, b| {
                // The first of several at the same distance
                distance(a).total_cmp(&distance(b)).then(a.cmp(b))
            });
            ids = nearest.into_iter().collect();
        }
        Ok(Selection::new(self, element, ids))
    }

    fn on_border(&self, element: Element, id: usize) -> bool {
        let id = id as u32;
        match element {
            Element::Vert => {
                let mut halves = self.vert_halves(VertId(id));
                halves.any(|h| self.face(h).is_none())
            }
            Element::Edge => self.is_border(EdgeId(id)),
            Element::Face => {
                let mut halves = self.face_halves(FaceId(id));
                halves.any(|h| self.face(h.twin()).is_none())
            }
        }
    }

    /// The first face that a ray meets after applying a transform to the mesh.
    pub fn raycast(&self, origin: DVec3, direction: DVec3, transform: &DAffine3) -> Option<Hit> {
        let direction = direction.try_normalize()?;
        let placed = Placed::new(self, transform);
        let hits = self.faces().filter_map(|f| {
            let distances = placed
                .triangles(f)
                .filter_map(|triangle| ray_distance(origin, direction, triangle));
            distances.min_by(f64::total_cmp).map(|d| (d, f))
        });
        let (distance, face) = hits.min_by(|a, b| a.0.total_cmp(&b.0))?;
        Some(Hit {
            face,
            point: origin + direction * distance,
            normal: placed.face_normal(face),
            distance,
        })
    }
}

fn in_ranges(points: &[DVec3], ranges: &[Option<[f64; 2]>; 3]) -> bool {
    ranges.iter().enumerate().all(|(axis, range)| {
        let Some([low, high]) = *range else {
            return true;
        };
        // Scripts read coordinates with single precision
        let slack = |limit: f64| {
            if limit.is_finite() {
                1e-6 * limit.abs().max(1.0)
            } else {
                0.0
            }
        };
        let (low, high) = (low - slack(low), high + slack(high));
        points.iter().all(|p| (low..=high).contains(&p[axis]))
    })
}

fn distance(placed: &Placed, element: Element, id: usize, point: DVec3) -> f64 {
    match element {
        Element::Face => {
            let triangles = placed.triangles(FaceId(id as u32));
            let distances = triangles.map(|t| closest_on_triangle(point, t).distance(point));
            distances.fold(f64::INFINITY, f64::min)
        }
        _ => match placed.points(element, id)[..] {
            [a, b] => closest_on_line(point, a, b).distance(point),
            [a] => a.distance(point),
            _ => f64::INFINITY,
        },
    }
}

pub(crate) fn closest_on_line(p: DVec3, a: DVec3, b: DVec3) -> DVec3 {
    let line = b - a;
    let length_squared = line.length_squared();
    if length_squared == 0.0 {
        return a;
    }
    a + line * ((p - a).dot(line) / length_squared).clamp(0.0, 1.0)
}

pub(crate) fn closest_on_triangle(p: DVec3, [a, b, c]: [DVec3; 3]) -> DVec3 {
    let normal = (b - a).cross(c - a);
    if normal.length_squared() > 0.0 {
        let above = p - normal * ((p - a).dot(normal) / normal.length_squared());
        let sides = [(a, b), (b, c), (c, a)];
        if sides
            .iter()
            .all(|&(a, b)| (b - a).cross(above - a).dot(normal) >= 0.0)
        {
            return above;
        }
    }
    let candidates = [(a, b), (b, c), (c, a)].map(|(a, b)| closest_on_line(p, a, b));
    let nearest = candidates
        .into_iter()
        .min_by(|x, y| x.distance(p).total_cmp(&y.distance(p)));
    nearest.unwrap_or(a)
}

/// Distance at which a ray meets a triangle from either side.
pub(crate) fn ray_distance(origin: DVec3, direction: DVec3, [a, b, c]: [DVec3; 3]) -> Option<f64> {
    let (ab, ac) = (b - a, c - a);
    let p = direction.cross(ac);
    let determinant = ab.dot(p);
    if determinant.abs() <= 1e-12 * ab.length() * ac.length() {
        return None;
    }
    let from_a = origin - a;
    let u = from_a.dot(p) / determinant;
    let q = from_a.cross(ab);
    let v = direction.dot(q) / determinant;
    // Rays must not slip through between two triangles
    let slack = 1e-9;
    if u < -slack || v < -slack || u + v > 1.0 + slack {
        return None;
    }
    let distance = ac.dot(q) / determinant;
    (distance >= 0.0).then_some(distance)
}
