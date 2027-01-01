//! Tests of surfaces that things stand on.

mod common;

use clai_mesh::glam::{DAffine3, DQuat, DVec2, DVec3, dvec2, dvec3};
use clai_mesh::primitives::{cylinder, grid};
use clai_mesh::{Ground, Mesh, Site};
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

#[test]
fn ground_can_be_made_level() {
    let slope = |count: u32| {
        let mut mesh = grid(DVec2::splat(10.0), [count; 2]).unwrap();
        let verts: Vec<_> = mesh.verts().collect();
        for v in verts {
            let p = mesh.point(v);
            mesh.set_point(v, dvec3(p.x, 0.5 * p.x, p.z));
        }
        mesh
    };
    let height = |mesh: &Mesh, place: &DAffine3, x: f64, z: f64| {
        ground(&[(mesh, *place)]).height(x, z).unwrap()
    };

    // The coordinates of the site are those after the transform
    let place = DAffine3::from_translation(dvec3(100.0, 5.0, 0.0));
    let square = [(99.0, -1.0), (101.0, -1.0), (101.0, 1.0), (99.0, 1.0)];
    let mut site = Site::Area {
        corners: square.map(|(x, z)| dvec2(x, z)).to_vec(),
        height: None,
    };
    let mut mesh = slope(40);
    let faces = mesh.level(&site, 1.0, &place);
    assert_eq!(mesh.count(&faces).unwrap(), 64);
    for (x, z) in [(99.0, -1.0), (100.3, 0.1), (101.0, 1.0)] {
        assert!((height(&mesh, &place, x, z) - 5.0).abs() < 1e-9);
    }
    // In between it is neither level nor as before
    let between = height(&mesh, &place, 102.0, 0.0);
    assert!(between > 5.0 && between < 6.0, "{between}");
    assert!((height(&mesh, &place, 103.0, 0.0) - 6.5).abs() < 1e-9);

    // Without a slope around it, only the faces that touch the site change
    if let Site::Area { height, .. } = &mut site {
        *height = Some(3.0);
    }
    let mut mesh = slope(40);
    mesh.level(&site, 0.0, &place);
    assert!((height(&mesh, &place, 100.9, 0.9) - 3.0).abs() < 1e-9);
    assert!((height(&mesh, &place, 102.0, 0.0) - 6.0).abs() < 1e-9);

    // A road follows the heights of its points
    let road = Site::Strip {
        points: vec![dvec3(0.0, 1.0, -5.0), dvec3(0.0, 2.0, 5.0)],
        width: 2.0,
    };
    let mut mesh = slope(20);
    mesh.level(&road, 0.5, &DAffine3::IDENTITY);
    for (x, z, y) in [(0.0, 0.0, 1.5), (0.9, -3.0, 1.2), (-0.9, 3.0, 1.8)] {
        assert!((height(&mesh, &DAffine3::IDENTITY, x, z) - y).abs() < 1e-9);
    }
}
