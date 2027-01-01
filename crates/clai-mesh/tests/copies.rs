//! Tests of mirroring, repeating and thickening whole meshes, and of the curves for copies.

mod common;

use clai_mesh::glam::{DAffine3, DQuat, DVec3, dvec3};
use clai_mesh::primitives::{cuboid, cylinder};
use clai_mesh::{Curve, Domain, EditError, Element, FaceId, Follow, Keep, Mesh, Selection, attr};
use common::*;
use std::f64::consts::{FRAC_1_SQRT_2, TAU};

/// A cube with a side length of one around a point.
fn cube_at(x: f64, y: f64, z: f64) -> Mesh {
    moved(cube(1), dvec3(x, y, z))
}

fn moved(mut mesh: Mesh, by: DVec3) -> Mesh {
    mesh.transform(&DAffine3::from_translation(by));
    mesh
}

fn steps(step: DVec3, count: u32) -> Vec<DAffine3> {
    let place = |i| DAffine3::from_translation(step * f64::from(i));
    (1..count).map(place).collect()
}

fn store_normals(mesh: &mut Mesh) {
    let normals = mesh.corner_normals();
    let layer = mesh.attrs_mut(Domain::Corner).ensure::<DVec3>(attr::NORMAL);
    layer.unwrap().copy_from_slice(&normals);
}

/// Checks that the shading looks to the same side as the faces.
fn check_normals(mesh: &Mesh) {
    let normals = mesh.corner_normals();
    for f in mesh.faces() {
        for h in mesh.face_halves(f) {
            assert!(normals[h.index()].dot(mesh.face_normal(f)) > 0.8);
        }
    }
}

#[test]
fn halves_become_one_solid() {
    // On either side, and with a small gap that is closed
    for (x, normal) in [(0.5, DVec3::X), (-0.5, DVec3::X), (0.500_05, -DVec3::X)] {
        let mut mesh = cube_at(x, 0.0, 0.0);
        mesh.mirror(DVec3::ZERO, normal, 1e-4).unwrap();
        // The faces in the middle are gone
        assert_eq!(counts(&mesh), [12, 20, 10], "{x}");
        assert!(mesh.is_closed());
        assert!((mesh.volume() - 2.0).abs() < 1e-3);
        close(mesh.bounds().unwrap().center().x, 0.0);
    }
    let mut mesh = cube_at(0.6, 0.0, 0.0);
    mesh.mirror(DVec3::ZERO, DVec3::X, 1e-4).unwrap();
    assert_eq!(counts(&mesh), [16, 24, 12]);
    close(mesh.volume(), 2.0);

    // The plane can be anywhere
    let mut mesh = cube(1);
    let normal = dvec3(1.0, 2.0, 0.5);
    mesh.mirror(dvec3(0.1, 0.0, 0.0), normal, 1e-4).unwrap();
    counts(&mesh);
    assert!(mesh.is_closed() && mesh.volume() > 0.5);
}

#[test]
fn one_side_replaces_the_other() {
    let original = cube_at(0.2, 0.0, 0.0);
    for (normal, width, kept, gone) in [
        (DVec3::X, 1.4, "right", "left"),
        (-DVec3::X, 0.6, "left", "right"),
    ] {
        let mut mesh = original.clone();
        let side = faces(&mesh, kept);
        mesh.mirror(DVec3::ZERO, normal, 1e-4).unwrap();
        assert!(mesh.is_closed());
        close(mesh.volume(), width);
        assert_eq!(count(&mesh, &faces(&mesh, kept)), 2);
        assert_eq!(count(&mesh, &faces(&mesh, gone)), 0);
        // Selections from before are still valid
        assert_eq!(count(&mesh, &side), 1);
    }
}

#[test]
fn solids_that_only_touch_the_plane_stay_separate() {
    let mut mesh = cube(1);
    mesh.transform(&DAffine3::from_rotation_z(TAU / 8.0));
    let mut mesh = moved(mesh, dvec3(FRAC_1_SQRT_2, 0.0, 0.0));
    mesh.mirror(DVec3::ZERO, DVec3::X, 1e-4).unwrap();
    assert_eq!(counts(&mesh), [16, 24, 12]);
    assert!(mesh.is_closed());
    close(mesh.volume(), 2.0);
}

#[test]
fn open_surfaces_are_mirrored_as_well() {
    let mut mesh = moved(sheet(1), dvec3(0.5, 0.0, 0.0));
    mesh.mirror(DVec3::ZERO, DVec3::X, 1e-4).unwrap();
    assert_eq!(counts(&mesh), [6, 7, 2]);
    assert!(mesh.faces().all(|f| mesh.face_normal(f).y > 0.9));

    let mut mesh = cylinder(1.0, 2.0, 16, 1, false).unwrap();
    store_normals(&mut mesh);
    mesh.mirror(DVec3::ZERO, dvec3(1.0, 0.0, 0.3), 1e-4)
        .unwrap();
    counts(&mesh);
    check_normals(&mesh);

    let refused = |mut mesh: Mesh, normal| mesh.mirror(DVec3::ZERO, normal, 1e-4).unwrap_err();
    assert_eq!(
        refused(sheet(1), DVec3::Y).to_string(),
        "everything lies in the mirror plane"
    );
    assert!(matches!(
        refused(cube(1), DVec3::ZERO),
        EditError::Refused(_)
    ));
}

#[test]
fn rows_of_solids_are_joined() {
    let mut mesh = cube(1);
    mesh.repeat(&steps(DVec3::X, 4), 1e-4).unwrap();
    assert_eq!(counts(&mesh), [20, 36, 18]);
    assert!(mesh.is_closed());
    close(mesh.volume(), 4.0);

    // Without welding, with a gap, and where they only share an edge
    for (step, weld) in [
        (DVec3::X, 0.0),
        (DVec3::X * 1.001, 1e-4),
        (dvec3(1.0, 1.0, 0.0), 1e-4),
    ] {
        let mut mesh = cube(1);
        mesh.repeat(&steps(step, 3), weld).unwrap();
        assert_eq!(counts(&mesh), [24, 36, 18], "{step}");
        assert!(mesh.is_closed());
        close(mesh.volume(), 3.0);
    }

    let mut mesh = cube(1);
    assert!(mesh.repeat(&steps(DVec3::X, 4), -1.0).is_err());
    assert_eq!(counts(&mesh), [8, 12, 6]);
}

#[test]
fn a_piece_becomes_a_ring() {
    let mut mesh = cylinder(1.0, 0.5, 12, 1, true).unwrap();
    store_normals(&mut mesh);
    let volume = mesh.volume();
    let direction = |degrees: f64| DQuat::from_rotation_y(degrees.to_radians()) * DVec3::X;
    for (degrees, keep) in [(0.0, Keep::Front), (60.0, Keep::Back)] {
        let all = mesh.select_all(Element::Face);
        mesh.plane_cut(&all, DVec3::ZERO, direction(degrees), keep, true)
            .unwrap();
    }
    let turn = |i| DAffine3::from_rotation_y((60.0 * f64::from(i)).to_radians());
    let turns: Vec<DAffine3> = (1..6).map(turn).collect();
    mesh.repeat(&turns, 1e-4).unwrap();
    // The faces that closed the cuts are gone, two vertices are on the axis
    assert_eq!(count(&mesh, &faces(&mesh, "fill")), 0);
    assert_eq!(counts(&mesh), [26, 48, 24]);
    assert!(mesh.is_closed());
    close(mesh.volume(), volume);
    check_normals(&mesh);
}

#[test]
fn surfaces_get_a_thickness() {
    let mut open = cube(1);
    open.delete(&faces(&open, "top")).unwrap();
    for (outward, volume) in [(0.0, 0.424), (1.0, 0.584), (0.5, 0.501)] {
        let mut mesh = open.clone();
        let shell = mesh.solidify(0.1, outward).unwrap();
        assert_eq!(counts(&mesh), [16, 28, 14]);
        assert!(mesh.is_closed());
        close(mesh.volume(), volume);
        assert_eq!(shell.inside, faces(&mesh, "inside"));
        assert_eq!(shell.rim, faces(&mesh, "rim"));
        assert_eq!(
            [count(&mesh, &shell.inside), count(&mesh, &shell.rim)],
            [5, 4]
        );
        // The old faces are still the outside
        assert_eq!(count(&mesh, &faces(&mesh, "side")), 4);
        let width = mesh.bounds().unwrap().size().x;
        close(width, 1.0 + 0.2 * outward);
    }

    // A sheet gets a border on all sides, a solid becomes hollow
    let mut mesh = sheet(3);
    let shell = mesh.solidify(0.25, 0.0).unwrap();
    assert_eq!(count(&mesh, &shell.rim), 12);
    close(mesh.volume(), 9.0 * 0.25);
    let mut mesh = cube(2);
    let shell = mesh.solidify(0.1, 0.0).unwrap();
    assert_eq!(count(&mesh, &shell.rim), 0);
    assert!(mesh.is_closed());
    close(mesh.volume(), 1.0 - 0.8_f64.powi(3));
}

#[test]
fn faces_that_touch_at_a_vertex_become_separate_solids() {
    let mut mesh = sheet(2);
    let all: Vec<FaceId> = mesh.faces().collect();
    let corners = Selection::of_faces(&mesh, [all[0], all[3]]);
    mesh.delete(&corners).unwrap();
    assert_eq!(counts(&mesh), [7, 8, 2]);
    mesh.solidify(0.1, 0.0).unwrap();
    assert_eq!(counts(&mesh), [16, 24, 12]);
    assert!(mesh.is_closed());
    close(mesh.volume(), 0.2);
}

#[test]
fn a_thickness_has_to_fit() {
    let mut mesh = cuboid(dvec3(1.0, 2.0, 0.4), [1; 3]).unwrap();
    mesh.delete(&faces(&mesh, "top")).unwrap();
    let error = mesh.solidify(0.2, 0.0).unwrap_err().to_string();
    assert!(
        error.starts_with("the thickness must be smaller than 0.2 here"),
        "{error}"
    );
    assert_eq!(counts(&mesh), [8, 12, 5]);
    mesh.clone().solidify(0.19, 0.0).unwrap();
    // Outwards there is space
    mesh.solidify(0.3, 1.0).unwrap();
    for (thickness, outward) in [(0.0, 0.0), (-1.0, 0.0), (0.1, 2.0)] {
        assert!(cube(1).solidify(thickness, outward).is_err());
    }
}

#[track_caller]
fn same(a: DVec3, b: DVec3) {
    assert!(a.distance(b) < 1e-9, "{a} instead of {b}");
}

#[test]
fn places_on_a_path_have_equal_distances() {
    let corner = [DVec3::ZERO, DVec3::X, dvec3(1.0, 0.0, 1.0)];
    let curve = Curve::new(&corner, false, false).unwrap();
    close(curve.length(), 2.0);
    let places = curve.spread(5, Follow::Path);
    let expected = [
        (DVec3::ZERO, DVec3::X),
        (dvec3(0.5, 0.0, 0.0), DVec3::X),
        (DVec3::X, dvec3(1.0, 0.0, 1.0).normalize()),
        (dvec3(1.0, 0.0, 0.5), DVec3::Z),
        (dvec3(1.0, 0.0, 1.0), DVec3::Z),
    ];
    for ((point, turn), (place, front)) in places.into_iter().zip(expected) {
        same(point, place);
        same(turn * DVec3::Z, front);
        same(turn * DVec3::Y, DVec3::Y);
    }
    assert_eq!(curve.count_for(0.5), 5);
    assert_eq!(curve.count_for(0.45), 5);
    assert_eq!(curve.count_for(100.0), 2);
    assert_eq!(
        curve.spread(1, Follow::Never),
        [(DVec3::ZERO, DQuat::IDENTITY)]
    );

    // A closed path may repeat its first point or not
    let square = [DVec3::ZERO, DVec3::X, dvec3(1.0, 0.0, 1.0), DVec3::Z];
    for points in [&square[..], &[&square[..], &square[..1]].concat()] {
        let curve = Curve::new(points, true, false).unwrap();
        close(curve.length(), 4.0);
        assert_eq!(curve.count_for(1.0), 4);
        for ((point, _), expected) in curve.spread(4, Follow::Path).into_iter().zip(square) {
            same(point, expected);
        }
    }
}

#[test]
fn smooth_paths_go_through_their_points() {
    let point = |i: u32| {
        let (sin, cos) = (TAU * f64::from(i) / 8.0).sin_cos();
        dvec3(cos, 0.0, sin)
    };
    let points: Vec<DVec3> = (0..8).map(point).collect();
    let curve = Curve::new(&points, true, true).unwrap();
    assert!((curve.length() - TAU).abs() < 0.03, "{}", curve.length());
    for (point, turn) in curve.spread(40, Follow::Path) {
        assert!((point.length() - 1.0).abs() < 0.01, "{point}");
        // Between eight points the curve is not exactly a circle
        assert!((turn * DVec3::Z).dot(point).abs() < 0.05, "{point}");
    }
    for ((point, _), expected) in curve.spread(8, Follow::Path).iter().zip(&points) {
        assert!(point.distance(*expected) < 1e-3, "{point} {expected}");
    }
    // Two points are a straight line
    let line = Curve::new(&[DVec3::ZERO, DVec3::X], false, true).unwrap();
    close(line.length(), 1.0);
}

#[test]
fn copies_stay_upright_where_that_is_possible() {
    let helix = |i: u32| {
        let (sin, cos) = (f64::from(i) * 0.3).sin_cos();
        dvec3(cos, f64::from(i) * 0.1, sin)
    };
    let helix: Vec<DVec3> = (0..40).map(helix).collect();
    let curve = Curve::new(&helix, false, true).unwrap();
    for (_, turn) in curve.spread(30, Follow::Path) {
        close((turn * DVec3::X).y, 0.0);
        assert!((turn * DVec3::Z).y > 0.2);
    }
    for (_, turn) in curve.spread(30, Follow::Upright) {
        same(turn * DVec3::Y, DVec3::Y);
    }

    // Around a frame on a wall, the same side always looks to the middle
    let frame = [DVec3::ZERO, DVec3::X, dvec3(1.0, 1.0, 0.0), DVec3::Y];
    let curve = Curve::new(&frame, true, false).unwrap();
    for (point, turn) in curve.spread(4 * 5, Follow::Path) {
        let middle = dvec3(0.5, 0.5, 0.0) - point;
        assert!((turn * DVec3::Y).dot(middle) > 0.4, "{point}");
        close((turn * DVec3::Z).z, 0.0);
    }
}

#[test]
fn impossible_paths_are_explained() {
    for (points, is_closed, expected) in [
        (&[DVec3::X][..], false, "the path needs at least 2 points"),
        (
            &[DVec3::X, DVec3::Y, DVec3::X],
            true,
            "the path needs at least 3 points",
        ),
        (
            &[DVec3::X, DVec3::Y, DVec3::Y],
            false,
            "point 3 is in the same place as the one before",
        ),
    ] {
        let error = Curve::new(points, is_closed, false).unwrap_err();
        assert_eq!(error.to_string(), expected);
    }
}
