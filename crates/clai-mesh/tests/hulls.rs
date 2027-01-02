//! Tests of convex hulls for collisions.

mod common;

use clai_mesh::glam::{DAffine3, DVec2, DVec3, dvec3};
use clai_mesh::primitives::{cuboid, cylinder, grid, sphere, torus};
use clai_mesh::{Boolean, Hulls, Mesh};

const USUAL: Hulls = Hulls {
    max: 8,
    error: 0.05,
    verts: 32,
};

fn block(size: [f64; 3], at: [f64; 3]) -> Mesh {
    let mut mesh = cuboid(size.into(), [1; 3]).unwrap();
    mesh.transform(&DAffine3::from_translation(at.into()));
    mesh
}

fn volume(hulls: &[Mesh]) -> f64 {
    hulls.iter().map(Mesh::volume).sum()
}

/// How far a point is outside of the closest hull.
fn outside(hulls: &[Mesh], p: DVec3) -> f64 {
    let distance = |hull: &Mesh| {
        let faces = hull.faces();
        let distances = faces.map(|f| hull.face_normal(f).dot(p - hull.face_center(f)));
        distances.fold(f64::NEG_INFINITY, f64::max)
    };
    hulls.iter().map(distance).fold(f64::INFINITY, f64::min)
}

fn check(name: &str, meshes: &[Mesh], hulls: &[Mesh], slack: f64) {
    for hull in hulls {
        hull.validate().unwrap();
        assert!(hull.is_closed() && hull.volume() > 0.0, "{name}");
        for v in hull.verts() {
            let out = outside(std::slice::from_ref(hull), hull.point(v));
            assert!(out < 1e-6, "{name}: not convex, {out}");
        }
    }
    for mesh in meshes {
        for v in mesh.verts() {
            let out = outside(hulls, mesh.point(v));
            assert!(out <= slack, "{name}: {out} outside");
        }
    }
}

#[test]
fn convex_shapes_need_one_hull() {
    let cube = block([1.0, 2.0, 3.0], [5.0, 0.0, 0.0]);
    let hulls = USUAL.around(std::slice::from_ref(&cube)).unwrap();
    check("cube", &[cube], &hulls, 1e-9);
    assert_eq!((hulls.len(), hulls[0].face_count()), (1, 6));

    let ball = sphere(1.0, 48, 24).unwrap();
    let hulls = USUAL.around(std::slice::from_ref(&ball)).unwrap();
    assert_eq!((hulls.len(), hulls[0].vert_count()), (1, 32));
    check("ball", &[ball], &hulls, 0.15);
    assert!(volume(&hulls) > 0.75 * 4.19);
}

#[test]
fn a_table_gets_its_legs() {
    let mut table = block([2.0, 0.1, 1.0], [0.0, 1.0, 0.0]);
    let legs = [[-0.9, -0.4], [0.9, -0.4], [-0.9, 0.4], [0.9, 0.4]];
    let legs = legs.map(|[x, z]| block([0.1, 1.0, 0.1], [x, 0.5, z]));
    table.boolean(&legs, Boolean::Union).unwrap();
    let hulls = USUAL.around(std::slice::from_ref(&table)).unwrap();
    check("table", std::slice::from_ref(&table), &hulls, 1e-6);
    assert_eq!(hulls.len(), 5);
    assert!((volume(&hulls) - table.volume()).abs() < 1e-6);

    // With fewer hulls, they cover more
    let two = Hulls { max: 2, ..USUAL }.around(&[table.clone()]).unwrap();
    check("two", std::slice::from_ref(&table), &two, 1e-6);
    assert_eq!(two.len(), 2);
    let one = Hulls { max: 1, ..USUAL }.around(&[table.clone()]).unwrap();
    assert_eq!(one.len(), 1);
    assert!(volume(&one) >= volume(&two) && volume(&two) > volume(&hulls));
}

#[test]
fn hollow_shapes_stay_hollow() {
    let mut cup = cylinder(0.5, 1.0, 32, 1, true).unwrap();
    let mut inside = cylinder(0.4, 1.0, 32, 1, true).unwrap();
    inside.transform(&DAffine3::from_translation(dvec3(0.0, 0.1, 0.0)));
    cup.boolean(&[inside], Boolean::Subtract).unwrap();
    let full = Hulls { max: 1, ..USUAL }.around(&[cup.clone()]).unwrap();
    let many = Hulls { max: 16, ..USUAL }.around(&[cup.clone()]).unwrap();
    check("cup", std::slice::from_ref(&cup), &many, 0.03);
    assert!(many.len() <= 16);
    assert!(volume(&many) < 0.7 * volume(&full));

    let ring = torus(1.0, 0.2, 48, 16).unwrap();
    let hulls = USUAL.around(std::slice::from_ref(&ring)).unwrap();
    check("ring", std::slice::from_ref(&ring), &hulls, 0.06);
    assert!(outside(&hulls, DVec3::ZERO) > 0.1);
}

#[test]
fn flat_and_many_parts_work() {
    let floor = grid(DVec2::splat(4.0), [4, 4]).unwrap();
    let hulls = USUAL.around(std::slice::from_ref(&floor)).unwrap();
    check("floor", &[floor], &hulls, 1e-9);
    assert_eq!(hulls.len(), 1);

    let posts: Vec<Mesh> = (0..300)
        .map(|i| block([0.1, 1.0, 0.1], [f64::from(i), 0.5, 0.0]))
        .collect();
    let hulls = USUAL.around(&posts).unwrap();
    check("posts", &posts, &hulls, 1e-6);
    assert_eq!(hulls.len(), 8);

    // Bolts on a plate do not need their own ones
    let mut plate = vec![block([1.0, 0.1, 1.0], [0.0; 3])];
    plate.extend([-0.4, 0.4].map(|x| block([0.04, 0.02, 0.04], [x, 0.06, 0.0])));
    assert_eq!(USUAL.around(&plate).unwrap().len(), 1);
    // But a box that is as small on a table does
    plate[1] = block([0.1, 0.1, 0.1], [0.0, 0.1, 0.0]);
    assert_eq!(USUAL.around(&plate).unwrap().len(), 2);

    // A hollow ball has no opening
    let mut ball = sphere(1.0, 24, 12).unwrap();
    ball.solidify(0.1, 0.0).unwrap();
    assert_eq!(USUAL.around(&[ball]).unwrap().len(), 1);

    assert!(USUAL.around(&[Mesh::new()]).is_err());
}
