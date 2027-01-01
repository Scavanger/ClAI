//! Booleans: joining solids, cutting them out of each other, and keeping what they share.
//!
//! Manifold calculates the shape from triangles. Each of them has the number of its section, a
//! flat part of an old face. Afterwards the triangles of a section are joined again, so that
//! faces have as few edges as possible, and everything finds back to its old face.

use super::draft::{Draft, DraftCorner, DraftFace, Place};
use super::join::root;
use super::{EditError, refuse};
use crate::append::Offsets;
use crate::filter::closest_on_line;
use crate::geometry::{Bounds, polygon_center};
use crate::id::{EdgeId, FaceId, HalfId, NONE, VertId};
use crate::mesh::Mesh;
use crate::primitives::{MAX_FACES, is_place_name};
use crate::select::{Element, Selection};
use glam::DVec3;
use manifold3d::{Manifold, MeshGL64, MeshGL64Options, OpType, triangulate_polygons};
use std::collections::{HashMap, HashSet};

/// How solids are combined.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Boolean {
    /// Everything that is inside at least one of them.
    Union,
    /// The first one without the others.
    Subtract,
    /// What all of them have in common.
    Intersect,
}

/// Coordinates that are closer are the same, relative to the size of all solids. Positions from
/// scripts often differ by rounding, and then faces that touch would not be recognised.
const FLUSH: f64 = 5e-7;

/// The same, relative to the size of the solid whose points are moved.
const FLUSH_SMALL: f64 = 1e-4;

/// Points of the result that are closer to an old one are the same, relative to the size.
const SAME: f64 = 1e-9;

/// Faces whose corners are closer to a plane count as flat, relative to their size.
const FLAT: f64 = 1e-4;

/// Points that are closer to a line are on it, relative to the size.
const STRAIGHT: f64 = 1e-7;

impl Mesh {
    /// Combines closed meshes. Faces that come from the others keep their tags in a union.
    /// Otherwise they get the tag `cut` in place of names such as `top`, which would mix with
    /// those of this mesh. Returns these faces for each of the others.
    pub fn boolean(
        &mut self,
        others: &[Mesh],
        operation: Boolean,
    ) -> Result<Vec<Selection>, EditError> {
        self.atomic(|mesh, before| {
            let solids = Solids::new(before, others, operation)?;
            let mut result = solids.combine(operation)?;
            let pieces = Pieces::new(&solids, &mut result);
            if pieces.loops.iter().filter(|line| !line.is_empty()).count() as u64 > MAX_FACES {
                return refuse(format!("this would create more than {MAX_FACES} faces"));
            }
            let (draft, places) = pieces.draft(&solids, &result);
            let likes: Vec<FaceId> = draft.faces.iter().map(|face| face.like).collect();
            let drafted = draft.build_loosely()?;
            *mesh = drafted.mesh;
            if !mesh.is_closed() {
                return refuse(
                    "the result would not be closed, move or scale one of the objects a little",
                );
            }
            for (v, place) in places {
                mesh.blend_vert(v, &solids.whole, &place);
            }
            let mut added = vec![Vec::new(); others.len()];
            for (like, f) in likes.iter().zip(&drafted.faces) {
                let next = solids.starts.partition_point(|s| s.faces <= like.index());
                if let (Some(other), Some(f)) = (next.checked_sub(2), f) {
                    added[other].push(*f);
                }
            }
            let added = added.into_iter();
            Ok(added
                .map(|faces| Selection::of_faces(mesh, faces))
                .collect())
        })
    }

    /// Gives a new vertex the attributes of a place in another mesh, and the tags that all
    /// corners around it have.
    fn blend_vert(&mut self, v: VertId, source: &Mesh, place: &Place) {
        if !self.has_vert(v) {
            return;
        }
        let from = place.corners.map(|h| source.start(h).index());
        self.vert_attrs
            .blend_from(&source.vert_attrs, from, place.parts, v.index());
        let around = from
            .iter()
            .zip(place.parts)
            .filter(|(_, part)| *part > 1e-6);
        let mut tags = around.map(|(&i, _)| source.vert_tags[i]);
        let first = tags.next().unwrap_or(0);
        self.vert_tags[v.index()] = tags.fold(first, |a, b| self.tag_sets.common(a, b));
    }

    /// The corner of a face that is closest to a point, and its distance.
    fn nearest_corner(&self, f: FaceId, point: DVec3) -> (HalfId, f64) {
        let corners = self.face_halves(f);
        let corners = corners.map(|h| (h, self.point(self.start(h)).distance_squared(point)));
        let nearest = corners.min_by(|a, b| a.1.total_cmp(&b.1));
        nearest.map_or((HalfId(self.face_half[f.index()]), f64::INFINITY), |n| {
            (n.0, n.1.sqrt())
        })
    }

    /// The edge of a face that contains a line.
    fn edge_along(&self, f: FaceId, [a, b]: [DVec3; 2], slack: f64) -> Option<EdgeId> {
        let distance = |h: HalfId| {
            let [start, end] = [self.start(h), self.end(h)].map(|v| self.point(v));
            let away = |p: DVec3| closest_on_line(p, start, end).distance(p);
            away(a).max(away(b))
        };
        let edges = self.face_halves(f).map(|h| (distance(h), h.edge()));
        let edges = edges.filter(|(distance, _)| *distance <= slack);
        edges.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, e)| e)
    }
}

/// The coordinates of points on each axis, in ascending order.
#[derive(Default)]
struct Levels([Vec<f64>; 3]);

impl Levels {
    fn add(&mut self, mesh: &Mesh) {
        for (axis, levels) in self.0.iter_mut().enumerate() {
            levels.extend(mesh.verts().map(|v| mesh.point(v)[axis]));
            levels.sort_unstable_by(f64::total_cmp);
            levels.dedup();
        }
    }

    /// Moves points that are almost at the same height as others exactly there.
    fn snap(&self, mesh: &mut Mesh, slack: f64) {
        for point in &mut mesh.points {
            for (axis, levels) in self.0.iter().enumerate() {
                let value = point[axis];
                let at = levels.partition_point(|&level| level < value);
                let close = levels[at.saturating_sub(1)..levels.len().min(at + 1)].iter();
                let close = close.min_by(|a, b| (*a - value).abs().total_cmp(&(*b - value).abs()));
                if let Some(&level) = close.filter(|&&level| (level - value).abs() <= slack) {
                    point[axis] = level;
                }
            }
        }
    }
}

/// All meshes in one. What is subtracted is inside out, as its faces are in the result.
struct Solids {
    whole: Mesh,
    /// Where the elements of each of them start.
    starts: Vec<Offsets>,
    /// The face that each section belongs to. Those of a face follow each other.
    sections: Vec<FaceId>,
    /// Corners and section of each triangle.
    triangles: Vec<([VertId; 3], u32)>,
    size: f64,
}

/// The triangles that Manifold returns.
struct Triangles {
    points: Vec<DVec3>,
    /// Index of the point where each side starts. Three belong to a triangle.
    starts: Vec<u32>,
    /// The same side of the neighbour, `NONE` if it is not clear.
    twins: Vec<u32>,
    sections: Vec<u32>,
}

fn size(mesh: &Mesh) -> f64 {
    mesh.bounds().map_or(0.0, |bounds| bounds.size().length())
}

impl Solids {
    fn new(first: &Mesh, others: &[Mesh], operation: Boolean) -> Result<Self, EditError> {
        if !first.is_closed() || !others.iter().all(Mesh::is_closed) {
            return refuse("only closed meshes can be combined");
        }
        let bounds = others.iter().filter_map(Mesh::bounds);
        let bounds = bounds.chain(first.bounds()).reduce(Bounds::union);
        let whole_size = bounds.map_or(0.0, |bounds| bounds.size().length());
        let mut levels = Levels::default();
        levels.add(first);
        let mut whole = first.clone();
        let mut starts = vec![Offsets { verts: 0, faces: 0 }];
        for other in others {
            let mut other = other.clone();
            let slack = (FLUSH * whole_size).min(FLUSH_SMALL * size(&other));
            levels.snap(&mut other, slack);
            levels.add(&other);
            if operation != Boolean::Union {
                other.mark_as_cut();
            }
            if operation == Boolean::Subtract {
                other.flip();
            }
            let Some(start) = whole.append(&other) else {
                return refuse("the objects have too many faces");
            };
            starts.push(start);
        }

        let (mut sections, mut triangles) = (Vec::new(), Vec::new());
        for f in whole.faces() {
            let is_flat = whole.unevenness(f) <= FLAT;
            for (i, triangle) in whole.triangulate(f).into_iter().enumerate() {
                if i == 0 || !is_flat {
                    sections.push(f);
                }
                let corners = triangle.map(|h| whole.start(h));
                triangles.push((corners, sections.len() as u32 - 1));
            }
        }
        Ok(Self {
            whole,
            starts,
            sections,
            triangles,
            size: whole_size,
        })
    }

    /// The face that a triangle of the result is a part of.
    fn face(&self, result: &Triangles, triangle: u32) -> FaceId {
        self.sections[result.sections[triangle as usize] as usize]
    }

    fn combine(&self, operation: Boolean) -> Result<Triangles, EditError> {
        let failed = |error: manifold3d::CsgError| {
            EditError::Refused(format!("the objects cannot be combined: {error}"))
        };
        let mut solids = Vec::with_capacity(self.starts.len());
        let mut rest = &self.triangles[..];
        for (i, start) in self.starts.iter().enumerate() {
            let next = self.starts.get(i + 1);
            let end = next.map_or(self.whole.points.len(), |next| next.verts);
            // The triangles are in the order of the faces
            let count = rest.partition_point(|(corners, _)| corners[0].index() < end);
            let (own, others) = rest.split_at(count);
            rest = others;
            let points = &self.whole.points[start.verts..end];
            let points: Vec<f64> = points.iter().flat_map(|p| p.to_array()).collect();
            // Manifold needs all solids the right way round
            let is_reversed = operation == Boolean::Subtract && i > 0;
            let corners = own.iter().flat_map(|&([a, b, c], _)| match is_reversed {
                true => [a, c, b],
                false => [a, b, c],
            });
            let corners: Vec<u64> = corners.map(|v| (v.index() - start.verts) as u64).collect();
            let sections: Vec<u64> = own.iter().map(|(_, section)| u64::from(*section)).collect();
            let options = MeshGL64Options::new().face_id(&sections);
            let mesh = MeshGL64::new_with_options(&points, 3, &corners, options).map_err(failed)?;
            solids.push(Manifold::from_meshgl64(&mesh).map_err(failed)?);
        }
        let is_common = operation == Boolean::Intersect;
        let operation = match operation {
            Boolean::Union => OpType::Add,
            Boolean::Subtract => OpType::Subtract,
            Boolean::Intersect => OpType::Intersect,
        };
        let result = Manifold::batch_boolean(&solids, operation);
        result.status().map_err(failed)?;
        if result.is_empty() {
            return refuse(match is_common {
                true => "nothing would remain, the objects have nothing in common",
                false => "nothing would remain",
            });
        }
        let mesh = result.to_meshgl64();
        let points = mesh.vert_properties();
        let points = points.chunks_exact(mesh.num_prop());
        let starts: Vec<u32> = mesh.tri_verts().iter().map(|&v| v as u32).collect();
        Ok(Triangles {
            points: points.map(|p| DVec3::new(p[0], p[1], p[2])).collect(),
            twins: twins(&starts),
            starts,
            sections: mesh
                .face_id()
                .iter()
                .map(|&section| section as u32)
                .collect(),
        })
    }
}

/// Triangles of one group that are connected.
struct Region {
    /// The sides around it and around its holes.
    outlines: Vec<Vec<u32>>,
    triangles: Vec<u32>,
}

impl Triangles {
    fn point(&self, side: u32) -> DVec3 {
        self.points[self.starts[side as usize] as usize]
    }

    /// Removes new points on a straight line between two groups, which remain where triangles
    /// ended that do not exist any more. Returns whether there were any.
    fn straighten(&mut self, groups: &mut Vec<u32>, old: &[Option<VertId>], slack: f64) -> bool {
        let regions = self.regions(groups);
        let start = |side: u32| self.starts[side as usize] as usize;
        let mut uses = vec![0u32; self.points.len()];
        let mut is_needed: Vec<bool> = old.iter().map(Option::is_some).collect();
        for line in regions.iter().flat_map(|region| &region.outlines) {
            for (i, &side) in line.iter().enumerate() {
                let n = line.len();
                let [before, after] = [line[(i + n - 1) % n], line[(i + 1) % n]];
                let [before, after] = [before, after].map(|side| self.point(side));
                uses[start(side)] += 1;
                is_needed[start(side)] |= !is_between(self.point(side), before, after, slack);
            }
        }
        for (is_needed, uses) in is_needed.iter_mut().zip(uses) {
            *is_needed |= uses != 2;
        }

        // Points that turn out to be needed change the regions next to them as well
        let mut filled: Vec<Option<Vec<[u32; 3]>>> = vec![None; regions.len()];
        let mut waiting: Vec<usize> = (0..regions.len()).collect();
        while let Some(next) = waiting.pop() {
            let region = &regions[next];
            let sides = region.outlines.iter().flatten();
            let removed = sides.map(|&side| start(side)).filter(|&i| !is_needed[i]);
            let removed: HashSet<usize> = removed.collect();
            filled[next] = match removed.is_empty() {
                true => None,
                false => self.fill(region, &is_needed, slack),
            };
            if removed.is_empty() || filled[next].is_some() {
                continue;
            }
            removed.iter().for_each(|&i| is_needed[i] = true);
            let is_changed = |region: &Region| {
                let mut sides = region.outlines.iter().flatten();
                sides.any(|&side| removed.contains(&start(side)))
            };
            waiting.extend((0..regions.len()).filter(|&i| is_changed(&regions[i])));
        }
        if filled.iter().all(Option::is_none) {
            return false;
        }

        let (mut starts, mut sections, mut new_groups) = (Vec::new(), Vec::new(), Vec::new());
        for (region, filled) in regions.iter().zip(filled) {
            let first = region.triangles[0] as usize;
            match filled {
                Some(triangles) => {
                    starts.extend(triangles.iter().flatten());
                    sections.resize(starts.len() / 3, self.sections[first]);
                }
                None => {
                    for &triangle in &region.triangles {
                        let first = 3 * triangle as usize;
                        starts.extend(&self.starts[first..first + 3]);
                        sections.push(self.sections[triangle as usize]);
                    }
                }
            }
            new_groups.resize(sections.len(), groups[first]);
        }
        self.twins = twins(&starts);
        self.starts = starts;
        self.sections = sections;
        *groups = new_groups;
        true
    }

    /// The connected triangles of each group with the lines around them.
    fn regions(&self, groups: &[u32]) -> Vec<Region> {
        let inner = |side: u32| {
            let twin = Some(self.twins[side as usize]).filter(|&twin| twin != NONE);
            twin.filter(|twin| groups[side as usize / 3] == groups[*twin as usize / 3])
        };
        let count = self.sections.len() as u32;
        let mut region_of = vec![NONE; count as usize];
        let mut regions: Vec<Region> = Vec::new();
        for first in 0..count {
            if region_of[first as usize] != NONE {
                continue;
            }
            let index = regions.len() as u32;
            region_of[first as usize] = index;
            let mut triangles = vec![first];
            let mut next = 0;
            while next < triangles.len() {
                let triangle = triangles[next];
                for twin in (3 * triangle..3 * triangle + 3).filter_map(inner) {
                    if region_of[twin as usize / 3] == NONE {
                        region_of[twin as usize / 3] = index;
                        triangles.push(twin / 3);
                    }
                }
                next += 1;
            }
            regions.push(Region {
                outlines: Vec::new(),
                triangles,
            });
        }
        let mut is_seen = vec![false; self.starts.len()];
        for first in 0..self.starts.len() as u32 {
            if is_seen[first as usize] || inner(first).is_some() {
                continue;
            }
            let mut line = Vec::new();
            let mut side = first;
            while !is_seen[side as usize] {
                is_seen[side as usize] = true;
                line.push(side);
                side = next_side(side);
                while let Some(twin) = inner(side) {
                    side = next_side(twin);
                }
            }
            regions[region_of[first as usize / 3] as usize]
                .outlines
                .push(line);
        }
        regions
    }

    /// Divides a region into new triangles between the points that are needed. `None` if they
    /// would not have the same shape.
    fn fill(&self, region: &Region, is_needed: &[bool], slack: f64) -> Option<Vec<[u32; 3]>> {
        let point = |index: u32| self.points[index as usize];
        let area = |[a, b, c]: [u32; 3]| {
            let [a, b, c] = [a, b, c].map(point);
            (b - a).cross(c - a) / 2.0
        };
        let corners = |triangle: u32| [0, 1, 2].map(|i| self.starts[(3 * triangle + i) as usize]);
        let triangles = region.triangles.iter();
        let whole: DVec3 = triangles.map(|&triangle| area(corners(triangle))).sum();
        let normal = whole.try_normalize()?;
        let right = normal.any_orthonormal_vector();
        let up = normal.cross(right);

        let mut lines: Vec<Vec<u32>> = Vec::with_capacity(region.outlines.len());
        let mut length = 0.0;
        for outline in &region.outlines {
            let points = outline.iter().map(|&side| self.starts[side as usize]);
            let mut points: Vec<u32> = points.collect();
            let first = points.iter().position(|&i| is_needed[i as usize])?;
            points.rotate_left(first);
            let needed = points.iter().copied();
            let needed: Vec<u32> = needed.filter(|&i| is_needed[i as usize]).collect();
            if needed.len() < 3 {
                return None;
            }
            let mut ends = needed.iter().zip(needed.iter().cycle().skip(1));
            let mut line = ends.next();
            for &i in &points[1..] {
                let (&a, &b) = line?;
                if is_needed[i as usize] {
                    line = ends.next();
                } else if !is_between(point(i), point(a), point(b), slack) {
                    return None;
                }
            }
            let ends = needed.iter().zip(needed.iter().cycle().skip(1));
            length += ends
                .map(|(&a, &b)| point(a).distance(point(b)))
                .sum::<f64>();
            lines.push(needed);
        }
        let origin = point(lines[0][0]);
        let flatten = |&i: &u32| [(point(i) - origin).dot(right), (point(i) - origin).dot(up)];
        let flat: Vec<Vec<[f64; 2]>> = lines
            .iter()
            .map(|line| line.iter().map(flatten).collect())
            .collect();
        let filled = triangulate_polygons(&flat, SAME * slack)?;
        let all = lines.concat();
        let filled: Vec<[u32; 3]> = filled
            .iter()
            .map(|triangle| triangle.map(|i| all[i as usize]))
            .collect();
        let covered: f64 = filled.iter().map(|&t| area(t).length()).sum();
        let is_same = filled.len() + 4 == all.len() + 2 * lines.len()
            && filled.iter().all(|&t| area(t).dot(normal) > 0.0)
            && (covered - whole.length()).abs() <= 10.0 * length * slack;
        is_same.then_some(filled)
    }
}

/// Whether a point is on the line between two others.
fn is_between(point: DVec3, a: DVec3, b: DVec3, slack: f64) -> bool {
    closest_on_line(point, a, b).distance(point) <= slack
}

fn next_side(side: u32) -> u32 {
    if side % 3 == 2 { side - 2 } else { side + 1 }
}

fn twins(starts: &[u32]) -> Vec<u32> {
    let ends = |side: u32| [side, next_side(side)].map(|side| starts[side as usize]);
    let mut sides: HashMap<[u32; 2], u32> = HashMap::with_capacity(starts.len());
    for side in 0..starts.len() as u32 {
        // Two sides with the same direction cannot be told apart
        sides
            .entry(ends(side))
            .and_modify(|other| *other = NONE)
            .or_insert(side);
    }
    let twin = |side: u32| {
        let [a, b] = ends(side);
        let is_clear = sides.get(&[a, b]) == Some(&side);
        let twin = sides.get(&[b, a]).copied().filter(|_| is_clear);
        twin.unwrap_or(NONE)
    };
    (0..starts.len() as u32).map(twin).collect()
}

impl Mesh {
    /// Replaces tags that say where a face is on its shape.
    fn mark_as_cut(&mut self) {
        let all = self.select_all(Element::Face);
        let tags = self.tag_counts(Element::Face).into_iter();
        let places = tags.map(|(tag, _)| tag).filter(|tag| is_place_name(tag));
        let places: Vec<String> = places.map(str::to_owned).collect();
        // The selection fits, and the names are valid
        for tag in places {
            let _ = self.remove_tag(&all, &tag);
        }
        let _ = self.add_tag(&all, "cut");
    }

    /// Where a point is in a face.
    fn place(&self, triangles: &[[HalfId; 3]], point: DVec3) -> Place {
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

/// The faces of the result.
struct Pieces {
    /// The sides around each of them, by its first triangle. Empty for all other triangles.
    loops: Vec<Vec<u32>>,
    /// The corner of the old face that is in the place where a side starts.
    corners: Vec<Option<HalfId>>,
    /// The old vertex in the place of each point.
    verts: Vec<Option<VertId>>,
}

impl Pieces {
    fn new(solids: &Solids, result: &mut Triangles) -> Self {
        let mut pieces = Self::find_old(solids, result);
        let mut groups = pieces.groups(solids, result);
        if result.straighten(&mut groups, &pieces.verts, STRAIGHT * solids.size) {
            pieces = Self::find_old(solids, result);
        }
        pieces.join(result, &groups);
        pieces.rotate(solids, result);
        pieces
    }

    /// Single triangles, and the old corners and vertices in the place of theirs.
    fn find_old(solids: &Solids, result: &Triangles) -> Self {
        let whole = &solids.whole;
        let slack = SAME * solids.size;
        let corner = |side: u32| {
            let point = result.point(side);
            let (corner, distance) = whole.nearest_corner(solids.face(result, side / 3), point);
            (distance <= slack).then_some(corner)
        };
        let corners: Vec<Option<HalfId>> = (0..result.starts.len() as u32).map(corner).collect();
        let mut verts: Vec<Option<VertId>> = vec![None; result.points.len()];
        for (&point, corner) in result.starts.iter().zip(&corners) {
            if let Some(corner) = corner {
                let (vert, old) = (&mut verts[point as usize], whole.start(*corner));
                *vert = Some(vert.map_or(old, |vert| vert.min(old)));
            }
        }
        Self {
            loops: (0..result.sections.len() as u32)
                .map(|triangle| (3 * triangle..3 * triangle + 3).collect())
                .collect(),
            corners,
            verts,
        }
    }

    /// Which triangles belong together. Bent faces are divided along the edges of their
    /// triangles, unless nothing has changed in them.
    fn groups(&self, solids: &Solids, result: &Triangles) -> Vec<u32> {
        let mut is_whole = vec![0u32; solids.sections.len()];
        for (triangle, &section) in result.sections.iter().enumerate() {
            let corners = &self.corners[3 * triangle..3 * triangle + 3];
            // A second triangle or a new corner makes it larger than one
            is_whole[section as usize] += match corners.iter().all(Option::is_some) {
                true => 1,
                false => 2,
            };
        }
        let mut group = Vec::with_capacity(solids.sections.len());
        let sections: Vec<u32> = (0..solids.sections.len() as u32).collect();
        for face in
            sections.chunk_by(|&a, &b| solids.sections[a as usize] == solids.sections[b as usize])
        {
            let is_same = face.iter().all(|&section| is_whole[section as usize] == 1);
            group.extend(
                face.iter()
                    .map(|&section| if is_same { face[0] } else { section }),
            );
        }
        let sections = result.sections.iter();
        sections.map(|&section| group[section as usize]).collect()
    }

    /// Joins the triangles of each group to as few faces as possible. Faces cannot have holes,
    /// so some edges remain around them. These are the shortest ones.
    fn join(&mut self, result: &Triangles, groups: &[u32]) {
        let length = |side: u32| {
            result
                .point(side)
                .distance_squared(result.point(next_side(side)))
        };
        let group = |side: u32| groups[side as usize / 3];
        let sides = (0..result.starts.len() as u32).filter(|&side| {
            let twin = result.twins[side as usize];
            twin != NONE && side < twin && group(side) == group(twin)
        });
        let mut sides: Vec<(f64, u32)> = sides.map(|side| (length(side), side)).collect();
        sides.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));

        let mut roots: Vec<u32> = (0..groups.len() as u32).collect();
        // The last attempt in which a point was part of the first face
        let mut seen = vec![NONE; result.points.len()];
        for (attempt, (_, side)) in sides.into_iter().enumerate() {
            let pair = [side, result.twins[side as usize]].map(|side| root(&mut roots, side / 3));
            let [a, b] = pair;
            if a == b {
                continue;
            }
            let mut is_shared = [(a, b), (b, a)].map(|(own, other)| {
                let sides = self.loops[own as usize].iter();
                let twins = sides.map(|&side| result.twins[side as usize]);
                twins
                    .map(|twin| twin != NONE && root(&mut roots, twin / 3) == other)
                    .collect::<Vec<bool>>()
            });
            let count = is_shared[0].iter().filter(|shared| **shared).count();
            let start = |side: &u32| result.starts[*side as usize] as usize;
            for side in &self.loops[a as usize] {
                seen[start(side)] = attempt as u32;
            }
            let others = self.loops[b as usize].iter();
            let touching = others.filter(|side| seen[start(side)] == attempt as u32);
            // They must touch along one line only, otherwise the result has a hole
            if touching.count() != count + 1 {
                continue;
            }
            let mut joined = Vec::new();
            for (piece, is_shared) in pair.into_iter().zip(&mut is_shared) {
                let mut line = std::mem::take(&mut self.loops[piece as usize]);
                let n = line.len();
                let first = (0..n).find(|&i| !is_shared[i] && is_shared[(i + n - 1) % n]);
                line.rotate_left(first.unwrap_or(0));
                line.truncate(n - count);
                joined.append(&mut line);
            }
            roots[a.max(b) as usize] = a.min(b);
            self.loops[a.min(b) as usize] = joined;
        }
    }

    /// Lets each face start at the same corner as before if it still has it.
    fn rotate(&mut self, solids: &Solids, result: &Triangles) {
        for (i, line) in self.loops.iter_mut().enumerate() {
            if line.is_empty() {
                continue;
            }
            let f = solids.face(result, i as u32);
            let first = Some(HalfId(solids.whole.face_half[f.index()]));
            let first = line
                .iter()
                .position(|&side| self.corners[side as usize] == first);
            line.rotate_left(first.unwrap_or(0));
        }
    }

    /// Describes the new mesh, and where its new vertices are in the old ones.
    fn draft<'a>(
        &self,
        solids: &'a Solids,
        result: &Triangles,
    ) -> (Draft<'a>, Vec<(VertId, Place)>) {
        let whole = &solids.whole;
        let point = |side: u32| result.point(side);
        // Attributes between corners take time and are rarely needed
        let has_places = !whole.corner_attrs.has_no_layers()
            || !whole.vert_attrs.has_no_layers()
            || whole.vert_tags.iter().any(|&tags| tags != 0);
        let mut draft = Draft::new(whole);
        draft.faces.clear();

        // The largest piece of a face keeps its index
        let mut largest: HashMap<FaceId, (f64, usize)> = HashMap::new();
        for (i, line) in self
            .loops
            .iter()
            .enumerate()
            .filter(|(_, line)| !line.is_empty())
        {
            let points: Vec<DVec3> = line.iter().map(|&side| point(side)).collect();
            let area = polygon_center(&points).0.length();
            let best = largest
                .entry(solids.face(result, i as u32))
                .or_insert((area, i));
            if area > best.0 {
                *best = (area, i);
            }
        }

        let mut is_taken = vec![false; whole.points.len()];
        let mut vert_of = vec![NONE; result.points.len()];
        let mut vert_places = Vec::new();
        let mut triangles: HashMap<FaceId, Vec<[HalfId; 3]>> = HashMap::new();
        for (i, line) in self
            .loops
            .iter()
            .enumerate()
            .filter(|(_, line)| !line.is_empty())
        {
            let f = solids.face(result, i as u32);
            let mut corners = Vec::with_capacity(line.len());
            for (k, &side) in line.iter().enumerate() {
                let next = line[(k + 1) % line.len()];
                let corner = self.corners[side as usize];
                let like = corner.unwrap_or_else(|| whole.nearest_corner(f, point(side)).0);
                let place = (corner.is_none() && has_places).then(|| {
                    let triangles = triangles.entry(f).or_insert_with(|| whole.triangulate(f));
                    whole.place(triangles, point(side))
                });
                let index = result.starts[side as usize] as usize;
                if vert_of[index] == NONE {
                    vert_of[index] = match self.verts[index] {
                        Some(old) if !is_taken[old.index()] => {
                            is_taken[old.index()] = true;
                            old.0
                        }
                        // Two surfaces that only touch there
                        Some(old) => draft.point(whole.point(old), old),
                        None => {
                            let vert = draft.point(point(side), whole.start(like));
                            vert_places.extend(place.map(|place| (VertId(vert), place)));
                            vert
                        }
                    };
                }
                let vert = vert_of[index];
                if let Some(place) = place {
                    draft.places.insert((f, vert), place);
                }
                let is_old =
                    corner.is_some_and(|h| Some(whole.next(h)) == self.corners[next as usize]);
                let edge = match corner.filter(|_| is_old) {
                    Some(h) => Some(h.edge()),
                    None => {
                        let slack = 10.0 * SAME * solids.size;
                        whole.edge_along(f, [point(side), point(next)], slack)
                    }
                };
                corners.push(DraftCorner { vert, like, edge });
            }
            draft.faces.push(DraftFace {
                id: (largest.get(&f).is_some_and(|best| best.1 == i)).then_some(f),
                is_part: true,
                like: f,
                tags: whole.face_tags[f.index()],
                surface: whole.face_surfaces[f.index()],
                corners,
            });
        }
        (draft, vert_places)
    }
}
