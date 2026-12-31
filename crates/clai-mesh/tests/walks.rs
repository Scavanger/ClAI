//! Tests of selections by place, direction and structure.

use clai_mesh::glam::{DAffine3, DQuat, DVec2, DVec3, dvec3};
use clai_mesh::primitives::{cuboid, cylinder, grid, sphere};
use clai_mesh::{Element, Filter, Mesh, Selection, SelectionError};

const HERE: DAffine3 = DAffine3::IDENTITY;

fn cube(segments: u32) -> Mesh {
    cuboid(DVec3::ONE, [segments; 3]).unwrap()
}

fn sheet(cells: u32) -> Mesh {
    grid(DVec2::splat(f64::from(cells)), [cells; 2]).unwrap()
}

fn tagged(mesh: &Mesh, element: Element, query: &str) -> Selection {
    mesh.select(element, &query.parse().unwrap())
}

fn filter(mesh: &Mesh, element: Element, filter: Filter) -> Selection {
    let all = mesh.select_all(element);
    mesh.filter(&all, &filter, &HERE).unwrap()
}

fn near(mesh: &Mesh, element: Element, point: DVec3) -> Selection {
    let nearest = Filter {
        near: Some(point),
        ..Filter::default()
    };
    filter(mesh, element, nearest)
}

fn count(mesh: &Mesh, selection: &Selection) -> usize {
    mesh.count(selection).unwrap()
}

#[test]
fn filters_combine_direction_and_place() {
    let mesh = cube(2);
    let up = Filter {
        normal: Some((DVec3::Y * 3.0, 30.0)),
        ..Filter::default()
    };
    let top = tagged(&mesh, Element::Face, "top");
    assert_eq!(filter(&mesh, Element::Face, up), top);

    // The transform is applied first
    let turned = DAffine3::from_quat(DQuat::from_rotation_x(90f64.to_radians()));
    let all = mesh.select_all(Element::Face);
    let back = tagged(&mesh, Element::Face, "back");
    assert_eq!(mesh.filter(&all, &up, &turned), Ok(back.clone()));
    let mirrored = DAffine3::from_scale(dvec3(1.0, -1.0, 1.0));
    let bottom = tagged(&mesh, Element::Face, "bottom");
    assert_eq!(mesh.filter(&all, &up, &mirrored), Ok(bottom));

    let mut upper = Filter::default();
    upper.ranges[1] = Some([0.0, f64::INFINITY]);
    assert_eq!(count(&mesh, &filter(&mesh, Element::Face, upper)), 12);
    upper.near = Some(dvec3(0.3, 9.0, 0.2));
    let nearest = filter(&mesh, Element::Face, upper);
    assert_eq!(count(&mesh, &nearest), 1);
    assert_eq!(nearest.difference(&top).map(|s| count(&mesh, &s)), Ok(0));
}

#[test]
fn sharp_and_border_edges_are_found() {
    let mesh = cube(2);
    let sharp = |angle| Filter {
        sharp: Some(angle),
        ..Filter::default()
    };
    assert_eq!(count(&mesh, &filter(&mesh, Element::Edge, sharp(30.0))), 24);
    assert_eq!(count(&mesh, &filter(&mesh, Element::Edge, sharp(91.0))), 0);
    let faces = mesh.select_all(Element::Face);
    let error = mesh.filter(&faces, &sharp(1.0), &HERE).unwrap_err();
    assert_eq!(
        error,
        SelectionError::WrongElement(Element::Edge, Element::Face)
    );
    assert_eq!(error.to_string(), "this works on edges, not on faces");

    let mesh = sheet(3);
    let border = |on| Filter {
        border: Some(on),
        ..Filter::default()
    };
    for (element, on, off) in [
        (Element::Vert, 12, 4),
        (Element::Edge, 12, 12),
        (Element::Face, 8, 1),
    ] {
        assert_eq!(count(&mesh, &filter(&mesh, element, border(true))), on);
        assert_eq!(count(&mesh, &filter(&mesh, element, border(false))), off);
    }
    // Border edges have no angle
    assert_eq!(count(&mesh, &filter(&mesh, Element::Edge, sharp(0.0))), 0);
}

#[test]
fn loops_and_rings_follow_quads() {
    let mesh = cylinder(1.0, 3.0, 12, 3, true).unwrap();
    let around = near(&mesh, Element::Edge, dvec3(0.1, 0.5, 1.0));
    let circle = mesh.edge_loops(&around).unwrap();
    assert_eq!(count(&mesh, &circle), 12);
    let bounds = mesh.measure(&circle, &HERE).unwrap().unwrap().bounds;
    assert!(bounds.size().y < 1e-12);

    let upright = near(&mesh, Element::Edge, dvec3(0.0, 0.0, 1.0));
    // The rims have vertices with three edges, there the line ends
    assert_eq!(count(&mesh, &mesh.edge_loops(&upright).unwrap()), 3);
    assert_eq!(count(&mesh, &mesh.edge_rings(&upright).unwrap()), 12);
    // Across the side, up to the round caps
    assert_eq!(count(&mesh, &mesh.edge_rings(&around).unwrap()), 4);

    let mesh = sheet(4);
    let corner = near(&mesh, Element::Edge, dvec3(1.5, 0.0, 2.0));
    assert_eq!(count(&mesh, &mesh.edge_loops(&corner).unwrap()), 16);
    assert_eq!(count(&mesh, &mesh.edge_rings(&corner).unwrap()), 5);
    let faces = mesh.select_all(Element::Face);
    assert!(mesh.edge_loops(&faces).is_err());
}

#[test]
fn selections_grow_and_shrink() {
    let mesh = sheet(5);
    for (element, sizes) in [
        (Element::Face, [1, 9, 25]),
        (Element::Vert, [1, 5, 13]),
        (Element::Edge, [1, 7, 23]),
    ] {
        let start = near(&mesh, element, dvec3(0.5, 0.0, 0.45));
        for (steps, size) in sizes.into_iter().enumerate() {
            let grown = mesh.grow(&start, steps as u32).unwrap();
            assert_eq!(count(&mesh, &grown), size, "{element} {steps}");
        }
    }
    let middle = near(&mesh, Element::Face, DVec3::ZERO);
    let block = mesh.grow(&middle, 1).unwrap();
    assert_eq!(mesh.shrink(&block, 1), Ok(middle));
    assert_eq!(count(&mesh, &mesh.outline(&block).unwrap()), 12);
    let all = mesh.select_all(Element::Face);
    // Nothing is outside
    assert_eq!(mesh.shrink(&all, 3), Ok(all.clone()));
    assert_eq!(count(&mesh, &mesh.outline(&all).unwrap()), 20);
}

#[test]
fn connected_parts_can_stop_at_edges() {
    let mesh = cube(3);
    let start = near(&mesh, Element::Face, DVec3::Y);
    let top = tagged(&mesh, Element::Face, "top");
    assert_eq!(mesh.connected(&start, 30.0), Ok(top));
    let all = mesh.select_all(Element::Face);
    assert_eq!(mesh.connected(&start, 180.0), Ok(all));
    let edge = near(&mesh, Element::Edge, DVec3::Y);
    let all = mesh.select_all(Element::Edge);
    assert_eq!(mesh.connected(&edge, 0.0), Ok(all));
}

#[test]
fn partly_selected_elements_can_be_included() {
    let mesh = cube(1);
    let vert = near(&mesh, Element::Vert, DVec3::ONE);
    for element in [Element::Edge, Element::Face] {
        assert_eq!(count(&mesh, &mesh.convert(&vert, element).unwrap()), 0);
        assert_eq!(count(&mesh, &mesh.touching(&vert, element).unwrap()), 3);
    }
    let edge = near(&mesh, Element::Edge, dvec3(1.0, 1.0, 0.0));
    let faces = mesh.touching(&edge, Element::Face).unwrap();
    assert_eq!(count(&mesh, &faces), 2);
}

#[test]
fn rays_hit_the_first_face() {
    let mesh = sphere(1.0, 32, 16).unwrap();
    let place = DAffine3::from_translation(dvec3(0.0, 2.0, 0.0));
    let hit = mesh.raycast(dvec3(0.0, 2.0, 5.0), -DVec3::Z, &place);
    let hit = hit.unwrap();
    assert!((hit.distance - 4.0).abs() < 0.02 && hit.normal.z > 0.99);
    assert!(hit.point.distance(dvec3(0.0, 2.0, 1.0)) < 0.02);
    // From inside it is the back side
    let inside = mesh
        .raycast(dvec3(0.0, 2.0, 0.0), DVec3::X, &place)
        .unwrap();
    assert!((inside.distance - 1.0).abs() < 0.02 && inside.normal.x > 0.99);
    assert_eq!(mesh.raycast(DVec3::ZERO, -DVec3::Y, &place), None);
    assert_eq!(mesh.raycast(DVec3::ZERO, DVec3::ZERO, &place), None);
}
