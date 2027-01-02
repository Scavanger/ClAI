//! Tests of the reduction to fewer triangles.

mod common;

use clai_mesh::glam::{DAffine3, DVec2, DVec3, dvec3};
use clai_mesh::primitives::{cuboid, cylinder, grid, sphere, torus};
use clai_mesh::{Bevel, Boolean, Domain, Element, Fault, Mesh, Reducer, attr};
use common::*;

fn rounded_box() -> Mesh {
    let mut mesh = cuboid(DVec3::ONE, [1; 3]).unwrap();
    let edges = mesh.select_all(Element::Edge);
    let bevel = Bevel {
        width: 0.05,
        segments: 4,
        profile: 0.5,
    };
    mesh.bevel(&edges, bevel).unwrap();
    mesh
}

/// A thin plate with many holes.
fn sieve() -> Mesh {
    let mut plate = cuboid(dvec3(1.0, 0.05, 1.0), [1; 3]).unwrap();
    let drill = |i: u32| {
        let mut drill = cylinder(0.08, 0.3, 24, 1, true).unwrap();
        let [x, z] = [i % 4, i / 4].map(|i| f64::from(i) * 0.24 - 0.36);
        drill.transform(&DAffine3::from_translation(dvec3(x, 0.0, z)));
        drill
    };
    let drills: Vec<Mesh> = (0..16).map(drill).collect();
    plate.boolean(&drills, Boolean::Subtract).unwrap();
    plate
}

#[test]
fn closed_shapes_stay_closed() {
    for (name, mesh) in [
        ("box", rounded_box()),
        ("sphere", sphere(1.0, 48, 24).unwrap()),
        ("torus", torus(1.0, 0.1, 48, 12).unwrap()),
        ("sieve", sieve()),
    ] {
        let count = mesh.triangle_count();
        let size = mesh.bounds().unwrap().size().length();
        let mut last = 0.0;
        for part in [0.5, 0.25, 0.1, 0.02] {
            let wanted = (count as f64 * part) as usize;
            let mut less = mesh.clone();
            let reduced = less.reduce(wanted, f64::INFINITY).unwrap();
            println!("{name}: {count} -> {reduced:?}, wanted {wanted}");
            less.validate().unwrap();
            assert!(less.is_closed(), "{name} {part}");
            assert_eq!(reduced.triangles, less.triangle_count());
            assert!(reduced.error >= last, "{name} {part}");
            last = reduced.error;
            if part > 0.05 {
                assert!(less.volume() > 0.6 * mesh.volume(), "{name} {part}");
                assert!(reduced.error < 0.1 * size, "{name} {part}");
            }
            if part > 0.2 {
                assert!(reduced.triangles <= wanted + 2, "{name} {part}");
                // Triangles of different sizes cannot be avoided
                let mut faults = less.lint(false);
                faults.retain(|finding| {
                    !matches!(finding.fault, Fault::Pole | Fault::Sliver | Fault::Shading)
                });
                assert!(faults.is_empty(), "{name} {part}: {faults:?}");
            }
        }
    }
}

#[test]
fn the_error_is_a_limit() {
    let ball = sphere(1.0, 48, 24).unwrap();
    let mut last = ball.triangle_count();
    for error in [0.002, 0.01, 0.05] {
        let mut mesh = ball.clone();
        let reduced = mesh.reduce(0, error).unwrap();
        assert!(reduced.triangles < last && reduced.triangles > 20);
        assert!(reduced.error <= error * 1.001, "{reduced:?}");
        for v in mesh.verts() {
            assert!((mesh.point(v).length() - 1.0).abs() < 1e-6);
        }
        last = reduced.triangles;
    }
    // Nothing to do
    let mut mesh = ball.clone();
    let reduced = mesh.reduce(1_000_000, 1.0).unwrap();
    assert_eq!(reduced.triangles, ball.triangle_count());
    assert!(mesh.reduce(1, -1.0).is_err());
}

#[test]
fn faces_become_simple_again() {
    // With a small error, only what nobody sees disappears
    let mut mesh = cuboid(DVec3::ONE, [5, 4, 3]).unwrap();
    let reduced = mesh.reduce(0, 1e-3).unwrap();
    assert_eq!((reduced.triangles, mesh.face_count()), (12, 6));
    for name in ["front", "back", "left", "right", "top", "bottom"] {
        assert_eq!(count(&mesh, &faces(&mesh, name)), 1, "{name}");
    }

    // The bevels disappear, and the sides get their names back
    let mut mesh = rounded_box();
    mesh.reduce(12, f64::INFINITY).unwrap();
    assert!(mesh.is_closed() && mesh.triangle_count() <= 14);
    assert!(count(&mesh, &faces(&mesh, "front")) > 0);
    assert!(count(&mesh, &faces(&mesh, "top")) > 0);
}

#[test]
fn given_tags_and_texture_coordinates_keep_their_borders() {
    let mut mesh = grid(DVec2::ONE, [8, 8]).unwrap();
    let all = mesh.select_all(Element::Face);
    let centers: Vec<f64> = mesh.faces().map(|f| mesh.face_center(f).x).collect();
    let half = all.pick(|i| centers[i] > 0.0);
    mesh.add_tag(&half, "mat.wood").unwrap();
    let places: Vec<(usize, DVec2)> = mesh
        .faces()
        .flat_map(|f| mesh.face_halves(f).collect::<Vec<_>>())
        .map(|h| {
            let p = mesh.point(mesh.start(h));
            (h.index(), DVec2::new(p.x, p.z))
        })
        .collect();
    let layer = mesh.attrs_mut(Domain::Corner).ensure::<DVec2>(attr::UV0);
    let layer = layer.unwrap();
    for (i, place) in places {
        layer[i] = place;
    }
    mesh.reduce(0, 1e-3).unwrap();
    mesh.validate().unwrap();
    assert_eq!((mesh.triangle_count(), mesh.face_count()), (4, 2));
    let wood = faces(&mesh, "mat.wood");
    let wood = mesh.faces_of(&wood).unwrap().into_iter();
    let area: f64 = wood.map(|f| mesh.face_area(f)).sum();
    assert!((area - 0.5).abs() < 1e-9);
    let uvs = mesh.attrs(Domain::Corner).get::<DVec2>(attr::UV0).unwrap();
    for f in mesh.faces() {
        for h in mesh.face_halves(f) {
            let p = mesh.point(mesh.start(h));
            assert_eq!(uvs[h.index()], DVec2::new(p.x, p.z));
        }
    }
}

#[test]
fn several_meshes_share_one_error() {
    let big = sphere(1.0, 48, 24).unwrap();
    let small = sphere(0.02, 48, 24).unwrap();
    let place = DAffine3::from_scale(DVec3::splat(2.0));
    let reducer = Reducer::new([(&big, place, 1), (&small, place, 10)]);
    let all = reducer.triangles();
    assert_eq!(all, 11 * big.triangle_count());
    let (less, error) = reducer.reduce(all / 10, f64::INFINITY).unwrap();
    let counts: Vec<usize> = less
        .iter()
        .map(|mesh| mesh.as_ref().map_or(0, Mesh::triangle_count))
        .collect();
    // The small ones lose more, because nobody sees it
    assert!(counts[0] + 10 * counts[1] <= all / 10);
    assert!(counts[0] + 10 * counts[1] > all / 15, "{counts:?}");
    assert!(counts[0] > 2 * counts[1], "{counts:?}");
    assert!(error < 0.05);

    // At the end only the big one is left
    let (less, _) = reducer.reduce(50, f64::INFINITY).unwrap();
    assert!(less[0].is_some() && less[1].is_none());
    let (same, error) = reducer.reduce(all, 1.0).unwrap();
    assert_eq!(
        same[1].as_ref().unwrap().triangle_count(),
        small.triangle_count()
    );
    assert!(error == 0.0);
}

#[test]
fn round_sides_stay_smooth() {
    let mut rod = cylinder(0.5, 2.0, 64, 1, true).unwrap();
    rod.reduce(32, f64::INFINITY).unwrap();
    assert!(rod.is_closed() && rod.triangle_count() <= 32);
    for e in rod.edges() {
        let [a, b] = rod.edge_faces(e).map(|f| rod.face_normal(f.unwrap()));
        let is_side = a.y.abs() < 0.5 && b.y.abs() < 0.5;
        assert_eq!(rod.looks_hard(e), !is_side);
    }
}
