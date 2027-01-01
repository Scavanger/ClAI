//! Tests of triangulation and normals.

use clai_mesh::glam::{DVec3, dvec3};
use clai_mesh::{
    Bevel, Direction, Domain, Element, FaceId, Look, Mesh, Polygons, Selection, attr, primitives,
};
use proptest::prelude::*;
use std::f64::consts::TAU;

fn polygon(points: &[DVec3]) -> Mesh {
    let mut polygons = Polygons::default();
    let corners: Vec<u32> = points.iter().map(|&p| polygons.point(p)).collect();
    polygons.face(corners);
    Mesh::from_polygons(&polygons).unwrap().mesh
}

/// Checks that the triangles cover the face exactly and returns their number.
fn check_triangles(mesh: &Mesh, f: FaceId) -> usize {
    let normal = mesh.face_normal(f);
    let triangles = mesh.triangulate(f);
    let area: f64 = triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|h| mesh.point(mesh.start(h)));
            let area = (b - a).cross(c - a).dot(normal) / 2.0;
            assert!(area > -1e-12, "a triangle is flipped");
            area
        })
        .sum();
    let expected = mesh.face_area(f);
    assert!((area - expected).abs() < 1e-9, "{area} not {expected}");
    triangles.len()
}

#[test]
fn quads_use_the_better_diagonal() {
    let check = |points: [(i32, i32); 4], expected: (usize, usize)| {
        let points = points.map(|(x, y)| dvec3(x.into(), y.into(), 0.0));
        let mesh = polygon(&points);
        let face = mesh.faces().next().unwrap();
        assert_eq!(check_triangles(&mesh, face), 2);
        let triangles = mesh.triangulate(face);
        let shared: Vec<usize> = (0..4)
            .filter(|&i| {
                let has = |t: &[_; 3]| t.iter().any(|&h| mesh.point(mesh.start(h)) == points[i]);
                triangles.iter().all(has)
            })
            .collect();
        assert_eq!(shared, [expected.0, expected.1]);
    };
    // The shorter one
    check([(0, 0), (4, 0), (5, 3), (1, 3)], (1, 3));
    check([(0, 0), (4, 0), (3, 3), (-1, 3)], (0, 2));
    // Only one lies inside this arrow, although it is longer
    check([(0, 0), (4, -9), (1, 0), (4, 9)], (0, 2));
}

#[test]
fn holes_connected_to_the_outline_are_kept_open() {
    // A square with a square hole and a bridge between them
    let outline = [(0, 0), (4, 0), (4, 4), (0, 4), (0, 0)];
    let hole = [(1, 1), (1, 3), (3, 3), (3, 1), (1, 1)];
    let points: Vec<DVec3> = outline
        .iter()
        .chain(&hole)
        .map(|&(x, y)| dvec3(x.into(), 0.0, (-y).into()))
        .collect();
    let mesh = polygon(&points);
    let face = mesh.faces().next().unwrap();
    assert!((mesh.face_area(face) - 12.0).abs() < 1e-12);
    assert_eq!(check_triangles(&mesh, face), 8);
}

#[test]
fn degenerate_faces_still_give_triangles() {
    let line: Vec<DVec3> = (0..6).map(|i| DVec3::X * f64::from(i)).collect();
    let mesh = polygon(&line);
    let face = mesh.faces().next().unwrap();
    assert_eq!(mesh.triangulate(face).len(), 4);
    assert!(mesh.corner_normals().iter().all(|n| n.is_normalized()));
}

#[test]
fn round_shapes_are_smooth_and_edges_sharp() {
    let mesh = primitives::cylinder(1.0, 2.0, 32, 1, true).unwrap();
    let normals = mesh.corner_normals();
    let side = mesh.select(Element::Face, &"side".parse().unwrap());
    let sides = mesh.count(&side).unwrap();
    let mut smooth = 0;
    for f in mesh.faces() {
        let is_side = mesh.face_tags(f).any(|tag| tag == "side");
        for h in mesh.face_halves(f) {
            let p = mesh.point(mesh.start(h));
            let expected = if is_side {
                smooth += 1;
                dvec3(p.x, 0.0, p.z)
            } else {
                DVec3::Y * p.y.signum()
            };
            assert!(normals[h.index()].distance(expected) < 1e-9);
        }
    }
    assert_eq!(smooth, sides * 4);

    let cube = primitives::cuboid(DVec3::ONE, [2, 2, 2]).unwrap();
    let normals = cube.corner_normals();
    for f in cube.faces() {
        for h in cube.face_halves(f) {
            assert!(normals[h.index()].distance(cube.face_normal(f)) < 1e-12);
        }
    }
    // Everything is smooth with a large enough angle
    let round = cube.smooth_normals(180.0);
    let corner = cube.verts().find(|&v| cube.point(v) == DVec3::splat(0.5));
    let expected = DVec3::ONE.normalize();
    for h in cube.vert_halves(corner.unwrap()) {
        assert!(round[h.index()].distance(expected) < 1e-12);
    }
}

#[test]
fn large_faces_look_flat_next_to_a_bevel() {
    let mut mesh = primitives::cuboid(DVec3::ONE, [1, 1, 1]).unwrap();
    let edges = mesh.select_all(Element::Edge);
    let shape = Bevel {
        width: 0.01,
        segments: 3,
        profile: 0.5,
    };
    mesh.bevel(&edges, shape).unwrap();
    let normals = mesh.corner_normals();
    let large = mesh.faces().filter(|&f| mesh.face_area(f) > 0.5);
    let corners: Vec<_> = large.flat_map(|f| mesh.face_halves(f)).collect();
    assert_eq!(corners.len(), 24);
    for h in corners {
        let normal = mesh.face_normal(mesh.face(h).unwrap());
        assert!(normals[h.index()].dot(normal) > 0.9999);
    }
}

#[test]
fn flat_sides_count_as_one_face() {
    // The faces of each side are as narrow as the bevel
    let mut mesh = primitives::cuboid(DVec3::ONE, [20, 20, 20]).unwrap();
    let sharp = mesh.edges().filter(|&e| mesh.is_sharp(e, 30.0));
    let edges = Selection::of_edges(&mesh, sharp.collect::<Vec<_>>());
    let shape = Bevel {
        width: 0.02,
        segments: 2,
        profile: 0.5,
    };
    mesh.bevel(&edges, shape).unwrap();
    let normals = mesh.corner_normals();
    for f in mesh
        .faces()
        .filter(|&f| !mesh.face_tags(f).any(|tag| tag == "bevel"))
    {
        for h in mesh.face_halves(f) {
            assert!(normals[h.index()].dot(mesh.face_normal(f)) > 0.9999);
        }
    }
}

#[test]
fn edges_look_as_they_were_set() {
    let hard = |mesh: &Mesh| mesh.edges().filter(|&e| mesh.looks_hard(e)).count();
    let mut mesh = primitives::cylinder(1.0, 1.0, 8, 1, true).unwrap();
    assert_eq!(hard(&mesh), 24);
    mesh.set_smooth_angle(50.0).unwrap();
    assert_eq!(hard(&mesh), 16);
    // New faces look like those they come from
    let top = mesh.select(Element::Face, &"top".parse().unwrap());
    mesh.inset(&top, 0.1, 0.0, false).unwrap();
    mesh.extrude(&top, 0.3, Direction::Normals).unwrap();
    assert_eq!(hard(&mesh), 32);

    let outline = mesh.outline(&top).unwrap();
    mesh.set_look(&outline, Look::Smooth).unwrap();
    assert_eq!(hard(&mesh), 24);
    let normals = mesh.corner_normals();
    let f = mesh
        .faces()
        .find(|&f| mesh.face_tags(f).any(|tag| tag == "top"));
    let h = mesh.face_halves(f.unwrap()).next().unwrap();
    assert!(normals[h.index()].distance(DVec3::Y) > 0.01);
    mesh.set_look(&outline, Look::Auto).unwrap();
    assert_eq!(mesh.corner_normals()[h.index()], DVec3::Y);

    mesh.set_smooth_angle(180.0).unwrap();
    assert_eq!(hard(&mesh), 0);
    mesh.set_look(&top, Look::Hard).unwrap();
    assert_eq!(hard(&mesh), 8);
    // A flat look still does not show edges within a plane
    mesh.set_look(&top, Look::Auto).unwrap();
    mesh.set_smooth_angle(0.0).unwrap();
    assert_eq!(hard(&mesh), 48);

    // Stored normals from a file are replaced
    let normals = mesh.attrs_mut(Domain::Corner);
    normals
        .ensure::<DVec3>(attr::NORMAL)
        .unwrap()
        .fill(DVec3::X);
    mesh.set_look(&top, Look::Hard).unwrap();
    assert_eq!(mesh.corner_normals()[h.index()], DVec3::Y);
    assert!(mesh.corner_normals().contains(&DVec3::X));
    mesh.set_smooth_angle(30.0).unwrap();
    assert!(!mesh.corner_normals().contains(&DVec3::X));

    assert!(mesh.set_smooth_angle(-1.0).is_err());
    let verts = mesh.select_all(Element::Vert);
    assert!(mesh.set_look(&verts, Look::Hard).is_err());
}

#[test]
fn stored_normals_win() {
    let mut mesh = primitives::cuboid(DVec3::ONE, [1, 1, 1]).unwrap();
    let h = mesh.face_halves(mesh.faces().next().unwrap()).next();
    let h = h.unwrap();
    let layer = mesh.attrs_mut(Domain::Corner);
    layer.ensure::<DVec3>(attr::NORMAL).unwrap()[h.index()] = DVec3::Z * 2.0;
    let normals = mesh.corner_normals();
    assert_eq!(normals[h.index()], DVec3::Z);
    // Corners without a stored value are calculated
    assert!(normals[mesh.next(h).index()].distance(DVec3::X) < 1e-12);
}

proptest! {
    /// Polygons around a point, with corners at random distances.
    #[test]
    fn star_shapes_are_covered(
        radii in prop::collection::vec(0.1f64..3.0, 5..40),
        tilt in 0.0f64..3.0,
    ) {
        let count = radii.len() as f64;
        let points: Vec<DVec3> = radii
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let (sin, cos) = (TAU * i as f64 / count).sin_cos();
                dvec3(r * cos, r * sin * tilt.cos(), r * sin * tilt.sin())
            })
            .collect();
        let mesh = polygon(&points);
        let face = mesh.faces().next().unwrap();
        prop_assert_eq!(check_triangles(&mesh, face), radii.len() - 2);
    }
}
