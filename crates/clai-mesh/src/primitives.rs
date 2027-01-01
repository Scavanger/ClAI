//! Basic shapes, centred at the origin, with tagged faces.

use crate::build::Polygons;
use crate::id::FaceId;
use crate::mesh::Mesh;
use crate::select::{Element, Selection};
use crate::surface::{CurvedSurface, SurfaceKind};
use glam::{DAffine3, DMat3, DVec2, DVec3, dvec3};
use std::collections::HashMap;
use std::f64::consts::TAU;

/// Largest number of faces of one shape.
pub const MAX_FACES: u64 = 4_000_000;

/// Whether a tag of a basic shape says where a face is.
pub(crate) fn is_place_name(tag: &str) -> bool {
    const NAMES: [&str; 11] = [
        "right", "left", "top", "bottom", "front", "back", "side", "upper", "lower", "outer",
        "inner",
    ];
    let number = tag.strip_prefix("side").unwrap_or_default();
    NAMES.contains(&tag) || (!number.is_empty() && number.chars().all(|c| c.is_ascii_digit()))
}

/// A shape cannot be built with these values.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct ShapeError(String);

/// A box with the faces `right` (+X), `left` (-X), `top` (+Y), `bottom` (-Y), `front` (+Z)
/// and `back` (-Z). All but top and bottom are also tagged `side`.
pub fn cuboid(size: DVec3, segments: [u32; 3]) -> Result<Mesh, ShapeError> {
    positive("size", &size.to_array())?;
    at_least("segments", 1, &segments)?;
    let [x, y, z] = segments.map(u64::from);
    check_faces(2 * (x * y + y * z + z * x))?;

    // Name, and the axis with its direction for right, up and outwards as seen from outside
    const SIDES: [(&str, [(usize, bool); 3]); 6] = [
        ("right", [(2, false), (1, true), (0, true)]),
        ("left", [(2, true), (1, true), (0, false)]),
        ("top", [(0, true), (2, false), (1, true)]),
        ("bottom", [(0, true), (2, true), (1, false)]),
        ("front", [(0, true), (1, true), (2, true)]),
        ("back", [(0, false), (1, true), (2, false)]),
    ];
    let mut shape = Shape::default();
    let mut lattice: HashMap<[u32; 3], u32> = HashMap::new();
    for (name, axes) in SIDES {
        let [right, up, out] = axes;
        for v in 0..segments[up.0] {
            for u in 0..segments[right.0] {
                let corners = [(u, v), (u + 1, v), (u + 1, v + 1), (u, v + 1)].map(|(u, v)| {
                    let mut cell = [0; 3];
                    for ((axis, positive), steps) in [(right, u), (up, v), (out, segments[out.0])] {
                        cell[axis] = if positive {
                            steps
                        } else {
                            segments[axis] - steps
                        };
                    }
                    *lattice.entry(cell).or_insert_with(|| {
                        let at = |i: usize| centered(cell[i], segments[i], size[i]);
                        shape.polygons.point(dvec3(at(0), at(1), at(2)))
                    })
                });
                shape.face(corners, &[name]);
                if !matches!(name, "top" | "bottom") {
                    shape.tag_last("side");
                }
            }
        }
    }
    shape.build()
}

/// A flat rectangle that faces up. Its border edges are tagged `front` (+Z), `back`, `right`
/// (+X) and `left`, its faces `top`.
pub fn grid(size: DVec2, segments: [u32; 2]) -> Result<Mesh, ShapeError> {
    positive("size", &size.to_array())?;
    at_least("segments", 1, &segments)?;
    check_faces(u64::from(segments[0]) * u64::from(segments[1]))?;

    let mut shape = Shape::default();
    let row = segments[0] + 1;
    // From front to back
    for v in 0..=segments[1] {
        for u in 0..=segments[0] {
            let x = centered(u, segments[0], size.x);
            let z = -centered(v, segments[1], size.y);
            shape.polygons.point(dvec3(x, 0.0, z));
        }
    }
    for v in 0..segments[1] {
        for u in 0..segments[0] {
            let i = v * row + u;
            shape.face([i, i + 1, i + 1 + row, i + row], &["top"]);
        }
    }
    let mut mesh = shape.build()?;
    let half = size / 2.0;
    for (name, axis, value) in [
        ("front", 2, half.y),
        ("back", 2, -half.y),
        ("right", 0, half.x),
        ("left", 0, -half.x),
    ] {
        let on_side = mesh.verts().filter(|&v| mesh.point(v)[axis] == value);
        let verts = Selection::of_verts(&mesh, on_side);
        let edges = mesh.convert(&verts, Element::Edge).map_err(failed)?;
        mesh.add_tag(&edges, name).map_err(failed)?;
    }
    Ok(mesh)
}

/// A cylinder along Y with the faces `side`, `top` and `bottom`.
pub fn cylinder(
    radius: f64,
    height: f64,
    segments: u32,
    height_segments: u32,
    caps: bool,
) -> Result<Mesh, ShapeError> {
    positive("radius", &[radius])?;
    cone([radius, radius], height, segments, height_segments, caps)
}

/// A cone or truncated cone along Y with the faces `side`, `top` and `bottom`. One of the
/// two radii, bottom and top, may be zero.
pub fn cone(
    radii: [f64; 2],
    height: f64,
    segments: u32,
    height_segments: u32,
    caps: bool,
) -> Result<Mesh, ShapeError> {
    let mut mesh = tube(radii, height, segments, height_segments, caps, 0.0, |_| {
        None
    })?;
    let (low, high) = (radii[0], radii[1]);
    let surface = if low == high {
        CurvedSurface {
            kind: SurfaceKind::Cylinder,
            frame: DAffine3::from_scale(dvec3(low, 1.0, low)),
        }
    } else {
        // From the tip, where the radius would be zero, to the wide end
        let wide = low.max(high);
        let length = height * wide / (low - high).abs();
        let down = if low > high { -1.0 } else { 1.0 };
        let scale = DMat3::from_diagonal(dvec3(wide, down * length, wide));
        let tip = dvec3(0.0, down * (height / 2.0 - length), 0.0);
        CurvedSurface {
            kind: SurfaceKind::Cone,
            frame: DAffine3::from_mat3_translation(scale, tip),
        }
    };
    let sides = mesh
        .faces()
        .filter(|&f| mesh.face_tags(f).any(|tag| tag == "side"));
    let sides = Selection::of_faces(&mesh, sides);
    mesh.set_surface(&sides, surface).map_err(failed)?;
    Ok(mesh)
}

/// A regular prism along Y with the faces `side`, `top` and `bottom`. The sides are also
/// tagged `side1`, `side2` and so on, from the one that faces front (+Z) towards +X. The
/// radius is the distance of the corners from the axis.
pub fn prism(sides: u32, radius: f64, height: f64, caps: bool) -> Result<Mesh, ShapeError> {
    positive("radius", &[radius])?;
    let name = |i: u32| Some(format!("side{}", i + 1));
    tube([radius, radius], height, sides, 1, caps, -0.5, name)
}

fn tube(
    radii: [f64; 2],
    height: f64,
    segments: u32,
    height_segments: u32,
    caps: bool,
    offset: f64,
    side_name: impl Fn(u32) -> Option<String>,
) -> Result<Mesh, ShapeError> {
    if !radii.iter().all(|r| r.is_finite() && *r >= 0.0) {
        return Err(ShapeError("a radius must not be negative".to_owned()));
    }
    if radii == [0.0, 0.0] {
        return Err(ShapeError("one radius must be larger than zero".to_owned()));
    }
    positive("height", &[height])?;
    at_least("segments", 3, &[segments])?;
    at_least("height segments", 1, &[height_segments])?;
    check_faces(u64::from(segments) * u64::from(height_segments))?;

    let mut shape = Shape::default();
    let rings: Vec<Ring> = (0..=height_segments)
        .map(|j| {
            let t = f64::from(j) / f64::from(height_segments);
            let radius = radii[0] + (radii[1] - radii[0]) * t;
            shape.ring(
                radius,
                centered(j, height_segments, height),
                segments,
                offset,
            )
        })
        .collect();
    for pair in rings.windows(2) {
        for i in 0..segments {
            shape.band(&pair[0], &pair[1], i, &["side"]);
            if let Some(name) = side_name(i) {
                shape.tag_last(&name);
            }
        }
    }
    if caps {
        if let Ring::Circle(points) = &rings[0] {
            shape.face(points.iter().rev().copied(), &["bottom"]);
        }
        if let Ring::Circle(points) = &rings[rings.len() - 1] {
            shape.face(points.iter().copied(), &["top"]);
        }
    }
    shape.build()
}

/// A sphere with poles on the Y axis. The faces above the equator are tagged `upper`, those
/// below `lower`, and the triangles at the poles also `top` and `bottom`.
pub fn sphere(radius: f64, segments: u32, rings: u32) -> Result<Mesh, ShapeError> {
    positive("radius", &[radius])?;
    at_least("segments", 3, &[segments])?;
    at_least("rings", 2, &[rings])?;
    check_faces(u64::from(segments) * u64::from(rings))?;

    let mut shape = Shape::default();
    let circles: Vec<Ring> = (0..=rings)
        .map(|j| {
            // From the south pole to the north pole
            let (sin, cos) = circle(f64::from(j), f64::from(rings) * 2.0);
            shape.ring(radius * sin, -radius * cos, segments, 0.0)
        })
        .collect();
    for (j, pair) in circles.windows(2).enumerate() {
        let j = j as u32;
        for i in 0..segments {
            shape.band(&pair[0], &pair[1], i, &[]);
            match (2 * j + 1).cmp(&rings) {
                std::cmp::Ordering::Less => shape.tag_last("lower"),
                std::cmp::Ordering::Equal => {}
                std::cmp::Ordering::Greater => shape.tag_last("upper"),
            }
            if j == 0 {
                shape.tag_last("bottom");
            }
            if j == rings - 1 {
                shape.tag_last("top");
            }
        }
    }
    shape.build_round(SurfaceKind::Sphere, radius)
}

/// A ring around the Y axis. `radius` is measured to the middle of the tube. The faces are
/// tagged `outer` or `inner` and `upper` or `lower`.
pub fn torus(
    radius: f64,
    tube_radius: f64,
    segments: u32,
    tube_segments: u32,
) -> Result<Mesh, ShapeError> {
    positive("radius", &[radius, tube_radius])?;
    if tube_radius >= radius {
        return Err(ShapeError(
            "the tube radius must be smaller than the ring radius".to_owned(),
        ));
    }
    at_least("segments", 3, &[segments, tube_segments])?;
    check_faces(u64::from(segments) * u64::from(tube_segments))?;

    let mut shape = Shape::default();
    let count = f64::from(tube_segments);
    let circles: Vec<Ring> = (0..tube_segments)
        .map(|j| {
            let (sin, cos) = circle(f64::from(j), count);
            shape.ring(radius + tube_radius * cos, tube_radius * sin, segments, 0.0)
        })
        .collect();
    for j in 0..tube_segments {
        let next = &circles[((j + 1) % tube_segments) as usize];
        let (sin, cos) = circle(f64::from(j) + 0.5, count);
        for i in 0..segments {
            shape.band(&circles[j as usize], next, i, &[]);
            for (value, positive, negative) in [(cos, "outer", "inner"), (sin, "upper", "lower")] {
                // Faces exactly in between get neither
                if value > 1e-9 {
                    shape.tag_last(positive);
                } else if value < -1e-9 {
                    shape.tag_last(negative);
                }
            }
        }
    }
    shape.build_round(SurfaceKind::Torus(tube_radius / radius), radius)
}

/// Polygons and the tags of their faces.
#[derive(Default)]
struct Shape {
    polygons: Polygons,
    tags: Vec<(String, Vec<FaceId>)>,
}

/// Points around the Y axis, starting at +Z towards +X.
enum Ring {
    Pole(u32),
    Circle(Vec<u32>),
}

impl Shape {
    fn face(&mut self, corners: impl IntoIterator<Item = u32>, tags: &[&str]) {
        self.polygons.face(corners);
        for tag in tags {
            self.tag_last(tag);
        }
    }

    fn tag_last(&mut self, tag: &str) {
        let face = FaceId(self.polygons.sizes.len() as u32 - 1);
        match self.tags.iter_mut().find(|(name, _)| name == tag) {
            Some((_, faces)) => faces.push(face),
            None => self.tags.push((tag.to_owned(), vec![face])),
        }
    }

    fn ring(&mut self, radius: f64, y: f64, segments: u32, offset: f64) -> Ring {
        if radius == 0.0 {
            return Ring::Pole(self.polygons.point(dvec3(0.0, y, 0.0)));
        }
        let points = (0..segments).map(|i| {
            let (sin, cos) = circle(f64::from(i) + offset, f64::from(segments));
            self.polygons.point(dvec3(radius * sin, y, radius * cos))
        });
        Ring::Circle(points.collect())
    }

    /// The face between two rings in segment `i`. It faces outwards if `upper` is above
    /// `lower`.
    fn band(&mut self, lower: &Ring, upper: &Ring, i: u32, tags: &[&str]) {
        let pair = |points: &[u32]| {
            let i = i as usize;
            [points[i], points[(i + 1) % points.len()]]
        };
        match (lower, upper) {
            (Ring::Circle(a), Ring::Circle(b)) => {
                let ([a0, a1], [b0, b1]) = (pair(a), pair(b));
                self.face([a0, a1, b1, b0], tags);
            }
            (Ring::Circle(a), Ring::Pole(pole)) => {
                let [a0, a1] = pair(a);
                self.face([a0, a1, *pole], tags);
            }
            (Ring::Pole(pole), Ring::Circle(b)) => {
                let [b0, b1] = pair(b);
                self.face([*pole, b1, b0], tags);
            }
            (Ring::Pole(_), Ring::Pole(_)) => unreachable!("two poles have no face in between"),
        }
    }

    fn build(self) -> Result<Mesh, ShapeError> {
        let built = Mesh::from_polygons(&self.polygons).map_err(failed)?;
        let mut mesh = built.mesh;
        for (tag, faces) in self.tags {
            let faces = faces.iter().filter_map(|f| built.faces[f.index()]);
            let selection = Selection::of_faces(&mesh, faces);
            mesh.add_tag(&selection, &tag).map_err(failed)?;
        }
        Ok(mesh)
    }

    /// All faces stand for the same surface, with a radius of one before it is scaled.
    fn build_round(self, kind: SurfaceKind, scale: f64) -> Result<Mesh, ShapeError> {
        let mut mesh = self.build()?;
        let frame = DAffine3::from_scale(DVec3::splat(scale));
        let all = mesh.select_all(Element::Face);
        mesh.set_surface(&all, CurvedSurface { kind, frame })
            .map_err(failed)?;
        Ok(mesh)
    }
}

/// Turns errors of the kernel into shape errors.
fn failed(error: impl std::fmt::Display) -> ShapeError {
    ShapeError(error.to_string())
}

/// Position of step `i` when a centred length is divided evenly. The ends are exact.
fn centered(i: u32, steps: u32, length: f64) -> f64 {
    let (i, steps) = (f64::from(i), f64::from(steps));
    length * ((2.0 * i - steps) / (2.0 * steps))
}

/// Sine and cosine of `i / steps` of a full turn, exact at quarter turns.
fn circle(i: f64, steps: f64) -> (f64, f64) {
    let quarters = 4.0 * i / steps;
    if quarters.fract() == 0.0 {
        return match (quarters as i64).rem_euclid(4) {
            0 => (0.0, 1.0),
            1 => (1.0, 0.0),
            2 => (0.0, -1.0),
            _ => (-1.0, 0.0),
        };
    }
    (TAU * i / steps).sin_cos()
}

fn positive(name: &str, values: &[f64]) -> Result<(), ShapeError> {
    if values.iter().all(|v| v.is_finite() && *v > 0.0) {
        Ok(())
    } else {
        Err(ShapeError(format!("the {name} must be larger than zero")))
    }
}

fn at_least(name: &str, minimum: u32, values: &[u32]) -> Result<(), ShapeError> {
    if values.iter().all(|&v| v >= minimum) {
        Ok(())
    } else {
        Err(ShapeError(format!("{name}: at least {minimum} needed")))
    }
}

fn check_faces(count: u64) -> Result<(), ShapeError> {
    if count <= MAX_FACES {
        Ok(())
    } else {
        Err(ShapeError(format!(
            "this would create {count} faces, the limit is {MAX_FACES}"
        )))
    }
}
