//! Tests of the basic shapes.

use clai_mesh::glam::{DVec3, dvec2, dvec3};
use clai_mesh::{Element, Mesh, Selection, primitives as shapes};
use std::f64::consts::PI;

/// Checks the structure and returns the number of vertices, edges and faces.
fn counts(mesh: &Mesh) -> [usize; 3] {
    mesh.validate().unwrap();
    [mesh.vert_count(), mesh.edge_count(), mesh.face_count()]
}

fn tag_counts(mesh: &Mesh) -> Vec<(&str, usize)> {
    mesh.tag_counts(Element::Face)
}

fn select(mesh: &Mesh, query: &str) -> Selection {
    mesh.select(Element::Face, &query.parse().unwrap())
}

fn normal(mesh: &Mesh, query: &str) -> DVec3 {
    let selection = select(mesh, query);
    let measured = mesh.measure(&selection, &Default::default()).unwrap();
    measured.unwrap().normal
}

fn assert_near(value: f64, expected: f64, tolerance: f64) {
    assert!(
        (value - expected).abs() <= tolerance * expected.abs(),
        "{value} instead of {expected}"
    );
}

/// Closed, facing outwards and centred, with exactly this size.
fn assert_solid(mesh: &Mesh, size: DVec3) {
    assert!(mesh.is_closed());
    assert!(mesh.volume() > 0.0);
    let bounds = mesh.bounds().unwrap();
    assert_eq!(bounds.size(), size);
    assert_eq!(bounds.center(), DVec3::ZERO);
    let euler = mesh.vert_count() + mesh.face_count() - mesh.edge_count();
    assert!(euler == 2 || euler == 0, "{euler}");
}

#[test]
fn cuboid_names_its_sides() {
    let size = dvec3(1.0, 0.6, 0.3);
    let mesh = shapes::cuboid(size, [1, 1, 1]).unwrap();
    assert_eq!(counts(&mesh), [8, 12, 6]);
    assert_solid(&mesh, size);
    for (tag, direction) in [
        ("right", DVec3::X),
        ("left", DVec3::NEG_X),
        ("top", DVec3::Y),
        ("bottom", DVec3::NEG_Y),
        ("front", DVec3::Z),
        ("back", DVec3::NEG_Z),
    ] {
        assert!(normal(&mesh, tag).distance(direction) < 1e-12, "{tag}");
    }
    assert_eq!(
        select(&mesh, "side"),
        select(&mesh, "front|back|left|right")
    );

    let mesh = shapes::cuboid(size, [2, 3, 4]).unwrap();
    assert_eq!(counts(&mesh), [54, 104, 52]);
    assert_solid(&mesh, size);
    assert_near(mesh.volume(), 0.18, 1e-12);
    assert_eq!(mesh.count(&select(&mesh, "front")), Ok(6));
    assert!(normal(&mesh, "left").distance(DVec3::NEG_X) < 1e-12);
}

#[test]
fn grid_names_its_borders() {
    let mesh = shapes::grid(dvec2(2.0, 1.0), [4, 3]).unwrap();
    assert_eq!(counts(&mesh), [20, 31, 12]);
    assert_eq!(normal(&mesh, "top"), DVec3::Y);
    assert_eq!(
        mesh.tag_counts(Element::Edge),
        [("front", 4), ("back", 4), ("right", 3), ("left", 3)]
    );
    let front = mesh.select(Element::Edge, &"front".parse().unwrap());
    let measured = mesh.measure(&front, &Default::default()).unwrap().unwrap();
    assert_eq!(measured.center, dvec3(0.0, 0.0, 0.5));
}

#[test]
fn sizes_are_exact_for_any_number_of_segments() {
    for n in 1..60 {
        let mesh = shapes::cuboid(DVec3::splat(0.1), [n, 1, 1]).unwrap();
        assert_solid(&mesh, DVec3::splat(0.1));
        let mesh = shapes::grid(dvec2(0.1, 0.7), [n, n]).unwrap();
        let expected = ["front", "back", "right", "left"].map(|tag| (tag, n as usize));
        assert_eq!(mesh.tag_counts(Element::Edge), expected);
    }
}

#[test]
fn cylinder_and_cone_have_caps() {
    let mesh = shapes::cylinder(0.5, 2.0, 32, 1, true).unwrap();
    assert_eq!(counts(&mesh), [64, 96, 34]);
    assert_solid(&mesh, dvec3(1.0, 2.0, 1.0));
    assert_near(mesh.volume(), PI * 0.5, 0.01);
    assert_eq!(tag_counts(&mesh), [("side", 32), ("bottom", 1), ("top", 1)]);
    assert_eq!(normal(&mesh, "top"), DVec3::Y);

    let open = shapes::cylinder(0.5, 2.0, 8, 3, false).unwrap();
    assert_eq!(counts(&open), [32, 56, 24]);
    assert_eq!(open.edges().filter(|&e| open.is_border(e)).count(), 16);

    let pointed = shapes::cone([1.0, 0.0], 3.0, 64, 2, true).unwrap();
    assert_eq!(counts(&pointed), [129, 256, 129]);
    assert_solid(&pointed, dvec3(2.0, 3.0, 2.0));
    assert_near(pointed.volume(), PI, 0.01);

    let upside_down = shapes::cone([0.0, 1.0], 3.0, 64, 1, true).unwrap();
    assert_solid(&upside_down, dvec3(2.0, 3.0, 2.0));
    assert_eq!(tag_counts(&upside_down), [("side", 64), ("top", 1)]);
}

#[test]
fn prism_numbers_its_sides_from_the_front() {
    let mesh = shapes::prism(4, 1.0, 1.0, true).unwrap();
    assert_eq!(counts(&mesh), [8, 12, 6]);
    for (tag, direction) in [
        ("side1", DVec3::Z),
        ("side2", DVec3::X),
        ("side3", DVec3::NEG_Z),
        ("side4", DVec3::NEG_X),
    ] {
        assert!(normal(&mesh, tag).distance(direction) < 1e-12, "{tag}");
    }
    let hexagon = shapes::prism(6, 1.0, 1.0, true).unwrap();
    assert!(hexagon.is_closed());
    assert_near(hexagon.volume(), 1.5 * 3f64.sqrt(), 1e-12);
    assert_eq!(hexagon.count(&select(&hexagon, "side")), Ok(6));
}

#[test]
fn sphere_has_two_halves() {
    let mesh = shapes::sphere(0.5, 32, 16).unwrap();
    assert_eq!(counts(&mesh), [482, 992, 512]);
    assert_solid(&mesh, DVec3::ONE);
    assert_near(mesh.volume(), PI / 6.0, 0.02);
    assert_eq!(
        tag_counts(&mesh),
        [("lower", 256), ("bottom", 32), ("upper", 256), ("top", 32)]
    );
    assert!(normal(&mesh, "upper").distance(DVec3::Y) < 1e-12);
    // An uneven number of rings leaves one around the equator
    let mesh = shapes::sphere(0.5, 8, 3).unwrap();
    assert_eq!(mesh.count(&select(&mesh, "!upper & !lower")), Ok(8));
}

#[test]
fn torus_has_four_quarters() {
    let mesh = shapes::torus(1.0, 0.25, 48, 16).unwrap();
    assert_eq!(counts(&mesh), [768, 1536, 768]);
    assert_solid(&mesh, dvec3(2.5, 0.5, 2.5));
    assert_near(mesh.volume(), 2.0 * PI * PI * 0.0625, 0.03);
    let tags = tag_counts(&mesh);
    assert!(tags.iter().all(|&(_, count)| count == 384), "{tags:?}");
    let upper = select(&mesh, "outer & upper");
    assert_eq!(mesh.count(&upper), Ok(192));
}

#[test]
fn impossible_shapes_are_refused() {
    let message = |result: Result<Mesh, shapes::ShapeError>| result.unwrap_err().to_string();
    let one = [1, 1, 1];
    assert_eq!(
        message(shapes::cuboid(dvec3(1.0, -1.0, 1.0), one)),
        "the size must be larger than zero"
    );
    assert_eq!(
        message(shapes::cylinder(1.0, f64::NAN, 8, 1, true)),
        "the height must be larger than zero"
    );
    assert_eq!(
        message(shapes::sphere(1.0, 2, 8)),
        "segments: at least 3 needed"
    );
    assert_eq!(
        message(shapes::cone([0.0, 0.0], 1.0, 8, 1, true)),
        "one radius must be larger than zero"
    );
    assert_eq!(
        message(shapes::torus(1.0, 1.0, 8, 8)),
        "the tube radius must be smaller than the ring radius"
    );
    assert_eq!(
        message(shapes::grid(dvec2(1.0, 1.0), [u32::MAX, u32::MAX])),
        "this would create 18446744065119617025 faces, the limit is 4000000"
    );
}
