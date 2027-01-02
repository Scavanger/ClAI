//! Islands of one or several objects in images.

mod common;

use clai_mesh::glam::{DVec2, DVec3, dvec3};
use clai_mesh::primitives::{cone, cuboid, cylinder, sphere};
use clai_mesh::{Direction, Element, FaceId, Mesh};
use clai_uv::{Image, Options, Packing, pack, unwrap};
use common::check_all;

/// A wide panel with a frame around it, a ball, a barrel and a cone, each with its own image.
fn props() -> Vec<Mesh> {
    let mut panel = cuboid(dvec3(2.0, 1.0, 0.1), [1; 3]).unwrap();
    let front = panel.select(Element::Face, &"front".parse().unwrap());
    let inner = panel.inset(&front, 0.1, 0.0, false).unwrap().caps;
    panel.extrude(&inner, -0.05, Direction::Normals).unwrap();
    let mut props = vec![
        panel,
        sphere(0.4, 24, 12).unwrap(),
        cylinder(0.2, 0.7, 24, 1, true).unwrap(),
        cone([0.3, 0.0], 0.5, 24, 1, true).unwrap(),
    ];
    for mesh in &mut props {
        let faces = mesh.select_all(Element::Face);
        unwrap(mesh, &faces, &Options::default()).unwrap();
    }
    props
}

fn packing(image: u32, padding: f64, rotate: bool) -> Packing {
    Packing {
        image,
        padding,
        rotate,
    }
}

/// The smallest distance of two islands of any mesh in parts of the image, and their borders.
fn smallest_gap(meshes: &[Mesh]) -> f64 {
    let mut borders: Vec<Vec<[DVec2; 2]>> = Vec::new();
    for mesh in meshes {
        let uvs = mesh.uvs().unwrap();
        for island in mesh.uv_islands() {
            let halves = island.iter().flat_map(|&f| mesh.face_halves(f));
            let border = halves.filter(|h| mesh.is_uv_seam(h.edge()));
            let side = |h: clai_mesh::HalfId| [uvs[h.index()], uvs[mesh.next(h).index()]];
            borders.push(border.map(side).collect());
        }
    }
    let to_side = |p: DVec2, [a, b]: [DVec2; 2]| {
        let way = b - a;
        let t = (p - a).dot(way) / way.length_squared().max(f64::MIN_POSITIVE);
        p.distance(a + way * t.clamp(0.0, 1.0))
    };
    let mut gap = f64::INFINITY;
    for (i, a) in borders.iter().enumerate() {
        for b in borders
            .iter()
            .enumerate()
            .filter(|(j, _)| *j != i)
            .map(|(_, b)| b)
        {
            for side in a {
                let ends = b.iter().map(|[start, _]| to_side(*start, *side));
                gap = ends.fold(gap, f64::min);
            }
        }
    }
    gap
}

fn together(_: usize, _: FaceId) -> usize {
    0
}

#[test]
fn objects_share_an_image() {
    let mut meshes = props();
    let images = pack(&mut meshes, together, &packing(1024, 8.0, true)).unwrap();
    let image: Image = images[&0];
    let stats = check_all(&meshes);
    assert!(image.used > 0.6, "{image:?}");
    let islands: usize = stats.iter().map(|stats| stats.islands).sum();
    assert_eq!(image.islands, islands);
    // All have the same scale, although the sizes of the objects differ
    for stats in &stats {
        let density = stats.density * 1024.0;
        assert!(
            (density / image.density - 1.0).abs() < 1e-6,
            "{stats:?} {image:?}"
        );
    }
    let gap = smallest_gap(&meshes) * 1024.0;
    assert!((7.999..20.0).contains(&gap), "{gap}");
}

#[test]
fn turns_save_space_without_changing_the_sides() {
    let images = [false, true].map(|rotate| {
        // Long boards of which only some stand upright
        let sizes = [(0.2, 1.9), (1.0, 0.3), (1.6, 0.25), (0.3, 1.2), (1.1, 0.2)];
        let mut meshes: Vec<Mesh> = sizes
            .iter()
            .map(|&(x, y)| cuboid(dvec3(x, y, 0.05), [1; 3]).unwrap())
            .collect();
        for mesh in &mut meshes {
            let faces = mesh.select_all(Element::Face);
            unwrap(mesh, &faces, &Options::default()).unwrap();
        }
        let images = pack(&mut meshes, together, &packing(1024, 4.0, rotate)).unwrap();
        for stats in check_all(&meshes) {
            assert!(stats.stretch < 1.0 + 1e-6);
        }
        images[&0].used
    });
    assert!(
        images[1] > images[0] + 0.02 && images[1] > 0.7,
        "{images:?}"
    );
}

#[test]
fn faces_can_be_divided_into_images() {
    let mut meshes = vec![
        cuboid(DVec3::ONE, [1; 3]).unwrap(),
        cuboid(DVec3::splat(3.0), [1; 3]).unwrap(),
    ];
    for mesh in &mut meshes {
        let faces = mesh.select_all(Element::Face);
        unwrap(mesh, &faces, &Options::default()).unwrap();
    }
    let up = |mesh: &Mesh, f: FaceId| mesh.face_normal(f).y > 0.5;
    let tops: Vec<FaceId> = meshes
        .iter()
        .filter_map(|mesh| mesh.faces().find(|f| up(mesh, *f)))
        .collect();
    let images = pack(
        &mut meshes,
        |mesh, f| usize::from(f == tops[mesh]),
        &Packing::default(),
    );
    let images = images.unwrap();
    assert_eq!(images[&0].islands, 10);
    assert_eq!(images[&1].islands, 2);
    // Two squares with sides of 1 and 3 metres
    assert!(
        (images[&1].density - 1016.0 / 4.0).abs() < 1.0,
        "{images:?}"
    );
}

#[test]
fn many_islands_with_much_padding_still_fit() {
    let mut meshes: Vec<Mesh> = (0..150)
        .map(|i| cuboid(DVec3::splat(0.1 + f64::from(i % 7) * 0.01), [1; 3]).unwrap())
        .collect();
    for mesh in &mut meshes {
        let faces = mesh.select_all(Element::Face);
        unwrap(mesh, &faces, &Options::default()).unwrap();
    }
    let images = pack(&mut meshes, together, &packing(256, 20.0, false)).unwrap();
    assert!(images[&0].used > 0.1, "{images:?}");
    check_all(&meshes);
}

#[test]
fn impossible_images_are_refused() {
    for (options, expected) in [
        (
            packing(8, 1.0, true),
            "the image must have 16 to 16384 pixels",
        ),
        (
            packing(64, 7.0, true),
            "the padding must be from 0 to a tenth of the image",
        ),
    ] {
        let error = pack(&mut props(), together, &options).unwrap_err();
        assert_eq!(error.to_string(), expected);
    }
}
