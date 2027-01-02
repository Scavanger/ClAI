//! Raising faces: extrude and inset.

use super::{EditError, refuse, short};
use crate::id::{FaceId, HalfId, NONE, VertId};
use crate::mesh::Mesh;
use crate::primitives::MAX_FACES;
use crate::select::{Element, Selection};
use glam::{DAffine3, DMat3, DQuat, DVec3};

/// Where faces go when they are extruded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Direction {
    /// Each face along its normal. Connected faces stay connected.
    Normals,
    /// Each face on its own along its normal.
    Each,
    /// All faces in the same direction.
    Along(DVec3),
}

/// A line along which faces are extruded.
#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    /// The centre of the faces moves through these points.
    pub points: Vec<DVec3>,
    /// Turn around the line from the start to the end, in degrees.
    pub twist: f64,
    /// Size at the end compared with the start.
    pub scale: f64,
}

/// The faces after an operation that raises them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Raised {
    /// The faces that were selected before.
    pub caps: Selection,
    /// The new faces around them.
    pub walls: Selection,
}

/// Connection between the raised faces and the rest.
struct Seam {
    walls: Vec<FaceId>,
    corners: Vec<SeamCorner>,
}

/// A place where the outline of the raised faces passes a vertex.
struct SeamCorner {
    old: VertId,
    /// Copy of the vertex that belongs to the raised faces.
    new: VertId,
    /// Half-edges of the raised faces that end and start at the new vertex.
    into: HalfId,
    out: HalfId,
}

/// Which faces are raised together, by index. `NONE` stands for faces that stay.
type Labels = Vec<u32>;

fn is_raised(labels: &Labels, face: Option<FaceId>) -> bool {
    label(labels, face) != NONE
}

fn label(labels: &Labels, face: Option<FaceId>) -> u32 {
    // Walls are newer than the labels
    face.and_then(|f| labels.get(f.index()).copied())
        .unwrap_or(NONE)
}

impl Mesh {
    /// Moves faces by a distance and connects them with their surroundings by new faces,
    /// tagged `wall`. A negative distance pushes them in.
    pub fn extrude(
        &mut self,
        faces: &Selection,
        distance: f64,
        direction: Direction,
    ) -> Result<Raised, EditError> {
        if distance == 0.0 {
            return refuse("the distance must not be zero");
        }
        self.atomic(|mesh, _| {
            let labels = mesh.labels(faces, direction == Direction::Each)?;
            let seam = mesh.raise(&labels, "wall", false);
            let offsets = match direction {
                Direction::Along(direction) => {
                    let Some(direction) = direction.try_normalize() else {
                        return refuse("the direction must not be zero");
                    };
                    let verts = mesh.raised_verts(&labels).into_iter();
                    verts.map(|v| (v, direction)).collect()
                }
                Direction::Normals | Direction::Each => mesh.normal_offsets(&labels),
            };
            for (v, offset) in offsets {
                mesh.points[v.index()] += offset * distance;
            }
            Ok(mesh.raised(faces, seam.walls))
        })
    }

    /// Extrudes faces several times, so that their centre follows a path. The faces turn with
    /// the path and end perpendicular to it.
    pub fn extrude_along(&mut self, faces: &Selection, path: &Path) -> Result<Raised, EditError> {
        self.atomic(|mesh, before| {
            let mut labels = mesh.labels(faces, false)?;
            let Some(start) = mesh.measure(faces, &DAffine3::IDENTITY)? else {
                return refuse("nothing is selected");
            };
            let sections = sections(path, start.center, start.normal)?;
            let outline = before.count(&before.outline(faces)?)? as u64;
            if outline * sections.len() as u64 > MAX_FACES {
                return refuse(format!("this would create more than {MAX_FACES} faces"));
            }
            // Where each raised vertex was at the start
            let mut origin = mesh.points.clone();
            let mut walls = Vec::new();
            for section in sections {
                let seam = mesh.raise(&labels, "wall", false);
                labels.resize(mesh.face_half.len(), NONE);
                origin.resize(mesh.points.len(), DVec3::ZERO);
                for corner in &seam.corners {
                    origin[corner.new.index()] = origin[corner.old.index()];
                }
                for v in mesh.raised_verts(&labels) {
                    let offset = origin[v.index()] - start.center;
                    mesh.points[v.index()] = section.transform_point3(offset);
                }
                walls.extend(seam.walls);
            }
            let raised = mesh.raised_verts(&labels);
            mesh.reset_normals_at(&raised);
            Ok(mesh.raised(faces, walls))
        })
    }

    /// Shrinks faces within their surface and fills the gap with new faces, tagged `rim`. The
    /// inner faces are also moved along their normals by `depth`.
    pub fn inset(
        &mut self,
        faces: &Selection,
        width: f64,
        depth: f64,
        each: bool,
    ) -> Result<Raised, EditError> {
        if width <= 0.0 {
            return refuse("the width must be larger than zero");
        }
        self.atomic(|mesh, before| {
            let labels = mesh.labels(faces, each)?;
            let seam = mesh.raise(&labels, "rim", true);
            if seam.walls.is_empty() {
                return refuse("the faces have no edge around them, select fewer faces");
            }
            let mut offsets = vec![DVec3::ZERO; mesh.points.len()];
            for corner in &seam.corners {
                let sides = [corner.into, corner.out].map(|h| mesh.inward(h));
                offsets[corner.new.index()] = between(sides);
            }
            // The first edge that would shrink to nothing sets the limit
            let mut limit = f64::INFINITY;
            for f in mesh.faces().filter(|&f| is_raised(&labels, Some(f))) {
                for h in mesh.face_halves(f) {
                    let [a, b] = [mesh.start(h), mesh.end(h)];
                    let edge = mesh.point(b) - mesh.point(a);
                    let growth =
                        (offsets[b.index()] - offsets[a.index()]).dot(edge.normalize_or_zero());
                    if growth < -1e-9 {
                        limit = limit.min(edge.length() / -growth);
                    }
                }
            }
            if width >= limit * (1.0 - 1e-6) {
                return refuse(format!(
                    "the width must be smaller than {} here",
                    short(limit)
                ));
            }
            let lifts = mesh.normal_offsets(&labels);
            for (offset, point) in offsets.iter().zip(&mut mesh.points) {
                *point += *offset * width;
            }
            mesh.place_inset(before, &labels, &seam.walls);
            for (v, lift) in lifts {
                mesh.points[v.index()] += lift * depth;
            }
            for &rim in &seam.walls {
                let mut sides = mesh.face_halves(rim).map(|h| mesh.face(h.twin()));
                let inner = sides.find(|&side| is_raised(&labels, side)).flatten();
                if let Some(inner) = inner {
                    drop(sides);
                    mesh.inherit_surface(rim, before, inner);
                }
            }
            Ok(mesh.raised(faces, seam.walls))
        })
    }

    /// Gives the corners of shrunk faces and of the rim around them the texture coordinates of
    /// their places in the old faces.
    fn place_inset(&mut self, before: &Mesh, labels: &Labels, walls: &[FaceId]) {
        if before.uvs_are_missing() {
            return;
        }
        let raised = before.faces().filter(|&f| is_raised(labels, Some(f)));
        for f in raised {
            let triangles = before.triangulate(f);
            let corners: Vec<HalfId> = self.face_halves(f).collect();
            for h in corners {
                let place = before.place(&triangles, self.point(self.start(h)));
                self.place_uvs(h, before, &place);
            }
        }
        for &wall in walls {
            let corners: Vec<HalfId> = self.face_halves(wall).collect();
            let inner = corners.iter().map(|h| h.twin());
            let mut inner = inner.filter_map(|h| self.face(h));
            let Some(f) = inner.find(|&f| is_raised(labels, Some(f))) else {
                continue;
            };
            let triangles = before.triangulate(f);
            for h in corners {
                let place = before.place(&triangles, self.point(self.start(h)));
                self.place_uvs(h, before, &place);
            }
        }
    }

    fn labels(&self, faces: &Selection, each: bool) -> Result<Labels, EditError> {
        faces.check_element(self, Element::Face)?;
        let mut labels = vec![NONE; self.face_half.len()];
        for id in self.existing(faces) {
            labels[id] = if each { id as u32 } else { 0 };
        }
        Ok(labels)
    }

    fn raised(&self, faces: &Selection, walls: Vec<FaceId>) -> Raised {
        Raised {
            caps: faces.clone(),
            walls: Selection::of_faces(self, walls),
        }
    }

    /// Separates faces from their neighbours with other labels and closes the gap with quads
    /// that have no height yet.
    fn raise(&mut self, labels: &Labels, tag: &str, keep_tags: bool) -> Seam {
        let raised = self.faces().filter(|&f| is_raised(labels, Some(f)));
        let halves = raised.flat_map(|f| self.face_halves(f));
        let same = |mesh: &Self, h: HalfId| {
            label(labels, mesh.face(h)) == label(labels, mesh.face(h.twin()))
        };
        let outline: Vec<HalfId> = halves.filter(|&h| !same(self, h)).collect();

        // The edge that connects both copies of the vertex where an outline edge starts
        let mut up = vec![NONE; self.halves.len()];
        let mut ends = Vec::with_capacity(outline.len());
        for &into in &outline {
            // The raised faces between this edge and the next one of the outline
            let mut inner = Vec::new();
            let mut out = self.next(into);
            while same(self, out) {
                inner.push(out);
                out = self.next(out.twin());
            }
            let old = self.start(out);
            let new = self.add_vert_like(self.point(old), old);
            for h in inner {
                self.halves[h.index()].vert = new.0;
            }
            if self.face(HalfId(self.vert_half[old.index()])).is_some() {
                self.vert_half[old.index()] = out.0;
            }
            up[out.index()] = self.add_edge_like(old, new, None).0;
            ends.push(out);
        }

        let mut top = vec![NONE; up.len()];
        let mut walls = Vec::with_capacity(outline.len());
        for (&h, &end) in outline.iter().zip(&ends) {
            let Some(face) = self.face(h) else { continue };
            let [up_a, up_b] = [h, end].map(|h| HalfId(up[h.index()]));
            let (a, b) = (self.end(up_a), self.end(up_b));
            // It takes the place of the old edge in the raised face
            let new = self.add_edge_like(a, b, Some(h.edge()));
            top[h.index()] = new.0;
            let (before, after) = (self.prev(h), self.next(h));
            self.link(before, new);
            self.link(new, after);
            self.halves[new.index()].face = face.0;
            self.face_half[face.index()] = new.0;
            self.vert_half[a.index()] = new.0;

            let wall = [h, up_b, new.twin(), up_a.twin()];
            for (from, to) in [(h, new), (h, wall[3]), (after, wall[1]), (after, wall[2])] {
                self.corner_attrs.copy(from.index(), to.index());
            }
            let kept = if keep_tags {
                self.face_tags[face.index()]
            } else {
                0
            };
            let tags = self.tag_sets.with(kept, tag);
            walls.push(self.add_face_on(&wall, face, tags));
            self.reset_corners(&wall);
        }
        let corners = outline.iter().zip(&ends).map(|(into, out)| {
            let [into, out_top] = [into, out].map(|h| HalfId(top[h.index()]));
            SeamCorner {
                old: self.start(*out),
                new: self.start(out_top),
                into,
                out: out_top,
            }
        });
        Seam {
            corners: corners.collect(),
            walls,
        }
    }

    fn raised_verts(&self, labels: &Labels) -> Vec<VertId> {
        let raised = self.faces().filter(|&f| is_raised(labels, Some(f)));
        let mut verts: Vec<VertId> = raised.flat_map(|f| self.face_verts(f)).collect();
        verts.sort_unstable();
        verts.dedup();
        verts
    }

    /// How far each raised vertex has to move so that the raised faces move by one along
    /// their normals.
    fn normal_offsets(&self, labels: &Labels) -> Vec<(VertId, DVec3)> {
        let verts = self.raised_verts(labels).into_iter();
        let offset = |v: VertId| {
            let corners = self.vert_halves(v);
            self.corner_offset(corners.filter(|&h| is_raised(labels, self.face(h))))
        };
        verts.map(|v| (v, offset(v))).collect()
    }

    /// How far a vertex has to move so that the faces of these corners at it move by one along
    /// their normals.
    pub(super) fn corner_offset(&self, corners: impl IntoIterator<Item = HalfId>) -> DVec3 {
        let mut normals: Vec<(DVec3, f64)> = Vec::new();
        for h in corners {
            let Some(f) = self.face(h) else { continue };
            let (normal, angle) = (self.face_normal(f), self.corner_angle(h));
            match normals.iter_mut().find(|(n, _)| n.dot(normal) > 1.0 - 1e-9) {
                Some((_, sum)) => *sum += angle,
                None if normal != DVec3::ZERO => normals.push((normal, angle)),
                None => {}
            }
        }
        normal_offset(&normals)
    }

    /// Unit vector from an edge into its face.
    pub(crate) fn inward(&self, h: HalfId) -> DVec3 {
        let edge = self.point(self.end(h)) - self.point(self.start(h));
        let normal = self.face(h).map_or(DVec3::ZERO, |f| self.face_normal(f));
        normal.cross(edge).normalize_or_zero()
    }
}

/// Where a corner goes when both of its edges move by one in these directions.
pub(crate) fn between([a, b]: [DVec3; 2]) -> DVec3 {
    // Very sharp corners would go very far
    (a + b) / (1.0 + a.dot(b)).max(0.1)
}

/// Where a vertex goes when the faces around it move by one. Takes the different normals of
/// the faces with their angles at the vertex.
fn normal_offset(normals: &[(DVec3, f64)]) -> DVec3 {
    match *normals {
        [] => DVec3::ZERO,
        [(normal, _)] => normal,
        [(a, _), (b, _)] => between([a, b]),
        _ => {
            // Least squares. Exact for three faces, as at the corner of a box
            let outer = |n: DVec3| DMat3::from_cols(n * n.x, n * n.y, n * n.z);
            let matrix = normals.iter().fold(DMat3::ZERO, |m, (n, _)| m + outer(*n));
            let sum: DVec3 = normals.iter().map(|(n, _)| *n).sum();
            let solution = matrix.inverse() * sum;
            if matrix.determinant() > 1e-6 && solution.length() < 3.0 {
                return solution;
            }
            let average: DVec3 = normals.iter().map(|(n, angle)| *n * *angle).sum();
            let average = average.normalize_or_zero();
            let angles: f64 = normals.iter().map(|(_, angle)| angle).sum();
            let height = normals.iter().map(|(n, angle)| n.dot(average) * angle);
            average / (height.sum::<f64>() / angles).max(0.3)
        }
    }
}

/// The place of the faces at each point of a path, relative to their centre at the start.
fn sections(path: &Path, center: DVec3, normal: DVec3) -> Result<Vec<DAffine3>, EditError> {
    let mut points = path.points.as_slice();
    // Number of the first point in messages
    let mut number = 1;
    if points.first().is_some_and(|p| p.distance(center) < 1e-9) {
        points = &points[1..];
        number = 2;
    }
    if points.is_empty() {
        return refuse("the path needs a point other than the centre of the faces");
    }
    if normal == DVec3::ZERO {
        return refuse("the directions of the faces cancel each other out");
    }
    let mut directions = Vec::with_capacity(points.len());
    let mut lengths = vec![0.0];
    let mut last = center;
    for (i, &point) in points.iter().enumerate() {
        let Some(direction) = (point - last).try_normalize() else {
            return refuse(format!(
                "point {} is in the same place as the one before",
                number + i
            ));
        };
        if directions
            .last()
            .is_some_and(|d: &DVec3| d.dot(direction) < -0.95)
        {
            let corner = number + i - 1;
            return refuse(format!("the path turns back too sharply at point {corner}"));
        }
        directions.push(direction);
        lengths.push(lengths[i] + last.distance(point));
        last = point;
    }

    // Into the mesh the faces move backwards
    let mut tangent = if directions[0].dot(normal) < 0.0 {
        -normal
    } else {
        normal
    };
    let mut turn = DQuat::IDENTITY;
    let mut sections = Vec::with_capacity(points.len());
    for (i, &point) in points.iter().enumerate() {
        let (into, out) = (
            directions[i],
            directions.get(i + 1).unwrap_or(&directions[i]),
        );
        let next = (into + *out).normalize();
        turn = DQuat::from_rotation_arc(tangent, next) * turn;
        tangent = next;
        let part = lengths[i + 1] / lengths[points.len()];
        let twist = DQuat::from_axis_angle(tangent, (path.twist * part).to_radians());
        let size = 1.0 + (path.scale - 1.0) * part;
        // In a bend the section is wider, so that the parts before and after it are not thinner
        let across = (*out - into).normalize_or_zero();
        let wider = 1.0 / into.dot(tangent) - 1.0;
        let stretch = DMat3::IDENTITY
            + DMat3::from_cols(across * across.x, across * across.y, across * across.z) * wider;
        let matrix = stretch * DMat3::from_quat(twist * turn) * size;
        sections.push(DAffine3::from_mat3_translation(matrix, point));
    }
    Ok(sections)
}
