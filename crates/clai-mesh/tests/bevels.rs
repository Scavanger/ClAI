//! Tests of bevels.

mod common;

use clai_mesh::glam::{DVec3, dvec3};
use clai_mesh::primitives::{cuboid, cylinder, sphere, torus};
use clai_mesh::{Bevel, Direction, Element, Mesh, Motion, Polygons, Selection};
use common::*;

fn bevel(width: f64, segments: u32) -> Bevel {
    Bevel {
        width,
        segments,
        profile: 0.5,
    }
}

/// Bevels the selection and checks that the width was not reduced.
#[track_caller]
fn apply(mesh: &mut Mesh, selection: &Selection, shape: Bevel) -> Selection {
    let bevelled = mesh.bevel(selection, shape).unwrap();
    assert_eq!(bevelled.width, shape.width);
    mesh.validate().unwrap();
    assert!(mesh.faces().all(|f| mesh.face_area(f) > 1e-9));
    bevelled.faces
}

fn all(mesh: &Mesh, element: Element) -> Selection {
    mesh.select_all(element)
}

/// Faces of a patch between k arcs.
fn patch(k: usize, segments: usize) -> usize {
    let half = segments / 2;
    match segments % 2 {
        0 => k * half * half,
        _ => k * half * (half + 1) + 1,
    }
}

#[test]
fn all_edges_of_a_box() {
    let mut mesh = cube(1);
    let edges = all(&mesh, Element::Edge);
    let faces = apply(&mut mesh, &edges, bevel(0.1, 1));
    assert_eq!(counts(&mesh), [24, 48, 26]);
    assert_eq!(count(&mesh, &faces), 20);
    assert_eq!(faces, common::faces(&mesh, "bevel"));
    assert_eq!(count(&mesh, &common::faces(&mesh, "top & !bevel")), 1);
    assert_eq!(count(&mesh, &edges), 0);
    let w: f64 = 0.1;
    close(
        mesh.volume(),
        1.0 - 6.0 * w * w * (1.0 - 2.0 * w) - 20.0 / 3.0 * w.powi(3),
    );

    for segments in 2..=9 {
        let mut mesh = cube(1);
        let edges = all(&mesh, Element::Edge);
        let faces = apply(&mut mesh, &edges, bevel(0.2, segments));
        let segments = segments as usize;
        assert_eq!(count(&mesh, &faces), 12 * segments + 8 * patch(3, segments));
        assert!(mesh.is_closed());
        // Every point has the same distance from a smaller box inside
        for v in mesh.verts() {
            let point = mesh.point(v);
            let inside = point.clamp(DVec3::splat(-0.3), DVec3::splat(0.3));
            close(point.distance(inside), 0.2);
        }
        // All faces look outwards
        for f in mesh.faces() {
            assert!(mesh.face_normal(f).dot(mesh.face_center(f)) > 0.0);
        }
    }
}

#[test]
fn profiles_change_the_shape() {
    let volume = |segments, profile| {
        let mut mesh = cube(1);
        let edges = all(&mesh, Element::Edge);
        let shape = Bevel {
            width: 0.2,
            segments,
            profile,
        };
        let bevelled = mesh.bevel(&edges, shape).unwrap();
        assert_eq!(bevelled.width, 0.2);
        mesh.validate().unwrap();
        mesh.volume()
    };
    let flat = volume(1, 0.5);
    close(volume(4, 0.25), flat);
    close(volume(5, 0.25), flat);
    close(volume(4, 1.0), 1.0);
    let volumes = [0.05, 0.15, 0.25, 0.4, 0.5, 0.7, 0.9, 1.0].map(|profile| volume(6, profile));
    assert!(volumes.is_sorted_by(|a, b| a < b), "{volumes:?}");
    // Close to the exact volume of a box with round edges
    let inner: f64 = 0.6;
    let round = inner.powi(3)
        + 6.0 * inner * inner * 0.2
        + 3.0 * std::f64::consts::PI * 0.04 * inner
        + 4.0 / 3.0 * std::f64::consts::PI * 0.008;
    // The points lie on it, so the faces are a little inside
    let missing = round - volume(32, 0.5);
    assert!((0.0..2e-4).contains(&missing), "{missing}");
}

#[test]
fn single_edges_and_lines() {
    let mut mesh = cube(1);
    let edge = near(&mesh, Element::Edge, dvec3(1.0, 1.0, 0.0));
    mesh.add_tag(&edge, "trim").unwrap();
    let faces = apply(&mut mesh, &edge, bevel(0.2, 3));
    assert_eq!(counts(&mesh), [14, 21, 9]);
    assert_eq!(faces, common::faces(&mesh, "bevel & trim"));

    let mut mesh = cube(1);
    let edge = near(&mesh, Element::Edge, dvec3(1.0, 1.0, 0.0));
    apply(&mut mesh, &edge, bevel(0.2, 1));
    close(mesh.volume(), 1.0 - 0.02);

    // Around the top, where two bevelled edges meet at each corner
    for segments in [1, 2, 5] {
        let mut mesh = cube(1);
        let top = common::faces(&mesh, "top");
        let edges = mesh.outline(&top).unwrap();
        apply(&mut mesh, &edges, bevel(0.2, segments));
        let segments = segments as usize;
        assert_eq!(counts(&mesh)[0], 4 + 4 * (segments + 1));
        assert_eq!(counts(&mesh)[2], 6 + 4 * segments);
        assert_eq!(count(&mesh, &common::faces(&mesh, "side & !bevel")), 4);
    }

    // The edges of a cylinder stay round
    let mut mesh = cylinder(1.0, 2.0, 24, 1, true).unwrap();
    let edges = sharp(&mesh);
    assert_eq!(count(&mesh, &edges), 48);
    apply(&mut mesh, &edges, bevel(0.1, 4));
    assert_eq!(counts(&mesh)[2], 26 + 48 * 4);
    let rim = mesh.verts().filter(|&v| mesh.point(v).y > 0.999);
    let radii: Vec<f64> = rim.map(|v| mesh.point(v).with_y(0.0).length()).collect();
    assert_eq!(radii.len(), 24);
    // The width is measured on the flat faces
    let expected = 1.0 - 0.1 / (std::f64::consts::PI / 24.0).cos();
    radii.into_iter().for_each(|radius| close(radius, expected));
}

#[test]
fn bevels_end_at_vertices_that_stay() {
    // Part of a longer edge
    let mut mesh = cube(3);
    let edge = near(&mesh, Element::Edge, dvec3(0.5, 0.5, 0.0));
    for segments in [1, 2, 4] {
        let mut mesh = mesh.clone();
        let before = counts(&mesh);
        apply(&mut mesh, &edge, bevel(0.1, segments));
        let segments = segments as usize;
        assert_eq!(counts(&mesh)[0], before[0] + 2 * (segments + 1));
        assert_eq!(counts(&mesh)[2], before[2] + 3 * segments);
        assert!(mesh.is_closed());
    }
    let keep = Bevel {
        profile: 1.0,
        ..bevel(0.1, 4)
    };
    mesh.bevel(&edge, keep).unwrap();
    mesh.validate().unwrap();
    close(mesh.volume(), 1.0);

    // At the border of an open box
    let mut mesh = cube(1);
    let top = faces(&mesh, "top");
    mesh.delete(&top).unwrap();
    let edges = [1.0, -1.0].map(|x| near(&mesh, Element::Edge, dvec3(x, 0.0, 1.0)));
    let edges = edges[0].union(&edges[1]).unwrap();
    apply(&mut mesh, &edges, bevel(0.1, 3));
    assert_eq!(counts(&mesh), [8 + 4 * 3, 10 + 2 * (4 + 2 * 3), 5 + 6]);
    let bottom = faces(&mesh, "bottom");
    assert_eq!(count(&mesh, &bottom), 1);

    // All edges inside a sheet, some of them end at the border
    let mut mesh = sheet(3);
    let area = mesh.area();
    let edges = all(&mesh, Element::Edge);
    apply(&mut mesh, &edges, bevel(0.1, 2));
    close(mesh.area(), area);
    let mut mesh = sheet(2);
    let edges = all(&mesh, Element::Edge);
    apply(&mut mesh, &edges, bevel(0.1, 3));
    close(mesh.area(), 4.0);
}

/// An L with a depth of one.
fn corner_shape() -> Mesh {
    let outline = [(0, 0), (2, 0), (2, 1), (1, 1), (1, 2), (0, 2)];
    let mut polygons = Polygons::default();
    for z in [0.0, 1.0] {
        for (x, y) in outline {
            polygons.point(dvec3(f64::from(x), f64::from(y), z));
        }
    }
    polygons.face((0..6).rev());
    polygons.face(6..12);
    for i in 0..6 {
        let next = (i + 1) % 6;
        polygons.face([i, next, next + 6, i + 6]);
    }
    Mesh::from_polygons(&polygons).unwrap().mesh
}

#[test]
fn hollow_corners_and_other_shapes() {
    for segments in 1..=6 {
        let mut mesh = corner_shape();
        let edges = all(&mesh, Element::Edge);
        apply(&mut mesh, &edges, bevel(0.1, segments));
        assert!(mesh.is_closed());
        assert!((mesh.volume() - 3.0).abs() < 0.12);
        assert!(mesh.area() < 14.0);

        // The hollow edge gets filled
        let mut mesh = corner_shape();
        let edge = near(&mesh, Element::Edge, dvec3(1.0, 1.0, 0.5));
        apply(&mut mesh, &edge, bevel(0.1, segments));
        assert!(mesh.volume() > 3.0);

        for (mut mesh, width) in [
            (torus(1.0, 0.3, 12, 8).unwrap(), 0.02),
            (sphere(1.0, 12, 8).unwrap(), 0.02),
            (cylinder(1.0, 1.0, 5, 1, true).unwrap(), 0.1),
        ] {
            let volume = mesh.volume();
            let edges = all(&mesh, Element::Edge);
            apply(&mut mesh, &edges, bevel(width, segments));
            assert!(mesh.is_closed());
            assert!(mesh.volume() < volume && mesh.volume() > 0.9 * volume);
        }
    }
}

#[test]
fn corners_of_a_recess_are_smooth() {
    for depth in [-0.3, 0.3] {
        for segments in 4..=8 {
            let mut mesh = cube(1);
            let front = faces(&mesh, "front");
            mesh.inset(&front, 0.25, 0.0, false).unwrap();
            mesh.extrude(&front, depth, Direction::Normals).unwrap();
            let edges = sharp(&mesh);
            assert_eq!(count(&mesh, &edges), 24);
            apply(&mut mesh, &edges, bevel(0.06, segments));
            assert!(mesh.is_closed());
            assert_eq!(count(&mesh, &sharp(&mesh)), 0, "{depth} {segments}");
        }
    }
}

/// The inner corners of a cross-shaped recess have four edges each, and the bevel ends there.
#[test]
fn bevels_can_end_at_hollow_corners() {
    for (depth, segments) in [-0.2, 0.2]
        .into_iter()
        .flat_map(|d| (1..=6).map(move |s| (d, s)))
    {
        let mut mesh = cube(3);
        let cross = mesh.faces().filter(|&f| {
            let center = mesh.face_center(f);
            center.y > 0.49 && center.x.abs().min(center.z.abs()) < 0.1
        });
        let cross = Selection::of_faces(&mesh, cross);
        mesh.inset(&cross, 0.05, 0.0, false).unwrap();
        mesh.extrude(&cross, depth, Direction::Normals).unwrap();
        let upright = mesh.edges().filter(|&e| {
            let [a, b] = mesh.edge_verts(e).map(|v| mesh.point(v));
            (a.y - b.y).abs() > 0.1 && a.y.max(b.y) > 0.49 && a.x.abs().max(a.z.abs()) < 0.49
        });
        let upright = Selection::of_edges(&mesh, upright);
        assert_eq!(count(&mesh, &upright), 12);
        apply(&mut mesh, &upright, bevel(0.06, segments));
        assert!(mesh.is_closed());
        // Seen from above the surface has no folds
        let flat = mesh.faces().filter(|&f| mesh.face_normal(f).y.abs() > 0.9);
        let (upper, lower): (Vec<_>, Vec<_>) = flat.partition(|&f| mesh.face_normal(f).y > 0.0);
        assert_eq!(lower.len(), 9, "{depth} {segments}");
        close(upper.iter().map(|&f| mesh.face_area(f)).sum(), 1.0);
    }
}

#[test]
fn bevels_beside_edges_without_length_stay_closed() {
    // Thin walls can have such edges where both sides meet
    let block = cuboid(DVec3::ONE, [2; 3]).unwrap();
    let mut successes = 0;
    for short in block.edges().step_by(5) {
        let mut mesh = block.clone();
        let line = Selection::of_edges(&mesh, [short]);
        let [a, b] = mesh.edge_verts(short).map(|v| mesh.point(v));
        let to_point = Motion::Scale {
            factor: DVec3::ZERO,
            around: a.midpoint(b),
        };
        mesh.move_by(&line, to_point, 0.0).unwrap();
        for e in block.edges() {
            for segments in 1..4 {
                let mut mesh = mesh.clone();
                let edge = Selection::of_edges(&mesh, [e]);
                let result = mesh.bevel(&edge, bevel(0.05, segments));
                assert!(mesh.is_closed(), "{short:?} {e:?} {segments}");
                successes += usize::from(result.is_ok());
            }
        }
    }
    assert!(successes > 1000, "{successes}");
}

#[test]
fn vertices_can_be_bevelled() {
    let mut mesh = cube(1);
    let verts = all(&mesh, Element::Vert);
    let faces = apply(&mut mesh, &verts, bevel(0.25, 1));
    assert_eq!(counts(&mesh), [24, 36, 14]);
    assert_eq!(count(&mesh, &faces), 8);
    close(mesh.volume(), 1.0 - 8.0 * 0.25f64.powi(3) / 6.0);

    let mut mesh = cube(1);
    let vert = near(&mesh, Element::Vert, DVec3::ONE);
    let faces = apply(&mut mesh, &vert, bevel(0.4, 4));
    assert_eq!(count(&mesh, &faces), patch(3, 4));
    assert!(mesh.is_closed());
    assert!(mesh.volume() < 1.0 && mesh.volume() > 1.0 - 0.4f64.powi(3) / 6.0);

    // The corners of a sheet
    let mut mesh = sheet(1);
    let verts = all(&mesh, Element::Vert);
    let faces = apply(&mut mesh, &verts, bevel(0.3, 16));
    assert_eq!(count(&mesh, &faces), 0);
    assert_eq!(counts(&mesh), [4 * 17, 4 * 17, 1]);
    let circle = std::f64::consts::PI * 0.09;
    assert!((mesh.area() - (1.0 - 0.36 + circle)).abs() < 1e-3);
}

#[test]
fn the_width_is_limited() {
    let mut mesh = cube(1);
    let edges = all(&mesh, Element::Edge);
    let bevelled = mesh.bevel(&edges, bevel(0.7, 2)).unwrap();
    close(bevelled.width, 0.495);
    mesh.validate().unwrap();
    // Only one side of the thin direction is bevelled
    let mut mesh = cuboid(dvec3(2.0, 0.1, 2.0), [1; 3]).unwrap();
    let top = faces(&mesh, "top");
    let edges = mesh.outline(&top).unwrap();
    close(mesh.bevel(&edges, bevel(5.0, 1)).unwrap().width, 0.099);

    let mut mesh = cube(1);
    let vert = near(&mesh, Element::Vert, DVec3::ONE);
    close(mesh.bevel(&vert, bevel(2.0, 3)).unwrap().width, 0.99);
}

#[test]
fn wrong_bevels_are_refused() {
    let mut mesh = sheet(1);
    let [edges, verts, faces] =
        [Element::Edge, Element::Vert, Element::Face].map(|element| all(&mesh, element));
    let with_profile = |profile| Bevel {
        profile,
        ..bevel(0.1, 2)
    };
    for (selection, shape, expected) in [
        (&faces, bevel(0.1, 1), "select edges or vertices"),
        (
            &edges,
            bevel(0.1, 1),
            "edges at a border cannot be bevelled",
        ),
        (&edges, bevel(0.0, 1), "the width must be larger than zero"),
        (
            &edges,
            bevel(0.1, 0),
            "the number of segments must be from 1 to 64",
        ),
        (
            &edges,
            with_profile(1.5),
            "the profile must be larger than 0 and at most 1",
        ),
        (
            &verts,
            with_profile(1.0),
            "the profile must be larger than 0 and smaller than 1 for vertices",
        ),
    ] {
        let error = mesh.bevel(selection, shape).unwrap_err();
        assert_eq!(error.to_string(), expected);
    }
    let mut mesh = sheet(2);
    let vert = near(&mesh, Element::Vert, dvec3(1.0, 0.0, 0.0));
    let error = mesh.bevel(&vert, bevel(0.1, 1)).unwrap_err();
    assert!(error.to_string().starts_with("vertices at a border"));
}
