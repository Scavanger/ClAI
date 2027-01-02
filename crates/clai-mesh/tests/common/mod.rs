//! Helpers for the tests of operations.
#![allow(dead_code)]

use clai_mesh::glam::{DAffine3, DVec2, DVec3};
use clai_mesh::primitives::{cuboid, grid};
use clai_mesh::{Domain, Element, FaceId, Filter, HalfId, Mesh, Polygons, Selection, attr};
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

/// Sets the texture coordinates of all corners.
pub fn set_uvs(mesh: &mut Mesh, uv: impl Fn(&Mesh, FaceId, HalfId) -> DVec2) {
    let corners: Vec<(FaceId, HalfId)> = mesh
        .faces()
        .flat_map(|f| mesh.face_halves(f).map(move |h| (f, h)))
        .collect();
    let uvs: Vec<DVec2> = corners.iter().map(|&(f, h)| uv(mesh, f, h)).collect();
    let layer = mesh.attrs_mut(Domain::Corner).ensure::<DVec2>(attr::UV0);
    let layer = layer.unwrap();
    for ((_, h), uv) in corners.into_iter().zip(uvs) {
        layer[h.index()] = uv;
    }
}

/// Puts each face on its own into the texture, in its real size.
pub fn lay_flat(mesh: &mut Mesh) {
    set_uvs(mesh, |mesh, f, h| {
        let along = mesh.face_halves(f).next().unwrap();
        let along = mesh.point(mesh.end(along)) - mesh.point(mesh.start(along));
        let along = along.normalize();
        let across = mesh.face_normal(f).cross(along);
        let p = mesh.point(mesh.start(h));
        DVec2::new(p.dot(along) + 10.0 * f.index() as f64, p.dot(across))
    });
}

/// The smallest and the largest scale of the texture on all flat faces that are not tiny.
pub fn scales(mesh: &Mesh) -> [f64; 2] {
    let uvs = mesh.uvs().unwrap();
    assert!(uvs.iter().all(|uv| uv.is_finite()));
    let mut range = [f64::INFINITY, 0.0f64];
    for f in mesh.faces().filter(|&f| mesh.face_area(f) > 1e-6) {
        let normal = mesh.face_normal(f);
        let center = mesh.face_center(f);
        let mut points = mesh.face_verts(f).map(|v| mesh.point(v) - center);
        if points.all(|p| p.dot(normal).abs() < 1e-9) {
            let [most, least] = mesh.slope(f, uvs).unwrap().stretch();
            range = [range[0].min(least), range[1].max(most)];
        }
    }
    range
}
