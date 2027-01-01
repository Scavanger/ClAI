//! Tests of the exact surfaces that faces stand for.

mod common;

use clai_mesh::glam::{DAffine3, DQuat, DVec3, dvec3};
use clai_mesh::primitives::{cone, cylinder, prism, sphere, torus};
use clai_mesh::{
    Bevel, CurvedSurface, Deform, Direction, Element, FaceId, Keep, Mesh, Motion, Selection,
    Surface, SurfaceKind,
};
use common::*;

fn curved(mesh: &Mesh, f: FaceId) -> Option<CurvedSurface> {
    match mesh.surface(f) {
        Some(Surface::Curved(surface)) => Some(surface),
        _ => None,
    }
}

/// Number of faces that stand for a round surface.
fn round(mesh: &Mesh) -> usize {
    mesh.validate().unwrap();
    mesh.faces().filter(|&f| curved(mesh, f).is_some()).count()
}

/// Checks that the corners of all round faces are on their surface.
fn check_corners(mesh: &Mesh) {
    for f in mesh.faces() {
        let Some(surface) = curved(mesh, f) else {
            continue;
        };
        for v in mesh.face_verts(f) {
            let p = surface.frame.inverse().transform_point3(mesh.point(v));
            let around = p.x.hypot(p.z);
            match surface.kind {
                SurfaceKind::Cylinder => close(around, 1.0),
                SurfaceKind::Cone => close(around, p.y),
                SurfaceKind::Sphere => close(p.length(), 1.0),
                SurfaceKind::Torus(tube) => close((around - 1.0).hypot(p.y), tube),
            }
        }
    }
}

#[test]
fn shapes_know_their_surfaces() {
    for (mesh, count) in [
        (cylinder(0.3, 2.0, 12, 2, true).unwrap(), 24),
        (cone([0.5, 0.0], 1.0, 8, 1, true).unwrap(), 8),
        (cone([0.2, 0.5], 1.0, 8, 3, true).unwrap(), 24),
        (sphere(2.0, 8, 4).unwrap(), 32),
        (torus(1.5, 0.5, 8, 6).unwrap(), 48),
        (prism(6, 1.0, 1.0, true).unwrap(), 0),
        (cube(2), 0),
    ] {
        assert_eq!(round(&mesh), count);
        check_corners(&mesh);
        for f in mesh.faces().filter(|&f| curved(&mesh, f).is_none()) {
            let Some(Surface::Plane { point, normal }) = mesh.surface(f) else {
                panic!("a flat face has no plane");
            };
            for v in mesh.face_verts(f) {
                close((mesh.point(v) - point).dot(normal), 0.0);
            }
        }
    }
}

#[test]
fn surfaces_follow_the_whole_object() {
    let mut mesh = cone([0.5, 0.2], 1.0, 8, 1, true).unwrap();
    // Also if it is scaled unevenly or mirrored
    let transform = DAffine3::from_scale_rotation_translation(
        dvec3(2.0, -1.0, 0.5),
        DQuat::from_rotation_x(0.4),
        dvec3(3.0, 2.0, 1.0),
    );
    mesh.transform(&transform);
    assert_eq!(round(&mesh), 8);
    check_corners(&mesh);

    // An edit in the coordinates of the scene does not change the numbers
    let before = mesh.to_parts().surfaces;
    let top = faces(&mesh, "top");
    mesh.edit_in(&transform, |mesh| mesh.inset(&top, 0.01, 0.0, false))
        .unwrap();
    assert_eq!(mesh.to_parts().surfaces, before);
}

#[test]
fn parts_of_a_face_keep_its_surface() {
    let side = |mesh: &Mesh| count(mesh, &faces(mesh, "side"));
    let mut mesh = cylinder(1.0, 2.0, 12, 1, true).unwrap();
    let all = mesh.select_all(Element::Face);
    mesh.plane_cut(&all, DVec3::ZERO, dvec3(0.3, 1.0, 0.2), Keep::Both, false)
        .unwrap();
    mesh.plane_cut(&all, DVec3::ZERO, dvec3(1.0, 0.1, 0.0), Keep::Back, true)
        .unwrap();
    assert_eq!(round(&mesh), side(&mesh));
    let sides = faces(&mesh, "side");
    mesh.split_into_triangles(&sides).unwrap();
    assert_eq!(round(&mesh), side(&mesh));
    mesh.compact();
    assert_eq!(round(&mesh), side(&mesh));

    // A rim lies on the surface only if it is not moved
    for (depth, expected) in [(0.0, 24), (0.1, 0)] {
        let mut mesh = cylinder(1.0, 2.0, 12, 1, true).unwrap();
        let sides = faces(&mesh, "side");
        let inset = mesh.inset(&sides, 0.1, depth, false).unwrap();
        assert_eq!(round(&mesh), if depth == 0.0 { 36 } else { expected });
        assert_eq!(count(&mesh, &inset.walls), 24);
    }

    // New surfaces are not round, and the sides only become shorter
    let mut mesh = cylinder(1.0, 2.0, 12, 1, true).unwrap();
    let rim = mesh.outline(&faces(&mesh, "top")).unwrap();
    let bevel = Bevel {
        width: 0.1,
        segments: 3,
        profile: 0.5,
    };
    mesh.bevel(&rim, bevel).unwrap();
    assert_eq!(round(&mesh), 12);
    check_corners(&mesh);
}

#[test]
fn copies_know_their_surfaces() {
    let surfaces = |mesh: &Mesh| mesh.to_parts().surfaces.len();
    // Both halves of a cylinder are on the same surface
    let original = cylinder(0.5, 1.0, 12, 1, true).unwrap();
    for normal in [DVec3::X, dvec3(1.0, 0.0, 0.4)] {
        let mut mesh = original.clone();
        mesh.mirror(DVec3::ZERO, normal, 1e-4).unwrap();
        assert_eq!(round(&mesh), count(&mesh, &faces(&mesh, "side")));
        assert_eq!(surfaces(&mesh), 1);
        // A plane between two corners cuts through the flat sides
        if normal == DVec3::X {
            check_corners(&mesh);
        }
    }

    let mut mesh = original.clone();
    let places = [DVec3::Y, DVec3::X * 3.0, DVec3::Z * 3.0].map(DAffine3::from_translation);
    mesh.repeat(&places, 1e-4).unwrap();
    assert_eq!(round(&mesh), 4 * 12);
    assert_eq!(surfaces(&mesh), 3);
    check_corners(&mesh);

    for shape in [
        cone([0.5, 0.2], 1.0, 8, 1, true).unwrap(),
        sphere(1.0, 8, 4).unwrap(),
        torus(1.0, 0.3, 8, 6).unwrap(),
    ] {
        let turned = [DAffine3::from_rotation_y(0.1)];
        for (places, expected) in [(&turned[..], 1), (&places[1..2], 2)] {
            let mut mesh = shape.clone();
            mesh.repeat(places, 0.0).unwrap();
            assert_eq!(surfaces(&mesh), expected);
            check_corners(&mesh);
        }
    }
}

#[test]
fn surfaces_are_forgotten_when_they_are_wrong() {
    let original = cylinder(1.0, 2.0, 12, 2, true).unwrap();
    let change = |edit: &dyn Fn(&mut Mesh)| {
        let mut mesh = original.clone();
        edit(&mut mesh);
        check_corners(&mesh);
        round(&mesh)
    };
    let all = original.select_all(Element::Face);
    let top = faces(&original, "top");
    let sides = faces(&original, "side");
    let vert = near(&original, Element::Vert, dvec3(0.0, 1.0, 1.0));
    let motion = |selection: &Selection, motion: Motion| {
        change(&|mesh| mesh.move_by(selection, motion, 0.0).unwrap())
    };
    // Along the surface, with everything, or away from it
    assert_eq!(motion(&top, Motion::Move(DVec3::Y)), 24);
    assert_eq!(motion(&all, Motion::Move(DVec3::X)), 24);
    assert_eq!(motion(&top, Motion::Move(DVec3::X)), 12);
    assert_eq!(motion(&vert, Motion::Move(DVec3::Z * 0.1)), 22);
    let wider = Motion::Scale {
        factor: dvec3(1.5, 1.0, 1.0),
        around: DVec3::ZERO,
    };
    assert_eq!(motion(&all, wider), 24);

    let twist = change(&|mesh| {
        mesh.deform(DVec3::Y, [0.0, 1.0], Deform::Twist(20.0))
            .unwrap()
    });
    assert_eq!(twist, 24);
    let taper = change(&|mesh| {
        mesh.deform(DVec3::Y, [0.0, 1.0], Deform::Taper(0.5))
            .unwrap()
    });
    assert_eq!(taper, 0);
    let extruded = change(&|mesh| {
        mesh.extrude(&sides, 0.1, Direction::Normals).unwrap();
    });
    assert_eq!(extruded, 0);
    let joined = change(&|mesh| {
        let ends = faces(mesh, "side | top");
        mesh.dissolve(&ends).unwrap();
    });
    assert_eq!(joined, 0);
}
