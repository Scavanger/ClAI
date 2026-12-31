//! Tests of operations that only move vertices.

mod common;

use clai_mesh::glam::{DQuat, DVec3, dvec3};
use clai_mesh::primitives::{cuboid, cylinder};
use clai_mesh::{Deform, Domain, Element, Mesh, Motion, attr};
use common::*;
use std::f64::consts::{FRAC_PI_2, PI};

#[test]
fn selections_can_be_moved() {
    let mut mesh = cube(1);
    let top = faces(&mesh, "top");
    mesh.move_by(&top, Motion::Move(DVec3::Y), 0.0).unwrap();
    close(mesh.volume(), 2.0);
    let flat = Motion::Scale {
        factor: dvec3(0.5, 1.0, 0.5),
        around: center(&mesh, &top),
    };
    mesh.move_by(&top, flat, 0.0).unwrap();
    // A pyramid without its tip
    close(mesh.volume(), 2.0 / 3.0 * (1.0 + 0.25 + 0.5));
    let turn = Motion::Rotate {
        turn: DQuat::from_rotation_y(FRAC_PI_2),
        around: DVec3::ZERO,
    };
    let volume = mesh.volume();
    let all = mesh.select_all(Element::Vert);
    mesh.move_by(&all, turn, 0.0).unwrap();
    close(mesh.volume(), volume);
    assert!(mesh.move_by(&all, turn, -1.0).is_err());
    counts(&mesh);
}

#[test]
fn vertices_nearby_follow() {
    let mut mesh = sheet(8);
    let middle = near(&mesh, Element::Vert, DVec3::ZERO);
    mesh.move_by(&middle, Motion::Move(DVec3::Y), 2.5).unwrap();
    for v in mesh.verts() {
        let p = mesh.point(v);
        let distance = (p.with_y(0.0).length() / 2.5).min(1.0);
        close(p.y, 1.0 - distance * distance * (3.0 - 2.0 * distance));
    }
    // The closest of several selected vertices counts
    let mut mesh = sheet(8);
    let border = borders(&mesh);
    mesh.move_by(&border, Motion::Move(DVec3::Y), 2.0).unwrap();
    for v in mesh.verts() {
        let p = mesh.point(v);
        let distance = 4.0 - p.x.abs().max(p.z.abs());
        let expected = if distance == 0.0 {
            1.0
        } else if distance == 1.0 {
            0.5
        } else {
            0.0
        };
        close(p.y, expected);
    }
}

#[test]
fn stored_normals_are_forgotten() {
    let mut mesh = cube(1);
    let normals = mesh.corner_normals();
    let layer = mesh.attrs_mut(Domain::Corner).ensure::<DVec3>(attr::NORMAL);
    layer.unwrap().copy_from_slice(&normals);
    let top = faces(&mesh, "top");
    let tilt = Motion::Rotate {
        turn: DQuat::from_rotation_x(0.3),
        around: DVec3::Y * 0.5,
    };
    mesh.move_by(&top, tilt, 0.0).unwrap();
    let f = mesh
        .faces()
        .find(|&f| mesh.face_tags(f).any(|tag| tag == "top"));
    let (f, normals) = (f.unwrap(), mesh.corner_normals());
    for h in mesh.face_halves(f) {
        assert!(normals[h.index()].distance(mesh.face_normal(f)) < 1e-9);
    }
}

fn rod() -> Mesh {
    cuboid(dvec3(0.2, 2.0, 0.2), [1, 40, 1]).unwrap()
}

#[test]
fn bending_keeps_the_length() {
    let mut mesh = rod();
    let bend = Deform::Bend {
        angle: 90.0,
        toward: DVec3::X,
        is_centered: false,
    };
    mesh.deform(DVec3::Y, [0.0, 1.0], bend).unwrap();
    counts(&mesh);
    // The centre line keeps its length and ends sideways
    let radius = 2.0 / FRAC_PI_2;
    let top = faces(&mesh, "top");
    let end = center(&mesh, &top);
    assert!(
        end.distance(dvec3(radius, radius - 1.0, 0.0)) < 1e-9,
        "{end}"
    );
    let f = mesh
        .faces()
        .find(|&f| mesh.face_tags(f).any(|tag| tag == "top"));
    assert!(mesh.face_normal(f.unwrap()).distance(DVec3::X) < 1e-9);
    assert!((mesh.volume() - 0.08).abs() < 1e-4);

    // Only the upper half, the rest follows
    let mut mesh = rod();
    let bend = Deform::Bend {
        angle: -180.0,
        toward: dvec3(0.0, 5.0, 1.0),
        is_centered: false,
    };
    mesh.deform(DVec3::Y, [0.5, 0.75], bend).unwrap();
    let end = center(&mesh, &faces(&mesh, "top"));
    let radius = 0.5 / PI;
    assert!(
        end.distance(dvec3(0.0, -0.5, -2.0 * radius)) < 1e-9,
        "{end}"
    );
    let bottom = center(&mesh, &faces(&mesh, "bottom"));
    assert!(bottom.distance(-DVec3::Y) < 1e-12);
    // Both ends move by the same amount
    let mut mesh = rod();
    let bend = Deform::Bend {
        angle: 60.0,
        toward: DVec3::X,
        is_centered: true,
    };
    mesh.deform(DVec3::Y, [0.0, 1.0], bend).unwrap();
    let ends = ["top", "bottom"].map(|tag| center(&mesh, &faces(&mesh, tag)));
    let radius = 2.0 / (PI / 3.0);
    let expected = dvec3(radius * (1.0 - (PI / 6.0).cos()), radius / 2.0, 0.0);
    assert!(ends[0].distance(expected) < 1e-9, "{}", ends[0]);
    assert!(ends[1].distance(expected * dvec3(1.0, -1.0, 1.0)) < 1e-9);
    // All the way round, the ends meet
    let mut mesh = rod();
    let bend = Deform::Bend {
        angle: 360.0,
        toward: DVec3::Z,
        is_centered: false,
    };
    mesh.deform(DVec3::Y, [0.0, 1.0], bend).unwrap();
    let ends = ["top", "bottom"].map(|tag| center(&mesh, &faces(&mesh, tag)));
    assert!(ends[0].distance(ends[1]) < 1e-9);
}

#[test]
fn twist_and_taper() {
    let mut mesh = rod();
    mesh.deform(DVec3::Y, [0.0, 1.0], Deform::Twist(90.0))
        .unwrap();
    counts(&mesh);
    // The sides are not flat any more, so the volume changes a little
    assert!((mesh.volume() - 0.08).abs() < 0.003);
    let middle = mesh.verts().filter(|&v| mesh.point(v).y.abs() < 1e-9);
    // Turned by 45 degrees there
    let middle: Vec<DVec3> = middle.map(|v| mesh.point(v)).collect();
    assert_eq!(middle.len(), 4);
    assert!(middle.iter().all(|p| (p.x * p.z).abs() < 1e-9));

    let mut mesh = cylinder(1.0, 3.0, 64, 1, true).unwrap();
    let volume = mesh.volume();
    mesh.deform(DVec3::Y, [0.0, 1.0], Deform::Taper(0.5))
        .unwrap();
    close(mesh.volume(), volume / 3.0 * (1.0 + 0.5 + 0.25));
    assert!(!mesh.has_sections(DVec3::Y));
    assert!(rod().has_sections(DVec3::Y) && !rod().has_sections(DVec3::X));

    for (axis, range, deform, expected) in [
        (
            DVec3::Y,
            [0.5, 0.2],
            Deform::Twist(1.0),
            "the range must be from 0 to 1",
        ),
        (
            DVec3::Y,
            [0.0, 1.0],
            Deform::Taper(0.0),
            "the factor must be larger",
        ),
        (
            DVec3::Y,
            [0.0, 1.0],
            Deform::Bend {
                angle: 10.0,
                toward: DVec3::Y,
                is_centered: false,
            },
            "the object cannot bend",
        ),
    ] {
        let error = mesh.deform(axis, range, deform).unwrap_err().to_string();
        assert!(error.starts_with(expected), "{error}");
    }
    let error = sheet(2).deform(DVec3::Y, [0.0, 1.0], Deform::Twist(9.0));
    let error = error.unwrap_err().to_string();
    assert_eq!(error, "the object has no length along this axis");
}
