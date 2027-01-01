//! Tests of surfaces that things stand on.

mod common;

use clai_mesh::glam::{DAffine3, DQuat, DVec3, dvec3};
use clai_mesh::primitives::{cylinder, grid};
use clai_mesh::{Ground, Mesh};
use common::{close, cube, faces};

fn ground(parts: &[(&Mesh, DAffine3)]) -> Ground {
    let triangles = parts
        .iter()
        .flat_map(|(mesh, place)| mesh.triangles_in(None, place).unwrap());
    Ground::new(triangles.collect())
}

fn at(x: f64, y: f64, z: f64) -> DAffine3 {
    DAffine3::from_translation(dvec3(x, y, z))
}

#[test]
fn the_highest_point_counts() {
    let cube = cube(3);
    let steps = ground(&[(&cube, at(0.0, 0.0, 0.0)), (&cube, at(0.5, 1.0, 0.0))]);
    for (x, expected) in [
        (-0.3, Some(0.5)),
        (0.3, Some(1.5)),
        (1.0, Some(1.5)),
        (1.1, None),
    ] {
        assert_eq!(steps.height(x, 0.1), expected, "{x}");
    }
    assert_eq!(steps.bounds().unwrap().max, dvec3(1.0, 1.5, 0.5));
    assert_eq!(Ground::new(Vec::new()).height(0.0, 0.0), None);
}

#[test]
fn things_go_up_or_down_until_they_touch() {
    let (small, large) = (cube(1), cube(2));
    let table = ground(&[(&large, DAffine3::from_scale(dvec3(4.0, 1.0, 4.0)))]);
    for (x, y, expected) in [
        (0.0, 3.0, Some(-2.0)),
        (0.0, 0.0, Some(1.0)),
        // Half of it stands over the edge, or it only touches the side
        (2.0, 1.0, Some(0.0)),
        (2.5, 0.0, None),
        (9.0, 0.0, None),
    ] {
        let lift = table.lift(&ground(&[(&small, at(x, y, 0.2))]));
        assert_eq!(lift.map(|lift| (lift * 1e9).round() / 1e9), expected, "{x}");
    }
    // A lid of the same size
    let lid = ground(&[(&large, DAffine3::from_translation(DVec3::Y * 5.0))]);
    close(
        ground(&[(&large, DAffine3::IDENTITY)]).lift(&lid).unwrap(),
        -4.0,
    );

    // Neither has a point above the other one where two edges cross
    let turn = |rotation| DAffine3::from_rotation_translation(rotation, DVec3::ZERO);
    let rod = cylinder(0.1, 4.0, 4, 1, true).unwrap();
    let lying = |rotation: DQuat, y: f64| at(0.0, y, 0.0) * turn(rotation);
    let along_x = DQuat::from_rotation_z(std::f64::consts::FRAC_PI_2);
    let along_z = DQuat::from_rotation_x(std::f64::consts::FRAC_PI_2);
    let crossed = ground(&[(&rod, lying(along_x, 0.0))]);
    let lift = crossed
        .lift(&ground(&[(&rod, lying(along_z, 1.0))]))
        .unwrap();
    assert!((lift + 0.8).abs() < 1e-6, "{lift}");
}

#[test]
fn things_can_sink_until_nothing_hangs_in_the_air() {
    // A slope that rises by half a metre for each metre
    let slope = grid([10.0, 10.0].into(), [10, 10]).unwrap();
    let tilt = DAffine3::from_rotation_z(0.5f64.atan());
    let slope = ground(&[(&slope, tilt)]);
    let house = ground(&[(&cube(1), at(0.0, 0.5, 0.0))]);
    assert!((slope.lift(&house).unwrap() - 0.25).abs() < 1e-5);
    assert!((slope.lift_sunk(&house).unwrap() + 0.25).abs() < 1e-5);
}

#[test]
fn the_closest_place_of_a_selection_is_found() {
    let cube = cube(2);
    let place = at(5.0, 0.0, 0.0);
    let right = faces(&cube, "right");
    let hit = cube
        .closest(&right, dvec3(9.0, 0.3, 2.0), &place)
        .unwrap()
        .unwrap();
    assert!(hit.point.distance(dvec3(5.5, 0.3, 0.5)) < 1e-12, "{hit:?}");
    assert!(hit.normal.distance(DVec3::X) < 1e-12);
    let none = faces(&cube, "nothing");
    assert_eq!(cube.closest(&none, DVec3::ZERO, &place).unwrap(), None);
}
