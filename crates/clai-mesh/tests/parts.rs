//! Taking meshes apart and building them again.

use clai_mesh::attr::{NORMAL, UV0};
use clai_mesh::glam::{DVec2, DVec3, dvec2, dvec3};
use clai_mesh::{Domain, Element, Mesh, Parts, Polygons, Selection, primitives};
use proptest::prelude::*;

/// A box with a gap, tags of all kinds and layers of several types.
fn sample() -> Mesh {
    let mut mesh = primitives::cuboid(dvec3(1.0, 2.0, 3.0), [2, 2, 2]).unwrap();
    let removed: Vec<_> = mesh.faces().skip(3).step_by(7).collect();
    mesh.remove_faces(removed);
    let edges: Vec<_> = mesh.edges().skip(2).step_by(5).collect();
    let verts: Vec<_> = mesh.verts().step_by(3).collect();
    mesh.add_tag(&Selection::of_edges(&mesh, edges), "seam")
        .unwrap();
    mesh.add_tag(&Selection::of_verts(&mesh, verts), "pin")
        .unwrap();
    let uvs = mesh.attrs_mut(Domain::Corner).ensure::<DVec2>(UV0);
    for (i, uv) in uvs.unwrap().iter_mut().enumerate() {
        *uv = dvec2(i as f64, 0.1);
    }
    let crease = mesh.attrs_mut(Domain::Edge).ensure::<f64>("crease");
    for (i, value) in crease.unwrap().iter_mut().enumerate() {
        *value = i as f64 / 3.0;
    }
    let ids = mesh.attrs_mut(Domain::Face).ensure::<i32>("id").unwrap();
    ids.iter_mut().zip(0..).for_each(|(id, i)| *id = i);
    mesh
}

#[test]
fn nothing_is_lost() {
    let mesh = sample();
    let parts = mesh.to_parts();
    let copy = Mesh::from_parts(parts.clone()).unwrap();
    copy.validate().unwrap();
    assert_eq!(copy.to_parts(), parts);
    assert_eq!(copy.edge_count(), mesh.edge_count());
    assert_eq!(copy.volume(), mesh.volume());
    for element in [Element::Vert, Element::Edge, Element::Face] {
        assert_eq!(copy.tag_counts(element), mesh.tag_counts(element));
    }
    // The values belong to the same edges
    let creases = |mesh: &Mesh| {
        let crease = mesh.attrs(Domain::Edge).get::<f64>("crease").unwrap();
        let mut lengths: Vec<(u64, u64)> = mesh
            .edges()
            .map(|e| {
                let [a, b] = mesh.edge_verts(e).map(|v| mesh.point(v));
                let place = (a + b).dot(dvec3(1.0, 10.0, 100.0));
                (place.to_bits(), crease[e.index()].to_bits())
            })
            .collect();
        lengths.sort_unstable();
        lengths
    };
    assert_eq!(creases(&copy), creases(&mesh));
}

#[test]
fn vertices_without_faces_are_kept() {
    let mut mesh = Mesh::new();
    let points = [DVec3::X, DVec3::ZERO, DVec3::Y, DVec3::Z];
    let verts = points.map(|p| mesh.add_vert(p));
    mesh.add_face(&verts[1..]).unwrap();
    mesh.add_tag(&Selection::of_verts(&mesh, [verts[0]]), "alone")
        .unwrap();
    let copy = Mesh::from_parts(mesh.to_parts()).unwrap();
    copy.validate().unwrap();
    assert_eq!(copy.vert_count(), 4);
    let alone = copy.verts().find(|&v| copy.vert_tags(v).count() > 0);
    assert_eq!(copy.point(alone.unwrap()), DVec3::X);
}

#[test]
fn damaged_parts_are_rejected() {
    let parts = sample().to_parts();
    let broken: [fn(&mut Parts); 12] = [
        |p| p.corners.truncate(5),
        |p| p.corners[3] = 1000,
        |p| p.sizes[0] += 1,
        |p| p.sizes[0] = u32::MAX,
        |p| p.corners[1] = p.corners[0],
        |p| p.points[0].x = f64::NAN,
        |p| p.tag_names[1] = "not valid".to_owned(),
        |p| p.tag_names[1] = p.tag_names[0].clone(),
        |p| p.tag_sets[1] = vec![99],
        |p| p.edge_tags[0] = 99,
        |p| p.vert_tags.truncate(1),
        |p| {
            let layer = p.layers[0].clone();
            p.layers.push(layer);
        },
    ];
    for (i, damage) in broken.into_iter().enumerate() {
        let mut parts = parts.clone();
        damage(&mut parts);
        assert!(Mesh::from_parts(parts).is_err(), "{i}");
    }
}

#[test]
fn normals_survive() {
    let mut mesh = primitives::sphere(1.0, 8, 4).unwrap();
    let normals = mesh.corner_normals();
    let layer = mesh.attrs_mut(Domain::Corner).ensure::<DVec3>(NORMAL);
    layer.unwrap().copy_from_slice(&normals);
    let copy = Mesh::from_parts(mesh.to_parts()).unwrap();
    let sum = |mesh: &Mesh| -> DVec3 {
        let normals = mesh.corner_normals();
        let halves = mesh.faces().flat_map(|f| mesh.face_halves(f));
        halves
            .map(|h| normals[h.index()] * dvec3(1.0, 2.0, 3.0))
            .sum()
    };
    assert_eq!(sum(&copy), sum(&mesh));
}

proptest! {
    /// Also for surfaces that had to be cut open.
    #[test]
    fn any_mesh_survives(
        faces in prop::collection::vec(prop::collection::vec(0u32..12, 3..6), 0..40),
        removed in prop::collection::vec(any::<prop::sample::Index>(), 0..5),
    ) {
        let mut polygons = Polygons::default();
        for i in 0..12 {
            polygons.point(dvec3(f64::from(i % 3), f64::from(i / 3), f64::from(i * i % 7)));
        }
        for face in faces {
            polygons.face(face);
        }
        let mut mesh = Mesh::from_polygons(&polygons).unwrap().mesh;
        let all: Vec<_> = mesh.faces().collect();
        if !all.is_empty() {
            mesh.remove_faces(removed.iter().map(|i| *i.get(&all)));
        }
        let parts = mesh.to_parts();
        let copy = Mesh::from_parts(parts.clone()).unwrap();
        copy.validate().map_err(TestCaseError::fail)?;
        prop_assert_eq!(copy.to_parts(), parts);
    }
}
