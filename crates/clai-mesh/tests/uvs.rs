//! Texture coordinates and seams stay usable when a mesh changes.

mod common;

use clai_mesh::glam::{DAffine3, DVec2, DVec3, Vec3Swizzles, dvec2, dvec3};
use clai_mesh::primitives::{cylinder, grid};
use clai_mesh::{
    Bevel, Boolean, Direction, EdgeId, EditError, Element, FaceId, Keep, Mesh, Path, Seam,
    Selection,
};
use common::*;

fn all(mesh: &Mesh, element: Element) -> Selection {
    mesh.select_all(element)
}

/// A cube with each side in its real size in the texture.
fn flat_cube(segments: u32) -> Mesh {
    let mut mesh = cube(segments);
    lay_flat(&mut mesh);
    mesh
}

/// A sheet with its place as texture coordinates.
fn flat_sheet(cells: u32) -> Mesh {
    let mut mesh = sheet(cells);
    set_uvs(&mut mesh, |mesh, _, h| {
        let p = mesh.point(mesh.start(h));
        dvec2(p.x, p.z)
    });
    mesh
}

/// Checks that the texture coordinates are still the place.
#[track_caller]
fn check_places(mesh: &Mesh) {
    let uvs = mesh.uvs().unwrap();
    for h in mesh.faces().flat_map(|f| mesh.face_halves(f)) {
        let p = mesh.point(mesh.start(h));
        let uv = uvs[h.index()];
        assert!(uv.distance(dvec2(p.x, p.z)) < 1e-9, "{uv} at {p}");
    }
}

/// The groups of faces that seams separate.
fn parts(mesh: &Mesh) -> Vec<Vec<FaceId>> {
    let mut done = vec![false; mesh.faces().map(|f| f.index() + 1).max().unwrap()];
    let mut parts = Vec::new();
    for first in mesh.faces() {
        if std::mem::replace(&mut done[first.index()], true) {
            continue;
        }
        let mut part = vec![first];
        let mut i = 0;
        while let Some(&f) = part.get(i) {
            i += 1;
            for h in mesh.face_halves(f) {
                if mesh.seam(h.edge()) != Seam::Cut
                    && let Some(next) = mesh.face(h.twin())
                    && !std::mem::replace(&mut done[next.index()], true)
                {
                    part.push(next);
                }
            }
        }
        parts.push(part);
    }
    parts
}

#[test]
fn new_faces_continue_the_texture() {
    type Change = fn(&mut Mesh) -> Result<(), EditError>;
    let changes: [(&str, Change); 13] = [
        ("extrude", |mesh| {
            let top = faces(mesh, "top");
            mesh.extrude(&top, 0.7, Direction::Normals).map(drop)
        }),
        ("extrude each", |mesh| {
            let faces = all(mesh, Element::Face);
            mesh.extrude(&faces, 0.2, Direction::Each).map(drop)
        }),
        ("extrude along", |mesh| {
            let top = faces(mesh, "top");
            let path = Path {
                points: vec![dvec3(0.0, 1.0, 0.0), dvec3(0.0, 2.0, 0.0)],
                twist: 0.0,
                scale: 1.0,
            };
            mesh.extrude_along(&top, &path).map(drop)
        }),
        ("inset", |mesh| {
            let front = faces(mesh, "front");
            mesh.inset(&front, 0.1, 0.0, false).map(drop)
        }),
        ("inset and back", |mesh| {
            let front = faces(mesh, "front");
            let inset = mesh.inset(&front, 0.1, 0.0, true)?;
            mesh.extrude(&inset.caps, -0.1, Direction::Normals)
                .map(drop)
        }),
        ("bevel", |mesh| {
            let edges = sharp(mesh);
            let shape = Bevel {
                width: 0.1,
                segments: 1,
                profile: 0.5,
            };
            mesh.bevel(&edges, shape).map(drop)
        }),
        ("round edges", |mesh| {
            let edges = tagged(mesh, Element::Face, "top");
            let edges = mesh.outline(&edges)?;
            let shape = Bevel {
                width: 0.1,
                segments: 4,
                profile: 0.5,
            };
            mesh.bevel(&edges, shape).map(drop)
        }),
        ("bevel corners", |mesh| {
            let corners = near(mesh, Element::Vert, dvec3(1.0, 2.0, 1.0));
            let shape = Bevel {
                width: 0.1,
                segments: 1,
                profile: 0.25,
            };
            mesh.bevel(&corners, shape).map(drop)
        }),
        ("fill", |mesh| {
            let top = faces(mesh, "top");
            mesh.delete(&top)?;
            let borders = borders(mesh);
            mesh.fill(&borders).map(drop)
        }),
        ("cut off", |mesh| {
            let faces = all(mesh, Element::Face);
            let point = dvec3(0.0, 0.6, 0.0);
            mesh.plane_cut(&faces, point, dvec3(0.3, 1.0, 0.2), Keep::Back, true)
                .map(drop)
        }),
        ("loop cut", |mesh| {
            let edge = near(mesh, Element::Edge, dvec3(0.5, 0.5, 0.5));
            mesh.loop_cut(&edge, &[0.3, 0.6]).map(drop)
        }),
        ("boolean", |mesh| {
            let mut drill = cylinder(0.2, 3.0, 24, 1, true).unwrap();
            drill.transform(&DAffine3::from_rotation_x(1.0));
            mesh.boolean(&[drill], Boolean::Subtract).map(drop)
        }),
        ("dissolve", |mesh| {
            let top = faces(mesh, "top");
            mesh.dissolve(&top).map(drop)
        }),
    ];
    for segments in [1, 3] {
        for (name, change) in changes {
            if (name, segments) == ("dissolve", 1) {
                continue;
            }
            let mut mesh = flat_cube(segments);
            change(&mut mesh).unwrap_or_else(|error| panic!("{name}: {error}"));
            mesh.validate().unwrap();
            let [least, most] = scales(&mesh);
            assert!(
                least > 1.0 - 1e-6 && most < 1.0 + 1e-6,
                "{name}: {least} to {most}"
            );
        }
    }
}

#[test]
fn shrunk_faces_keep_their_place_in_the_texture() {
    for each in [false, true] {
        let mut mesh = flat_sheet(3);
        let inner = near(&mesh, Element::Face, DVec3::ZERO);
        let inner = mesh.grow(&inner, 1).unwrap();
        mesh.inset(&inner, 0.2, 0.3, each).unwrap();
        check_places(&mesh);
    }
    let mut mesh = flat_sheet(3);
    let inner = near(&mesh, Element::Vert, dvec3(0.5, 0.0, 0.5));
    let shape = Bevel {
        width: 0.2,
        segments: 1,
        profile: 0.25,
    };
    mesh.bevel(&inner, shape).unwrap();
    check_places(&mesh);
}

#[test]
fn both_sides_of_a_sheet_have_the_same_texture() {
    let mut mesh = flat_sheet(2);
    let shell = mesh.solidify(0.1, 0.5).unwrap();
    assert_eq!(scales(&mesh).map(|scale| (scale * 1e9).round()), [1e9; 2]);
    let rim = mesh.faces_of(&shell.rim).unwrap();
    mesh.delete(&Selection::of_faces(&mesh, rim)).unwrap();
    check_places(&mesh);
}

#[test]
fn a_round_hole_has_one_wall_in_the_texture() {
    let mut mesh = flat_cube(1);
    let drill = cylinder(0.2, 3.0, 24, 1, true).unwrap();
    mesh.boolean(&[drill], Boolean::Subtract).unwrap();
    let islands = mesh.uv_islands();
    // The wall belongs to the side with the first edge
    assert_eq!(islands.len(), 6);
    let wall = islands.iter().map(Vec::len).max().unwrap();
    assert!(wall >= 24, "{wall}");
}

#[test]
fn joined_faces_get_one_texture() {
    let mut mesh = flat_sheet(2);
    // Another place for each face
    set_uvs(&mut mesh, |mesh, f, h| {
        let p = mesh.point(mesh.start(h));
        dvec2(p.x + 7.0 * f.index() as f64, p.z)
    });
    assert_eq!(mesh.uv_islands().len(), 4);
    let inner = near(&mesh, Element::Vert, DVec3::ZERO);
    mesh.dissolve(&inner).unwrap();
    assert_eq!(mesh.face_count(), 1);
    assert_eq!(scales(&mesh).map(|scale| (scale * 1e9).round()), [1e9; 2]);
}

#[test]
fn faces_without_texture_are_no_islands() {
    let mut mesh = grid(DVec2::ONE, [2, 1]).unwrap();
    assert!(mesh.uv_islands().is_empty());
    assert!(mesh.edges().all(|e| mesh.is_uv_seam(e)));
    set_uvs(&mut mesh, |mesh, f, h| match f.index() {
        0 => mesh.point(mesh.start(h)).truncate(),
        _ => DVec2::ZERO,
    });
    // Seen from the side it has no area
    assert!(mesh.uv_islands().is_empty());
    set_uvs(&mut mesh, |mesh, f, h| match f.index() {
        0 => mesh.point(mesh.start(h)).xz(),
        _ => DVec2::ZERO,
    });
    assert_eq!(mesh.uv_islands().len(), 1);
}

#[test]
fn seams_are_set_and_removed() {
    let mut mesh = cube(1);
    let top = faces(&mesh, "top");
    mesh.set_seam(&top, Seam::Cut).unwrap();
    let count = |mesh: &Mesh, seam| mesh.edges().filter(|&e| mesh.seam(e) == seam).count();
    assert_eq!(count(&mesh, Seam::Cut), 4);
    assert_eq!(parts(&mesh).len(), 2);
    let edges = mesh.select_all(Element::Edge);
    mesh.set_seam(&edges, Seam::Whole).unwrap();
    assert_eq!(count(&mesh, Seam::Whole), 12);
    mesh.set_seam(&edges, Seam::Auto).unwrap();
    assert_eq!(count(&mesh, Seam::Auto), 12);
    let corners = mesh.select_all(Element::Vert);
    assert!(mesh.set_seam(&corners, Seam::Cut).is_err());
}

#[test]
fn bevelled_seams_still_separate_the_same_faces() {
    for segments in 1..5 {
        for profile in [0.25, 0.5, 1.0] {
            let shape = Bevel {
                width: 0.1,
                segments,
                profile,
            };
            let mut mesh = cube(1);
            let edges = all(&mesh, Element::Edge);
            mesh.set_seam(&edges, Seam::Cut).unwrap();
            mesh.bevel(&edges, shape).unwrap();
            let parts = parts(&mesh);
            assert_eq!(parts.len(), 6);
            // Each of them has one of the old sides
            for part in parts {
                let sides = part
                    .iter()
                    .filter(|&&f| mesh.face_tags(f).all(|tag| tag != "bevel"));
                assert_eq!(sides.count(), 1);
            }

            // Only around one side, and all edges are bevelled
            let mut mesh = cube(2);
            let front = faces(&mesh, "front");
            mesh.set_seam(&front, Seam::Cut).unwrap();
            let edges = sharp(&mesh);
            mesh.bevel(&edges, shape).unwrap();
            assert_eq!(self::parts(&mesh).len(), 2);
            let front = self::parts(&mesh);
            let front = front.iter().map(Vec::len).min().unwrap();
            assert_eq!(front, 4, "the strips belong to the other sides");
        }
    }
}

#[test]
fn seams_survive_changes() {
    let mut mesh = cube(2);
    let top = faces(&mesh, "top");
    mesh.set_seam(&top, Seam::Cut).unwrap();
    mesh.subdivide(1, false).unwrap();
    assert_eq!(parts(&mesh).len(), 2);
    let edge = near(&mesh, Element::Edge, dvec3(0.1, 1.0, 0.1));
    mesh.loop_cut(&edge, &[0.5]).unwrap();
    assert_eq!(parts(&mesh).len(), 2);
    let every = all(&mesh, Element::Face);
    let normal = dvec3(1.0, 0.2, 0.3);
    mesh.plane_cut(&every, DVec3::Y * 0.5, normal, Keep::Both, false)
        .unwrap();
    assert_eq!(parts(&mesh).len(), 2);
    mesh.split_into_triangles(&every).unwrap();
    assert_eq!(parts(&mesh).len(), 2);
    let seams = |mesh: &Mesh| -> Vec<EdgeId> {
        let edges = mesh.edges();
        edges.filter(|&e| mesh.seam(e) == Seam::Cut).collect()
    };
    let count = seams(&mesh).len();
    mesh.mirror(DVec3::X * 3.0, DVec3::X, 0.0).unwrap();
    assert_eq!(seams(&mesh).len(), 2 * count);
}
