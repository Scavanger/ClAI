//! Connected parts of a mesh: which borders lie on each other, and which side is the outside.

use crate::edit::{Cells, root};
use crate::geometry::Bounds;
use crate::id::{EdgeId, FaceId, HalfId, VertId};
use crate::mesh::Mesh;
use crate::tree::{Tree, Triangle};
use glam::DVec3;

/// Two border edges in the same place. Both half-edges have a face.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Seam {
    pub sides: [HalfId; 2],
    /// Whether the faces look to different sides, so that one of them has to be turned.
    is_turned: bool,
}

/// What belongs together in a mesh.
pub(crate) struct Shells {
    /// A number for each face, the same for all that are connected by edges.
    pub of_faces: Vec<u32>,
    pub seams: Vec<Seam>,
    /// Faces that look inwards, or to the other side than most faces around them.
    pub inverted: Vec<FaceId>,
    /// Borders through which one sees the inside of a body. Borders of sheets do not count.
    pub holes: Vec<EdgeId>,
}

/// The sums that the volume of a shell follows from, for any origin.
#[derive(Clone, Copy, Default)]
struct Sums {
    area: f64,
    vector: DVec3,
    moment: f64,
}

/// A surface whose faces look to all sides encloses something. This is the largest part of the
/// area that may look to one side.
const ONE_SIDED: f64 = 0.5;

impl Mesh {
    /// A number for each face, the same for all that are connected by edges.
    pub(crate) fn face_groups(&self) -> Vec<u32> {
        let mut roots: Vec<u32> = (0..self.face_half.len() as u32).collect();
        for e in self.edges() {
            if let [Some(a), Some(b)] = self.edge_faces(e) {
                let [a, b] = [a, b].map(|f| root(&mut roots, f.0));
                roots[a.max(b) as usize] = a.min(b);
            }
        }
        let faces = 0..roots.len() as u32;
        faces.map(|f| root(&mut roots, f)).collect()
    }

    /// Borders count as being in the same place up to a distance.
    pub(crate) fn shells(&self, distance: f64) -> Shells {
        let of_faces = self.face_groups();
        let seams = self.seams(distance);

        let origin = self.bounds().map_or(DVec3::ZERO, Bounds::center);
        let mut sums = vec![Sums::default(); of_faces.len()];
        for f in self.faces() {
            let vector = self.face_area_vector(f);
            let corner = self.point(self.start(HalfId(self.face_half[f.index()]))) - origin;
            let sum = &mut sums[of_faces[f.index()] as usize];
            sum.area += vector.length();
            sum.vector += vector;
            sum.moment += corner.dot(vector);
        }

        // Shells that are connected by seams form a group. Within it, some have to be turned so
        // that all look to the same side
        let shell = |h: HalfId| self.face(h).map_or(0, |f| of_faces[f.index()]);
        let mut neighbours: Vec<Vec<(u32, bool)>> = vec![Vec::new(); of_faces.len()];
        let mut is_seam = vec![false; self.halves.len() / 2];
        for Seam { sides, is_turned } in &seams {
            let [a, b] = sides.map(shell);
            neighbours[a as usize].push((b, *is_turned));
            neighbours[b as usize].push((a, *is_turned));
            sides.iter().for_each(|h| is_seam[h.edge().index()] = true);
        }
        let mut borders: Vec<Vec<EdgeId>> = vec![Vec::new(); of_faces.len()];
        let open = self.edges().filter(|&e| self.is_border(e));
        for e in open.filter(|e| !is_seam[e.index()]) {
            let side = e.halves().into_iter().find(|&h| self.face(h).is_some());
            borders[side.map_or(0, shell) as usize].push(e);
        }
        let mut sides: Vec<Option<bool>> = vec![None; of_faces.len()];
        let mut groups: Vec<Group> = Vec::new();
        for f in self.faces() {
            let first = of_faces[f.index()];
            if sides[first as usize].is_some() {
                continue;
            }
            sides[first as usize] = Some(false);
            let mut members = vec![first];
            let mut next = 0;
            while next < members.len() {
                let own = sides[members[next] as usize] == Some(true);
                for &(other, is_turned) in &neighbours[members[next] as usize] {
                    let side = &mut sides[other as usize];
                    if side.is_none() {
                        *side = Some(own != is_turned);
                        members.push(other);
                    }
                }
                next += 1;
            }
            let is_turned = |shell: u32| sides[shell as usize] == Some(true);
            let edges = members.iter().flat_map(|&s| borders[s as usize].iter());
            let edges: Vec<EdgeId> = edges.copied().collect();
            groups.push(self.group(&members, is_turned, &sums, edges, origin));
        }

        let mut inverted = vec![false; of_faces.len()];
        for (i, group) in groups.iter().enumerate() {
            let is_cavity = group.is_inside_out
                && group.edges.is_empty()
                && self.is_in_another(i, &groups, &of_faces);
            for &shell in &group.members {
                let is_turned = sides[shell as usize] == Some(true);
                inverted[shell as usize] = is_turned != (group.is_inside_out && !is_cavity);
            }
        }
        let holes = groups.iter().filter(|group| group.is_body);
        let holes = holes.flat_map(|group| group.edges.iter().copied());
        Shells {
            holes: holes.collect(),
            inverted: self
                .faces()
                .filter(|f| inverted[of_faces[f.index()] as usize])
                .collect(),
            of_faces,
            seams,
        }
    }

    /// Judges shells that are connected, as if some of them were turned.
    fn group(
        &self,
        members: &[u32],
        is_turned: impl Fn(u32) -> bool,
        sums: &[Sums],
        edges: Vec<EdgeId>,
        origin: DVec3,
    ) -> Group {
        let (mut all, mut turned) = (Sums::default(), 0.0);
        for &shell in members {
            let Sums {
                area,
                vector,
                moment,
            } = sums[shell as usize];
            let side = if is_turned(shell) { -1.0 } else { 1.0 };
            all.area += area;
            all.vector += vector * side;
            all.moment += moment * side;
            if is_turned(shell) {
                turned += area;
            }
        }
        let verts = edges.iter().flat_map(|&e| self.edge_verts(e));
        let center = Bounds::of(verts.map(|v| self.point(v) - origin));
        // As if the border was closed by a tent with its tip in the middle
        let volume =
            (all.moment - center.map_or(DVec3::ZERO, Bounds::center).dot(all.vector)) / 3.0;
        let is_body = all.vector.length() < ONE_SIDED * all.area;
        let is_noise = volume.abs() < 1e-9 * all.area.powf(1.5);
        Group {
            members: members.to_vec(),
            is_body,
            is_inside_out: match is_body && !is_noise {
                true => volume < 0.0,
                // Nothing says where the outside is, so the larger part decides
                false => turned > all.area / 2.0 * (1.0 + 1e-9),
            },
            edges,
        }
    }

    /// Whether a closed group is a cavity in a solid one.
    fn is_in_another(&self, group: usize, groups: &[Group], of_faces: &[u32]) -> bool {
        let face = groups[group].members[0];
        let point = self.point(self.start(HalfId(self.face_half[face as usize])));
        let others = groups.iter().enumerate();
        let mut others = others
            .filter(|(i, other)| *i != group && other.edges.is_empty() && !other.is_inside_out);
        others.any(|(_, other)| {
            let faces = self.faces();
            let faces = faces.filter(|f| other.members.contains(&of_faces[f.index()]));
            self.tree_of(faces).encloses(point)
        })
    }

    /// The triangles of some faces. Each has the index of its face.
    pub(crate) fn tree_of(&self, faces: impl Iterator<Item = FaceId>) -> Tree {
        let triangles = faces.flat_map(|f| {
            let triangles = self.triangulate(f).into_iter();
            triangles.map(move |corners| Triangle {
                points: corners.map(|h| self.point(self.start(h))),
                id: f.0,
            })
        });
        Tree::new(triangles.collect())
    }

    fn seams(&self, distance: f64) -> Vec<Seam> {
        let is_open = |h: &HalfId| self.face(h.twin()).is_none() && self.face(*h).is_some();
        let sides = self.edges().flat_map(EdgeId::halves).filter(is_open);
        let sides: Vec<HalfId> = sides.collect();
        let mut cells = Cells::new(distance);
        let mut places = vec![None; self.points.len()];
        let mut place = |v: VertId| {
            *places[v.index()].get_or_insert_with(|| {
                let point = self.point(v);
                let near = cells.near(point).next().map(|(other, _)| other);
                near.unwrap_or_else(|| {
                    cells.add(v.0, point);
                    v.0
                })
            })
        };
        let mut lines: Vec<(u32, u32, HalfId, bool)> = Vec::with_capacity(sides.len());
        for h in sides {
            let (a, b) = (place(self.start(h)), place(self.end(h)));
            if a != b {
                lines.push((a.min(b), a.max(b), h, a < b));
            }
        }
        lines.sort_unstable();
        let pairs = lines.chunk_by(|x, y| (x.0, x.1) == (y.0, y.1));
        // More than two cannot be joined to one surface
        let pairs = pairs.filter_map(|group| match group {
            [(_, _, a, forward), (_, _, b, other)] => Some(Seam {
                sides: [*a, *b],
                is_turned: forward == other,
            }),
            _ => None,
        });
        pairs.collect()
    }

    /// The vertices that lie on each other at a seam.
    pub(crate) fn seam_verts(&self, seam: &Seam) -> [[VertId; 2]; 2] {
        let [a, b] = seam.sides;
        match seam.is_turned {
            true => [[self.start(a), self.start(b)], [self.end(a), self.end(b)]],
            false => [[self.start(a), self.end(b)], [self.end(a), self.start(b)]],
        }
    }
}

/// Shells that are connected, or would be after joining seams.
struct Group {
    members: Vec<u32>,
    /// Borders that are not a part of a seam.
    edges: Vec<EdgeId>,
    /// Whether it encloses something, apart from holes.
    is_body: bool,
    /// Whether the first shell looks to the wrong side.
    is_inside_out: bool,
}
