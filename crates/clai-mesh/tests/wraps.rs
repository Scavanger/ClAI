//! Flat meshes on curved surfaces.

mod common;

use clai_mesh::glam::{DAffine3, DQuat, DVec2, DVec3, dvec3};
use clai_mesh::primitives::{cuboid, cylinder, grid, sphere};
use clai_mesh::{Bevel, Element, Mesh};
use common::close;
use std::f64::consts::{PI, TAU};

/// A sheet that looks to +Z, like the frames below.
fn sheet(width: f64, height: f64) -> Mesh {
    let mut mesh = grid(DVec2::new(width, height), [1; 2]).unwrap();
    mesh.transform(&DAffine3::from_rotation_x(PI / 2.0));
    mesh
}

fn assert_point(a: DVec3, b: DVec3) {
    assert!(a.distance(b) < 1e-6, "{a} is not {b}");
}

fn frame(at: DVec3, turn: DQuat) -> DAffine3 {
    DAffine3::from_rotation_translation(turn, at)
}

/// Lays a mesh that was made around the origin onto another one.
fn wrapped(mut mesh: Mesh, target: &Mesh, frame: &DAffine3, offset: f64) -> Mesh {
    let was_closed = mesh.is_closed();
    mesh.transform(frame);
    assert_eq!(mesh.wrap(target, frame, offset), Ok(0));
    assert_eq!(mesh.validate(), Ok(()));
    assert_eq!(mesh.is_closed(), was_closed);
    mesh
}

/// Length of one side of a polygon around a circle with the radius one.
fn side(segments: u32) -> f64 {
    2.0 * (PI / f64::from(segments)).sin()
}

#[test]
fn lengths_stay_the_same_on_a_cylinder() {
    let target = cylinder(1.0, 4.0, 24, 1, true).unwrap();
    for (at, angle) in [(5.0, 0.0), (1.1, 0.3), (0.5, -2.0)] {
        let turn = DQuat::from_rotation_y(angle);
        let frame = frame(turn * dvec3(0.0, 0.4, at), turn);
        let mesh = wrapped(sheet(2.0, 0.5), &target, &frame, 0.0);
        // Every new edge lies on one of the cylinder, so nothing is cut off
        close(mesh.area(), 1.0);
        let bounds = mesh.bounds().unwrap();
        close(bounds.min.y, 0.15);
        close(bounds.max.y, 0.65);
        for v in mesh.verts() {
            let radius = mesh.point(v).with_y(0.0).length();
            assert!(((PI / 24.0).cos() - 1e-9..=1.0 + 1e-9).contains(&radius));
        }
        // Two radians have at least seven edges of 15 degrees between them
        assert!((7..=8).contains(&(mesh.face_count() - 1)));
    }
}

#[test]
fn a_band_closes_around_a_cylinder() {
    let target = cylinder(1.0, 2.0, 24, 1, true).unwrap();
    let frame = frame(dvec3(0.0, 0.0, 2.0), DQuat::IDENTITY);
    let mesh = wrapped(sheet(24.0 * side(24), 0.2), &target, &frame, 0.0);
    let (bounds, back) = (mesh.bounds().unwrap(), dvec3(0.0, 0.1, -1.0));
    assert_point(bounds.min, dvec3(-1.0, -0.1, -1.0));
    let middle = DAffine3::from_rotation_y(0.0).transform_point3(back);
    let ends = mesh.verts().filter(|&v| {
        let p = mesh.point(v);
        p.x.abs() < 1e-9 && p.z < 0.0 && p.distance(middle) < 1e-9
    });
    assert_eq!(ends.count(), 2);
}

#[test]
fn slanted_strips_become_spirals() {
    let target = cylinder(1.0, 8.0, 96, 1, true).unwrap();
    let turn = DQuat::from_rotation_z(0.5);
    let length = TAU / 0.5f64.cos();
    let strip = cuboid(dvec3(length, 0.02, 0.02), [1; 3]).unwrap();
    let frame = frame(dvec3(0.0, 0.0, 2.0), turn);
    let mesh = wrapped(strip, &target, &frame, 0.0);
    // Once around the cylinder, as high as without bending
    let bounds = mesh.bounds().unwrap();
    assert!((bounds.size().y - length * 0.5f64.sin()).abs() < 0.03);
    assert!((bounds.size().x - 2.0).abs() < 0.03);
}

#[test]
fn details_keep_their_height_on_a_sphere() {
    let target = sphere(1.0, 48, 24).unwrap();
    for (direction, angle) in [
        (dvec3(0.0, 0.0, 1.0), 0.0),
        (dvec3(1.0, 1.0, 1.0), 0.4),
        (dvec3(-0.3, -1.0, 0.1), 2.0),
    ] {
        let z = direction.normalize();
        let turn = DQuat::from_rotation_arc(DVec3::Z, z) * DQuat::from_rotation_z(angle);
        let plate = cuboid(dvec3(0.8, 0.5, 0.1), [1; 3]).unwrap();
        let mesh = wrapped(plate, &target, &frame(z * 3.0, turn), 0.05);
        for v in mesh.verts() {
            let height = mesh.point(v).length() - 1.0;
            let nearest = if height > 0.05 { 0.1 } else { 0.0 };
            assert!((height - nearest).abs() < 0.01, "{height}");
        }
        // The plate is a part of a shell around the sphere, a little narrower at its ends
        let volume = mesh.volume();
        assert!((0.038..0.045).contains(&volume), "{volume}");
    }
}

#[test]
fn details_follow_rounded_edges() {
    let mut target = cuboid(DVec3::ONE, [1; 3]).unwrap();
    let edges = target.select_all(Element::Edge);
    let shape = Bevel {
        width: 0.2,
        segments: 6,
        profile: 0.5,
    };
    target.bevel(&edges, shape).unwrap();
    // From the front around an edge to the right side
    let strip = cuboid(dvec3(1.5, 0.1, 0.02), [1; 3]).unwrap();
    let mesh = wrapped(
        strip,
        &target,
        &frame(dvec3(0.3, 0.0, 2.0), DQuat::IDENTITY),
        0.0,
    );
    let bounds = mesh.bounds().unwrap();
    assert!((bounds.max.x - 0.51).abs() < 1e-6, "{bounds:?}");
    assert!((bounds.max.z - 0.51).abs() < 1e-6, "{bounds:?}");
    assert!(bounds.min.x > -0.46 && bounds.min.z < 0.0);

    // Flat surfaces only move it
    let plate = cuboid(dvec3(0.3, 0.2, 0.1), [1; 3]).unwrap();
    let mesh = wrapped(
        plate,
        &target,
        &frame(dvec3(0.0, 0.1, 2.0), DQuat::IDENTITY),
        0.05,
    );
    assert_eq!(mesh.face_count(), 6);
    let bounds = mesh.bounds().unwrap();
    assert_point(bounds.min, dvec3(-0.15, 0.0, 0.5));
    assert_point(bounds.max, dvec3(0.15, 0.2, 0.6));
}

#[test]
fn existing_edges_are_used() {
    let target = cylinder(1.0, 2.0, 36, 1, true).unwrap();
    let frame = frame(dvec3(0.0, 0.0, 2.0), DQuat::IDENTITY);
    let mut strip = cuboid(dvec3(1.0, 0.1, 0.1), [40, 1, 1]).unwrap();
    let faces = strip.face_count();
    strip.transform(&frame);
    strip.wrap(&target, &frame, 0.0).unwrap();
    assert_eq!(strip.face_count(), faces);
}

#[test]
fn borders_and_wrong_places_are_reported() {
    let open = cylinder(1.0, 1.0, 24, 1, false).unwrap();
    let place = frame(dvec3(0.0, 0.4, 2.0), DQuat::IDENTITY);
    let mut mesh = sheet(0.2, 0.4);
    mesh.transform(&place);
    // The upper half goes on straight behind the border
    let beyond = mesh.wrap(&open, &place, 0.0).unwrap();
    assert!(beyond >= 2, "{beyond}");
    close(mesh.bounds().unwrap().max.y, 0.6);

    let before = mesh.area();
    for (at, turn) in [
        (dvec3(3.0, 0.0, 2.0), DQuat::IDENTITY),
        (dvec3(0.0, 2.0, 0.0), DQuat::IDENTITY),
    ] {
        let error = mesh.wrap(&open, &frame(at, turn), 0.0).unwrap_err();
        assert!(error.to_string().contains("misses the surface"), "{error}");
    }
    close(mesh.area(), before);
}
