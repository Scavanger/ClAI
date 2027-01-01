//! Tests of joining, subtracting and intersecting solids.

mod common;

use clai_mesh::attr::{NORMAL, UV0};
use clai_mesh::glam::{DAffine3, DQuat, DVec2, DVec3, dvec2, dvec3};
use clai_mesh::primitives::{cone, cuboid, cylinder, sphere, torus};
use clai_mesh::{Boolean, Deform, Domain, Element, Mesh, Selection, Surface, SurfaceKind};
use common::*;
use proptest::prelude::*;

fn moved(mut mesh: Mesh, by: DVec3) -> Mesh {
    mesh.transform(&DAffine3::from_translation(by));
    mesh
}

fn block(size: [f64; 3], at: [f64; 3]) -> Mesh {
    moved(
        cuboid(DVec3::from_array(size), [1; 3]).unwrap(),
        DVec3::from_array(at),
    )
}

fn combine(mesh: &mut Mesh, other: &Mesh, operation: Boolean) -> Selection {
    let added = mesh.boolean(std::slice::from_ref(other), operation);
    let added = added.unwrap().remove(0);
    mesh.validate().unwrap();
    assert!(mesh.is_closed());
    added
}

/// Number of corners of each selected face, in ascending order.
fn sizes(mesh: &Mesh, selection: &Selection) -> Vec<usize> {
    let faces = mesh.faces().filter(|&f| {
        let one = Selection::of_faces(mesh, [f]);
        count(mesh, &one.intersection(selection).unwrap()) == 1
    });
    let mut sizes: Vec<usize> = faces.map(|f| mesh.face_verts(f).count()).collect();
    sizes.sort_unstable();
    sizes
}

#[test]
fn a_hole_leaves_clean_faces() {
    let mut mesh = cube(1);
    let (front, top) = (faces(&mesh, "front"), faces(&mesh, "top"));
    let hole = combine(
        &mut mesh,
        &block([0.5, 0.5, 2.0], [0.0; 3]),
        Boolean::Subtract,
    );
    close(mesh.volume(), 0.75);
    assert_eq!(mesh.vert_count(), 16);
    // Front and back need two edges each to go around the hole
    assert_eq!(mesh.face_count(), 4 + 2 * 2 + 4);
    let around = sizes(&mesh, &faces(&mesh, "front | back"));
    assert_eq!((around.len(), around.iter().sum()), (4, 24));
    assert_eq!(hole, faces(&mesh, "cut"));
    assert_eq!(sizes(&mesh, &hole), [4; 4]);
    // Names of the cutter do not mix with those of the block
    assert_eq!(
        count(&mesh, &faces(&mesh, "cut & (side | top | bottom)")),
        0
    );
    assert_eq!(count(&mesh, &faces(&mesh, "side")), 2 + 4);
    // Earlier selections still refer to the same faces
    assert_eq!(faces(&mesh, "top"), top);
    let rest = front.intersection(&faces(&mesh, "front")).unwrap();
    assert_eq!(count(&mesh, &rest), 1);
    // The rims of the hole are between the new faces and the others
    let rims = mesh.outline(&hole).unwrap();
    assert_eq!(count(&mesh, &rims), 8);
}

#[test]
fn a_pocket_keeps_the_rest_untouched() {
    let mut mesh = cube(3);
    let before = mesh.clone();
    let drill = moved(cylinder(0.1, 0.5, 16, 1, true).unwrap(), DVec3::Y * 0.5);
    let pocket = combine(&mut mesh, &drill, Boolean::Subtract);
    assert_eq!(count(&mesh, &pocket), 17);
    assert_eq!(mesh.face_count(), before.face_count() + 17 + 1);
    let center = near(&before, Element::Face, DVec3::Y * 0.5);
    for f in before.faces() {
        if count(
            &before,
            &center
                .intersection(&Selection::of_faces(&before, [f]))
                .unwrap(),
        ) == 0
        {
            assert!(mesh.face_verts(f).eq(before.face_verts(f)));
        }
    }
    assert!(before.verts().all(|v| mesh.point(v) == before.point(v)));
    assert!(
        before
            .edges()
            .all(|e| mesh.edge_verts(e) == before.edge_verts(e))
    );
    // The walls look into the hole and stand for a cylinder
    for f in mesh.faces() {
        if let Some(Surface::Curved(surface)) = mesh.surface(f) {
            assert_eq!(surface.kind, SurfaceKind::Cylinder);
            let center = mesh.face_center(f);
            assert!(mesh.face_normal(f).dot(dvec3(center.x, 0.0, center.z)) < 0.0);
        }
    }
}

#[test]
fn touching_solids_become_one() {
    // 0.1 + 0.2 is not 0.3
    let step = 0.1 + 0.2;
    for error in [0.0, 1e-16, 3e-8, -3e-8] {
        let mut mesh = block([1.0, 0.3, 1.0], [0.0, 0.15, 0.0]);
        let upper = block([1.0, 0.4, 1.0], [0.0, step + 0.2 + error, 0.0]);
        let added = combine(&mut mesh, &upper, Boolean::Union);
        assert!((mesh.volume() - 0.7).abs() < 1e-6, "{error}");
        // Both keep their sides, and what touched is gone
        assert_eq!(counts(&mesh), [12, 20, 10], "{error}");
        assert_eq!(count(&mesh, &added), 5);
        assert_eq!(count(&mesh, &faces(&mesh, "top")), 1);
        assert_eq!(count(&mesh, &faces(&mesh, "side")), 8);
    }
    // A cut that ends exactly at a side is open there
    let mut mesh = cube(1);
    combine(
        &mut mesh,
        &block([0.5, 0.5, 1.0], [0.0, 0.25, 0.0]),
        Boolean::Subtract,
    );
    close(mesh.volume(), 0.75);
    assert_eq!(sizes(&mesh, &faces(&mesh, "front")), [8]);
    assert_eq!(count(&mesh, &faces(&mesh, "top")), 2);
}

#[test]
fn several_solids_at_once() {
    let mut mesh = block([1.0, 0.1, 1.0], [0.0; 3]);
    let drills: Vec<Mesh> = (0..16)
        .map(|i| {
            let at = dvec3(f64::from(i % 4), 0.0, f64::from(i / 4)) * 0.2 - dvec3(0.3, 0.0, 0.3);
            moved(cylinder(0.05, 1.0, 8, 1, true).unwrap(), at)
        })
        .collect();
    let area = drills[0].face_area(drills[0].faces().last().unwrap());
    let holes = mesh.boolean(&drills, Boolean::Subtract).unwrap();
    mesh.validate().unwrap();
    close(mesh.volume(), 0.1 * (1.0 - 16.0 * area));
    assert!(holes.iter().all(|hole| count(&mesh, hole) == 8));
    let center = center(&mesh, &holes[5]);
    assert!(center.distance(dvec3(-0.1, 0.0, -0.1)) < 1e-9);
    assert_eq!(mesh.vert_count(), 8 + 16 * 16);
    // Few faces go around all holes
    assert!(count(&mesh, &faces(&mesh, "top")) <= 16 + 4);

    let mut mesh = cube(1);
    let others = [
        block([1.0; 3], [0.5, 0.0, 0.0]),
        block([1.0; 3], [0.0, 0.5, 0.0]),
    ];
    mesh.boolean(&others, Boolean::Intersect).unwrap();
    close(mesh.volume(), 0.25);
    assert_eq!(counts(&mesh), [8, 12, 6]);
}

#[test]
fn no_points_are_left_on_straight_edges() {
    let mut mesh = block([2.0, 0.2, 1.0], [0.0; 3]);
    let drill = |x: f64| {
        moved(
            cylinder(0.18, 1.0, 32, 1, true).unwrap(),
            dvec3(x, 0.0, 0.0),
        )
    };
    let slot = block([0.3, 0.2, 2.0], [0.9, 0.1, 0.0]);
    mesh.boolean(&[drill(-0.3), drill(0.55), slot], Boolean::Subtract)
        .unwrap();
    // The profile with its step has six corners
    assert_eq!(counts(&mesh)[0], 2 * 6 + 4 * 32);
    // Outline, two holes and the cuts between them
    assert_eq!(count(&mesh, &faces(&mesh, "top")), 3);
}

#[test]
fn tags_survive() {
    let mut mesh = cube(1);
    let top = faces(&mesh, "top");
    mesh.add_tag(&top, "lid").unwrap();
    let rim = mesh.outline(&top).unwrap();
    mesh.add_tag(&rim, "rim").unwrap();
    let corners = mesh.convert(&top, Element::Vert).unwrap();
    mesh.add_tag(&corners, "corner").unwrap();
    let mut cutter = block([0.5, 0.5, 2.0], [0.0, 0.5, 0.0]);
    let all = cutter.select_all(Element::Face);
    cutter.add_tag(&all, "slot").unwrap();

    let mut cut = mesh.clone();
    combine(&mut cut, &cutter, Boolean::Subtract);
    assert_eq!(count(&cut, &faces(&cut, "lid & top")), 2);
    assert_eq!(count(&cut, &faces(&cut, "slot & cut")), 3);
    // Two edges were divided by the cut
    let rims = tagged(&cut, Element::Edge, "rim");
    assert_eq!(count(&cut, &rims), 6);
    for e in cut
        .edges()
        .filter(|&e| cut.edge_tags(e).any(|tag| tag == "rim"))
    {
        assert!(cut.edge_verts(e).iter().all(|&v| cut.point(v).y == 0.5));
    }
    // New corners on the rim are between two others
    assert_eq!(count(&cut, &tagged(&cut, Element::Vert, "corner")), 8);

    let mut joined = mesh.clone();
    combine(&mut joined, &cutter, Boolean::Union);
    assert_eq!(count(&joined, &faces(&joined, "cut")), 0);
    assert_eq!(count(&joined, &faces(&joined, "slot & top")), 1);
}

#[test]
fn attributes_are_continued() {
    // Values that change evenly along each side
    let uv = |p: DVec3| dvec2(p.x + 2.0 * p.y, p.z - p.y);
    let prepare = |mesh: &mut Mesh| {
        let corners: Vec<_> = mesh.faces().flat_map(|f| mesh.face_halves(f)).collect();
        let points: Vec<DVec3> = corners.iter().map(|&h| mesh.point(mesh.start(h))).collect();
        let uvs = mesh.attrs_mut(Domain::Corner).ensure::<DVec2>(UV0).unwrap();
        for (h, p) in corners.iter().zip(points) {
            uvs[h.index()] = uv(p);
        }
        let normals = mesh.smooth_normals(30.0);
        let layer = mesh.attrs_mut(Domain::Corner).ensure::<DVec3>(NORMAL);
        layer.unwrap().copy_from_slice(&normals);
        let heights: Vec<f64> = mesh.verts().map(|v| mesh.point(v).y).collect();
        let layer = mesh.attrs_mut(Domain::Vert).ensure::<f64>("height");
        layer.unwrap().copy_from_slice(&heights);
    };
    let mut mesh = cube(1);
    let mut cutter = moved(
        cylinder(0.3, 2.0, 12, 1, true).unwrap(),
        dvec3(0.1, 0.0, 0.05),
    );
    cutter.transform(&DAffine3::from_rotation_z(0.3));
    prepare(&mut mesh);
    prepare(&mut cutter);
    combine(&mut mesh, &cutter, Boolean::Subtract);
    let uvs = mesh.attrs(Domain::Corner).get::<DVec2>(UV0).unwrap();
    let heights = mesh.attrs(Domain::Vert).get::<f64>("height").unwrap();
    let normals = mesh.corner_normals();
    for f in mesh.faces() {
        for h in mesh.face_halves(f) {
            let p = mesh.point(mesh.start(h));
            assert!(uvs[h.index()].distance(uv(p)) < 1e-9);
            close(heights[mesh.start(h).index()], p.y);
            // Those of the cutter point into the hole now
            assert!(normals[h.index()].dot(mesh.face_normal(f)) > 0.9);
        }
    }
}

#[test]
fn bent_faces_keep_their_shape() {
    let mut mesh = cuboid(dvec3(1.0, 2.0, 1.0), [1, 2, 1]).unwrap();
    mesh.deform(DVec3::Y, [0.0, 1.0], Deform::Twist(60.0))
        .unwrap();
    let before = mesh.clone();
    combine(
        &mut mesh,
        &block([0.3, 0.3, 3.0], [0.0, 0.5, 0.0]),
        Boolean::Subtract,
    );
    // The lower half has the same faces as before
    let lower = before.faces().filter(|&f| before.face_center(f).y < 0.0);
    for f in lower {
        assert!(mesh.face_verts(f).eq(before.face_verts(f)));
    }
    let mut rest = before.clone();
    combine(
        &mut rest,
        &block([0.3, 0.3, 3.0], [0.0, 0.5, 0.0]),
        Boolean::Intersect,
    );
    // The volume of a bent face depends on how it is divided
    let triangles = |mesh: &Mesh| {
        let mut mesh = mesh.clone();
        let all = mesh.select_all(Element::Face);
        mesh.split_into_triangles(&all).unwrap();
        mesh.volume()
    };
    assert!((triangles(&mesh) + triangles(&rest) - triangles(&before)).abs() < 1e-6);
}

#[test]
fn impossible_combinations_are_refused() {
    let error = |a: &Mesh, b: &Mesh, operation: Boolean| {
        let mut mesh = a.clone();
        let error = mesh
            .boolean(std::slice::from_ref(b), operation)
            .unwrap_err();
        assert_eq!(mesh.to_parts(), a.to_parts());
        error.to_string()
    };
    let (small, large) = (cube(1), block([2.0; 3], [0.0; 3]));
    let far = block([1.0; 3], [5.0, 0.0, 0.0]);
    assert_eq!(
        error(&small, &large, Boolean::Subtract),
        "nothing would remain"
    );
    assert_eq!(
        error(&small, &far, Boolean::Intersect),
        "nothing would remain, the objects have nothing in common"
    );
    let open = error(&small, &sheet(1), Boolean::Union);
    assert_eq!(open, "only closed meshes can be combined");

    // Nothing to cut is fine, as are two parts that do not touch
    let mut mesh = small.clone();
    assert_eq!(
        count(&small, &combine(&mut mesh, &far, Boolean::Subtract)),
        0
    );
    assert_eq!(counts(&mesh), counts(&small));
    combine(&mut mesh, &far, Boolean::Union);
    assert_eq!(counts(&mesh), [16, 24, 12]);
}

fn shape(kind: u32) -> Mesh {
    match kind {
        0 => cube(1),
        1 => cube(2),
        2 => cylinder(0.4, 1.3, 9, 2, true).unwrap(),
        3 => cone([0.6, 0.0], 1.0, 7, 1, true).unwrap(),
        4 => sphere(0.6, 10, 6).unwrap(),
        _ => torus(0.5, 0.2, 8, 6).unwrap(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 300,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn volumes_add_up(
        kinds in (0u32..6, 0u32..6),
        // Steps of a quarter lead to many faces and edges in the same place
        place in prop::array::uniform3(-4i32..5),
        turn in prop::array::uniform3(0u32..8),
        is_free in any::<bool>(),
        offset in prop::array::uniform3(-0.1f64..0.1),
    ) {
        let (a, mut b) = (shape(kinds.0), shape(kinds.1));
        let offset = if is_free { DVec3::from_array(offset) } else { DVec3::ZERO };
        let step = std::f64::consts::FRAC_PI_4;
        let [x, y, z] = turn.map(|i| f64::from(i) * step);
        let turn = DQuat::from_rotation_y(y) * DQuat::from_rotation_x(x) * DQuat::from_rotation_z(z);
        let at = DVec3::from_array(place.map(|i| f64::from(i) / 4.0)) + offset;
        b.transform(&DAffine3::from_rotation_translation(turn, at));
        let volume = |operation: Boolean| {
            let mut mesh = a.clone();
            match mesh.boolean(std::slice::from_ref(&b), operation) {
                Ok(_) => {
                    mesh.validate().map_err(TestCaseError::fail)?;
                    prop_assert!(mesh.is_closed());
                    Ok(mesh.volume())
                }
                Err(error) => {
                    prop_assert!(error.to_string().starts_with("nothing would remain"));
                    Ok(0.0)
                }
            }
        };
        let union = volume(Boolean::Union)?;
        let common = volume(Boolean::Intersect)?;
        let rest = volume(Boolean::Subtract)?;
        let slack = 1e-4;
        prop_assert!((union + common - a.volume() - b.volume()).abs() < slack, "{union} {common}");
        prop_assert!((rest + common - a.volume()).abs() < slack, "{rest} {common}");
    }
}
