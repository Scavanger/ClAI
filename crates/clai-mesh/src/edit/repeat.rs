//! Operations that add copies of a mesh to it: mirroring and repeating.

use super::draft::{Draft, DraftCorner, DraftFace, Origin};
use super::join::{Cells, cancel_opposite_faces};
use super::{EditError, refuse};
use crate::attr::{Domain, NORMAL};
use crate::id::{FaceId, NONE, VertId};
use crate::mesh::Mesh;
use crate::primitives::MAX_FACES;
use crate::select::Element;
use glam::{DAffine3, DMat3, DVec3};

/// Points that are closer to a mirror plane are on it, relative to the size.
const ON_PLANE: f64 = 1e-9;

impl Mesh {
    /// Makes the mesh symmetric. What is in front of a plane, where the normal points to,
    /// replaces everything behind it. If nothing is in front, it is the other way round.
    /// Vertices that are closer to the plane than `weld` move onto it, and both sides are
    /// connected there.
    pub fn mirror(&mut self, point: DVec3, normal: DVec3, weld: f64) -> Result<(), EditError> {
        let Some(normal) = normal.try_normalize() else {
            return refuse("the normal must not be zero");
        };
        check_weld(weld)?;
        self.atomic(|mesh, before| {
            let verts = before.used_verts();
            let extent = verts.iter().map(|&v| before.point(v).distance(point));
            let weld = weld.max(ON_PLANE * extent.fold(0.0, f64::max));
            let height = |p: DVec3| (p - point).dot(normal);
            let (mut low, mut high) = (0.0_f64, 0.0_f64);
            for v in verts {
                let height = height(mesh.point(v));
                if height.abs() <= weld {
                    mesh.points[v.index()] -= normal * height;
                } else {
                    (low, high) = (low.min(height), high.max(height));
                }
            }
            if low == 0.0 && high == 0.0 {
                return refuse("everything lies in the mirror plane");
            }
            if low < 0.0 && high > 0.0 {
                let all = mesh.select_all(Element::Face);
                mesh.divide(&all, point, normal)?;
            }
            // Faces in the plane would end up inside
            let side = if high > 0.0 { 1.0 } else { -1.0 };
            let is_kept = |f: &FaceId| {
                mesh.face_verts(*f)
                    .any(|v| height(mesh.point(v)) * side > weld)
            };
            let gone: Vec<FaceId> = mesh.faces().filter(|f| !is_kept(f)).collect();
            mesh.remove_faces(gone);

            let [x, y, z] = DVec3::AXES.map(|axis| axis - 2.0 * normal * normal.dot(axis));
            let image = DAffine3::from_mat3_translation(
                DMat3::from_cols(x, y, z),
                2.0 * normal * normal.dot(point),
            );
            mesh.repeat(&[image], weld)?;
            mesh.check_closed(before)
        })
    }

    /// Adds a copy of the mesh for each transform. Where copies touch, vertices that are not
    /// farther apart than `weld` are joined, and faces between two copies disappear. Nothing is
    /// joined if it is zero.
    pub fn repeat(&mut self, places: &[DAffine3], weld: f64) -> Result<(), EditError> {
        check_weld(weld)?;
        if self.face_count() as u64 * (places.len() as u64 + 1) > MAX_FACES {
            return refuse(format!("this would create more than {MAX_FACES} faces"));
        }
        self.atomic(|mesh, before| {
            let verts = before.used_verts();
            let faces: Vec<FaceId> = before.faces().collect();
            let mut draft = Draft::new(before);
            let mut cells = Cells::new(weld);
            if weld > 0.0 {
                verts.iter().for_each(|&v| cells.add(v.0, before.point(v)));
            }
            // The last copy that uses each point, where zero is the original
            let mut users = vec![0; before.points.len()];
            let mut is_joined = vec![false; before.points.len()];
            for (copy, place) in (1..).zip(places) {
                let mut new = vec![NONE; before.points.len()];
                for &v in &verts {
                    let point = place.transform_point3(before.point(v));
                    // Points of the same copy stay separate
                    let near = cells
                        .near(point)
                        .filter(|(p, _)| users[*p as usize] != copy);
                    let near = near.min_by(|a, b| a.1.total_cmp(&b.1));
                    new[v.index()] = match near {
                        Some((p, _)) => {
                            users[p as usize] = copy;
                            is_joined[p as usize] = true;
                            p
                        }
                        None => {
                            users.push(copy);
                            is_joined.push(false);
                            draft.point(point, v)
                        }
                    };
                }
                if weld > 0.0 {
                    let added = new.iter().filter(|&&p| p != NONE && !is_joined[p as usize]);
                    added.for_each(|&p| cells.add(p, draft.points[p as usize]));
                }
                let is_mirrored = place.matrix3.determinant() < 0.0;
                for &f in &faces {
                    let corner = |h| DraftCorner {
                        vert: new[before.start(h).index()],
                        // In the other direction, the edge before a corner follows it
                        edge: Some(if is_mirrored { before.prev(h) } else { h }.edge()),
                        like: h,
                    };
                    let mut corners: Vec<DraftCorner> = before.face_halves(f).map(corner).collect();
                    if is_mirrored {
                        corners.reverse();
                    }
                    draft.faces.push(DraftFace {
                        id: None,
                        origin: Origin::Part,
                        like: f,
                        tags: before.face_tags[f.index()],
                        surface: NONE,
                        corners,
                    });
                }
            }
            let kept = cancel_opposite_faces(&mut draft.faces, |i, face| {
                let mut corners = face.corners.iter();
                let is_touching = corners.all(|corner| is_joined[corner.vert as usize]);
                is_touching.then_some(i / faces.len())
            });
            if kept.is_empty() {
                return refuse("nothing would remain");
            }
            let drafted = draft.build_loosely()?;
            *mesh = drafted.mesh;
            mesh.check_closed(before)?;

            // The new and the old face for each face of each copy
            let mut copies = vec![Vec::new(); places.len() + 1];
            for (i, f) in kept.into_iter().zip(drafted.faces) {
                if let Some(f) = f {
                    copies[i / faces.len()].push((f, faces[i % faces.len()]));
                }
            }
            for (place, faces) in places.iter().zip(&copies[1..]) {
                mesh.turn_normals(faces, place);
                mesh.copy_surfaces(faces, before, place);
            }
            let joined = (0..is_joined.len()).filter(|&p| is_joined[p]);
            let joined = joined.map(|p| VertId(p as u32));
            let joined: Vec<VertId> = joined.filter(|&v| mesh.has_vert(v)).collect();
            mesh.reset_normals_at(&joined);
            Ok(())
        })
    }

    /// The vertices that belong to faces.
    fn used_verts(&self) -> Vec<VertId> {
        let verts = self.verts();
        verts
            .filter(|v| self.vert_half[v.index()] != NONE)
            .collect()
    }

    /// Refuses a result with holes that were not there before.
    fn check_closed(&self, before: &Mesh) -> Result<(), EditError> {
        match before.is_closed() && !self.is_closed() {
            true => refuse(
                "the copies touch in a way that cannot be joined without holes, move them a \
                 little",
            ),
            false => Ok(()),
        }
    }

    /// Turns the stored normals of faces that were copied with a transform.
    fn turn_normals(&mut self, faces: &[(FaceId, FaceId)], place: &DAffine3) {
        if self.corner_attrs.get::<DVec3>(NORMAL).is_none() {
            return;
        }
        let corners = faces.iter().flat_map(|&(f, _)| self.face_halves(f));
        let corners: Vec<usize> = corners.map(|h| h.index()).collect();
        let matrix = place.matrix3.inverse().transpose();
        if let Some(normals) = self.attrs_mut(Domain::Corner).get_mut::<DVec3>(NORMAL) {
            for h in corners {
                normals[h] = (matrix * normals[h]).normalize_or_zero();
            }
        }
    }
}

fn check_weld(weld: f64) -> Result<(), EditError> {
    match weld < 0.0 {
        true => refuse("the distance for welding must not be negative"),
        false => Ok(()),
    }
}
