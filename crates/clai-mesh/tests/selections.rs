//! Tests of tags and selections through the public interface.

use clai_mesh::glam::{DAffine3, DQuat, DVec3, dvec3};
use clai_mesh::{Element, FaceId, Mesh, Polygons, Selection, SelectionError, TagError};
use proptest::prelude::*;
use std::f64::consts::FRAC_PI_2;

/// A row of unit squares along X that face up. Every square is tagged with its number.
fn strip(cells: usize) -> Mesh {
    let mut polygons = Polygons::default();
    for x in 0..=cells {
        polygons.point(dvec3(x as f64, 0.0, 0.0));
        polygons.point(dvec3(x as f64, 0.0, 1.0));
    }
    for i in 0..cells as u32 {
        polygons.face([0, 1, 3, 2].map(|k| 2 * i + k));
    }
    let mut mesh = Mesh::from_polygons(&polygons).unwrap().mesh;
    for i in 0..cells {
        let face = faces(&mesh, [i]);
        mesh.add_tag(&face, &format!("cell{i}")).unwrap();
    }
    mesh
}

fn faces(mesh: &Mesh, indices: impl IntoIterator<Item = usize>) -> Selection {
    let all: Vec<FaceId> = mesh.faces().collect();
    Selection::of_faces(mesh, indices.into_iter().map(|i| all[i]))
}

fn select(mesh: &Mesh, query: &str) -> Selection {
    mesh.select(Element::Face, &query.parse().unwrap())
}

#[test]
fn tags_are_added_and_removed() {
    let mut mesh = strip(4);
    let left = faces(&mesh, [0, 1]);
    mesh.add_tag(&left, "left").unwrap();
    mesh.add_tag(&left, "left").unwrap();
    assert_eq!(select(&mesh, "left"), left);
    assert_eq!(select(&mesh, "left & !cell0"), faces(&mesh, [1]));
    assert_eq!(select(&mesh, "cell*"), mesh.select_all(Element::Face));
    assert_eq!(mesh.tag_counts(Element::Face).last(), Some(&("left", 2)));
    let first = mesh.faces().next().unwrap();
    let tags: Vec<&str> = mesh.face_tags(first).collect();
    assert_eq!(tags, ["cell0", "left"]);

    mesh.remove_tag(&faces(&mesh, [0]), "left").unwrap();
    assert_eq!(select(&mesh, "left"), faces(&mesh, [1]));
    // Vertices and edges have their own tags
    assert!(mesh.tag_counts(Element::Edge).is_empty());

    let error = mesh.add_tag(&left, "to p").unwrap_err();
    assert_eq!(error, TagError::InvalidName("to p".to_owned()));
}

#[test]
fn tags_survive_edits() {
    let mut mesh = strip(4);
    let end = faces(&mesh, [3]);
    let middle = select(&mesh, "cell1 | cell2");
    mesh.remove_faces(mesh.faces().take(2).collect::<Vec<_>>());
    assert_eq!(select(&mesh, "cell3"), end);
    assert_eq!(mesh.count(&middle), Ok(1));

    mesh.compact();
    assert_eq!(mesh.count(&select(&mesh, "cell3")), Ok(1));
    assert_eq!(mesh.tag_counts(Element::Face), [("cell2", 1), ("cell3", 1)]);
    assert_eq!(mesh.count(&end), Err(SelectionError::Outdated));
    assert_eq!(
        mesh.add_tag(&end, "end"),
        Err(TagError::Selection(SelectionError::Outdated))
    );
}

#[test]
fn conversions_follow_the_elements() {
    let mesh = strip(3);
    let convert = |s: &Selection, e| mesh.convert(s, e).unwrap();
    let count = |s: &Selection| mesh.count(s).unwrap();

    let two = faces(&mesh, [0, 1]);
    let edges = convert(&two, Element::Edge);
    let verts = convert(&two, Element::Vert);
    assert_eq!([count(&edges), count(&verts)], [7, 6]);
    for back in [&edges, &verts] {
        assert_eq!(convert(back, Element::Face), two);
    }
    assert_eq!(convert(&edges, Element::Vert), verts);
    assert_eq!(convert(&verts, Element::Edge), edges);

    // The edge between two faces
    let shared = convert(&faces(&mesh, [1]), Element::Edge)
        .intersection(&convert(&faces(&mesh, [2]), Element::Edge))
        .unwrap();
    assert_eq!(count(&shared), 1);
    assert_eq!(count(&convert(&shared, Element::Face)), 0);

    let error = shared.union(&two).unwrap_err().to_string();
    assert_eq!(error, "cannot combine edges with faces");
    let other = strip(3);
    assert_eq!(
        two.union(&faces(&other, [0])),
        Err(SelectionError::DifferentMeshes)
    );
}

#[test]
fn measurements_use_the_transform() {
    let mesh = strip(3);
    let transform = DAffine3::from_scale_rotation_translation(
        DVec3::splat(2.0),
        DQuat::from_rotation_x(FRAC_PI_2),
        dvec3(0.0, 1.0, 0.0),
    );
    let close = |a: DVec3, b: DVec3| assert!(a.distance(b) < 1e-12, "{a} instead of {b}");
    let faces = faces(&mesh, [1, 2]);
    let measured = mesh.measure(&faces, &transform).unwrap().unwrap();
    close(measured.center, dvec3(4.0, 0.0, 0.0));
    close(measured.normal, DVec3::Z);
    assert!((measured.size - 8.0).abs() < 1e-12);
    close(measured.bounds.size(), dvec3(4.0, 2.0, 0.0));

    let mirrored = DAffine3::from_scale(dvec3(-1.0, 1.0, 1.0));
    let measured = mesh.measure(&faces, &mirrored).unwrap().unwrap();
    close(measured.normal, DVec3::Y);

    let edges = mesh.convert(&faces, Element::Edge).unwrap();
    let measured = mesh.measure(&edges, &DAffine3::IDENTITY).unwrap().unwrap();
    assert!((measured.size - 7.0).abs() < 1e-12);
    close(measured.normal, DVec3::Y);

    let none = faces.difference(&faces).unwrap();
    assert_eq!(mesh.measure(&none, &transform), Ok(None));
}

#[test]
fn center_of_a_concave_face_is_the_center_of_its_area() {
    let mut polygons = Polygons::default();
    for (x, y) in [(0, 0), (3, 0), (3, 1), (1, 1), (1, 3), (0, 3)] {
        polygons.point(dvec3(x as f64, y as f64, 0.0));
    }
    polygons.face(0..6);
    let mesh = Mesh::from_polygons(&polygons).unwrap().mesh;
    let face = mesh.faces().next().unwrap();
    assert!((mesh.face_area(face) - 5.0).abs() < 1e-12);
    // A 3 x 1 and a 1 x 2 rectangle
    let expected = (dvec3(1.5, 0.5, 0.0) * 3.0 + dvec3(0.5, 2.0, 0.0) * 2.0) / 5.0;
    assert!(mesh.face_center(face).distance(expected) < 1e-12);
}

proptest! {
    #[test]
    fn set_operations_match_sets(
        a in prop::collection::btree_set(0usize..12, 0..12),
        b in prop::collection::btree_set(0usize..12, 0..12),
    ) {
        let mesh = strip(12);
        let (x, y) = (faces(&mesh, a.clone()), faces(&mesh, b.clone()));
        let expect = |ids: Vec<usize>| faces(&mesh, ids);
        prop_assert_eq!(x.union(&y).unwrap(), expect(a.union(&b).copied().collect()));
        prop_assert_eq!(
            x.intersection(&y).unwrap(),
            expect(a.intersection(&b).copied().collect())
        );
        prop_assert_eq!(
            x.difference(&y).unwrap(),
            expect(a.difference(&b).copied().collect())
        );
    }
}
