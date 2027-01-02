//! Building a mesh again from a changed list of its faces.

use super::{EditError, refuse};
use crate::build::{Polygons, Repairs};
use crate::id::{EdgeId, FaceId, HalfId, NONE, REMOVED, VertId};
use crate::mesh::{Half, Mesh};
use crate::tags::TagSets;
use glam::DVec3;
use std::collections::HashMap;

/// The faces of a mesh as a list that can be changed freely.
///
/// Unlike changes of the half-edges, this needs no care for the order of steps. It takes time
/// for the whole mesh, though.
pub(crate) struct Draft<'a> {
    old: &'a Mesh,
    /// One point for each vertex slot of the old mesh, then the new ones.
    pub points: Vec<DVec3>,
    /// The old vertex that each new one gets its tags and attributes from.
    likes: Vec<VertId>,
    pub faces: Vec<DraftFace>,
    pub tag_sets: TagSets,
    /// Where new vertices are in an old face. It gives their corners in parts of that face the
    /// attributes that the face has there.
    pub places: HashMap<(FaceId, u32), Place>,
}

/// A point of a face as a mixture of three of its corners. The parts add up to one.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Place {
    pub corners: [HalfId; 3],
    pub parts: [f64; 3],
}

/// What a face of a draft has to do with the old one that it is like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Origin {
    /// A part of it or a copy.
    Part,
    /// It with others whose texture coordinates do not fit.
    Joined,
    /// Another surface with the same texture coordinates.
    Double,
    /// A new surface next to it.
    New,
}

#[derive(Clone, Debug)]
pub(crate) struct DraftFace {
    /// The old face whose index it keeps, `None` if it gets a new one.
    pub id: Option<FaceId>,
    pub origin: Origin,
    /// The old face with the same attributes.
    pub like: FaceId,
    pub tags: u32,
    /// Index of its round surface, `NONE` for all others.
    pub surface: u32,
    pub corners: Vec<DraftCorner>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct DraftCorner {
    /// Index of the point.
    pub vert: u32,
    /// The old corner with the same attributes.
    pub like: HalfId,
    /// The old edge from which the edge to the next corner gets its tags and attributes.
    pub edge: Option<EdgeId>,
}

impl<'a> Draft<'a> {
    pub fn new(old: &'a Mesh) -> Self {
        let face = |f: FaceId| DraftFace {
            id: Some(f),
            origin: Origin::Part,
            like: f,
            tags: old.face_tags[f.index()],
            surface: old.face_surfaces[f.index()],
            corners: old.face_halves(f).map(|h| old.draft_corner(h)).collect(),
        };
        Self {
            old,
            points: old.points.clone(),
            likes: Vec::new(),
            faces: old.faces().map(face).collect(),
            tag_sets: old.tag_sets.clone(),
            places: HashMap::new(),
        }
    }

    /// Adds a vertex with the tags and attributes of another one.
    pub fn point(&mut self, point: DVec3, like: VertId) -> u32 {
        self.points.push(point);
        self.likes.push(like);
        self.points.len() as u32 - 1
    }

    /// Adds a face that did not exist before, with only one tag.
    pub fn face(&mut self, like: FaceId, tag: &str, corners: Vec<DraftCorner>) {
        self.add(Origin::New, like, tag, corners);
    }

    /// Adds a second surface for an old face, with only one tag.
    pub fn double(&mut self, like: FaceId, tag: &str, corners: Vec<DraftCorner>) {
        self.add(Origin::Double, like, tag, corners);
    }

    fn add(&mut self, origin: Origin, like: FaceId, tag: &str, corners: Vec<DraftCorner>) {
        let tags = self.tag_sets.with(0, tag);
        self.faces.push(DraftFace {
            id: None,
            origin,
            like,
            tags,
            surface: NONE,
            corners,
        });
    }

    /// Builds the mesh and refuses if the faces do not form a valid surface.
    pub fn build(self) -> Result<Drafted, EditError> {
        let drafted = self.build_loosely()?;
        if drafted.repairs == Repairs::default() {
            Ok(drafted)
        } else {
            refuse("the faces would overlap or more than two would meet at an edge")
        }
    }

    /// Builds the mesh and cuts it open where the faces do not form a valid surface.
    pub fn build_loosely(self) -> Result<Drafted, EditError> {
        let old = self.old;
        let mut polygons = Polygons {
            points: self.points,
            ..Polygons::default()
        };
        for face in &self.faces {
            polygons.face(face.corners.iter().map(|c| c.vert));
        }
        let built = match Mesh::from_polygons(&polygons) {
            Ok(built) => built,
            Err(error) => return refuse(error.to_string()),
        };
        let new = &built.mesh;
        let corners = self.faces.iter().flat_map(|face| &face.corners);
        let corners: Vec<(&DraftCorner, HalfId)> = corners
            .zip(&built.corners)
            .filter_map(|(corner, half)| Some((corner, (*half)?)))
            .collect();

        // Old elements keep their index, others get one behind them
        let mut verts = Slots::new(new.points.len(), polygons.points.len());
        let mut vert_likes = vec![NONE; new.points.len()];
        for (corner, half) in &corners {
            let v = new.start(*half).index();
            verts.claim(v, corner.vert as usize);
            let added = (corner.vert as usize).checked_sub(old.points.len());
            vert_likes[v] = added.map_or(corner.vert, |i| self.likes[i].0);
        }
        // Points without faces are not part of the polygons
        let loose = |v: &VertId| old.vert_half[v.index()] == NONE;
        let loose: Vec<VertId> = old.verts().filter(loose).collect();
        verts.fill();

        let mut edges = Slots::new(new.halves.len() / 2, old.halves.len() / 2);
        let mut edge_likes = vec![NONE; new.halves.len() / 2];
        for (corner, half) in &corners {
            if let Some(like) = corner.edge {
                edges.claim(half.edge().index(), like.index());
                edge_likes[half.edge().index()] = like.0;
            }
        }
        edges.fill();
        // The side of the edge on which a corner keeps its index
        let mut flipped = vec![false; new.halves.len() / 2];
        for (corner, half) in &corners {
            let e = half.edge();
            if edges.slots[e.index()] == corner.like.edge().0 {
                flipped[e.index()] = (half.0 ^ corner.like.0) & 1 == 1;
            }
        }
        let half_slot = |h: u32| {
            let e = (h >> 1) as usize;
            edges.slots[e] << 1 | (h & 1) ^ u32::from(flipped[e])
        };

        let mut faces = Slots::new(new.face_half.len(), old.face_half.len());
        for (face, built) in self.faces.iter().zip(&built.faces) {
            if let (Some(id), Some(built)) = (face.id, built) {
                faces.claim(built.index(), id.index());
            }
        }
        faces.fill();

        let gone = Half {
            next: NONE,
            prev: NONE,
            vert: REMOVED,
            face: NONE,
        };
        let mut mesh = Mesh {
            points: polygons.points,
            vert_half: vec![REMOVED; verts.len],
            halves: vec![gone; 2 * edges.len],
            face_half: vec![REMOVED; faces.len],
            removed_verts: verts.len - new.points.len() - loose.len(),
            removed_edges: edges.len - new.halves.len() / 2,
            removed_faces: faces.len - new.face_half.len(),
            vert_attrs: old.vert_attrs.clone(),
            corner_attrs: old.corner_attrs.clone(),
            edge_attrs: old.edge_attrs.clone(),
            face_attrs: old.face_attrs.clone(),
            tag_sets: self.tag_sets,
            vert_tags: old.vert_tags.clone(),
            edge_tags: old.edge_tags.clone(),
            face_tags: old.face_tags.clone(),
            surfaces: old.surfaces.clone(),
            face_surfaces: old.face_surfaces.clone(),
            layout: old.layout,
        };
        mesh.points.resize(verts.len, DVec3::ZERO);
        mesh.resize_layers();
        for v in loose {
            mesh.vert_half[v.index()] = NONE;
        }
        for (i, &like) in vert_likes.iter().enumerate() {
            let slot = verts.slots[i] as usize;
            mesh.points[slot] = new.points[i];
            mesh.vert_half[slot] = half_slot(new.vert_half[i]);
            mesh.vert_tags[slot] = old.vert_tags[like as usize];
            mesh.vert_attrs
                .copy_from(&old.vert_attrs, like as usize, slot);
        }
        for (h, half) in new.halves.iter().enumerate() {
            let face = match half.face {
                NONE => NONE,
                f => faces.slots[f as usize],
            };
            mesh.halves[half_slot(h as u32) as usize] = Half {
                next: half_slot(half.next),
                prev: half_slot(half.prev),
                vert: verts.slots[half.vert as usize],
                face,
            };
        }
        for (e, &like) in edge_likes.iter().enumerate() {
            let slot = edges.slots[e] as usize;
            mesh.edge_tags[slot] = 0;
            if like != NONE {
                mesh.edge_tags[slot] = old.edge_tags[like as usize];
                mesh.edge_attrs
                    .copy_from(&old.edge_attrs, like as usize, slot);
            }
        }
        for (corner, half) in &corners {
            let slot = half_slot(half.0) as usize;
            let place = old.face(corner.like).map(|f| (f, corner.vert));
            match place.and_then(|place| self.places.get(&place)) {
                Some(place) => {
                    let from = place.corners.map(HalfId::index);
                    mesh.corner_attrs
                        .blend_from(&old.corner_attrs, from, place.parts, slot);
                }
                None => {
                    let like = corner.like.index();
                    mesh.corner_attrs.copy_from(&old.corner_attrs, like, slot);
                }
            }
        }
        let (mut added, mut corners) = (Vec::new(), Vec::new());
        for (face, built) in self.faces.iter().zip(&built.faces) {
            let Some(built) = built else { continue };
            let slot = faces.slots[built.index()];
            mesh.face_half[slot as usize] = half_slot(new.face_half[built.index()]);
            mesh.face_tags[slot as usize] = face.tags;
            mesh.face_surfaces[slot as usize] = face.surface;
            let like = face.like.index();
            mesh.face_attrs
                .copy_from(&old.face_attrs, like, slot as usize);
            let f = FaceId(slot);
            match face.origin {
                Origin::Part => {}
                Origin::Joined => mesh.extend_uvs(f, old, face.like),
                Origin::Double | Origin::New => {
                    corners.clear();
                    corners.extend(mesh.face_halves(f));
                    mesh.reset_normals(corners.iter().copied());
                    if face.origin == Origin::New {
                        mesh.unset_uvs(&corners);
                    }
                    added.push(f);
                }
            }
        }
        let index = |built: &Option<FaceId>| Some(FaceId(faces.slots[built.as_ref()?.index()]));
        Ok(Drafted {
            mesh,
            faces: built.faces.iter().map(index).collect(),
            added,
            repairs: built.repairs,
        })
    }
}

/// The result of a [`Draft`].
pub(crate) struct Drafted {
    /// New vertices have the index of their point in the draft.
    pub mesh: Mesh,
    /// The faces of the draft, `None` for those that could not be built.
    pub faces: Vec<Option<FaceId>>,
    /// The faces that are new surfaces.
    pub added: Vec<FaceId>,
    repairs: Repairs,
}

/// Assigns indices to elements.
struct Slots {
    slots: Vec<u32>,
    taken: Vec<bool>,
    len: usize,
}

impl Slots {
    fn new(elements: usize, len: usize) -> Self {
        Self {
            slots: vec![NONE; elements],
            taken: vec![false; len],
            len,
        }
    }

    /// The first one who asks for an index gets it.
    fn claim(&mut self, element: usize, slot: usize) {
        if self.slots[element] == NONE && !self.taken[slot] {
            self.slots[element] = slot as u32;
            self.taken[slot] = true;
        }
    }

    /// Everything without an index gets a new one at the end.
    fn fill(&mut self) {
        for slot in &mut self.slots {
            if *slot == NONE {
                *slot = self.len as u32;
                self.len += 1;
            }
        }
    }
}

impl Mesh {
    /// The corner of a [`Draft`] that is the same as an existing one.
    pub(crate) fn draft_corner(&self, h: HalfId) -> DraftCorner {
        DraftCorner {
            vert: self.start(h).0,
            like: h,
            edge: Some(h.edge()),
        }
    }

    /// Where a point is in a face, given by the triangles of the face.
    pub(crate) fn place(&self, triangles: &[[HalfId; 3]], point: DVec3) -> Place {
        let mut best = Place {
            corners: triangles[0],
            parts: [1.0, 0.0, 0.0],
        };
        let mut best_score = f64::NEG_INFINITY;
        for &corners in triangles {
            let [a, b, c] = corners.map(|h| self.point(self.start(h)));
            let normal = (b - a).cross(c - a);
            let area = normal.length_squared();
            if area == 0.0 {
                continue;
            }
            let part = |p: DVec3, q: DVec3| (p - point).cross(q - point).dot(normal) / area;
            let parts = [part(b, c), part(c, a), part(a, b)];
            let score = parts.into_iter().fold(f64::INFINITY, f64::min);
            if score > best_score {
                best_score = score;
                best = Place { corners, parts };
            }
        }
        let parts = best.parts.map(|part| part.max(0.0));
        let sum: f64 = parts.iter().sum();
        best.parts = parts.map(|part| part / sum);
        best
    }
}
