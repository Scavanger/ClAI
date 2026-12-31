//! Tests of extrude, inset and the operations that join or connect elements.

mod common;

use clai_mesh::glam::{DAffine3, DQuat, DVec2, DVec3, dvec3};
use clai_mesh::primitives::{cuboid, cylinder};
use clai_mesh::{Direction, Domain, Element, Mesh, Path, Selection, attr};
use common::*;

#[test]
fn faces_are_extruded_with_walls() {
    let mut mesh = cube(1);
    let top = faces(&mesh, "top");
    let raised = mesh.extrude(&top, 0.5, Direction::Normals).unwrap();
    assert_eq!(counts(&mesh), [12, 20, 10]);
    close(mesh.volume(), 1.5);
    // The old selection still refers to the raised face
    assert_eq!(raised.caps, top);
    assert_eq!(faces(&mesh, "top"), top);
    assert_eq!(center(&mesh, &top), DVec3::Y);
    assert_eq!(raised.walls, faces(&mesh, "wall"));
    assert_eq!(count(&mesh, &faces(&mesh, "wall & side")), 0);

    // Pushed in again, but smaller
    mesh.inset(&top, 0.25, 0.0, false).unwrap();
    mesh.extrude(&top, -1.0, Direction::Normals).unwrap();
    assert_eq!(counts(&mesh), [20, 36, 18]);
    close(mesh.volume(), 1.25);
    assert!(mesh.is_closed());
}

#[test]
fn connected_faces_stay_connected() {
    let mut mesh = cube(2);
    let sides = faces(&mesh, "front | right");
    mesh.extrude(&sides, 0.5, Direction::Normals).unwrap();
    // The corner between them moves diagonally, so both walls are equally thick
    close(mesh.volume(), 2.25);
    assert!(mesh.is_closed());
    counts(&mesh);

    let mut mesh = cube(1);
    let all = mesh.select_all(Element::Face);
    let raised = mesh.extrude(&all, 0.5, Direction::Normals).unwrap();
    assert_eq!(counts(&mesh), [8, 12, 6]);
    assert_eq!(count(&mesh, &raised.walls), 0);
    close(mesh.volume(), 8.0);

    let mut mesh = cylinder(1.0, 1.0, 16, 1, true).unwrap();
    let side = faces(&mesh, "side");
    mesh.extrude(&side, 0.5, Direction::Normals).unwrap();
    let step = 0.5 / (std::f64::consts::PI / 16.0).cos();
    for v in mesh.verts_of(&side).unwrap() {
        let p = mesh.point(v);
        close(DVec2::new(p.x, p.z).length(), 1.0 + step);
    }
}

#[test]
fn faces_can_be_extruded_separately_or_in_one_direction() {
    let mut mesh = cube(1);
    let all = mesh.select_all(Element::Face);
    let raised = mesh.extrude(&all, 0.5, Direction::Each).unwrap();
    assert_eq!(counts(&mesh), [32, 60, 30]);
    assert_eq!(count(&mesh, &raised.walls), 24);
    close(mesh.volume(), 4.0);

    let mut mesh = cube(1);
    let top = faces(&mesh, "top");
    let slanted = Direction::Along(dvec3(3.0, 4.0, 0.0));
    mesh.extrude(&top, 1.0, slanted).unwrap();
    assert!(center(&mesh, &top).distance(dvec3(0.6, 1.3, 0.0)) < 1e-12);

    let error = mesh.extrude(&top, 0.0, Direction::Each).unwrap_err();
    assert_eq!(error.to_string(), "the distance must not be zero");
    let edges = mesh.select_all(Element::Edge);
    let error = mesh.extrude(&edges, 1.0, Direction::Each).unwrap_err();
    assert_eq!(error.to_string(), "this works on faces, not on edges");
}

#[test]
fn open_sheets_can_be_extruded() {
    // Two faces that touch at the middle vertex only
    let mut mesh = sheet(2);
    let ends = [dvec3(-0.5, 0.0, -0.5), dvec3(0.5, 0.0, 0.5)];
    let [a, b] = ends.map(|p| near(&mesh, Element::Face, p));
    let two = a.union(&b).unwrap();
    mesh.extrude(&two, 1.0, Direction::Normals).unwrap();
    assert_eq!(counts(&mesh), [17, 28, 12]);
    close(mesh.area(), 12.0);

    let mut mesh = sheet(1);
    let face = mesh.select_all(Element::Face);
    mesh.extrude(&face, 1.0, Direction::Normals).unwrap();
    assert_eq!(counts(&mesh), [8, 12, 5]);
    assert_eq!(count(&mesh, &borders(&mesh)), 4);
}

#[test]
fn insets_keep_their_width() {
    let mut mesh = cuboid(dvec3(2.0, 1.0, 1.0), [2, 1, 1]).unwrap();
    let front = faces(&mesh, "front");
    let raised = mesh.inset(&front, 0.25, 0.0, false).unwrap();
    assert_eq!(count(&mesh, &raised.walls), 6);
    close(mesh.volume(), 2.0);
    let area = |s: &Selection| mesh.measure(s, &DAffine3::IDENTITY).unwrap().unwrap().size;
    close(area(&front), 1.5 * 0.5);
    // Both parts of the old face still belong to the front
    close(area(&faces(&mesh, "front")), 2.0);
    assert_eq!(raised.walls, faces(&mesh, "front & rim"));

    // Around a corner the width is measured along each face
    let mut mesh = cube(1);
    let sides = faces(&mesh, "front | right");
    mesh.inset(&sides, 0.1, 0.0, false).unwrap();
    close(mesh.volume(), 1.0);
    let bounds = mesh
        .measure(&sides, &DAffine3::IDENTITY)
        .unwrap()
        .unwrap()
        .bounds;
    assert!(bounds.min.distance(dvec3(-0.4, -0.4, -0.4)) < 1e-12);
    assert!(bounds.max.distance(dvec3(0.5, 0.4, 0.5)) < 1e-12);

    let mut mesh = cube(1);
    let front = faces(&mesh, "front");
    mesh.inset(&front, 0.2, -0.1, false).unwrap();
    // A frustum is missing
    close(mesh.volume(), 1.0 - 0.1 / 3.0 * (1.0 + 0.36 + 0.6));
}

#[test]
fn insets_have_a_limit() {
    let mut mesh = cuboid(dvec3(1.0, 0.5, 1.0), [1; 3]).unwrap();
    let front = faces(&mesh, "front");
    let before = mesh.to_parts();
    let error = mesh.inset(&front, 0.25, 0.0, false).unwrap_err();
    assert_eq!(
        error.to_string(),
        "the width must be smaller than 0.25 here"
    );
    assert_eq!(mesh.to_parts(), before);
    let all = mesh.select_all(Element::Face);
    let error = mesh.inset(&all, 0.1, 0.0, false).unwrap_err();
    assert!(error.to_string().contains("no edge around them"));
    mesh.inset(&all, 0.1, 0.0, true).unwrap();
    assert_eq!(counts(&mesh), [32, 60, 30]);
}

#[test]
fn faces_follow_a_path() {
    let mut mesh = cube(1);
    let top = faces(&mesh, "top");
    let mut path = Path {
        points: vec![
            dvec3(0.0, 0.5, 0.0),
            dvec3(0.0, 1.5, 0.0),
            dvec3(2.0, 1.5, 0.0),
        ],
        twist: 0.0,
        scale: 1.0,
    };
    mesh.extrude_along(&top, &path).unwrap();
    assert_eq!(counts(&mesh), [16, 28, 14]);
    // The bend does not change the thickness
    close(mesh.volume(), 1.0 + 3.0);
    let end = mesh.measure(&top, &DAffine3::IDENTITY).unwrap().unwrap();
    assert!(end.center.distance(dvec3(2.0, 1.5, 0.0)) < 1e-12);
    assert!(end.normal.distance(DVec3::X) < 1e-12);

    let mut mesh = cube(1);
    path.points = vec![dvec3(0.0, 1.5, 0.0)];
    path.twist = 45.0;
    path.scale = 0.5;
    mesh.extrude_along(&top_of(&mesh), &path).unwrap();
    let size = mesh.measure(&top_of(&mesh), &DAffine3::IDENTITY);
    let size = size.unwrap().unwrap().bounds.size();
    assert!(size.distance(dvec3(0.5f64.sqrt(), 0.0, 0.5f64.sqrt())) < 1e-12);

    for (points, expected) in [
        (
            vec![],
            "the path needs a point other than the centre of the faces",
        ),
        (
            vec![DVec3::Y, DVec3::Y],
            "point 2 is in the same place as the one before",
        ),
        (
            vec![DVec3::Y * 2.0, DVec3::Y],
            "the path turns back too sharply at point 1",
        ),
    ] {
        path.points = points;
        let mut mesh = cube(1);
        let error = mesh.extrude_along(&top_of(&mesh), &path).unwrap_err();
        assert_eq!(error.to_string(), expected);
    }
}

fn top_of(mesh: &Mesh) -> Selection {
    faces(mesh, "top")
}

#[test]
fn flat_edges_can_be_dissolved() {
    let mut mesh = cube(3);
    let flat = mesh
        .select_all(Element::Edge)
        .difference(&sharp(&mesh))
        .unwrap();
    let joined = mesh.dissolve(&flat).unwrap();
    assert_eq!(counts(&mesh), [8, 12, 6]);
    assert_eq!(count(&mesh, &joined), 6);
    assert_eq!(count(&mesh, &faces(&mesh, "side")), 4);
    close(mesh.volume(), 1.0);

    // Faces that become one only keep common tags
    let mut mesh = cube(2);
    let middle = near(&mesh, Element::Edge, dvec3(0.5, 0.25, 0.5));
    mesh.dissolve(&middle).unwrap();
    assert_eq!(counts(&mesh), [26, 47, 23]);
    assert_eq!(count(&mesh, &faces(&mesh, "front | right")), 6);
    assert_eq!(count(&mesh, &faces(&mesh, "side")), 15);
}

#[test]
fn faces_and_vertices_can_be_dissolved() {
    let mut mesh = sheet(3);
    let middle = near(&mesh, Element::Vert, dvec3(0.5, 0.0, 0.5));
    mesh.dissolve(&middle).unwrap();
    assert_eq!(counts(&mesh), [13, 18, 6]);
    let all = mesh.select_all(Element::Face);
    mesh.dissolve(&all).unwrap();
    // The points along the sides are gone, the corners are not
    assert_eq!(counts(&mesh), [4, 4, 1]);
    close(mesh.area(), 9.0);
    let corner = near(&mesh, Element::Vert, dvec3(9.0, 0.0, 9.0));
    mesh.dissolve(&corner).unwrap();
    assert_eq!(counts(&mesh), [3, 3, 1]);

    let mut mesh = sheet(3);
    let middle = near(&mesh, Element::Face, DVec3::ZERO);
    let ring = mesh.select_all(Element::Face).difference(&middle).unwrap();
    let error = mesh.dissolve(&ring).unwrap_err().to_string();
    assert_eq!(error, "the joined face would have a hole");
    let error = mesh.dissolve(&borders(&mesh)).unwrap_err().to_string();
    assert_eq!(error, "there are no faces to join on both sides");
    let mut mesh = cube(1);
    let all = mesh.select_all(Element::Face);
    assert!(mesh.dissolve(&all).is_err());
    assert_eq!(counts(&mesh), [8, 12, 6]);
}

#[test]
fn touching_boxes_are_merged() {
    let mut other = cube(1);
    other.transform(&DAffine3::from_translation(dvec3(1.0, 1e-6, 0.0)));
    let mut mesh = both(&cube(1), &other);
    let all = mesh.select_all(Element::Vert);
    let kept = mesh.merge(&all, 1e-4).unwrap();
    assert_eq!(count(&mesh, &kept), 4);
    // The two faces in between are gone
    assert_eq!(counts(&mesh), [12, 20, 10]);
    assert!(mesh.is_closed());
    assert!((mesh.volume() - 2.0).abs() < 1e-5);
    assert_eq!(count(&mesh, &faces(&mesh, "top")), 2);

    // Along an edge the boxes cannot be connected
    let mut other = cube(1);
    other.transform(&DAffine3::from_translation(dvec3(1.0, 1.0, 0.0)));
    let mut mesh = both(&cube(1), &other);
    let all = mesh.select_all(Element::Vert);
    mesh.merge(&all, 1e-4).unwrap();
    assert_eq!(counts(&mesh), [16, 24, 12]);
}

#[test]
fn parts_collapse_to_a_point() {
    let mut mesh = cube(1);
    let edge = near(&mesh, Element::Edge, dvec3(1.0, 1.0, 0.0));
    let vert = mesh.collapse(&edge).unwrap();
    assert_eq!(counts(&mesh), [7, 11, 6]);
    assert_eq!(center(&mesh, &vert), dvec3(0.5, 0.5, 0.0));

    // Every part on its own
    let mut mesh = cuboid(DVec3::ONE, [1, 3, 1]).unwrap();
    let ends = faces(&mesh, "top | bottom");
    let verts = mesh.collapse(&ends).unwrap();
    assert_eq!(count(&mesh, &verts), 2);
    assert_eq!(counts(&mesh), [10, 20, 12]);
    let all = mesh.select_all(Element::Face);
    let error = mesh.collapse(&all).unwrap_err().to_string();
    assert_eq!(error, "nothing would remain");
    let mut mesh = cube(1);
    let top = faces(&mesh, "top");
    mesh.collapse(&top).unwrap();
    assert_eq!(counts(&mesh), [5, 8, 5]);
    close(mesh.volume(), 1.0 / 3.0);
}

#[test]
fn holes_are_filled() {
    let mut mesh = cube(2);
    let ends = faces(&mesh, "top | bottom");
    mesh.delete(&ends).unwrap();
    assert_eq!(counts(&mesh), [24, 40, 16]);
    // One edge is enough
    let edge = near(&mesh, Element::Edge, dvec3(0.25, 0.6, 0.5));
    let lid = mesh.fill(&edge).unwrap();
    assert_eq!(count(&mesh, &lid), 1);
    assert_eq!(lid, faces(&mesh, "fill"));
    let lower = borders(&mesh);
    assert_eq!(count(&mesh, &lower), 8);
    mesh.fill(&lower).unwrap();
    assert!(mesh.is_closed());
    close(mesh.volume(), 1.0);
    let error = mesh.fill(&lower).unwrap_err().to_string();
    assert!(error.starts_with("none of the edges is on an open border"));

    // Two holes that touch at a vertex
    let mut mesh = sheet(4);
    for at in [dvec3(-0.5, 0.0, -0.5), dvec3(0.5, 0.0, 0.5)] {
        let face = near(&mesh, Element::Face, at);
        mesh.delete(&face).unwrap();
    }
    let edge = near(&mesh, Element::Edge, dvec3(-0.5, 0.0, 0.0));
    mesh.fill(&edge).unwrap();
    assert_eq!(counts(&mesh), [25, 40, 15]);
    let edge = near(&mesh, Element::Edge, dvec3(0.5, 0.0, 0.0));
    mesh.fill(&edge).unwrap();
    assert_eq!(counts(&mesh), [25, 40, 16]);
}

#[test]
fn bridges_connect_holes() {
    // A hole through a box
    let mut mesh = cube(3);
    let ends = [DVec3::Z, -DVec3::Z].map(|p| near(&mesh, Element::Face, p));
    let ends = ends[0].union(&ends[1]).unwrap();
    let bridge = mesh.bridge(&ends, 1).unwrap();
    assert_eq!(count(&mesh, &bridge), 4);
    assert!(mesh.is_closed());
    counts(&mesh);
    close(mesh.volume(), 1.0 - 1.0 / 9.0);

    // Different numbers of edges
    let mut upper = cylinder(1.0, 1.0, 7, 1, true).unwrap();
    upper.transform(&DAffine3::from_translation(DVec3::Y * 3.0));
    let mut mesh = both(&upper, &cylinder(1.0, 1.0, 12, 1, true).unwrap());
    let inner = near(&mesh, Element::Face, DVec3::Y * 2.0);
    let other = near(&mesh, Element::Face, DVec3::Y);
    let bridge = mesh.bridge(&inner.union(&other).unwrap(), 1).unwrap();
    assert_eq!(count(&mesh, &bridge), 12);
    assert!(mesh.is_closed());
    let sizes = mesh.faces().map(|f| mesh.face_verts(f).count());
    assert_eq!(sizes.filter(|&n| n == 3).count(), 5);
    assert!(mesh.volume() > 7.0);

    // Open lines
    let mut other = sheet(2);
    other.transform(&DAffine3::from_translation(dvec3(3.0, 0.0, 0.0)));
    let mut mesh = both(&sheet(2), &other);
    let side = |x: f64| {
        let edges = [-0.5, 0.5].map(|z| near(&mesh, Element::Edge, dvec3(x, 0.0, z)));
        edges[0].union(&edges[1]).unwrap()
    };
    let sides = side(1.0).union(&side(2.0)).unwrap();
    mesh.bridge(&sides, 1).unwrap();
    assert_eq!(counts(&mesh), [18, 27, 10]);
    close(mesh.area(), 10.0);
    let error = mesh.bridge(&borders(&mesh), 1).unwrap_err().to_string();
    assert!(error.ends_with("got 1"), "{error}");
}

#[test]
fn operations_can_use_scene_coordinates() {
    let place = DAffine3::from_scale_rotation_translation(
        dvec3(2.0, -3.0, 0.7),
        DQuat::from_rotation_y(0.3),
        dvec3(0.1, 0.2, 0.3),
    );
    let mut mesh = cube(1);
    let top = faces(&mesh, "top");
    let bottom = mesh.verts_of(&faces(&mesh, "bottom")).unwrap();
    let before: Vec<DVec3> = bottom.iter().map(|&v| mesh.point(v)).collect();
    mesh.edit_in(&place, |mesh| mesh.extrude(&top, 0.6, Direction::Normals))
        .unwrap();
    counts(&mesh);
    assert!(mesh.volume() > 0.0);
    assert!((center(&mesh, &top).y - 0.7).abs() < 1e-12);
    let after: Vec<DVec3> = bottom.iter().map(|&v| mesh.point(v)).collect();
    assert_eq!(before, after);

    let before = mesh.to_parts();
    let failed = mesh.edit_in(&place, |mesh| mesh.inset(&top, 9.0, 0.0, false));
    assert!(failed.is_err());
    assert_eq!(mesh.to_parts(), before);
    let flat = DAffine3::from_scale(dvec3(1.0, 0.0, 1.0));
    assert!(mesh.edit_in(&flat, |mesh| mesh.delete(&top)).is_err());
}

#[test]
fn attributes_follow_their_elements() {
    let mut mesh = cube(2);
    let points: Vec<DVec3> = (0..mesh.edge_count() * 2).map(|_| DVec3::ZERO).collect();
    let mut places = points.clone();
    for h in mesh.faces().flat_map(|f| mesh.face_halves(f)) {
        places[h.index()] = mesh.point(mesh.start(h));
    }
    let corners = mesh.attrs_mut(Domain::Corner);
    corners
        .ensure::<DVec3>("place")
        .unwrap()
        .copy_from_slice(&places);
    corners
        .ensure::<DVec3>(attr::NORMAL)
        .unwrap()
        .fill(DVec3::Y);
    for y in [-0.25, 0.25] {
        let edge = near(&mesh, Element::Edge, dvec3(0.5, y, 0.5));
        mesh.add_tag(&edge, "seam").unwrap();
    }

    let flat = mesh
        .select_all(Element::Edge)
        .difference(&sharp(&mesh))
        .unwrap();
    mesh.dissolve(&flat).unwrap();
    let front = faces(&mesh, "front");
    mesh.extrude(&front, 1.0, Direction::Normals).unwrap();
    // The edge was copied, and both copies have the tag
    assert_eq!(count(&mesh, &tagged(&mesh, Element::Edge, "seam")), 2);
    let places = mesh.attrs(Domain::Corner).get::<DVec3>("place").unwrap();
    let normals = mesh
        .attrs(Domain::Corner)
        .get::<DVec3>(attr::NORMAL)
        .unwrap();
    for f in mesh.faces() {
        let is_front = mesh.face_tags(f).any(|tag| tag == "front");
        let is_wall = mesh.face_tags(f).any(|tag| tag == "wall");
        for h in mesh.face_halves(f) {
            let place = places[h.index()] + if is_front { DVec3::Z } else { DVec3::ZERO };
            let point = mesh.point(mesh.start(h));
            assert!(is_wall || place == point);
            // Normals of new faces are calculated
            assert_eq!(normals[h.index()] == DVec3::ZERO, is_wall);
        }
    }
}
