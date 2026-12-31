//! Tests of the operations that divide faces.

mod common;

use clai_mesh::glam::{DAffine3, DVec2, DVec3, dvec2, dvec3};
use clai_mesh::primitives::{cuboid, cylinder, torus};
use clai_mesh::{Domain, Element, Keep, Mesh, Polygons, Selection, attr};
use common::*;

fn all_faces(mesh: &Mesh) -> Selection {
    mesh.select_all(Element::Face)
}

fn sizes(mesh: &Mesh) -> [usize; 3] {
    let mut sizes = [0; 3];
    for f in mesh.faces() {
        sizes[mesh.face_verts(f).count().clamp(3, 5) - 3] += 1;
    }
    sizes
}

/// Cuts everything, keeps the front and closes the cut.
fn cut_off(mesh: &mut Mesh, point: DVec3, normal: DVec3) -> usize {
    let all = all_faces(mesh);
    let cut = mesh
        .plane_cut(&all, point, normal, Keep::Front, true)
        .unwrap();
    assert!(mesh.is_closed());
    counts(mesh);
    count(mesh, &cut.caps)
}

#[test]
fn loops_are_cut_around_quads() {
    let mut mesh = cube(1);
    // Both edges belong to the same row
    let edges = [1.0, -1.0].map(|x| near(&mesh, Element::Edge, dvec3(x, 0.0, 1.0)));
    let edges = edges[0].union(&edges[1]).unwrap();
    let cut = mesh.loop_cut(&edges, &[0.1, 0.8]).unwrap();
    assert_eq!(counts(&mesh), [16, 28, 14]);
    assert_eq!(count(&mesh, &cut), 8);
    close(mesh.volume(), 1.0);
    for v in mesh.verts_of(&cut).unwrap() {
        let y = mesh.point(v).y;
        assert!((y + 0.4).abs() < 1e-12 || (y - 0.3).abs() < 1e-12);
    }
    // All parts keep the tags
    assert_eq!(count(&mesh, &faces(&mesh, "front & side")), 3);

    // An open row that ends at faces with many edges
    let mut mesh = cylinder(1.0, 1.0, 12, 1, true).unwrap();
    let rim = near(&mesh, Element::Edge, dvec3(0.1, 0.5, 1.0));
    let cut = mesh.loop_cut(&rim, &[0.5]).unwrap();
    assert_eq!(count(&mesh, &cut), 1);
    assert_eq!(counts(&mesh), [26, 39, 15]);

    let mut mesh = torus(1.0, 0.3, 8, 6).unwrap();
    let around = near(&mesh, Element::Edge, dvec3(0.3, 0.0, 2.0));
    mesh.loop_cut(&around, &[0.25, 0.5, 0.75]).unwrap();
    assert_eq!(counts(&mesh), [66, 132, 66]);
}

#[test]
fn loop_cuts_need_quads_and_valid_positions() {
    let mut mesh = cube(1);
    let edge = near(&mesh, Element::Edge, dvec3(1.0, 0.0, 1.0));
    for at in [&[][..], &[0.0], &[0.5, 0.5], &[0.7, 0.2], &[1.5]] {
        let error = mesh.loop_cut(&edge, at).unwrap_err().to_string();
        assert!(error.starts_with("the positions must be"), "{error}");
    }
    let all = all_faces(&mesh);
    mesh.split_into_triangles(&all).unwrap();
    let error = mesh.loop_cut(&edge, &[0.5]).unwrap_err().to_string();
    assert_eq!(error, "there is no quad next to the edge");
}

#[test]
fn planes_cut_faces() {
    let mut mesh = cube(1);
    let all = all_faces(&mesh);
    let cut = mesh.plane_cut(&all, DVec3::X * 0.2, DVec3::X, Keep::Both, false);
    assert_eq!(count(&mesh, &cut.unwrap().edges), 4);
    assert_eq!(counts(&mesh), [12, 20, 10]);
    close(mesh.volume(), 1.0);
    // Again at the same place nothing is left to cut
    let all = all_faces(&mesh);
    mesh.plane_cut(&all, DVec3::X * 0.2, -DVec3::X, Keep::Both, false)
        .unwrap();
    assert_eq!(counts(&mesh), [12, 20, 10]);

    // Through vertices
    let mut mesh = cube(1);
    let all = all_faces(&mesh);
    let cut = mesh.plane_cut(&all, DVec3::ZERO, dvec3(1.0, 0.0, 1.0), Keep::Both, false);
    assert_eq!(count(&mesh, &cut.unwrap().edges), 4);
    assert_eq!(counts(&mesh), [8, 14, 8]);

    // Only some faces, the others get a vertex on their edge
    let mut mesh = cube(1);
    let front = faces(&mesh, "front");
    mesh.plane_cut(&front, DVec3::ZERO, DVec3::X, Keep::Both, false)
        .unwrap();
    assert_eq!(counts(&mesh), [10, 15, 7]);
    let error = mesh
        .plane_cut(&front, DVec3::X * 3.0, DVec3::X, Keep::Both, false)
        .unwrap_err();
    assert_eq!(error.to_string(), "the plane does not cut any of the faces");
}

#[test]
fn one_side_of_a_cut_can_be_removed() {
    let mut mesh = cube(2);
    assert_eq!(
        cut_off(&mut mesh, dvec3(0.3, 0.0, 0.0), dvec3(1.0, 1.0, 0.0)),
        1
    );
    assert_eq!(count(&mesh, &faces(&mesh, "fill")), 1);
    // A triangular prism
    close(mesh.volume(), 0.7 * 0.7 / 2.0);

    // Faces on the plane belong to the side behind them
    let mut mesh = cube(1);
    let all = all_faces(&mesh);
    let top = DVec3::Y * 0.5;
    mesh.plane_cut(&all, top, DVec3::Y, Keep::Back, true)
        .unwrap();
    assert_eq!(counts(&mesh), [8, 12, 6]);
    let error = mesh.plane_cut(&all, top, DVec3::Y, Keep::Front, true);
    assert_eq!(error.unwrap_err().to_string(), "nothing would remain");

    // Inside out
    let mut mesh = cube(1);
    mesh.flip();
    assert_eq!(cut_off(&mut mesh, DVec3::ZERO, DVec3::X), 1);
    close(mesh.volume(), -0.5);
}

#[test]
fn concave_faces_can_be_cut() {
    // A U with a width of 3 and a height of 3
    let outline = [
        (0, 0),
        (3, 0),
        (3, 3),
        (2, 3),
        (2, 1),
        (1, 1),
        (1, 3),
        (0, 3),
    ];
    let mut polygons = Polygons::default();
    for z in [0.0, 1.0] {
        for (x, y) in outline {
            polygons.point(dvec3(f64::from(x), f64::from(y), z));
        }
    }
    polygons.face((0..8).rev());
    polygons.face(8..16);
    for i in 0..8 {
        let next = (i + 1) % 8;
        polygons.face([i, next, next + 8, i + 8]);
    }
    let shape = Mesh::from_polygons(&polygons).unwrap().mesh;
    close(shape.volume(), 7.0);

    let mut mesh = shape.clone();
    assert_eq!(cut_off(&mut mesh, dvec3(0.0, 2.0, 0.0), DVec3::Y), 2);
    close(mesh.volume(), 2.0);
    // Along the ground between the arms
    let mut mesh = shape.clone();
    assert_eq!(cut_off(&mut mesh, dvec3(0.0, 1.0, 0.0), -DVec3::Y), 2);
    close(mesh.volume(), 3.0);
    let mut mesh = shape.clone();
    assert_eq!(cut_off(&mut mesh, dvec3(0.0, 1.0, 0.0), DVec3::Y), 2);
    close(mesh.volume(), 4.0);
    // Along the inside of an arm
    let mut mesh = shape.clone();
    assert_eq!(cut_off(&mut mesh, dvec3(1.0, 0.0, 0.0), DVec3::X), 1);
    close(mesh.volume(), 4.0);
    // Through the edge between the ground and an arm
    let mut mesh = shape;
    let normal = dvec3(1.0, 1.0, 0.0);
    assert_eq!(cut_off(&mut mesh, normal, normal), 1);
    close(mesh.volume(), 5.0);
}

/// A box with holes from top to bottom.
fn with_holes(size: DVec3, segments: [u32; 2], holes: &[(f64, f64)]) -> Mesh {
    let mut mesh = cuboid(size, [segments[0], 1, segments[1]]).unwrap();
    for &(x, z) in holes {
        let ends = [1.0, -1.0].map(|y| near(&mesh, Element::Face, dvec3(x, y * size.y, z)));
        let ends = ends[0].union(&ends[1]).unwrap();
        mesh.bridge(&ends, 1).unwrap();
    }
    assert!(mesh.is_closed());
    mesh
}

#[test]
fn cuts_through_holes_are_closed_around_them() {
    // A pipe
    let mut mesh = cylinder(1.0, 2.0, 16, 1, true).unwrap();
    let ends = faces(&mesh, "top | bottom");
    mesh.inset(&ends, 0.2, 0.0, false).unwrap();
    mesh.bridge(&ends, 1).unwrap();
    let volume = mesh.volume();
    let mut half = mesh.clone();
    assert_eq!(cut_off(&mut half, DVec3::ZERO, DVec3::Y), 16);
    close(half.volume(), volume / 2.0);
    assert_eq!(sizes(&half), [0, 64, 0]);
    // Lengthwise both walls are closed on their own
    assert_eq!(cut_off(&mut mesh, DVec3::ZERO, DVec3::X), 2);
    close(mesh.volume(), volume / 2.0);

    // A square hole in a surface with more edges, and several holes
    for (size, segments, holes) in [
        (DVec3::splat(3.0), [3, 3], &[(0.0, 0.0)][..]),
        (dvec3(5.0, 1.0, 3.0), [5, 3], &[(-1.0, 0.0), (1.0, 0.0)]),
        (
            dvec3(5.0, 1.0, 5.0),
            [5, 5],
            &[(-1.0, -1.0), (1.0, -1.0), (0.0, 1.0)],
        ),
    ] {
        let mut mesh = with_holes(size, segments, holes);
        let volume = mesh.volume();
        close(volume, (size.x * size.z - holes.len() as f64) * size.y);
        assert!(cut_off(&mut mesh, DVec3::ZERO, DVec3::Y) > holes.len());
        close(mesh.volume(), volume / 2.0);
        let up = mesh.faces().filter(|&f| mesh.face_normal(f).y < -0.5);
        close(up.map(|f| mesh.face_area(f)).sum(), volume / size.y);

        // Rounding errors must not lead to faces without an area
        let mut mesh = with_holes(size, segments, holes);
        let normal = dvec3(0.1, 1.0, 0.03).normalize();
        cut_off(&mut mesh, dvec3(0.01, 0.0, 0.0), normal);
        assert!(mesh.faces().all(|f| mesh.face_area(f) > 1e-3));
    }
}

#[test]
fn faces_become_triangles_and_quads_again() {
    let mut mesh = cylinder(1.0, 1.0, 9, 2, true).unwrap();
    let volume = mesh.volume();
    let all = all_faces(&mesh);
    let triangles = mesh.split_into_triangles(&all).unwrap();
    assert_eq!(count(&mesh, &triangles), 18 * 2 + 7 * 2);
    assert_eq!(sizes(&mesh), [50, 0, 0]);
    counts(&mesh);
    close(mesh.volume(), volume);
    assert_eq!(count(&mesh, &faces(&mesh, "top")), 7);

    let mut mesh = cuboid(dvec3(1.0, 2.0, 3.0), [3, 2, 4]).unwrap();
    let before = counts(&mesh);
    let all = all_faces(&mesh);
    let all = mesh.split_into_triangles(&all).unwrap();
    let quads = mesh.join_triangles(&all, 40.0).unwrap();
    assert_eq!(counts(&mesh), before);
    assert_eq!(sizes(&mesh), [0, 52, 0]);
    assert_eq!(count(&mesh, &quads), 52);
    // Pairs with different tags or a sharp edge between them stay apart
    let mut mesh = cube(1);
    let all = all_faces(&mesh);
    let all = mesh.split_into_triangles(&all).unwrap();
    mesh.join_triangles(&all, 180.0).unwrap();
    assert_eq!(sizes(&mesh), [0, 6, 0]);
}

#[test]
fn both_sides_of_a_sheet_can_be_split() {
    // Both sides have the same vertices, so they cannot use the same diagonal
    let mut mesh = cylinder(1.0, 1.0, 7, 1, true).unwrap();
    let side = faces(&mesh, "side");
    mesh.delete(&side).unwrap();
    let mut mesh = sheet(1);
    let border = borders(&mesh);
    mesh.fill(&border).unwrap();
    assert_eq!(counts(&mesh), [4, 4, 2]);
    let all = all_faces(&mesh);
    let cut = mesh.plane_cut(&all, DVec3::ZERO, DVec3::X, Keep::Both, false);
    assert!(count(&mesh, &cut.unwrap().edges) >= 2);
    counts(&mesh);
    let all = all_faces(&mesh);
    mesh.split_into_triangles(&all).unwrap();
    counts(&mesh);
    assert_eq!(sizes(&mesh)[1..], [0, 0]);
    assert!(mesh.is_closed());
    close(mesh.area(), 2.0);
}

#[test]
fn meshes_are_split_along_edges() {
    let mut mesh = sheet(4);
    let line = near(&mesh, Element::Edge, dvec3(0.0, 0.0, 0.5));
    let error = mesh.split(&line).unwrap_err().to_string();
    assert!(error.starts_with("the edges do not separate anything"));
    let line = mesh.edge_loops(&line).unwrap();
    mesh.split(&line).unwrap();
    assert_eq!(counts(&mesh), [30, 44, 16]);
    let left = near(&mesh, Element::Face, dvec3(-1.0, 0.0, 0.0));
    let left = mesh.connected(&left, 180.0).unwrap();
    assert_eq!(count(&mesh, &left), 8);

    // Two edges in the middle open a slit
    let mut mesh = sheet(4);
    let edges = [0.5, -0.5].map(|z| near(&mesh, Element::Edge, dvec3(0.0, 0.0, z)));
    mesh.split(&edges[0].union(&edges[1]).unwrap()).unwrap();
    assert_eq!(counts(&mesh), [26, 42, 16]);

    let mut mesh = cube(1);
    let top = faces(&mesh, "top");
    mesh.split(&top).unwrap();
    assert_eq!(counts(&mesh), [12, 16, 6]);
    assert_eq!(mesh.connected(&top, 180.0), Ok(top));
}

#[test]
fn bridges_can_have_several_rows() {
    let mut mesh = cuboid(DVec3::splat(3.0), [3; 3]).unwrap();
    let ends = [DVec3::Z, -DVec3::Z].map(|p| near(&mesh, Element::Face, p * 9.0));
    let bridge = mesh.bridge(&ends[0].union(&ends[1]).unwrap(), 4).unwrap();
    assert_eq!(count(&mesh, &bridge), 16);
    assert_eq!(bridge, faces(&mesh, "bridge"));
    assert_eq!(sizes(&mesh)[2], 0);
    counts(&mesh);
    close(mesh.volume(), 24.0);

    let mut other = cylinder(1.0, 1.0, 5, 1, true).unwrap();
    other.transform(&DAffine3::from_translation(DVec3::Y * 3.0));
    let mut mesh = both(&cube(1), &other);
    let ends = [0.5, 2.5].map(|y| near(&mesh, Element::Face, DVec3::Y * y));
    let error = mesh
        .bridge(&ends[0].union(&ends[1]).unwrap(), 2)
        .unwrap_err();
    assert!(error.to_string().ends_with("got 5 and 4"), "{error}");
}

#[test]
fn attributes_are_interpolated() {
    let mut mesh = sheet(1);
    let halves: Vec<_> = mesh.faces().flat_map(|f| mesh.face_halves(f)).collect();
    let uvs: Vec<DVec2> = halves
        .iter()
        .map(|&h| {
            let p = mesh.point(mesh.start(h));
            dvec2(p.x, p.z)
        })
        .collect();
    let layer = mesh
        .attrs_mut(Domain::Corner)
        .ensure::<DVec2>(attr::UV0)
        .unwrap();
    for (h, uv) in halves.iter().zip(uvs) {
        layer[h.index()] = uv;
    }
    let edge = near(&mesh, Element::Edge, dvec3(0.0, 0.0, 1.0));
    mesh.loop_cut(&edge, &[0.2, 0.7]).unwrap();
    let all = all_faces(&mesh);
    mesh.plane_cut(
        &all,
        dvec3(0.1, 0.0, 0.0),
        dvec3(1.0, 0.0, 0.7),
        Keep::Both,
        false,
    )
    .unwrap();
    let all = all_faces(&mesh);
    mesh.split_into_triangles(&all).unwrap();
    counts(&mesh);
    let uvs = mesh.attrs(Domain::Corner).get::<DVec2>(attr::UV0).unwrap();
    for h in mesh.faces().flat_map(|f| mesh.face_halves(f)) {
        let p = mesh.point(mesh.start(h));
        assert!(uvs[h.index()].distance(dvec2(p.x, p.z)) < 1e-12);
    }
}
