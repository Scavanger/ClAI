//! The plain data of a mesh, for saving it without loss.

use crate::attr::{Domain, Values};
use crate::build::{BuildError, Polygons, Repairs};
use crate::id::{EdgeId, FaceId, HalfId, NONE};
use crate::mesh::Mesh;
use crate::select::Selection;
use crate::surface::CurvedSurface;
use crate::tags::TagSets;
use glam::DVec3;

/// The content of a mesh as lists without gaps.
///
/// Corners are listed face by face. Edges are listed in the order in which the corners reach
/// them for the first time, where the edge of a corner is the one that starts there.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Parts {
    pub points: Vec<DVec3>,
    /// Number of corners of each face.
    pub sizes: Vec<u32>,
    /// Point of each corner.
    pub corners: Vec<u32>,
    pub tag_names: Vec<String>,
    /// Combinations of tags as ascending indices of names. The first one is empty.
    pub tag_sets: Vec<Vec<u32>>,
    /// Tag combination of each element.
    pub vert_tags: Vec<u32>,
    pub edge_tags: Vec<u32>,
    pub face_tags: Vec<u32>,
    pub layers: Vec<(Domain, String, Values)>,
    /// Round surfaces and the faces that stand for them, in ascending order.
    pub surfaces: Vec<(CurvedSurface, Vec<u32>)>,
}

/// The parts do not fit together.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PartsError {
    #[error(transparent)]
    Build(#[from] BuildError),
    #[error("the mesh is damaged: {0}")]
    Damaged(&'static str),
}

const DOMAINS: [Domain; 4] = [Domain::Vert, Domain::Corner, Domain::Edge, Domain::Face];

fn pick(list: &[u32], sources: &[u32]) -> Vec<u32> {
    sources.iter().map(|&i| list[i as usize]).collect()
}

/// The edges in the order of [`Parts`].
fn edges_of(mesh: &Mesh, corners: &[u32]) -> Vec<u32> {
    let mut seen = vec![false; mesh.halves.len() / 2];
    let edges = corners.iter().map(|&h| HalfId(h).edge());
    edges
        .filter(|e| !std::mem::replace(&mut seen[e.index()], true))
        .map(|EdgeId(e)| e)
        .collect()
}

impl Mesh {
    pub fn to_parts(&self) -> Parts {
        let verts: Vec<u32> = self.verts().map(|v| v.0).collect();
        let faces: Vec<u32> = self.faces().map(|f| f.0).collect();
        let halves = |&f: &u32| self.face_halves(FaceId(f)).map(|h| h.0);
        let corners: Vec<u32> = faces.iter().flat_map(halves).collect();
        let edges = edges_of(self, &corners);

        let mut new_vert = vec![NONE; self.points.len()];
        for (new, &old) in verts.iter().enumerate() {
            new_vert[old as usize] = new as u32;
        }
        let mut layers = Vec::new();
        for domain in DOMAINS {
            let sources = match domain {
                Domain::Vert => &verts,
                Domain::Corner => &corners,
                Domain::Edge => &edges,
                Domain::Face => &faces,
            };
            for (name, values) in self.attrs(domain).iter() {
                layers.push((domain, name.to_owned(), values.gathered(sources)));
            }
        }
        let mut surfaces: Vec<(CurvedSurface, Vec<u32>)> =
            self.surfaces.iter().map(|&s| (s, Vec::new())).collect();
        for (new, &old) in faces.iter().enumerate() {
            if let Some((_, list)) = surfaces.get_mut(self.face_surfaces[old as usize] as usize) {
                list.push(new as u32);
            }
        }
        surfaces.retain(|(_, list)| !list.is_empty());
        Parts {
            points: verts.iter().map(|&v| self.points[v as usize]).collect(),
            sizes: faces.iter().map(|f| halves(f).count() as u32).collect(),
            corners: corners
                .iter()
                .map(|&h| new_vert[self.start(HalfId(h)).index()])
                .collect(),
            tag_names: self.tag_sets.names().to_vec(),
            tag_sets: self.tag_sets.sets().to_vec(),
            vert_tags: pick(&self.vert_tags, &verts),
            edge_tags: pick(&self.edge_tags, &edges),
            face_tags: pick(&self.face_tags, &faces),
            layers,
            surfaces,
        }
    }

    /// Builds the mesh again. The parts may come from a damaged file.
    pub fn from_parts(parts: Parts) -> Result<Self, PartsError> {
        let ensure =
            |condition: bool, problem| condition.then_some(()).ok_or(PartsError::Damaged(problem));
        let total: u64 = parts.sizes.iter().map(|&size| u64::from(size)).sum();
        ensure(
            total == parts.corners.len() as u64,
            "wrong number of corners",
        )?;
        let polygons = Polygons {
            points: parts.points,
            corners: parts.corners,
            sizes: parts.sizes,
        };
        let built = Mesh::from_polygons(&polygons)?;
        ensure(
            built.repairs == Repairs::default(),
            "its faces do not form a valid surface",
        )?;
        let mut mesh = built.mesh;
        // Nothing was repaired, so each face and corner exists
        let corners: Vec<u32> = built.corners.iter().flatten().map(|h| h.0).collect();
        let faces: Vec<u32> = built.faces.iter().flatten().map(|f| f.0).collect();
        let edges = edges_of(&mesh, &corners);
        let mut verts = vec![NONE; polygons.points.len()];
        for (&h, &point) in corners.iter().zip(&polygons.corners) {
            verts[point as usize] = mesh.start(HalfId(h)).0;
        }
        for (vert, &point) in verts.iter_mut().zip(&polygons.points) {
            if *vert == NONE {
                *vert = mesh.add_vert(point).0;
            }
        }

        mesh.tag_sets = TagSets::from_lists(parts.tag_names, parts.tag_sets)
            .ok_or(PartsError::Damaged("wrong tags"))?;
        let set_count = mesh.tag_sets.sets().len();
        for (list, tags, targets) in [
            (&mut mesh.vert_tags, parts.vert_tags, &verts),
            (&mut mesh.edge_tags, parts.edge_tags, &edges),
            (&mut mesh.face_tags, parts.face_tags, &faces),
        ] {
            ensure(
                tags.len() == targets.len() && tags.iter().all(|&set| (set as usize) < set_count),
                "wrong tags",
            )?;
            for (&target, set) in targets.iter().zip(tags) {
                list[target as usize] = set;
            }
        }
        for (domain, name, values) in parts.layers {
            let targets = match domain {
                Domain::Vert => &verts,
                Domain::Corner => &corners,
                Domain::Edge => &edges,
                Domain::Face => &faces,
            };
            ensure(
                values.len() == targets.len(),
                "a layer has the wrong length",
            )?;
            let layers = mesh.attrs_mut(domain);
            let added = layers.insert(&name, |len| values.scattered(targets, len));
            ensure(added, "two layers have the same name")?;
        }
        for (surface, list) in parts.surfaces {
            let is_known = list.iter().all(|&f| (f as usize) < faces.len());
            ensure(surface.is_valid() && is_known, "wrong surfaces")?;
            let list = list.iter().map(|&f| FaceId(faces[f as usize]));
            let list = Selection::of_faces(&mesh, list);
            mesh.set_surface(&list, surface)
                .map_err(|_| PartsError::Damaged("wrong surfaces"))?;
        }
        Ok(mesh)
    }
}
