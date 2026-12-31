//! Tests of the half-edge structure through the public interface.

use clai_mesh::glam::{DAffine3, DVec3, dvec3};
use clai_mesh::{AddFaceError, Built, Domain, Mesh, Polygons, Repairs, VertId, attr};
use proptest::prelude::*;

const BOX_FACES: [[u32; 4]; 6] = [
    [1, 3, 7, 5], // +X
    [0, 4, 6, 2], // -X
    [2, 6, 7, 3], // +Y
    [0, 1, 5, 4], // -Y
    [4, 5, 7, 6], // +Z
    [0, 2, 3, 1], // -Z
];

/// Adds a unit cube. Points shared with earlier cubes are reused.
fn add_cube(polygons: &mut Polygons, corner: DVec3) {
    let points: Vec<u32> = (0..8)
        .map(|i| {
            let p = corner + dvec3((i & 1) as f64, (i >> 1 & 1) as f64, (i >> 2) as f64);
            match polygons.points.iter().position(|&q| q == p) {
                Some(index) => index as u32,
                None => polygons.point(p),
            }
        })
        .collect();
    for face in BOX_FACES {
        polygons.face(face.map(|i| points[i as usize]));
    }
}

fn cubes(corners: &[DVec3]) -> Built {
    let mut polygons = Polygons::default();
    for &corner in corners {
        add_cube(&mut polygons, corner);
    }
    build(&polygons)
}

fn build(polygons: &Polygons) -> Built {
    let built = Mesh::from_polygons(polygons).unwrap();
    built.mesh.validate().unwrap();
    built
}

fn grid(cells: u32) -> Mesh {
    let mut polygons = Polygons::default();
    for z in 0..=cells {
        for x in 0..=cells {
            polygons.point(dvec3(x as f64, 0.0, z as f64));
        }
    }
    let row = cells + 1;
    for z in 0..cells {
        for x in 0..cells {
            let i = z * row + x;
            polygons.face([i, i + row, i + row + 1, i + 1]);
        }
    }
    build(&polygons).mesh
}

fn counts(mesh: &Mesh) -> [usize; 3] {
    [mesh.vert_count(), mesh.edge_count(), mesh.face_count()]
}

#[test]
fn cube_has_expected_measurements() {
    let built = cubes(&[DVec3::ZERO]);
    let mesh = &built.mesh;
    assert_eq!(built.repairs, Repairs::default());
    assert_eq!(counts(mesh), [8, 12, 6]);
    assert!(mesh.is_closed());
    assert!((mesh.volume() - 1.0).abs() < 1e-12);
    assert!((mesh.area() - 6.0).abs() < 1e-12);
    assert_eq!(mesh.bounds().unwrap().size(), DVec3::ONE);
    let normals: Vec<DVec3> = mesh.faces().map(|f| mesh.face_normal(f)).collect();
    let x = DVec3::X;
    assert_eq!(normals[..2], [x, -x]);
    assert!(mesh.verts().all(|v| mesh.vert_halves(v).count() == 3));
    // Vertices keep the order of the input points
    assert_eq!(
        mesh.point(mesh.verts().nth(6).unwrap()),
        dvec3(0.0, 1.0, 1.0)
    );
}

#[test]
fn touching_cubes_stay_separate() {
    let along_edge = cubes(&[DVec3::ZERO, dvec3(1.0, 1.0, 0.0)]);
    assert_eq!(along_edge.repairs.split_edges, 1);
    assert_eq!(along_edge.repairs.added_verts, 2);

    let at_corner = cubes(&[DVec3::ZERO, DVec3::ONE]);
    assert_eq!(at_corner.repairs.split_edges, 0);
    assert_eq!(at_corner.repairs.added_verts, 1);

    for built in [along_edge, at_corner] {
        assert_eq!(counts(&built.mesh), [16, 24, 12]);
        assert!(built.mesh.is_closed());
        assert!((built.mesh.volume() - 2.0).abs() < 1e-12);
    }
}

#[test]
fn fin_on_an_edge_is_cut_off() {
    let mut polygons = Polygons::default();
    add_cube(&mut polygons, DVec3::ZERO);
    let a = polygons.point(dvec3(2.0, 2.0, 0.0));
    let b = polygons.point(dvec3(2.0, 2.0, 1.0));
    polygons.face([3, 7, b, a]);
    let built = build(&polygons);
    assert_eq!(built.repairs.split_edges, 1);
    assert_eq!(counts(&built.mesh), [12, 16, 7]);
    let border = built.mesh.edges().filter(|&e| built.mesh.is_border(e));
    assert_eq!(border.count(), 4);
}

#[test]
fn opposite_orientation_splits_the_edge() {
    let mut polygons = Polygons::default();
    for p in [DVec3::ZERO, DVec3::X, DVec3::Y, DVec3::Z] {
        polygons.point(p);
    }
    polygons.face([0, 1, 2]);
    polygons.face([0, 1, 3]);
    let built = build(&polygons);
    assert_eq!(built.repairs.split_edges, 1);
    assert_eq!(counts(&built.mesh), [6, 6, 2]);
}

#[test]
fn degenerate_faces_are_dropped_or_cleaned() {
    let mut polygons = Polygons::default();
    for p in [DVec3::ZERO, DVec3::X, DVec3::Y, DVec3::Z] {
        polygons.point(p);
    }
    polygons.face([0, 0, 1]);
    polygons.face([0, 1, 1, 2]);
    polygons.face([]);
    let built = build(&polygons);
    assert_eq!(built.repairs.dropped_faces, 2);
    assert_eq!(counts(&built.mesh), [3, 3, 1]);
    assert_eq!(built.faces.iter().filter(|f| f.is_some()).count(), 1);
    // Corners 0 to 2 belong to the dropped face, corner 5 repeats corner 4
    let dropped: Vec<usize> = (0..7).filter(|&c| built.corners[c].is_none()).collect();
    assert_eq!(dropped, [0, 1, 2, 5]);
}

#[test]
fn wrong_input_is_rejected() {
    let mut polygons = Polygons::default();
    polygons.point(DVec3::ZERO);
    polygons.face([0, 1, 2]);
    let error = Mesh::from_polygons(&polygons).unwrap_err().to_string();
    assert_eq!(
        error,
        "face 0 refers to point 1, but there are only 1 points"
    );
    polygons.point(DVec3::NAN);
    polygons.point(DVec3::ZERO);
    assert!(Mesh::from_polygons(&polygons).is_err());
}

#[test]
fn removed_faces_can_be_added_again() {
    let mut mesh = grid(3);
    let before = counts(&mesh);
    // Two faces that touch at a vertex, so it lies on two borders afterwards
    let faces: Vec<_> = [0, 4].map(|i| mesh.faces().nth(i).unwrap()).to_vec();
    let verts: Vec<Vec<VertId>> = faces
        .iter()
        .map(|&f| mesh.face_verts(f).collect())
        .collect();
    mesh.remove_faces(faces);
    mesh.validate().unwrap();
    assert_eq!(counts(&mesh), [15, 22, 7]);

    // The corner vertex of the grid was removed with its face
    let corner = mesh.add_vert(DVec3::ZERO);
    let first: Vec<VertId> = verts[0]
        .iter()
        .map(|&v| if mesh.has_vert(v) { v } else { corner })
        .collect();
    mesh.add_face(&first).unwrap();
    mesh.validate().unwrap();
    mesh.add_face(&verts[1]).unwrap();
    mesh.validate().unwrap();
    assert_eq!(counts(&mesh), before);
}

#[test]
fn faces_that_do_not_fit_are_refused() {
    let mut mesh = cubes(&[DVec3::ZERO]).mesh;
    let v: Vec<VertId> = mesh.verts().collect();
    let extra = mesh.add_vert(DVec3::ZERO);
    let before = counts(&mesh);
    assert_eq!(mesh.add_face(&v[..2]), Err(AddFaceError::TooFewVerts));
    let repeated = mesh.add_face(&[v[0], v[1], v[0]]);
    assert_eq!(repeated, Err(AddFaceError::RepeatedVert));
    let closed = mesh.add_face(&[extra, v[0], v[1]]);
    assert_eq!(closed, Err(AddFaceError::ClosedVert(v[0])));

    let face = mesh.faces().next().unwrap();
    let corners: Vec<VertId> = mesh.face_verts(face).collect();
    mesh.remove_faces([face]);
    let wrong_side: Vec<VertId> = corners.iter().rev().copied().collect();
    let error = mesh.add_face(&wrong_side).unwrap_err();
    assert!(matches!(error, AddFaceError::UsedEdge(..)), "{error}");
    mesh.add_face(&corners).unwrap();
    mesh.validate().unwrap();
    assert_eq!(counts(&mesh), before);
}

#[test]
fn vertex_shared_by_several_fans_cannot_be_closed() {
    let mut mesh = Mesh::new();
    let center = mesh.add_vert(DVec3::ZERO);
    let mut fan = |x: f64| {
        let v = [0.0, 1.0, 2.0].map(|y| mesh.add_vert(dvec3(x, y, 1.0)));
        mesh.add_face(&[center, v[0], v[1]]).unwrap();
        mesh.add_face(&[center, v[1], v[2]]).unwrap();
        v
    };
    let [first, _, _] = [fan(0.0), fan(1.0), fan(2.0)];
    mesh.validate().unwrap();
    let error = mesh.add_face(&[center, first[2], first[0]]);
    assert_eq!(error, Err(AddFaceError::Entangled(center)));
    mesh.validate().unwrap();
}

#[test]
fn compact_keeps_attributes_at_their_elements() {
    let mut mesh = grid(3);
    let points: Vec<DVec3> = mesh.verts().map(|v| mesh.point(v)).collect();
    let layer = mesh
        .attrs_mut(Domain::Vert)
        .ensure::<DVec3>("rest")
        .unwrap();
    layer.copy_from_slice(&points);
    let halves: Vec<_> = mesh.faces().flat_map(|f| mesh.face_halves(f)).collect();
    let starts: Vec<DVec3> = halves.iter().map(|&h| mesh.point(mesh.start(h))).collect();
    let corner = mesh
        .attrs_mut(Domain::Corner)
        .ensure::<DVec3>("start")
        .unwrap();
    for (h, p) in halves.iter().zip(&starts) {
        corner[h.index()] = *p;
    }

    let first: Vec<_> = mesh.faces().take(4).collect();
    mesh.remove_faces(first);
    let before = counts(&mesh);
    mesh.compact();
    mesh.validate().unwrap();
    assert_eq!(counts(&mesh), before);
    assert_eq!(mesh.verts().last().unwrap().index() + 1, before[0]);
    let rest = mesh.attrs(Domain::Vert).get::<DVec3>("rest").unwrap();
    assert!(mesh.verts().all(|v| rest[v.index()] == mesh.point(v)));
    let start = mesh.attrs(Domain::Corner).get::<DVec3>("start").unwrap();
    for h in mesh.faces().flat_map(|f| mesh.face_halves(f)) {
        assert_eq!(start[h.index()], mesh.point(mesh.start(h)));
    }
}

#[test]
fn mirroring_keeps_faces_pointing_outwards() {
    let mut mesh = cubes(&[dvec3(1.0, 0.0, 0.0)]).mesh;
    let halves: Vec<_> = mesh
        .faces()
        .flat_map(|f| mesh.face_halves(f).map(move |h| (f, h)))
        .collect();
    let normals: Vec<DVec3> = halves.iter().map(|&(f, _)| mesh.face_normal(f)).collect();
    let layer = mesh
        .attrs_mut(Domain::Corner)
        .ensure::<DVec3>(attr::NORMAL)
        .unwrap();
    for (&(_, h), n) in halves.iter().zip(normals) {
        layer[h.index()] = n;
    }

    mesh.transform(&DAffine3::from_scale(dvec3(-2.0, 1.0, 1.0)));
    mesh.validate().unwrap();
    assert!((mesh.volume() - 2.0).abs() < 1e-12);
    assert_eq!(mesh.bounds().unwrap().min.x, -4.0);
    let normals = mesh
        .attrs(Domain::Corner)
        .get::<DVec3>(attr::NORMAL)
        .unwrap();
    for f in mesh.faces() {
        for h in mesh.face_halves(f) {
            assert_eq!(normals[h.index()], mesh.face_normal(f));
        }
    }

    mesh.flip();
    mesh.validate().unwrap();
    assert!((mesh.volume() + 2.0).abs() < 1e-12);
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 2000,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// Any polygons, however tangled, give a valid mesh with the corners where they were.
    #[test]
    fn polygon_soup_becomes_valid(
        faces in prop::collection::vec(prop::collection::vec(0u32..8, 0..7), 0..14)
    ) {
        let mut polygons = Polygons::default();
        for i in 0..8 {
            let i = i as f64;
            polygons.point(dvec3(i, (i * 1.7).sin(), (i * 2.3).cos()));
        }
        for face in &faces {
            polygons.face(face.iter().copied());
        }
        let built = Mesh::from_polygons(&polygons).unwrap();
        prop_assert_eq!(built.mesh.validate(), Ok(()));
        let corners = faces.iter().flatten();
        for (half, &point) in built.corners.iter().zip(corners) {
            if let Some(h) = *half {
                let expected = polygons.points[point as usize];
                prop_assert_eq!(built.mesh.point(built.mesh.start(h)), expected);
            }
        }
        let dropped = built.faces.iter().filter(|f| f.is_none()).count();
        prop_assert_eq!(dropped, built.repairs.dropped_faces);
        prop_assert_eq!(built.mesh.face_count() + dropped, faces.len());
    }

    #[test]
    fn edits_keep_the_mesh_valid(
        steps in prop::collection::vec((any::<bool>(), prop::collection::vec(0usize..16, 3..6)), 1..40)
    ) {
        let mut mesh = grid(3);
        for (add, picks) in steps {
            if add {
                let verts: Vec<VertId> = mesh.verts().collect();
                if verts.is_empty() {
                    break;
                }
                let picked: Vec<VertId> =
                    picks.iter().map(|&i| verts[i % verts.len()]).collect();
                let before = counts(&mesh);
                if mesh.add_face(&picked).is_err() {
                    prop_assert_eq!(counts(&mesh), before);
                }
            } else {
                let faces: Vec<_> = mesh.faces().collect();
                if faces.is_empty() {
                    break;
                }
                mesh.remove_faces(picks.iter().map(|&i| faces[i % faces.len()]));
            }
            prop_assert_eq!(mesh.validate(), Ok(()));
        }
        let before = counts(&mesh);
        mesh.flip();
        prop_assert_eq!(mesh.validate(), Ok(()));
        mesh.compact();
        prop_assert_eq!(mesh.validate(), Ok(()));
        prop_assert_eq!(counts(&mesh), before);
    }
}
