//! Giving a surface a thickness.

use super::draft::{Draft, DraftCorner};
use super::{EditError, refuse, short};
use crate::id::{FaceId, HalfId, NONE};
use crate::mesh::Mesh;
use crate::primitives::MAX_FACES;
use crate::select::Selection;
use glam::DVec3;

/// The new faces of a surface that got a thickness.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shell {
    /// The second surface.
    pub inside: Selection,
    /// The faces between both surfaces, along the former borders.
    pub rim: Selection,
}

impl Mesh {
    /// Gives the surface a thickness. The old faces are its outside, a copy of them is tagged
    /// `inside`, and the faces between both at open borders are tagged `rim`. `outward` is the
    /// part of the thickness by which the old faces move outwards, from 0 to 1.
    pub fn solidify(&mut self, thickness: f64, outward: f64) -> Result<Shell, EditError> {
        if thickness <= 0.0 {
            return refuse("the thickness must be larger than zero");
        }
        if !(0.0..=1.0).contains(&outward) {
            return refuse("the part outwards must be from 0 to 1");
        }
        self.atomic(|mesh, before| {
            let borders = before.edges().flat_map(|e| e.halves());
            let borders: Vec<HalfId> = borders.filter(|&h| before.face(h).is_none()).collect();
            let count = before.face_count();
            if (2 * count + borders.len()) as u64 > MAX_FACES {
                return refuse(format!("this would create more than {MAX_FACES} faces"));
            }
            let mut draft = Draft::new(before);
            // Outer and inner point of each corner, and how far they move for a thickness of one
            let mut points = vec![[NONE; 2]; before.halves.len()];
            let mut offsets = vec![DVec3::ZERO; before.halves.len()];
            for v in before.verts() {
                let halves: Vec<HalfId> = before.vert_halves(v).collect();
                // Parts that only touch at the vertex would share the edge between both points
                let fans = halves.chunk_by(|_, h| before.face(*h).is_some());
                for (i, fan) in fans.enumerate() {
                    let point = before.point(v);
                    let offset = before.corner_offset(fan.iter().copied());
                    let outer = point + offset * (thickness * outward);
                    let outer = match i {
                        0 => {
                            draft.points[v.index()] = outer;
                            v.0
                        }
                        _ => draft.point(outer, v),
                    };
                    let inner = draft.point(point - offset * (thickness * (1.0 - outward)), v);
                    for h in fan {
                        points[h.index()] = [outer, inner];
                        offsets[h.index()] = offset;
                    }
                }
            }

            // The first edge that would shrink to nothing sets the limit
            let mut limit = f64::INFINITY;
            for h in before.faces().flat_map(|f| before.face_halves(f)) {
                let edge = before.point(before.end(h)) - before.point(before.start(h));
                let growth = offsets[before.next(h).index()] - offsets[h.index()];
                let growth = growth.dot(edge.normalize_or_zero());
                for growth in [growth * outward, -growth * (1.0 - outward)] {
                    if growth < -1e-9 {
                        limit = limit.min(edge.length() / -growth);
                    }
                }
            }
            if thickness >= limit * (1.0 - 1e-6) {
                return refuse(format!(
                    "the thickness must be smaller than {} here, because narrow faces such as \
                     bevels would turn inside out",
                    short(limit)
                ));
            }

            for corner in draft.faces.iter_mut().flat_map(|face| &mut face.corners) {
                corner.vert = points[corner.like.index()][0];
            }
            for f in before.faces() {
                let corner = |h: HalfId| DraftCorner {
                    vert: points[h.index()][1],
                    like: h,
                    edge: None,
                };
                let mut corners: Vec<DraftCorner> = before.face_halves(f).map(corner).collect();
                corners.reverse();
                draft.double(f, "inside", corners);
            }
            for border in borders {
                let start = border.twin();
                let Some(like) = before.face(start) else {
                    continue;
                };
                let end = before.next(start);
                let corner = |h: HalfId, side: usize| DraftCorner {
                    vert: points[h.index()][side],
                    like: h,
                    edge: None,
                };
                let outer = DraftCorner {
                    edge: Some(start.edge()),
                    ..corner(end, 0)
                };
                let corners = vec![outer, corner(start, 0), corner(start, 1), corner(end, 1)];
                draft.face(like, "rim", corners);
            }
            let drafted = draft.build()?;
            *mesh = drafted.mesh;
            let (inside, rim) = drafted.faces[count..].split_at(count);
            let faces = |faces: &[Option<FaceId>]| {
                Selection::of_faces(mesh, faces.iter().copied().flatten())
            };
            Ok(Shell {
                inside: faces(inside),
                rim: faces(rim),
            })
        })
    }
}
