//! Finding faults of a mesh that an engine or an image would show.
//!
//! Usual models must not cause any findings, because agents pay for each of them. What can be
//! right or wrong, such as faces with many corners, is only reported on request.

use crate::attr::{LOOK, SMOOTH};
use crate::geometry::Bounds;
use crate::id::{EdgeId, FaceId, NONE, VertId};
use crate::mesh::Mesh;
use crate::select::Selection;
use crate::tree::{common_area, crossing};
use glam::DVec3;
use std::collections::BTreeMap;

/// What can be wrong with a mesh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fault {
    /// Vertices without faces.
    Loose,
    /// Border edges that lie on each other without being connected.
    Seam,
    /// Borders through which one sees the inside of a body, and the number of holes.
    Hole(usize),
    /// Faces that look inwards.
    Inverted,
    /// Faces without an area.
    Degenerate,
    /// Faces that cover others in the same plane.
    Double,
    /// Faces of one surface that pass through each other.
    Crossing,
    /// Faces whose corners are not in one plane, so that programs show them differently.
    Bent,
    /// Edges of round sides that look hard. It has the largest angle at them in degrees. Only on
    /// request, because small parts often have few sides.
    Faceted(f64),
    /// Faces whose normals have little to do with their direction.
    Shading,
    /// Triangles like needles on a smooth surface.
    Sliver,
    /// Vertices on a smooth surface where faces of very different width meet.
    Pole,
    /// Faces with more than four corners. Only on request.
    Ngon,
}

/// A fault and where it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub fault: Fault,
    pub part: Selection,
}

/// Borders that are closer are in the same place, relative to the size of the mesh.
pub(crate) const SAME_PLACE: f64 = 1e-5;
/// Edges that are shorter have no length, relative to the size of the mesh.
pub(crate) const NO_LENGTH: f64 = 1e-7;
/// Faces that are narrower on average have no area, relative to the size of the mesh.
const NO_WIDTH: f64 = 1e-6;
/// Distance of a corner from the plane of a face with many corners, relative to its size.
const BENT: f64 = 0.01;
/// Angle between the two halves of a quad in degrees.
const FOLDED: f64 = 45.0;
/// Angle between a normal and its face in degrees.
const WRONG_NORMAL: f64 = 50.0;
/// Height of a needle relative to its length.
const NEEDLE: f64 = 0.01;
/// Part of the faces that may be needles, or of the area that may have strange normals.
const MANY: f64 = 0.005;
/// What is smaller cannot be seen, relative to the size of the mesh.
const VISIBLE: f64 = 0.002;
/// Side length of a visible square in which two faces lie on each other, relative to the size
/// of the mesh.
const VISIBLE_SQUARE: f64 = 0.01;
/// Edges at a vertex that are still usual.
const USUAL_EDGES: usize = 6;
/// Ratio between the angles at a vertex from which on its surface looks dented.
const UNEVEN: f64 = 4.0;
/// Comparing all faces of larger meshes with each other would take too long.
const MAX_COMPARED: usize = 200_000;

impl Mesh {
    /// Searches for faults. Strict also reports what is only a problem in some cases: round
    /// sides with few faces, faces with many corners, single needles and every vertex with many
    /// edges.
    pub fn lint(&self, strict: bool) -> Vec<Finding> {
        let Some(bounds) = self.bounds() else {
            return Vec::new();
        };
        let size = bounds.size().length();
        let mut findings = Vec::new();
        let mut add = |fault: Fault, part: Selection| {
            if self.count(&part).is_ok_and(|count| count > 0) {
                findings.push(Finding { fault, part });
            }
        };
        let faces = |faces: Vec<FaceId>| Selection::of_faces(self, faces);
        let edges = |edges: Vec<EdgeId>| Selection::of_edges(self, edges);
        let verts = |verts: Vec<VertId>| Selection::of_verts(self, verts);

        let shells = self.shells(SAME_PLACE * size);
        add(Fault::Loose, verts(self.loose_verts()));
        let seams = shells.seams.iter().flat_map(|seam| seam.sides);
        add(Fault::Seam, edges(seams.map(|h| h.edge()).collect()));
        let holes = self.count_loops(&shells.holes);
        add(Fault::Hole(holes), edges(shells.holes.clone()));
        add(Fault::Inverted, faces(shells.inverted.clone()));
        let degenerate = self.degenerate_faces(size);
        add(Fault::Degenerate, faces(degenerate.clone()));
        let [double, crossing] = self.colliding_faces(&shells.of_faces, bounds);
        add(Fault::Double, faces(double));
        add(Fault::Crossing, faces(crossing));
        add(Fault::Bent, faces(self.bent_faces(size)));
        if strict {
            let (round, angle) = self.faceted_edges();
            add(Fault::Faceted(angle), edges(round));
        }
        add(Fault::Shading, faces(self.badly_shaded_faces()));
        let slivers = self.slivers(strict, &degenerate);
        if strict || slivers.len() as f64 > MANY * self.face_count() as f64 {
            add(Fault::Sliver, faces(slivers));
        }
        add(Fault::Pole, verts(self.poles(strict)));
        if strict {
            let has_many = |&f: &FaceId| self.face_halves(f).count() > 4;
            add(Fault::Ngon, faces(self.faces().filter(has_many).collect()));
        }
        findings
    }

    pub(crate) fn loose_verts(&self) -> Vec<VertId> {
        let verts = self.verts();
        verts
            .filter(|v| self.vert_half[v.index()] == NONE)
            .collect()
    }

    /// Number of connected lines that edges form.
    fn count_loops(&self, edges: &[EdgeId]) -> usize {
        let mut roots: Vec<u32> = (0..self.points.len() as u32).collect();
        let mut is_used = vec![false; self.points.len()];
        for &e in edges {
            let [a, b] = self.edge_verts(e);
            (is_used[a.index()], is_used[b.index()]) = (true, true);
            let [a, b] = [a, b].map(|v| crate::edit::root(&mut roots, v.0));
            roots[a.max(b) as usize] = a.min(b);
        }
        let verts = 0..roots.len();
        verts
            .filter(|&v| is_used[v] && roots[v] == v as u32)
            .count()
    }

    /// Faces that are not wider than rounding errors.
    pub(crate) fn degenerate_faces(&self, size: f64) -> Vec<FaceId> {
        let is_degenerate = |&f: &FaceId| {
            let lengths = || self.face_halves(f).map(|h| self.edge_length(h.edge()));
            let around: f64 = lengths().sum();
            lengths().any(|length| length <= NO_LENGTH * size)
                || 2.0 * self.face_area(f) <= NO_WIDTH * size * around
        };
        self.faces().filter(is_degenerate).collect()
    }

    /// Faces that lie on others, and those that pass through others of the same surface.
    fn colliding_faces(&self, shells: &[u32], bounds: Bounds) -> [Vec<FaceId>; 2] {
        let mut crossings = Vec::new();
        // The pairs of faces and the common area for each pair of shells
        let mut covers: BTreeMap<[u32; 2], (f64, Vec<FaceId>)> = BTreeMap::new();
        if self.face_count() > MAX_COMPARED {
            return [Vec::new(), crossings];
        }
        let size = bounds.size().length();
        let slack = SAME_PLACE * size;
        // Nobody sees on what an object stands
        let is_below = |points: &[DVec3; 3]| points.iter().all(|p| p.y <= bounds.min.y + slack);
        let area = |[a, b, c]: &[DVec3; 3]| (b - a).cross(c - a).length() / 2.0;
        self.tree_of(self.faces()).own_pairs(|a, b| {
            if a.id == b.id {
                return true;
            }
            let pair = [a.id, b.id].map(FaceId);
            let common = common_area(&a.points, &b.points, slack);
            let smaller = area(&a.points).min(area(&b.points));
            let own = pair.map(|f| shells[f.index()]);
            if common > 1e-3 * smaller && !is_below(&a.points) {
                let pairs = covers.entry([own[0].min(own[1]), own[0].max(own[1])]);
                let (area, faces) = pairs.or_default();
                *area += common;
                faces.extend(pair);
            }
            let shared = a.points.iter().filter(|p| b.points.contains(p)).count();
            if shared < 2 && own[0] == own[1] && crossing(&a.points, &b.points, slack).is_some() {
                crossings.extend(pair);
            }
            true
        });
        let least = (VISIBLE_SQUARE * size).powi(2);
        let covers = covers.into_values().filter(|(area, _)| *area > least);
        [covers.flat_map(|(_, faces)| faces).collect(), crossings]
    }

    /// Faces that are not flat, unless nobody can see it in a mesh of this size.
    pub(crate) fn bent_faces(&self, size: f64) -> Vec<FaceId> {
        let is_bent = |&f: &FaceId| match self.face_halves(f).count() {
            0..=3 => false,
            4 => {
                let halves = self.triangulate(f).into_iter().map(|corners| {
                    let [a, b, c] = corners.map(|h| self.point(self.start(h)));
                    (b - a).cross(c - a)
                });
                // The angle is not a number if one of them has no area
                match halves.collect::<Vec<DVec3>>()[..] {
                    [a, b] => a.angle_between(b).to_degrees() > FOLDED,
                    _ => false,
                }
            }
            _ => self.unevenness(f) > BENT,
        };
        let is_visible = |&f: &FaceId| {
            let (center, normal) = (self.face_center(f), self.face_normal(f));
            let mut points = self.face_verts(f).map(|v| self.point(v) - center);
            points.any(|p| p.dot(normal).abs() > VISIBLE * size)
        };
        let bent = self.faces().filter(is_bent);
        bent.filter(is_visible).collect()
    }

    /// Edges within a round surface that look hard although nobody has asked for it, and the
    /// largest angle between their faces.
    fn faceted_edges(&self) -> (Vec<EdgeId>, f64) {
        let looks = self.edge_attrs.get::<i32>(LOOK);
        let angles = self.face_attrs.get::<f64>(SMOOTH);
        let mut largest = 0.0f64;
        let is_faceted = |&e: &EdgeId| {
            let [Some(a), Some(b)] = self.edge_faces(e) else {
                return false;
            };
            let surface = self.face_surfaces[a.index()];
            let is_wanted = looks.is_some_and(|looks| looks[e.index()] != 0)
                || angles.is_some_and(|angles| angles[a.index()] != 0.0);
            surface != NONE
                && surface == self.face_surfaces[b.index()]
                && !is_wanted
                && self.looks_hard(e)
        };
        let edges: Vec<EdgeId> = self.edges().filter(is_faceted).collect();
        for &e in &edges {
            if let [Some(a), Some(b)] = self.edge_faces(e) {
                let angle = self.face_normal(a).angle_between(self.face_normal(b));
                largest = largest.max(angle.to_degrees());
            }
        }
        (edges, largest)
    }

    /// Faces with a normal that looks away from them. Those that only differ much count if they
    /// cover a visible part of the mesh, because rough surfaces always have some.
    pub(crate) fn badly_shaded_faces(&self) -> Vec<FaceId> {
        let limit = WRONG_NORMAL.to_radians().cos();
        let normals = self.corner_normals();
        // The normal at the tip of a cone never fits
        let is_tip = |v: VertId| {
            let mut halves = self.vert_halves(v);
            halves.all(|h| !self.looks_hard(h.edge())) && self.vert_halves(v).count() > 4
        };
        let worst = |f: FaceId| {
            let normal = self.face_normal(f);
            let corners = self.face_halves(f).filter(|&h| !is_tip(self.start(h)));
            let fits = corners.map(|h| normals[h.index()].dot(normal));
            match normal == DVec3::ZERO {
                true => 1.0,
                false => fits.fold(1.0, f64::min),
            }
        };
        let wrong = self.faces().map(|f| (f, worst(f)));
        let mut wrong: Vec<(FaceId, f64)> = wrong.filter(|(_, fit)| *fit < limit).collect();
        let area: f64 = wrong.iter().map(|(f, _)| self.face_area(*f)).sum();
        if area <= MANY * self.area() {
            wrong.retain(|(_, fit)| *fit < 0.0);
        }
        wrong.into_iter().map(|(f, _)| f).collect()
    }

    fn slivers(&self, strict: bool, degenerate: &[FaceId]) -> Vec<FaceId> {
        let is_sliver = |&f: &FaceId| {
            if self.face_halves(f).count() != 3 || degenerate.binary_search(&f).is_ok() {
                return false;
            }
            let lengths = self.face_halves(f).map(|h| self.edge_length(h.edge()));
            let longest = lengths.fold(0.0, f64::max);
            let is_needle = 2.0 * self.face_area(f) < NEEDLE * longest * longest;
            // On flat sides they are not visible
            let is_visible = || {
                let mut edges = self.face_halves(f).map(|h| h.edge());
                edges.any(|e| self.is_sharp(e, 1.0) && !self.looks_hard(e))
            };
            is_needle && (strict || is_visible())
        };
        self.faces().filter(is_sliver).collect()
    }

    fn poles(&self, strict: bool) -> Vec<VertId> {
        let is_pole = |&v: &VertId| {
            let count = self.vert_halves(v).count();
            if count <= USUAL_EDGES {
                return false;
            }
            if strict {
                return true;
            }
            let mut halves = self.vert_halves(v);
            if !halves.all(|h| self.face(h).is_some() && !self.looks_hard(h.edge())) {
                return false;
            }
            let angles = self.vert_halves(v).map(|h| self.corner_angle(h));
            let (least, most) = angles.fold((f64::INFINITY, 0.0f64), |(least, most), angle| {
                (least.min(angle), most.max(angle))
            });
            let mut halves = self.vert_halves(v);
            most > UNEVEN * least && halves.any(|h| self.is_sharp(h.edge(), 5.0))
        };
        self.verts().filter(is_pole).collect()
    }
}
