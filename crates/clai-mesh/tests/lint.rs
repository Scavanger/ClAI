//! Finding and repairing faults.

mod common;

use clai_mesh::glam::{DAffine3, DVec2, DVec3, dvec2, dvec3};
use clai_mesh::primitives::{cone, cuboid, cylinder, grid, prism, sphere, torus};
use clai_mesh::{
    Bevel, Boolean, Domain, Element, Fault, Finding, Mesh, Polygons, Repaired, Selection, attr,
};
use common::*;

fn lint(mesh: &Mesh) -> Vec<Fault> {
    mesh.lint(false)
        .into_iter()
        .map(|found| found.fault)
        .collect()
}

/// The only finding of a mesh.
#[track_caller]
fn only(mesh: &Mesh) -> Finding {
    let findings = mesh.lint(false);
    assert_eq!(findings.len(), 1, "{findings:?}");
    findings.into_iter().next().unwrap()
}

fn moved(mut mesh: Mesh, by: DVec3) -> Mesh {
    mesh.transform(&DAffine3::from_translation(by));
    mesh
}

/// A cube whose sides are not connected. Some of them look inwards.
fn loose_cube(turned: &[usize], gap: f64) -> Mesh {
    let whole = cube(1);
    let mut polygons = Polygons::default();
    for (i, f) in whole.faces().enumerate() {
        let out = whole.face_normal(f) * gap;
        let points = whole.face_verts(f).map(|v| whole.point(v) + out);
        let mut corners: Vec<u32> = points.map(|p| polygons.point(p)).collect();
        if turned.contains(&i) {
            corners.reverse();
        }
        polygons.face(corners);
    }
    Mesh::from_polygons(&polygons).unwrap().mesh
}

#[test]
fn usual_meshes_have_no_findings() {
    let mut drilled = cube(1);
    let drill = cylinder(0.2, 2.0, 24, 1, true).unwrap();
    drilled.boolean(&[drill], Boolean::Subtract).unwrap();
    let mut bevelled = cube(1);
    let edges = bevelled.select_all(Element::Edge);
    let shape = Bevel {
        width: 0.1,
        segments: 3,
        profile: 0.5,
    };
    bevelled.bevel(&edges, shape).unwrap();
    let mut smooth = cube(1);
    smooth.subdivide(2, true).unwrap();
    let mut thick = sheet(3);
    thick.solidify(0.1, 0.0).unwrap();
    for (name, mesh) in [
        ("cube", cube(1)),
        ("divided cube", cube(4)),
        ("sheet", sheet(3)),
        ("long sheet", grid(dvec2(50.0, 0.1), [1, 1]).unwrap()),
        ("thin box", cuboid(dvec3(2.0, 0.001, 1.0), [1; 3]).unwrap()),
        ("tiny", cuboid(DVec3::splat(1e-3), [2; 3]).unwrap()),
        ("sphere", sphere(1.0, 32, 16).unwrap()),
        ("cylinder", cylinder(1.0, 2.0, 32, 1, true).unwrap()),
        ("cone", cone([1.0, 0.0], 2.0, 32, 1, true).unwrap()),
        ("prism", prism(6, 1.0, 2.0, true).unwrap()),
        ("torus", torus(1.0, 0.3, 32, 16).unwrap()),
        ("drilled", drilled),
        ("bevelled", bevelled),
        ("smooth", smooth),
        ("thick", thick),
        ("two", both(&cube(1), &moved(cube(1), DVec3::X * 3.0))),
        ("empty", Mesh::new()),
    ] {
        assert_eq!(mesh.lint(false), [], "{name}");
        let mut repaired = mesh.clone();
        let before = counts(&mesh);
        assert_eq!(repaired.repair(None), Ok(Repaired::default()), "{name}");
        assert_eq!(counts(&repaired), before, "{name}");
    }
}

#[test]
fn a_cavity_is_not_inverted() {
    let mut inside = cube(1);
    inside.flip();
    let big = cuboid(DVec3::splat(3.0), [1; 3]).unwrap();
    let hollow = both(&big, &inside);
    assert_eq!(lint(&hollow), []);
    close(hollow.volume(), 26.0);
    // Without the solid around it, the same faces are wrong
    assert_eq!(
        lint(&both(&moved(big, DVec3::X * 9.0), &inside)),
        [Fault::Inverted]
    );
}

#[test]
fn seams_are_connected() {
    let mut mesh = loose_cube(&[], 0.0);
    let found = only(&mesh);
    assert_eq!(found.fault, Fault::Seam);
    assert_eq!(count(&mesh, &found.part), 24);
    let done = mesh.repair(None).unwrap();
    assert_eq!((done.seams, done.turned), (12, 0));
    assert_eq!(counts(&mesh), [8, 12, 6]);
    assert!(mesh.is_closed());
    assert_eq!(lint(&mesh), []);

    // A gap that one can see is a hole until somebody says how large it may be
    let mut apart = loose_cube(&[], 0.001);
    apart.repair(None).unwrap();
    assert!(!apart.is_closed());
    assert!(apart.repair(Some(0.003)).unwrap().seams > 0);
    assert!(apart.is_closed());
    assert!(apart.repair(Some(-1.0)).is_err());
}

#[test]
fn faces_are_turned_outwards() {
    let mut mesh = cube(2);
    mesh.flip();
    let found = only(&mesh);
    assert_eq!(found.fault, Fault::Inverted);
    assert_eq!(count(&mesh, &found.part), 24);
    assert_eq!(mesh.repair(None).unwrap().turned, 24);
    close(mesh.volume(), 1.0);
    assert_eq!(lint(&mesh), []);

    for turned in [
        vec![2],
        vec![0, 3, 5],
        vec![0, 1, 2, 3, 4],
        (0..6).collect(),
    ] {
        let mut mesh = loose_cube(&turned, 0.0);
        assert_eq!(lint(&mesh), [Fault::Seam, Fault::Inverted]);
        let done = mesh.repair(None).unwrap();
        assert_eq!((done.seams, done.turned), (12, turned.len()));
        assert!(mesh.is_closed());
        close(mesh.volume(), 1.0);
        assert_eq!(lint(&mesh), []);
    }

    // An open box has an inside as well
    let mut open = cube(1);
    open.delete(&faces(&open, "top")).unwrap();
    open.flip();
    assert_eq!(lint(&open), [Fault::Hole(1), Fault::Inverted]);
}

#[test]
fn holes_of_bodies_are_reported() {
    let mut mesh = cube(3);
    for point in [DVec3::Y, DVec3::NEG_X] {
        let face = near(&mesh, Element::Face, point * 0.5);
        mesh.delete(&face).unwrap();
    }
    let found = only(&mesh);
    assert_eq!(found.fault, Fault::Hole(2));
    assert_eq!(count(&mesh, &found.part), 8);
    // Nobody knows whether they are wanted
    assert_eq!(mesh.repair(None), Ok(Repaired::default()));
    mesh.fill(&found.part).unwrap();
    assert_eq!(lint(&mesh), []);

    // Through the ends of a pipe without walls, one sees that they have no back
    let pipe = cylinder(1.0, 2.0, 32, 1, false).unwrap();
    assert_eq!(lint(&pipe), [Fault::Hole(2)]);
}

#[test]
fn loose_vertices_are_removed() {
    let mut mesh = cube(1);
    mesh.add_vert(DVec3::ZERO);
    mesh.add_vert(DVec3::X);
    let found = only(&mesh);
    assert_eq!(found.fault, Fault::Loose);
    assert_eq!(count(&mesh, &found.part), 2);
    assert_eq!(mesh.repair(None).unwrap().loose, 2);
    assert_eq!(counts(&mesh), [8, 12, 6]);
}

#[test]
fn copies_are_removed() {
    let mut mesh = both(&cube(1), &cube(1));
    let found = only(&mesh);
    assert_eq!(found.fault, Fault::Double);
    // The ones at the bottom do not count
    assert_eq!(count(&mesh, &found.part), 10);
    assert_eq!(mesh.repair(None).unwrap().copies, 6);
    assert_eq!(counts(&mesh), [8, 12, 6]);
    assert_eq!(lint(&mesh), []);

    // Also if one of them looks inwards
    let mut flipped = cube(1);
    flipped.flip();
    let mut mesh = both(&flipped, &cube(1));
    assert_eq!(lint(&mesh), [Fault::Inverted]);
    let done = mesh.repair(None).unwrap();
    assert_eq!((done.turned, done.copies), (6, 6));
    close(mesh.volume(), 1.0);

    // The copy of an open part must not close it
    let mut open = cube(1);
    let top = open.faces().next().unwrap();
    open.remove_faces([top]);
    let mut mesh = both(&open, &open);
    assert_eq!(mesh.repair(None).unwrap().copies, 5);
    assert_eq!(counts(&mesh), [8, 12, 5]);
    assert_eq!(lint(&mesh), [Fault::Hole(1)]);

    // Tiny ones are not visible
    let tiny = cuboid(dvec3(0.01, 1.0, 0.01), [1; 3]).unwrap();
    assert_eq!(lint(&both(&cube(1), &tiny)), []);

    // Those that only lie on each other need a decision
    let small = cuboid(dvec3(0.5, 1.0, 0.5), [1; 3]).unwrap();
    let mut flush = both(&cube(1), &small);
    assert_eq!(only(&flush).fault, Fault::Double);
    assert_eq!(flush.repair(None).unwrap().copies, 0);
}

#[test]
fn faces_without_area_are_dissolved() {
    // The left side of the second face has a vertex on it that only the needle uses
    let mut polygons = Polygons::default();
    for [x, z] in [[0, 0], [0, 2], [2, 2], [2, 0], [0, 1], [-2, 2], [-2, 0]] {
        polygons.point(dvec3(f64::from(x), 0.0, f64::from(z)));
    }
    polygons.face([0, 1, 2, 3]);
    polygons.face([0, 4, 1]);
    polygons.face([6, 5, 1, 4, 0]);
    let mut mesh = Mesh::from_polygons(&polygons).unwrap().mesh;
    let found = only(&mesh);
    assert_eq!(found.fault, Fault::Degenerate);
    assert_eq!(count(&mesh, &found.part), 1);
    assert_eq!(mesh.repair(None).unwrap().degenerate, 1);
    assert_eq!(mesh.face_count(), 2);
    close(mesh.area(), 8.0);
    assert_eq!(lint(&mesh), []);

    // An edge without length
    let mut mesh = cube(2);
    let top = near(&mesh, Element::Vert, dvec3(0.0, 0.5, 0.0));
    let corner = near(&mesh, Element::Vert, dvec3(0.5, 0.5, 0.0));
    let target = mesh.verts_of(&corner).unwrap()[0];
    let source = mesh.verts_of(&top).unwrap()[0];
    mesh.set_point(source, mesh.point(target));
    assert!(lint(&mesh).contains(&Fault::Degenerate));
    mesh.repair(None).unwrap();
    assert!(mesh.is_closed());
    mesh.validate().unwrap();
    assert!(!lint(&mesh).contains(&Fault::Degenerate));
}

#[test]
fn surfaces_that_cross_themselves_are_reported() {
    let mut mesh = cuboid(dvec3(3.0, 1.0, 1.0), [3, 1, 1]).unwrap();
    let upper = mesh.verts().filter(|&v| {
        let p = mesh.point(v);
        p.y > 0.0 && p.x.abs() < 1.0
    });
    let upper: Vec<_> = upper.collect();
    for v in upper {
        let p = mesh.point(v);
        mesh.set_point(v, dvec3(p.x, -0.9, p.z));
    }
    assert!(lint(&mesh).contains(&Fault::Crossing));
    // Separate shells may pass through each other
    assert_eq!(
        lint(&both(&cube(1), &moved(cube(1), DVec3::splat(0.3)))),
        []
    );
}

#[test]
fn bent_faces_are_divided() {
    let mut mesh = sheet(1);
    let corner = mesh.verts().next().unwrap();
    mesh.set_point(corner, mesh.point(corner) + DVec3::Y);
    assert_eq!(only(&mesh).fault, Fault::Bent);
    assert_eq!(mesh.repair(None).unwrap().bent, 1);
    assert_eq!(mesh.face_count(), 2);
    assert_eq!(lint(&mesh), []);

    let mut mesh = prism(6, 1.0, 1.0, true).unwrap();
    let corner = near(&mesh, Element::Vert, dvec3(0.0, 0.5, 1.0));
    let corner = mesh.verts_of(&corner).unwrap()[0];
    mesh.set_point(corner, mesh.point(corner) + DVec3::Y * 0.3);
    let found = only(&mesh);
    assert_eq!(found.fault, Fault::Bent);
    assert_eq!(count(&mesh, &found.part), 1);
}

#[test]
fn coarse_round_sides_look_faceted() {
    let mesh = cylinder(1.0, 2.0, 8, 1, true).unwrap();
    // A small part may look like that
    assert_eq!(lint(&mesh), []);
    let strict = |mesh: &Mesh| mesh.lint(true);
    let found = &strict(&mesh)[0];
    let Fault::Faceted(angle) = found.fault else {
        panic!("{found:?}");
    };
    close(angle, 45.0);
    assert_eq!(count(&mesh, &found.part), 8);
    // Somebody has decided how it has to look
    for angle in [0.0, 60.0] {
        let mut mesh = mesh.clone();
        mesh.set_smooth_angle(angle).unwrap();
        let is_faceted = |found: &Finding| matches!(found.fault, Fault::Faceted(_));
        assert!(!strict(&mesh).iter().any(is_faceted));
    }
}

#[test]
fn wrong_normals_are_calculated_again() {
    let mut mesh = cube(1);
    let mut normals = mesh.corner_normals();
    let top = faces(&mesh, "top");
    let top = mesh.faces_of(&top).unwrap()[0];
    for h in mesh.face_halves(top) {
        normals[h.index()] = DVec3::NEG_Y;
    }
    let layer = mesh.attrs_mut(Domain::Corner).ensure::<DVec3>(attr::NORMAL);
    layer.unwrap().copy_from_slice(&normals);
    let found = only(&mesh);
    assert_eq!(found.fault, Fault::Shading);
    assert_eq!(count(&mesh, &found.part), 1);
    assert_eq!(mesh.repair(None).unwrap().shaded, 1);
    assert_eq!(lint(&mesh), []);
    assert_eq!(mesh.corner_normals(), cube(1).corner_normals());
}

#[test]
fn needles_and_poles_count_on_smooth_surfaces_only() {
    // A flat side with a fan has both, but nobody sees it
    let mut polygons = Polygons::default();
    let center = polygons.point(DVec3::ZERO);
    let rim: Vec<u32> = (0..9)
        .map(|i| {
            let angle = [0.0f64, 1.0, 2.0, 40.0, 80.0, 120.0, 180.0, 240.0, 300.0][i];
            let (sin, cos) = angle.to_radians().sin_cos();
            polygons.point(dvec3(cos, 0.0, -sin))
        })
        .collect();
    for i in 0..9 {
        polygons.face([center, rim[i], rim[(i + 1) % 9]]);
    }
    let mut mesh = Mesh::from_polygons(&polygons).unwrap().mesh;
    assert_eq!(lint(&mesh), []);
    let strict = mesh.lint(true);
    let kinds: Vec<_> = strict.iter().map(|found| found.fault).collect();
    assert_eq!(kinds, [Fault::Pole]);

    let middle = mesh.verts().next().unwrap();
    mesh.set_point(middle, DVec3::Y * 0.15);
    assert_eq!(lint(&mesh), [Fault::Pole]);

    let mesh = prism(6, 1.0, 1.0, true).unwrap();
    let strict = mesh.lint(true);
    assert_eq!(strict.len(), 1);
    assert_eq!(strict[0].fault, Fault::Ngon);
    assert_eq!(count(&mesh, &strict[0].part), 2);
}

#[test]
fn repairs_keep_tags_and_attributes() {
    let mut mesh = loose_cube(&[1], 0.0);
    mesh.attrs_mut(Domain::Corner)
        .ensure::<DVec2>(attr::UV0)
        .unwrap();
    let all: Vec<_> = mesh.faces().collect();
    let uvs: Vec<DVec2> = (0..mesh.edge_count() * 2)
        .map(|i| DVec2::splat(i as f64))
        .collect();
    let layer = mesh.attrs_mut(Domain::Corner).get_mut::<DVec2>(attr::UV0);
    layer.unwrap().copy_from_slice(&uvs);
    for (i, &f) in all.iter().enumerate() {
        let face = Selection::of_faces(&mesh, [f]);
        mesh.add_tag(&face, &format!("side{i}")).unwrap();
    }
    let corner = |mesh: &Mesh, f, point: DVec3| {
        let uvs = mesh.attrs(Domain::Corner).get::<DVec2>(attr::UV0).unwrap();
        let mut halves = mesh.face_halves(f);
        let corner = halves.find(|&h| mesh.point(mesh.start(h)).distance(point) < 1e-9);
        uvs[corner.unwrap().index()]
    };
    let before = mesh.clone();
    mesh.repair(None).unwrap();
    for (i, &f) in all.iter().enumerate() {
        assert_eq!(mesh.face_tags(f).collect::<Vec<_>>(), [format!("side{i}")]);
        for v in before.face_verts(f) {
            let point = before.point(v);
            assert_eq!(corner(&mesh, f, point), corner(&before, f, point));
        }
    }
}

#[test]
fn faults_are_found_at_every_size() {
    for scale in [1e-4, 1.0, 1e5] {
        let place = DAffine3::from_scale(DVec3::splat(scale));
        let mut faulty = loose_cube(&[3], 0.0);
        faulty.transform(&place);
        let faults = lint(&faulty);
        assert_eq!(faults, [Fault::Seam, Fault::Inverted], "{scale}");
        faulty.repair(None).unwrap();
        assert_eq!(lint(&faulty), [], "{scale}");
        let mut round = sphere(1.0, 32, 16).unwrap();
        round.transform(&place);
        assert_eq!(lint(&round), [], "{scale}");
    }
}
