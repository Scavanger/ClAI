//! Parts that float or reach into each other.

mod common;

use clai_mesh::glam::{DAffine3, DVec3, dvec3};
use clai_mesh::primitives::{cuboid, cylinder, grid, sphere};
use clai_mesh::{Bodies, Floating, Mesh, Overlap, Volumes};
use common::*;

fn floating(parts: &[(&Mesh, DVec3)]) -> Vec<Floating> {
    let mut bodies = Bodies::default();
    for (mesh, place) in parts {
        bodies.add(mesh, &DAffine3::from_translation(*place));
    }
    bodies.floating()
}

fn overlaps(parts: &[(&Mesh, DVec3)]) -> Vec<Overlap> {
    let mut volumes = Volumes::default();
    for (i, (mesh, place)) in parts.iter().enumerate() {
        volumes.add(i, mesh, &DAffine3::from_translation(*place));
    }
    volumes.overlaps()
}

#[test]
fn parts_float_if_nothing_holds_them() {
    let (block, small) = (cube(1), cuboid(DVec3::splat(0.2), [1; 3]).unwrap());
    let at = |y: f64| (&small, dvec3(0.1, y, 0.0));
    let base = (&block, DVec3::ZERO);
    assert_eq!(floating(&[base]), []);
    assert_eq!(floating(&[]), []);
    // On top, a little inside and completely inside
    for y in [0.6, 0.6005, 0.55, 0.0] {
        assert_eq!(floating(&[base, at(y)]), [], "{y}");
    }
    let found = floating(&[base, at(0.65), at(0.85)]);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].bodies, [1, 2]);
    assert!(found[0].is_whole);
    let (nearest, distance) = found[0].nearest.unwrap();
    assert_eq!(nearest, 0);
    close(distance, 0.05);

    // What stands beside it or at the height zero does not float
    assert_eq!(floating(&[base, (&small, dvec3(3.0, -0.4, 0.0))]), []);
    assert_eq!(floating(&[base, (&small, dvec3(3.0, 0.1, 0.0))]), []);
    assert_eq!(floating(&[base, (&small, dvec3(3.0, 0.3, 0.0))]).len(), 1);
}

#[test]
fn parts_float_inside_a_hollow_body() {
    let mut inside = cube(1);
    inside.flip();
    let hollow = both(&cuboid(DVec3::splat(1.5), [1; 3]).unwrap(), &inside);
    let ball = sphere(0.2, 16, 8).unwrap();
    assert_eq!(
        floating(&[(&hollow, DVec3::ZERO), (&ball, DVec3::ZERO)]).len(),
        1
    );
    let found = floating(&[(&hollow, DVec3::ZERO), (&ball, dvec3(0.3, 0.0, 0.0))]);
    assert_eq!(found, []);
}

#[test]
fn pieces_of_a_mesh_can_float() {
    let small = cuboid(DVec3::splat(0.2), [1; 3]).unwrap();
    let mut lifted = small.clone();
    lifted.transform(&DAffine3::from_translation(DVec3::Y * 0.7));
    let mesh = both(&cube(1), &lifted);
    let found = floating(&[(&mesh, DVec3::ZERO)]);
    assert_eq!(found.len(), 1);
    assert_eq!((&found[0].bodies[..], found[0].is_whole), (&[0][..], false));
    let (nearest, distance) = found[0].nearest.unwrap();
    assert_eq!(nearest, 0);
    close(distance, 0.1);
}

#[test]
fn overlaps_are_measured() {
    let block = cube(1);
    let rod = cylinder(0.1, 1.0, 16, 1, true).unwrap();
    // Parts that only touch do not overlap
    for by in [DVec3::X, dvec3(1.0, 1.0, 0.0), DVec3::X * 1.5] {
        assert_eq!(overlaps(&[(&block, DVec3::ZERO), (&block, by)]), [], "{by}");
    }
    let found = overlaps(&[(&block, DVec3::ZERO), (&rod, DVec3::Y * 0.97)]);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].bodies, [0, 1]);
    close(found[0].depth.unwrap(), 0.03);
    assert!(found[0].center.distance(DVec3::Y * 0.485) < 1e-9);

    // Without lines in which the surfaces cross
    let small = cuboid(DVec3::splat(0.2), [1; 3]).unwrap();
    for by in [DVec3::ZERO, dvec3(0.4, 0.0, 0.0)] {
        for pair in [
            [(&block, DVec3::ZERO), (&small, by)],
            [(&small, by), (&block, DVec3::ZERO)],
        ] {
            let found = overlaps(&pair);
            assert_eq!(found.len(), 1, "{by}");
            close(found[0].depth.unwrap(), 0.2);
        }
    }
    let found = overlaps(&[(&block, DVec3::ZERO), (&block, DVec3::ZERO)]);
    close(found[0].depth.unwrap(), 1.0);
}

#[test]
fn open_meshes_can_overlap() {
    let floor = grid(clai_mesh::glam::dvec2(4.0, 4.0), [4, 4]).unwrap();
    let block = cube(1);
    let found = overlaps(&[(&floor, DVec3::ZERO), (&block, DVec3::ZERO)]);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].depth, None);
    assert!(found[0].center.length() < 1e-9);
    assert_eq!(
        overlaps(&[(&floor, DVec3::ZERO), (&block, DVec3::Y * 0.5)]),
        []
    );
}

#[test]
fn mirrored_and_scaled_meshes_are_compared_in_the_scene() {
    let block = cube(1);
    let mut volumes = Volumes::default();
    volumes.add(4, &block, &DAffine3::from_scale(dvec3(-2.0, 1.0, 1.0)));
    volumes.add(7, &block, &DAffine3::from_translation(DVec3::X * 1.4));
    let found = volumes.overlaps();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].bodies, [4, 7]);
    close(found[0].depth.unwrap(), 0.1);
}
