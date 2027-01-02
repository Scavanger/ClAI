//! Unwrapping of shapes, and what must be true for every result.

use clai_mesh::glam::{DAffine3, DVec2, DVec3, dvec2, dvec3};
use clai_mesh::primitives::{cone, cuboid, cylinder, grid, sphere, torus};
use clai_mesh::sweep::{Lathe, lathe};
use clai_mesh::{
    Bevel, Boolean, Direction, EdgeId, EditError, Element, Filter, Mesh, Seam, Selection,
};
use clai_uv::{Options, Projection, Shape, Stats, project, unwrap};

fn tagged(mesh: &Mesh, tag: &str) -> Selection {
    mesh.select(Element::Face, &tag.parse().unwrap())
}

fn sharp(mesh: &Mesh) -> Selection {
    let filter = Filter {
        sharp: Some(30.0),
        ..Filter::default()
    };
    let edges = mesh.select_all(Element::Edge);
    mesh.filter(&edges, &filter, &DAffine3::IDENTITY).unwrap()
}

/// A mesh at another place.
fn moved(mut mesh: Mesh, by: DVec3) -> Mesh {
    mesh.transform(&DAffine3::from_translation(by));
    mesh
}

fn unwrap_all(mesh: &mut Mesh, options: &Options) -> Result<usize, EditError> {
    let faces = mesh.select_all(Element::Face);
    unwrap(mesh, &faces, options)
}

fn project_all(mesh: &mut Mesh, projection: &Projection) -> Result<(), EditError> {
    let faces = mesh.select_all(Element::Face);
    project(mesh, &faces, projection)
}

/// Unwraps everything and checks the result.
#[track_caller]
fn unwrapped(mesh: &mut Mesh, options: &Options) -> Stats {
    let count = unwrap_all(mesh, options).unwrap();
    let stats = check(mesh);
    assert_eq!(stats.islands, count);
    stats
}

/// Nothing may be missing, outside of the image, upside down or above something else.
#[track_caller]
fn check(mesh: &Mesh) -> Stats {
    const SIZE: usize = 512;
    let uvs = mesh.uvs().unwrap();
    let mut is_used = vec![false; SIZE * SIZE];
    let (mut total, mut twice, mut flipped) = (0, 0, 0.0);
    for f in mesh.faces() {
        for corners in mesh.triangulate(f) {
            let [a, b, c] = corners.map(|h| uvs[h.index()]);
            for uv in [a, b, c] {
                assert!(
                    uv.min_element() >= 0.0 && uv.max_element() <= 1.0,
                    "{uv} is outside"
                );
            }
            let area = (b - a).perp_dot(c - a);
            if area <= 0.0 {
                flipped -= area;
                continue;
            }
            let [low, high] = [a.min(b).min(c), a.max(b).max(c)].map(|p| p * SIZE as f64);
            for y in low.y as usize..=(high.y as usize).min(SIZE - 1) {
                for x in low.x as usize..=(high.x as usize).min(SIZE - 1) {
                    let p = dvec2(x as f64 + 0.5, y as f64 + 0.5) / SIZE as f64;
                    let sides = [[a, b], [b, c], [c, a]];
                    let is_inside = |[from, to]: [DVec2; 2]| {
                        (to - from).perp_dot(p - from) > 1e-3 / SIZE as f64 * (to - from).length()
                    };
                    if sides.into_iter().all(is_inside) {
                        total += 1;
                        let is_used = &mut is_used[y * SIZE + x];
                        twice += usize::from(std::mem::replace(is_used, true));
                    }
                }
            }
        }
    }
    assert!(
        1000 * twice <= total,
        "{twice} of {total} pixels are used twice"
    );
    let stats = Stats::of(mesh).unwrap();
    assert_eq!(stats.unmapped, 0);
    assert!(flipped < 1e-3 * stats.coverage, "{flipped} is upside down");
    stats
}

#[test]
fn shapes_get_few_islands_without_distortion() {
    let unit = [1; 3];
    let shapes: [(&str, Mesh, usize, f64); 9] = [
        ("box", cuboid(DVec3::ONE, unit).unwrap(), 6, 1.0),
        ("divided box", cuboid(DVec3::ONE, [4; 3]).unwrap(), 6, 1.0),
        (
            "plate",
            cuboid(dvec3(1.0, 0.02, 1.0), unit).unwrap(),
            2,
            1.0,
        ),
        ("cylinder", cylinder(0.5, 1.0, 32, 3, true).unwrap(), 3, 1.0),
        ("tube", cylinder(0.5, 1.0, 32, 1, false).unwrap(), 1, 1.0),
        ("cone", cone([0.5, 0.0], 1.0, 32, 1, true).unwrap(), 2, 1.0),
        ("sheet", grid(DVec2::ONE, [5, 5]).unwrap(), 1, 1.0),
        ("sphere", sphere(1.0, 32, 16).unwrap(), 3, 1.35),
        ("torus", torus(1.0, 0.2, 48, 16).unwrap(), 1, 1.35),
    ];
    for (name, mut mesh, islands, stretch) in shapes {
        let stats = unwrapped(&mut mesh, &Options::default());
        assert_eq!(stats.islands, islands, "{name}");
        assert!(stats.stretch < stretch + 1e-3, "{name}: {stats:?}");
        assert!(stats.coverage > 0.15, "{name}: {stats:?}");
    }
}

#[test]
fn bevels_stay_with_the_faces_they_belong_to() {
    for (segments, size, most) in [
        (1, DVec3::ONE, 6),
        (4, DVec3::ONE, 6),
        // Long bodies with round edges are unrolled like a tube
        (4, dvec3(0.1, 1.0, 0.1), 3),
    ] {
        let mut mesh = cuboid(size, [1; 3]).unwrap();
        let bevel = Bevel {
            width: 0.01,
            segments,
            profile: 0.5,
        };
        mesh.bevel(&sharp(&mesh), bevel).unwrap();
        let stats = unwrapped(&mut mesh, &Options::default());
        assert!(stats.islands <= most, "{segments}: {stats:?}");
        assert!(stats.stretch < 1.2, "{segments}: {stats:?}");
    }
}

#[test]
fn drilled_holes_are_unrolled() {
    let mut mesh = cuboid(dvec3(0.4, 0.05, 0.2), [1; 3]).unwrap();
    let drills = [-0.12, 0.0, 0.12].map(|x| {
        let drill = cylinder(0.03, 0.2, 24, 1, true).unwrap();
        moved(drill, dvec3(x, 0.0, 0.0))
    });
    mesh.boolean(&drills, Boolean::Subtract).unwrap();
    let stats = unwrapped(&mut mesh, &Options::default());
    assert!(stats.islands <= 9, "{stats:?}");
    assert!(stats.stretch < 1.01, "{stats:?}");
}

#[test]
fn soft_bodies_are_relaxed() {
    let mut body = cuboid(dvec3(0.4, 1.0, 0.3), [2, 4, 2]).unwrap();
    for side in ["left", "right", "top"] {
        let faces = tagged(&body, side);
        body.extrude(&faces, 0.3, Direction::Normals).unwrap();
    }
    body.subdivide(2, true).unwrap();
    let outline = [
        (0.0, 0.0),
        (0.1, 0.0),
        (0.14, 0.1),
        (0.06, 0.3),
        (0.08, 0.4),
        (0.07, 0.4),
        (0.05, 0.3),
        (0.12, 0.1),
        (0.0, 0.02),
    ];
    let outline: Vec<DVec2> = outline.iter().map(|&(x, y)| dvec2(x, y)).collect();
    let shape = Lathe {
        angle: 360.0,
        segments: 32,
        caps: false,
        is_closed: false,
    };
    let vase = lathe(&outline, shape).unwrap();
    for (name, mut mesh, most) in [("body", body, 12), ("vase", vase, 9)] {
        let stats = unwrapped(&mut mesh, &Options::default());
        assert!(stats.islands <= most, "{name}: {stats:?}");
        assert!(stats.stretch < 1.3, "{name}: {stats:?}");
    }
}

#[test]
fn rough_ground_stays_whole() {
    let mut ground = grid(dvec2(10.0, 10.0), [48, 48]).unwrap();
    let mut random = 1u32;
    for v in ground.verts().collect::<Vec<_>>() {
        random = random.wrapping_mul(48_271) % 0x7fff_ffff;
        let point = ground.point(v);
        ground.set_point(
            v,
            point + DVec3::Y * (f64::from(random % 1000) / 1000.0) * 0.3,
        );
    }
    let stats = unwrapped(&mut ground, &Options::default());
    assert!(stats.islands <= 5, "{stats:?}");
}

#[test]
fn results_are_always_the_same() {
    let uvs = || {
        let mut mesh = cuboid(DVec3::ONE, [3; 3]).unwrap();
        let ball = moved(sphere(0.5, 24, 12).unwrap(), DVec3::splat(0.4));
        mesh.boolean(&[ball], Boolean::Union).unwrap();
        mesh.bevel(
            &sharp(&mesh),
            Bevel {
                width: 0.01,
                segments: 2,
                profile: 0.5,
            },
        )
        .unwrap();
        unwrapped(&mut mesh, &Options::default());
        mesh.uvs().unwrap().to_vec()
    };
    assert_eq!(uvs(), uvs());
}

#[test]
fn seams_decide_where_it_is_cut() {
    let options = Options {
        only_seams: true,
        ..Options::default()
    };
    let mut mesh = cuboid(DVec3::ONE, [1; 3]).unwrap();
    let error = unwrap_all(&mut mesh, &options).unwrap_err();
    assert!(
        matches!(&error, EditError::Refused(reason) if reason.contains("mark more seams")),
        "{error}"
    );
    assert!(mesh.uvs().is_none());

    // A cross of six sides
    let top = mesh.outline(&tagged(&mesh, "top")).unwrap();
    let has = |f: clai_mesh::FaceId, tag: &str| mesh.face_tags(f).any(|t| t == tag);
    let is_cut = |e: &EdgeId| {
        let [Some(a), Some(b)] = mesh.edge_faces(*e) else {
            return false;
        };
        let is_between = |x, y| (has(a, x) && has(b, y)) || (has(a, y) && has(b, x));
        let upright = ["front", "back"].map(|x| ["left", "right"].map(|y| is_between(x, y)));
        let above = ["left", "right", "back"].map(|x| is_between("top", x));
        upright.concat().contains(&true) || above.contains(&true)
    };
    let cuts = Selection::of_edges(&mesh, mesh.edges().filter(is_cut));
    mesh.set_seam(&cuts, Seam::Cut).unwrap();
    let stats = unwrapped(&mut mesh, &options);
    assert_eq!(stats.islands, 1);
    assert!(stats.stretch < 1.001);

    // Without them, edges that must not be cut keep the faces together
    mesh.set_seam(&mesh.select_all(Element::Edge), Seam::Auto)
        .unwrap();
    mesh.set_seam(&top, Seam::Whole).unwrap();
    let stats = unwrapped(&mut mesh, &Options::default());
    assert_eq!(stats.islands, 2);
}

#[test]
fn a_part_is_unwrapped_without_changing_the_others() {
    let mut mesh = cuboid(dvec3(1.0, 2.0, 3.0), [1; 3]).unwrap();
    unwrapped(&mut mesh, &Options::default());
    let top = tagged(&mesh, "top");
    mesh.extrude(&top, 0.5, Direction::Normals).unwrap();
    let before = Stats::of(&mesh).unwrap();
    let walls = tagged(&mesh, "wall");
    unwrap(&mut mesh, &walls, &Options::default()).unwrap();
    let after = check(&mesh);
    assert!(after.stretch < 1.001, "{before:?} {after:?}");
    assert_eq!(after.islands, 10);
}

#[test]
fn a_texture_that_repeats_has_its_real_size() {
    let options = Options {
        size: Some(0.5),
        ..Options::default()
    };
    let wall = |x: f64| {
        let mesh = cuboid(dvec3(1.0, 1.0, 0.1), [1; 3]).unwrap();
        let mut mesh = moved(mesh, dvec3(x, 0.0, 0.0));
        unwrap_all(&mut mesh, &options).unwrap();
        mesh
    };
    let at = |mesh: &Mesh, x: f64| {
        let front = mesh.faces_of(&tagged(mesh, "front")).unwrap()[0];
        let halves = mesh.face_halves(front);
        let mut found = halves.filter(|&h| {
            let point = mesh.point(mesh.start(h));
            (point.x - x).abs() < 1e-9 && point.y < 0.0
        });
        mesh.uvs().unwrap()[found.next().unwrap().index()]
    };
    let walls = [0.0, 1.0].map(wall);
    for wall in &walls {
        let stats = Stats::of(wall).unwrap();
        assert!((stats.density - 2.0).abs() < 1e-9 && stats.stretch < 1.001);
    }
    // It continues where both touch
    assert!(at(&walls[0], 0.5).distance(at(&walls[1], 0.5)) < 1e-9);
}

#[test]
fn projections() {
    let uvs_of = |mut mesh: Mesh, shape: Shape, size: Option<f64>| {
        let projection = Projection {
            shape,
            axis: None,
            size,
        };
        project_all(&mut mesh, &projection).unwrap();
        mesh
    };
    let range = |mesh: &Mesh| {
        let uvs = mesh.uvs().unwrap();
        let corners = mesh.faces().flat_map(|f| mesh.face_halves(f));
        corners.fold([DVec2::INFINITY, DVec2::NEG_INFINITY], |[min, max], h| {
            [min.min(uvs[h.index()]), max.max(uvs[h.index()])]
        })
    };
    let block = cuboid(dvec3(2.0, 1.0, 1.0), [1; 3]).unwrap();
    let block = uvs_of(block, Shape::Box, Some(0.5));
    let stats = Stats::of(&block).unwrap();
    assert!((stats.density - 2.0).abs() < 1e-9 && stats.stretch < 1.001);

    // The whole picture fits on a sheet, and around a cylinder exactly three times
    let sheet = uvs_of(grid(dvec2(2.0, 1.0), [2, 2]).unwrap(), Shape::Plane, None);
    let [min, max] = range(&sheet);
    assert!(min.distance(dvec2(0.0, 0.25)) < 1e-9 && max.distance(dvec2(1.0, 0.75)) < 1e-9);
    let tube = cylinder(0.5, 1.0, 24, 1, false).unwrap();
    let tube = uvs_of(tube, Shape::Cylinder, Some(1.0));
    let [min, max] = range(&tube);
    assert!((max.x - min.x - 3.0).abs() < 1e-9 && (max.y - min.y - 1.0).abs() < 1e-9);
    assert_eq!(Stats::of(&tube).unwrap().islands, 1);

    let ball = uvs_of(sphere(0.5, 24, 12).unwrap(), Shape::Sphere, None);
    let [min, max] = range(&ball);
    assert!(min.distance(DVec2::ZERO) < 1e-9 && max.distance(DVec2::ONE) < 1e-9);

    let mut mesh = cuboid(DVec3::ONE, [1; 3]).unwrap();
    let projection = Projection {
        shape: Shape::Plane,
        axis: Some(DVec3::ZERO),
        size: None,
    };
    let error = project_all(&mut mesh, &projection).unwrap_err();
    assert_eq!(error.to_string(), "the axis must not be zero");
}

#[test]
fn strips_become_straight() {
    let [straight, relaxed] = [true, false].map(|straighten| {
        let options = Options {
            straighten,
            ..Options::default()
        };
        let mut mesh = torus(1.0, 0.1, 48, 12).unwrap();
        unwrapped(&mut mesh, &options);
        let uvs = mesh.uvs().unwrap();
        let halves = mesh.faces().flat_map(|f| mesh.face_halves(f));
        let ways = halves.map(|h| uvs[mesh.next(h).index()] - uvs[h.index()]);
        let bend = ways.map(|way| way.abs().min_element()).fold(0.0, f64::max);
        bend < 1e-9
    });
    assert!(straight && !relaxed);
}

#[test]
fn wrong_options_are_refused() {
    let mut mesh = cuboid(DVec3::ONE, [1; 3]).unwrap();
    for (options, expected) in [
        (
            Options {
                margin: 0.3,
                ..Options::default()
            },
            "the margin must be from 0 to 0.25",
        ),
        (
            Options {
                size: Some(0.0),
                ..Options::default()
            },
            "the size must be larger than zero",
        ),
    ] {
        let error = unwrap_all(&mut mesh, &options).unwrap_err();
        assert_eq!(error.to_string(), expected);
    }
}
