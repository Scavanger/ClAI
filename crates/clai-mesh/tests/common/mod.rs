//! Helpers for the tests of operations.
#![allow(dead_code)]

use clai_mesh::glam::{DAffine3, DVec2, DVec3};
use clai_mesh::primitives::{cuboid, grid};
use clai_mesh::{Element, Filter, Mesh, Polygons, Selection};
use std::collections::HashMap;

pub fn cube(segments: u32) -> Mesh {
    cuboid(DVec3::ONE, [segments; 3]).unwrap()
}

/// A square of faces with a side length of one.
pub fn sheet(cells: u32) -> Mesh {
    grid(DVec2::splat(f64::from(cells)), [cells; 2]).unwrap()
}

/// Both meshes with their face tags, not connected.
pub fn both(a: &Mesh, b: &Mesh) -> Mesh {
    let mut polygons = Polygons::default();
    let mut tags = Vec::new();
    for mesh in [a, b] {
        let mut points = HashMap::new();
        for f in mesh.faces() {
            let verts: Vec<_> = mesh.face_verts(f).collect();
            let corners: Vec<u32> = verts
                .into_iter()
                .map(|v| {
                    *points
                        .entry(v)
                        .or_insert_with(|| polygons.point(mesh.point(v)))
                })
                .collect();
            polygons.face(corners);
            tags.push(mesh.face_tags(f).map(str::to_owned).collect::<Vec<_>>());
        }
    }
    let mut mesh = Mesh::from_polygons(&polygons).unwrap().mesh;
    let faces: Vec<_> = mesh.faces().collect();
    for (f, tags) in faces.into_iter().zip(tags) {
        for tag in tags {
            let face = Selection::of_faces(&mesh, [f]);
            mesh.add_tag(&face, &tag).unwrap();
        }
    }
    mesh
}

pub fn faces(mesh: &Mesh, query: &str) -> Selection {
    tagged(mesh, Element::Face, query)
}

pub fn tagged(mesh: &Mesh, element: Element, query: &str) -> Selection {
    mesh.select(element, &query.parse().unwrap())
}

pub fn filter(mesh: &Mesh, element: Element, filter: Filter) -> Selection {
    let all = mesh.select_all(element);
    mesh.filter(&all, &filter, &DAffine3::IDENTITY).unwrap()
}

pub fn near(mesh: &Mesh, element: Element, point: DVec3) -> Selection {
    let nearest = Filter {
        near: Some(point),
        ..Filter::default()
    };
    filter(mesh, element, nearest)
}

pub fn sharp(mesh: &Mesh) -> Selection {
    let sharp = Filter {
        sharp: Some(30.0),
        ..Filter::default()
    };
    filter(mesh, Element::Edge, sharp)
}

pub fn borders(mesh: &Mesh) -> Selection {
    let border = Filter {
        border: Some(true),
        ..Filter::default()
    };
    filter(mesh, Element::Edge, border)
}

pub fn count(mesh: &Mesh, selection: &Selection) -> usize {
    mesh.count(selection).unwrap()
}

/// Numbers of vertices, edges and faces of a mesh that has to be valid.
pub fn counts(mesh: &Mesh) -> [usize; 3] {
    mesh.validate().unwrap();
    [mesh.vert_count(), mesh.edge_count(), mesh.face_count()]
}

#[track_caller]
pub fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} instead of {b}");
}

pub fn center(mesh: &Mesh, selection: &Selection) -> DVec3 {
    let measured = mesh.measure(selection, &DAffine3::IDENTITY).unwrap();
    measured.unwrap().center
}
