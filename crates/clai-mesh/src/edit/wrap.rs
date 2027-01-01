//! Lays flat meshes onto the surface of other ones.
//!
//! Every vertex walks straight ahead on the surface, first to the side and then upwards, and
//! rises from there. A straight way over an edge is one that stays straight when both triangles
//! are unfolded, so lengths stay the same. On surfaces that look smooth, the direction follows
//! the smooth normals. Otherwise two ways that pass a vertex on different sides would part.

use super::{EditError, refuse};
use crate::filter::ray_distance;
use crate::geometry::Bounds;
use crate::id::{HalfId, VertId};
use crate::mesh::Mesh;
use crate::primitives::MAX_FACES;
use crate::select::Element;
use glam::{DAffine3, DQuat, DVec2, DVec3};
use std::collections::HashMap;

/// Where the surface bends by more than this angle in degrees, the flat mesh gets an edge.
const MAX_BEND: f64 = 10.0;
/// Smaller angles in degrees are only rounding.
const SMALLEST_BEND: f64 = 0.01;
const MISSED: &str = "the line along its own Z axis misses the surface, place the object in front \
                      of it with +Z pointing away";
/// Triangles on one way, as a limit for surfaces with errors.
const MAX_STEPS: usize = 100_000;

impl Mesh {
    /// Lays the mesh onto the surface of another one, in the same coordinates. The frame says
    /// how the flat mesh lies: X and Y go along the surface and Z away from it. Its origin moves
    /// along Z to the closest point of the surface. Faces get the edges they need to follow the
    /// surface. Returns the number of vertices that lie beyond a border of the surface.
    pub fn wrap(
        &mut self,
        target: &Mesh,
        frame: &DAffine3,
        offset: f64,
    ) -> Result<usize, EditError> {
        let mut skin = Skin::new(target);
        let to_flat = frame.inverse();
        let flat = |mesh: &Mesh, v: VertId| to_flat.transform_point3(mesh.point(v));
        let Some(bounds) = Bounds::of(self.verts().map(|v| flat(self, v))) else {
            return refuse("there is nothing to lay onto the surface");
        };
        // The longer side follows one straight way, which distorts least
        let first = usize::from(bounds.size().y > bounds.size().x);
        let is_bent = match Map::new(&skin, frame, first) {
            Some(mut map) => self
                .verts()
                .any(|v| map.place(flat(self, v).truncate()).bend > SMALLEST_BEND),
            None => return refuse(MISSED),
        };
        skin.is_flat = !is_bent;
        let Some(mut map) = Map::new(&skin, frame, first) else {
            return refuse(MISSED);
        };
        let cuts = match is_bent {
            true => map.cuts(&bounds),
            false => Default::default(),
        };
        self.atomic(|mesh, _| {
            for (axis, cuts) in cuts.into_iter().enumerate() {
                let along = mesh.verts().map(|v| flat(mesh, v)[axis]);
                let cuts = snapped(&cuts, along.collect(), [bounds.min[axis], bounds.max[axis]]);
                for at in cuts {
                    let all = mesh.select_all(Element::Face);
                    let normal = frame.matrix3.col(axis);
                    mesh.divide(&all, frame.translation + normal * at, normal)?;
                    if mesh.face_count() as u64 > MAX_FACES {
                        return refuse(format!("this would create more than {MAX_FACES} faces"));
                    }
                }
            }
            let mut beyond = 0;
            let verts: Vec<VertId> = mesh.verts().collect();
            for &v in &verts {
                let p = flat(mesh, v);
                let place = map.place(p.truncate());
                mesh.points[v.index()] = place.point + skin.normal(&place) * (p.z + offset);
                beyond += usize::from(place.is_beyond);
            }
            mesh.reset_normals_at(&verts);
            Ok(beyond)
        })
    }
}

/// Moves cuts to vertices close to them, which avoids thin faces and edges that exist already.
fn snapped(cuts: &[f64], mut verts: Vec<f64>, [min, max]: [f64; 2]) -> Vec<f64> {
    verts.sort_by(f64::total_cmp);
    let place = |i: usize| {
        let at = cuts[i];
        let before = if i == 0 { min } else { cuts[i - 1] };
        let after = cuts.get(i + 1).copied().unwrap_or(max);
        let reach = 0.25 * (at - before).min(after - at);
        let next = verts.partition_point(|&vert| vert < at);
        let near = verts[next.saturating_sub(1)..].iter().take(2);
        let nearest = near.min_by(|a, b| (*a - at).abs().total_cmp(&(*b - at).abs()));
        match nearest {
            Some(&vert) if (vert - at).abs() <= reach => vert,
            _ => at,
        }
    };
    (0..cuts.len()).map(place).collect()
}

/// A place on the surface with a direction in which a way goes on.
#[derive(Clone, Copy)]
struct Place {
    triangle: usize,
    point: DVec3,
    /// Unit vector across the smooth normal.
    direction: DVec3,
    /// Sum of the angles between the triangles on the way, in degrees.
    bend: f64,
    /// Behind the border the surface goes on as a plane.
    is_beyond: bool,
}

/// How a plane lies on the surface.
struct Map<'a> {
    skin: &'a Skin,
    /// The origin of the plane. Its direction is the X axis.
    anchor: Place,
    /// The axis along which a way begins, 0 for X and 1 for Y.
    first: usize,
    /// Places after the first part of a way, which many points share.
    ways: HashMap<u64, Place>,
}

impl<'a> Map<'a> {
    /// `None` if the surface is not behind the origin of the frame.
    fn new(skin: &'a Skin, frame: &DAffine3, first: usize) -> Option<Self> {
        Some(Self {
            skin,
            anchor: skin.anchor(frame)?,
            first,
            ways: HashMap::new(),
        })
    }

    /// The place with its direction turned to the other axis.
    fn turned(&self, place: Place, from: usize) -> Place {
        let normal = self.skin.normal(&place);
        let direction = match from {
            0 => normal.cross(place.direction),
            _ => place.direction.cross(normal),
        };
        Place {
            direction: direction.normalize_or_zero(),
            ..place
        }
    }

    /// The anchor with the direction of the first axis.
    fn start(&self) -> Place {
        match self.first {
            0 => self.anchor,
            _ => self.turned(self.anchor, 0),
        }
    }

    /// The place on the surface for a point of the plane.
    fn place(&mut self, p: DVec2) -> Place {
        let along = p[self.first];
        let (skin, start) = (self.skin, self.start());
        let first = *self
            .ways
            .entry(along.to_bits())
            .or_insert_with(|| skin.walk(start, along, &mut |_, _| {}));
        let across = self.turned(first, self.first);
        self.skin.walk(across, p[1 - self.first], &mut |_, _| {})
    }

    /// Positions on both axes of the plane where it needs edges to follow the surface.
    fn cuts(&self, bounds: &Bounds) -> [Vec<f64>; 2] {
        let ends = |axis: usize| [bounds.min[axis], bounds.max[axis]];
        let mut cuts = [Vec::new(), Vec::new()];
        cuts[self.first] = self.bends(self.start(), ends(self.first));
        // The surface can bend at the ends even if it is flat in the middle
        let [from, to] = ends(self.first);
        for along in [0.0, from, (from + to) / 2.0, to] {
            let start = self.skin.walk(self.start(), along, &mut |_, _| {});
            let bends = self.bends(self.turned(start, self.first), ends(1 - self.first));
            if bends.len() > cuts[1 - self.first].len() {
                cuts[1 - self.first] = bends;
            }
        }
        cuts
    }

    fn bends(&self, start: Place, [min, max]: [f64; 2]) -> Vec<f64> {
        let mut bends: Vec<(f64, f64)> = Vec::new();
        for end in [min, max] {
            let side = end.signum();
            self.skin.walk(start, end, &mut |at, angle| {
                if angle > SMALLEST_BEND {
                    bends.push((at * side, angle));
                }
            });
        }
        // Behind an end that lies on the other side of the start there is nothing to cut
        let gap = 1e-6 * (max - min);
        bends.retain(|(at, _)| *at > min + gap && *at < max - gap);
        bends.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut cuts: Vec<f64> = Vec::new();
        let mut turn = 0.0;
        for (i, (at, angle)) in bends.iter().enumerate() {
            turn += angle;
            let next = bends.get(i + 1).map_or(0.0, |bend| bend.1);
            if turn + next > MAX_BEND && cuts.last().is_none_or(|last| at - last > gap) {
                cuts.push(*at);
                turn = 0.0;
            }
        }
        cuts
    }
}

struct Triangle {
    points: [DVec3; 3],
    /// Smooth normals at the corners.
    normals: [DVec3; 3],
    /// Unit normal of its plane.
    normal: DVec3,
    /// The triangle behind each edge, and which one of its edges that is. The first edge goes
    /// from the first to the second corner.
    next: [Option<(usize, usize)>; 3],
}

impl Triangle {
    /// Across an edge to the inside, as unit vector.
    fn inward(&self, edge: usize) -> DVec3 {
        let along = self.points[(edge + 1) % 3] - self.points[edge];
        self.normal.cross(along).normalize_or_zero()
    }

    /// The smooth normal at a point of the triangle.
    fn smooth(&self, p: DVec3) -> DVec3 {
        let normal: DVec3 = (0..3)
            .map(|edge| {
                let opposite = (edge + 2) % 3;
                let inward = self.inward(edge);
                let height = (self.points[opposite] - self.points[edge]).dot(inward);
                let part = (p - self.points[edge]).dot(inward) / height;
                let part = if part.is_finite() { part } else { 0.0 };
                self.normals[opposite] * part.clamp(0.0, 1.0)
            })
            .sum();
        normal.try_normalize().unwrap_or(self.normal)
    }
}

/// The surface of a mesh as connected triangles.
struct Skin {
    triangles: Vec<Triangle>,
    /// Takes the triangles as they are. Next to round edges, smooth normals lean over on flat
    /// faces as well, which would distort a detail that lies only on such a face.
    is_flat: bool,
}

impl Skin {
    fn new(mesh: &Mesh) -> Self {
        let normals = mesh.corner_normals();
        let corners: Vec<[HalfId; 3]> = mesh.faces().flat_map(|f| mesh.triangulate(f)).collect();
        let mut edges = HashMap::new();
        for (i, corners) in corners.iter().enumerate() {
            let verts = corners.map(|h| mesh.start(h));
            for edge in 0..3 {
                edges.insert((verts[edge], verts[(edge + 1) % 3]), (i, edge));
            }
        }
        let triangles = corners.iter().map(|corners| {
            let verts = corners.map(|h| mesh.start(h));
            let points = verts.map(|v| mesh.point(v));
            let normal = (points[1] - points[0]).cross(points[2] - points[0]);
            let normal = normal.normalize_or_zero();
            Triangle {
                points,
                normals: corners.map(|h| normals[h.index()]),
                normal,
                next: [0, 1, 2].map(|edge| {
                    let twin = (verts[(edge + 1) % 3], verts[edge]);
                    edges.get(&twin).copied()
                }),
            }
        });
        Self {
            triangles: triangles.collect(),
            is_flat: true,
        }
    }

    fn normal(&self, place: &Place) -> DVec3 {
        self.smooth(place.triangle, place.point)
    }

    fn smooth(&self, triangle: usize, p: DVec3) -> DVec3 {
        let triangle = &self.triangles[triangle];
        match self.is_flat {
            true => triangle.normal,
            false => triangle.smooth(p),
        }
    }

    /// The point of the surface closest to the origin of the frame on its Z axis, on either
    /// side. Only places that look in the direction of Z count, so the origin may also lie
    /// inside of a solid.
    fn anchor(&self, frame: &DAffine3) -> Option<Place> {
        let (origin, z) = (frame.translation, frame.matrix3.z_axis);
        let mut nearest: Option<(f64, usize)> = None;
        for (i, triangle) in self.triangles.iter().enumerate() {
            if triangle.normal.dot(z) < 1e-6 {
                continue;
            }
            for side in [1.0, -1.0] {
                if let Some(distance) = ray_distance(origin, z * side, triangle.points)
                    && nearest.is_none_or(|(best, _)| distance < best.abs())
                {
                    nearest = Some((distance * side, i));
                }
            }
        }
        let (distance, triangle) = nearest?;
        let point = origin + z * distance;
        let normal = self.smooth(triangle, point);
        let direction = DQuat::from_rotation_arc(z, normal) * frame.matrix3.x_axis;
        Some(Place {
            triangle,
            point,
            direction: direction.reject_from_normalized(normal).normalize(),
            bend: 0.0,
            is_beyond: false,
        })
    }

    /// Goes straight ahead, or back if the distance is negative. Reports the distance and the
    /// angle in degrees of each edge on the way.
    fn walk(&self, from: Place, distance: f64, report: &mut dyn FnMut(f64, f64)) -> Place {
        let side = if distance < 0.0 { -1.0 } else { 1.0 };
        let mut place = from;
        place.direction *= side;
        let mut left = distance.abs();
        let mut entry = None;
        for _ in 0..MAX_STEPS {
            if place.is_beyond {
                break;
            }
            let triangle = &self.triangles[place.triangle];
            // In the plane of the triangle
            let smooth = self.normal(&place);
            let turn = DQuat::from_rotation_arc(smooth, triangle.normal);
            let mut along = turn * place.direction;
            if let Some(edge) = entry {
                // Rounding must not lead back to the triangle before
                let inward = triangle.inward(edge);
                along -= inward * along.dot(inward).min(0.0);
            }
            let along = along
                .reject_from_normalized(triangle.normal)
                .normalize_or_zero();
            let exits = (0..3).filter(|&edge| Some(edge) != entry);
            let exits = exits.filter_map(|edge| {
                let inward = triangle.inward(edge);
                let height = (place.point - triangle.points[edge]).dot(inward);
                let speed = -along.dot(inward);
                (speed > 1e-9).then(|| (height.max(0.0) / speed, edge))
            });
            let exit = exits.min_by(|a, b| a.0.total_cmp(&b.0));
            let step = exit.map_or(left, |(way, _)| way.min(left));
            place.point += along * step;
            left -= step;
            let normal = self.normal(&place);
            place.direction = DQuat::from_rotation_arc(triangle.normal, normal) * along;
            let Some((_, edge)) = exit.filter(|_| left > 0.0) else {
                break;
            };
            match triangle.next[edge] {
                Some((next, edge)) => {
                    let behind = self.triangles[next].normal;
                    let angle = triangle.normal.angle_between(behind).to_degrees();
                    report(distance.abs() - left, angle);
                    place.bend += angle;
                    place.triangle = next;
                    let turn = DQuat::from_rotation_arc(normal, self.normal(&place));
                    place.direction = turn * place.direction;
                    entry = Some(edge);
                }
                None => place.is_beyond = true,
            }
        }
        place.point += place.direction * if place.is_beyond { left } else { 0.0 };
        place.direction *= side;
        place
    }
}
