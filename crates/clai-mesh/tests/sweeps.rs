//! Tests of shapes that are made from outlines.

mod common;

use clai_mesh::glam::{DAffine3, DVec2, DVec3, dvec2, dvec3};
use clai_mesh::outline::{Profile, circle, rectangle, round_corners};
use clai_mesh::sweep::{Lathe, Station, Sweep, extrude, lathe, loft, sweep};
use clai_mesh::{Curve, Element, Mesh, Surface, SurfaceKind};
use common::*;
use std::f64::consts::{PI, TAU};

const FULL: Lathe = Lathe {
    angle: 360.0,
    segments: 32,
    caps: true,
    is_closed: false,
};

fn square(size: f64) -> Profile {
    Profile::new(&rectangle(DVec2::splat(size)).unwrap(), &[]).unwrap()
}

fn shifted(line: &[DVec2], x: f64, y: f64) -> Vec<DVec2> {
    line.iter().map(|p| *p + dvec2(x, y)).collect()
}

/// A path straight from point to point.
fn path(points: &[DVec3], is_closed: bool) -> Curve {
    Curve::new(points, is_closed, false).unwrap()
}

fn tags(mesh: &Mesh) -> Vec<(&str, usize)> {
    let mut tags = mesh.tag_counts(Element::Face);
    tags.sort_unstable();
    tags
}

#[track_caller]
fn same(a: DVec3, b: DVec3) {
    assert!(a.distance(b) < 1e-9, "{a} instead of {b}");
}

/// Closed, valid and with the faces outside.
#[track_caller]
fn solid(mesh: &Mesh) {
    mesh.validate().unwrap();
    assert!(mesh.is_closed());
    assert!(mesh.volume() > 0.0, "volume {}", mesh.volume());
}

fn normal(mesh: &Mesh, query: &str) -> DVec3 {
    let measured = mesh.measure(&faces(mesh, query), &DAffine3::IDENTITY);
    measured.unwrap().unwrap().normal
}

#[test]
fn outlines_become_plates() {
    let outline = [
        dvec2(0.0, 0.0),
        dvec2(3.0, 0.0),
        dvec2(3.0, 1.0),
        dvec2(1.0, 1.0),
        dvec2(1.0, 2.0),
        dvec2(0.0, 2.0),
    ];
    let mut clockwise = outline.to_vec();
    clockwise.reverse();
    // It may also repeat its first point
    let repeated = [&outline[..], &outline[..1]].concat();
    for outline in [&outline[..], &clockwise, &repeated] {
        let mesh = extrude(&Profile::new(outline, &[]).unwrap(), 0.5).unwrap();
        solid(&mesh);
        assert_eq!(counts(&mesh), [12, 18, 8]);
        close(mesh.volume(), 2.0);
        assert_eq!(tags(&mesh), [("back", 1), ("front", 1), ("side", 6)]);
        same(normal(&mesh, "front"), DVec3::Z);
        same(normal(&mesh, "back"), -DVec3::Z);
        let bounds = mesh.bounds().unwrap();
        assert_eq!(bounds.min, dvec3(0.0, 0.0, -0.25));
        assert_eq!(bounds.max, dvec3(3.0, 2.0, 0.25));
    }
    let flat = extrude(&Profile::new(&outline, &[]).unwrap(), 0.0).unwrap();
    assert_eq!(counts(&flat), [6, 6, 1]);
    same(normal(&flat, "front"), DVec3::Z);
}

#[test]
fn plates_have_holes() {
    let plate = rectangle(dvec2(4.0, 2.0)).unwrap();
    let hole = circle(0.5, 16).unwrap();
    let area = 16.0 / 2.0 * 0.25 * (TAU / 16.0).sin();
    for places in [&[0.0][..], &[-1.0, 1.0], &[-1.4, 0.0, 1.4]] {
        let holes: Vec<_> = places.iter().map(|&x| shifted(&hole, x, 0.1)).collect();
        let profile = Profile::new(&plate, &holes).unwrap();
        let mesh = extrude(&profile, 0.1).unwrap();
        solid(&mesh);
        let n = holes.len();
        close(mesh.volume(), (8.0 - area * n as f64) * 0.1);
        // Few faces, because each cut leads around one hole at least
        assert_eq!(count(&mesh, &faces(&mesh, "hole")), 16 * n);
        for side in ["front", "back"] {
            assert!((2..=n + 1).contains(&count(&mesh, &faces(&mesh, side))));
        }
        for f in mesh.faces() {
            assert!(mesh.face_area(f) > 1e-3);
        }
    }
    // A ring becomes quads
    let profile = Profile::new(&circle(1.0, 24).unwrap(), &[circle(0.8, 24).unwrap()]).unwrap();
    let mesh = extrude(&profile, 0.0).unwrap();
    assert_eq!(counts(&mesh), [48, 72, 24]);
}

#[test]
fn impossible_outlines_are_explained() {
    let plate = rectangle(DVec2::splat(2.0)).unwrap();
    let hole = circle(0.5, 16).unwrap();
    for (outline, holes, expected) in [
        (
            &plate[..2],
            vec![],
            "the outline needs at least 3 points, got 2",
        ),
        (
            &[DVec2::ZERO, DVec2::X, DVec2::X, DVec2::Y],
            vec![],
            "point 3 of the outline is in the same place as the one before",
        ),
        (
            &[DVec2::ZERO, DVec2::X, dvec2(2.0, 0.0)],
            vec![],
            "the outline has no area",
        ),
        (
            &[
                DVec2::ZERO,
                dvec2(2.0, 1.0),
                dvec2(2.0, 0.0),
                dvec2(0.0, 2.0),
            ],
            vec![],
            "the outline crosses or touches itself: the lines that start at points 1 and 3",
        ),
        (
            &plate,
            vec![shifted(&hole, 3.0, 0.0)],
            "hole 1 is not inside the outline",
        ),
        (
            &plate,
            vec![shifted(&hole, 0.8, 0.0)],
            "hole 1 touches the outline",
        ),
        (
            &plate,
            vec![shifted(&hole, -0.3, 0.0), shifted(&hole, 0.3, 0.0)],
            "hole 2 touches hole 1",
        ),
        (
            &plate,
            vec![hole.clone(), circle(0.1, 8).unwrap()],
            "hole 2 and hole 1 are in each other",
        ),
    ] {
        let error = Profile::new(outline, &holes).unwrap_err();
        assert_eq!(error.to_string(), expected);
    }
    let error = extrude(&square(1.0), -1.0).unwrap_err();
    assert_eq!(error.to_string(), "the depth must not be negative");
}

#[test]
fn corners_become_round() {
    let corner = [DVec3::ZERO, dvec3(2.0, 0.0, 0.0), dvec3(2.0, 0.0, 2.0)];
    let rounded = round_corners(&corner, false, &[0.5; 3], 4);
    assert_eq!(rounded.reduced, None);
    assert_eq!(rounded.points.len(), 7);
    same(rounded.points[1], dvec3(1.5, 0.0, 0.0));
    same(rounded.points[5], dvec3(2.0, 0.0, 0.5));
    for p in &rounded.points[1..6] {
        close(p.distance(dvec3(1.5, 0.0, 0.5)), 0.5);
    }
    // An arc of 45 degrees needs fewer pieces
    let shallow = [DVec3::ZERO, DVec3::X, dvec3(2.0, 1.0, 0.0)];
    assert_eq!(round_corners(&shallow, false, &[0.1; 3], 4).points.len(), 5);

    // Arcs that do not fit meet in the middle of the side
    let plate: Vec<DVec3> = rectangle(dvec2(2.0, 1.0))
        .unwrap()
        .iter()
        .map(|p| p.extend(0.0))
        .collect();
    let rounded = round_corners(&plate, true, &[9.0; 4], 2);
    let [fits, wanted] = rounded.reduced.unwrap();
    close(fits, 0.5);
    assert_eq!(wanted, 9.0);
    assert_eq!(rounded.points.len(), 4 * 3 - 2);
    for pair in rounded.points.windows(2) {
        assert!(pair[0].distance(pair[1]) > 0.1);
    }
    // Only one corner
    let rounded = round_corners(&plate, true, &[0.0, 0.2], 2);
    assert_eq!((rounded.points.len(), rounded.reduced), (6, None));
}

#[test]
fn profiles_follow_paths() {
    // The corner has the full width, so both parts keep their thickness
    let corner = [DVec3::ZERO, dvec3(0.0, 0.0, 2.0), dvec3(3.0, 0.0, 2.0)];
    let mesh = sweep(
        &square(0.2),
        &path(&corner, false),
        Sweep::default(),
        "hole",
    )
    .unwrap();
    solid(&mesh);
    assert_eq!(counts(&mesh), [12, 20, 10]);
    close(mesh.volume(), 5.0 * 0.04);
    assert_eq!(tags(&mesh), [("end", 1), ("side", 8), ("start", 1)]);
    same(normal(&mesh, "start"), -DVec3::Z);
    same(normal(&mesh, "end"), DVec3::X);
    let bounds = mesh.bounds().unwrap();
    same(bounds.min, dvec3(-0.1, -0.1, 0.0));
    same(bounds.max, dvec3(3.0, 0.1, 2.1));

    // A frame on the wall and one on the floor
    for axis in [DVec3::Y, DVec3::Z] {
        let frame = [DVec3::ZERO, DVec3::X, DVec3::X + axis, axis].map(|p| p * 2.0);
        for reverse in [false, true] {
            let mut frame = frame.to_vec();
            if reverse {
                frame.reverse();
            }
            let mesh = sweep(&square(0.2), &path(&frame, true), Sweep::default(), "hole").unwrap();
            solid(&mesh);
            assert_eq!(counts(&mesh), [16, 32, 16]);
            close(mesh.volume(), 8.0 * 0.04);
            assert_eq!(tags(&mesh), [("side", 16)]);
        }
    }

    // Upwards and along all axes, it neither rolls nor gets thinner
    let zigzag = [
        DVec3::ZERO,
        DVec3::Y,
        dvec3(1.0, 1.0, 0.0),
        dvec3(1.0, 1.0, 1.0),
        dvec3(1.0, 2.0, 1.0),
    ];
    let mesh = sweep(
        &square(0.2),
        &path(&zigzag, false),
        Sweep::default(),
        "hole",
    )
    .unwrap();
    solid(&mesh);
    close(mesh.volume(), 4.0 * 0.04);
    for f in mesh.faces() {
        // All faces are flat and look along an axis
        close(mesh.face_normal(f).abs().max_element(), 1.0);
    }
}

#[test]
fn sweeps_can_be_hollow_twisted_and_pointed() {
    let line = [DVec3::ZERO, dvec3(0.0, 0.0, 1.0)];
    let ring = Profile::new(&circle(0.2, 16).unwrap(), &[circle(0.1, 16).unwrap()]).unwrap();
    let mesh = sweep(&ring, &path(&line, false), Sweep::default(), "inside").unwrap();
    solid(&mesh);
    assert_eq!(
        tags(&mesh),
        [("end", 16), ("inside", 16), ("side", 16), ("start", 16)]
    );
    let open = Sweep {
        caps: false,
        ..Sweep::default()
    };
    let mesh = sweep(&ring, &path(&line, false), open, "inside").unwrap();
    assert_eq!(count(&mesh, &borders(&mesh)), 4 * 16);

    let points: Vec<DVec3> = (0..=8).map(|i| DVec3::Z * f64::from(i)).collect();
    let shape = Sweep {
        twist: 90.0,
        scale: 0.5,
        ..Sweep::default()
    };
    let bar = Profile::new(&rectangle(dvec2(2.0, 1.0)).unwrap(), &[]).unwrap();
    let mesh = sweep(&bar, &path(&points, false), shape, "hole").unwrap();
    solid(&mesh);
    let end = mesh.face_verts(mesh.faces().last().unwrap());
    let end = clai_mesh::Bounds::of(end.map(|v| mesh.point(v))).unwrap();
    same(end.size(), dvec3(0.5, 1.0, 0.0));

    let tip = Sweep {
        scale: 0.0,
        ..Sweep::default()
    };
    let mesh = sweep(&square(1.0), &path(&line, false), tip, "hole").unwrap();
    solid(&mesh);
    assert_eq!(counts(&mesh), [5, 8, 5]);
    close(mesh.volume(), 1.0 / 3.0);
}

#[test]
fn round_bends_are_exact() {
    // Arcs that almost meet become a circle without tiny pieces in between
    let square = [DVec3::X, -DVec3::Z, -DVec3::X, DVec3::Z];
    let radius = 0.5_f64.sqrt();
    let tube = Profile::new(&circle(0.3, 12).unwrap(), &[]).unwrap();
    for wanted in [radius, 0.9999 * radius, 2.0 * radius] {
        let (curve, reduced) = Curve::with_bends(&square, true, wanted, 6).unwrap();
        assert_eq!(reduced.is_some(), wanted > radius);
        assert_eq!(curve.points().len(), 25);
        let mesh = sweep(&tube, &curve, Sweep::default(), "hole").unwrap();
        solid(&mesh);
        for v in mesh.verts() {
            // Distance from the circle in the middle of the tube
            let p = mesh.point(v);
            let distance = (p.x.hypot(p.z) - radius).hypot(p.y);
            assert!((distance - 0.3).abs() < 1e-3, "{distance}");
        }
    }
    // Straight parts of a pipe keep their exact size
    let corner = [DVec3::ZERO, DVec3::X * 2.0, dvec3(2.0, 0.0, 2.0)];
    let (curve, _) = Curve::with_bends(&corner, false, 0.5, 3).unwrap();
    let mesh = sweep(&tube, &curve, Sweep::default(), "hole").unwrap();
    solid(&mesh);
    let verts = mesh
        .verts()
        .map(|v| mesh.point(v))
        .filter(|p| p.x < 1.5 + 1e-9);
    for p in verts.collect::<Vec<_>>() {
        close(p.y.hypot(p.z), 0.3);
        assert!(p.x.abs() < 1e-9 || (p.x - 1.5).abs() < 1e-9);
    }
}

#[test]
fn closed_paths_end_where_they_start() {
    // This path is steep and not flat, so the profile has to turn back to its start
    let point = |i: u32| {
        let (sin, cos) = (TAU * f64::from(i) / 40.0).sin_cos();
        let (sin2, cos2) = (2.0 * TAU * f64::from(i) / 40.0).sin_cos();
        dvec3(2.0 * sin, 2.0 * cos + cos2, sin2)
    };
    let points: Vec<DVec3> = (0..40).map(point).collect();
    let mesh = sweep(&square(0.2), &path(&points, true), Sweep::default(), "hole").unwrap();
    solid(&mesh);
    assert_eq!(mesh.face_count(), 160);
    // No row of faces is twisted more than the others
    let bent = |f| {
        let corners: Vec<DVec3> = mesh.face_verts(f).map(|v| mesh.point(v)).collect();
        (corners[2] - corners[0]).dot(mesh.face_normal(f)).abs()
    };
    let worst = mesh.faces().map(bent).fold(0.0, f64::max);
    assert!(worst < 0.03, "{worst}");
}

#[test]
fn impossible_sweeps_are_explained() {
    let corner = [DVec3::ZERO, dvec3(1.0, 0.0, 0.0), dvec3(1.0, 0.0, 1.0)];
    let (bend, _) = Curve::with_bends(&corner, false, 0.2, 4).unwrap();
    let back = [DVec3::ZERO, DVec3::X, dvec3(0.1, 0.0, 0.1)];
    let scaled = Sweep {
        scale: 2.0,
        ..Sweep::default()
    };
    for (size, curve, shape, expected) in [
        (
            0.5,
            bend.clone(),
            Sweep::default(),
            "the bend near {0.8765, 0, 0.01522} is too tight for this width, use a larger radius, more \
             distance between the points or a smaller profile",
        ),
        (
            0.1,
            path(&back, false),
            Sweep::default(),
            "the path turns back too sharply at {1, 0, 0}",
        ),
        (
            0.1,
            path(&corner, true),
            scaled,
            "a closed path needs a scale of 1 and a twist of full turns",
        ),
    ] {
        let error = sweep(&square(size), &curve, shape, "hole").unwrap_err();
        assert_eq!(error.to_string(), expected);
    }
    sweep(&square(0.3), &bend, Sweep::default(), "hole").unwrap();
}

#[test]
fn outlines_turn_around_an_axis() {
    // The same as a cylinder, whichever way the outline runs
    let up = [dvec2(0.5, 0.0), dvec2(0.5, 2.0)];
    for line in [up, [up[1], up[0]]] {
        let mesh = lathe(&line, FULL).unwrap();
        solid(&mesh);
        assert_eq!(counts(&mesh), [64, 96, 34]);
        assert_eq!(tags(&mesh), [("bottom", 1), ("side", 32), ("top", 1)]);
        same(normal(&mesh, "top"), DVec3::Y);
        same(normal(&mesh, "bottom"), -DVec3::Y);
        let open = lathe(
            &line,
            Lathe {
                caps: false,
                ..FULL
            },
        )
        .unwrap();
        assert_eq!(counts(&open), [64, 96, 32]);
        for f in open.faces() {
            assert!(
                open.face_normal(f)
                    .dot(open.face_center(f) * dvec3(1.0, 0.0, 1.0))
                    > 0.0
            );
        }
    }

    // A shaft with a step, a tip, and a ring around it
    let shaft = [
        (0.0, 0.0),
        (1.0, 0.0),
        (1.0, 1.0),
        (0.5, 1.0),
        (0.5, 2.0),
        (0.0, 3.0),
    ];
    let mesh = lathe(&shaft.map(|(x, y)| dvec2(x, y)), FULL).unwrap();
    solid(&mesh);
    assert_eq!(tags(&mesh), [("bottom", 1), ("side", 96), ("top", 32)]);
    let round = |query: &str| -> Vec<Option<SurfaceKind>> {
        let parts = faces(&mesh, query);
        let inside = mesh.faces().filter(|&f| {
            let one = clai_mesh::Selection::of_faces(&mesh, [f]);
            count(&mesh, &one.intersection(&parts).unwrap()) == 1
        });
        let mut kinds: Vec<_> = inside
            .map(|f| match mesh.surface(f) {
                Some(Surface::Curved(surface)) => Some(surface.kind),
                _ => None,
            })
            .collect();
        kinds.dedup();
        kinds
    };
    assert_eq!(
        round("side"),
        [SurfaceKind::Cylinder, SurfaceKind::Cone].map(Some)
    );
    assert_eq!(round("top"), [None]);

    let ring = shifted(&circle(0.2, 12).unwrap(), 1.0, 0.0);
    let mesh = lathe(
        &ring,
        Lathe {
            is_closed: true,
            ..FULL
        },
    )
    .unwrap();
    solid(&mesh);
    assert_eq!(counts(&mesh), [384, 768, 384]);
    assert!((mesh.volume() - 2.0 * PI * PI * 0.04).abs() < 0.05);

    // A flat disc looks up
    let disc = lathe(&[DVec2::ZERO, DVec2::X], FULL).unwrap();
    assert_eq!(counts(&disc), [32, 32, 1]);
    same(normal(&disc, "top"), DVec3::Y);
}

#[test]
fn a_part_of_a_turn_has_ends() {
    let quarter = Lathe {
        angle: 90.0,
        ..FULL
    };
    let up = [dvec2(1.0, 0.0), dvec2(1.0, 1.0)];
    let mesh = lathe(&up, quarter).unwrap();
    solid(&mesh);
    assert_eq!(
        tags(&mesh),
        [
            ("bottom", 1),
            ("end", 1),
            ("side", 8),
            ("start", 1),
            ("top", 1)
        ]
    );
    // It goes from the front to the right
    same(normal(&mesh, "start"), -DVec3::X);
    same(normal(&mesh, "end"), -DVec3::Z);
    let bounds = mesh.bounds().unwrap();
    same(bounds.min, DVec3::ZERO);
    same(bounds.max, DVec3::ONE);

    // A bent pipe
    let outline = shifted(&circle(0.2, 12).unwrap(), 1.0, 0.0);
    let mesh = lathe(
        &outline,
        Lathe {
            is_closed: true,
            ..quarter
        },
    )
    .unwrap();
    solid(&mesh);
    assert_eq!(tags(&mesh), [("end", 1), ("side", 96), ("start", 1)]);
}

#[test]
fn impossible_turns_are_explained() {
    let line = |points: &[(f64, f64)]| -> Vec<DVec2> {
        points.iter().map(|&(x, y)| dvec2(x, y)).collect()
    };
    for (outline, shape, expected) in [
        (
            line(&[(1.0, 0.0)]),
            FULL,
            "the outline needs at least 2 points, got 1",
        ),
        (
            line(&[(0.0, 0.0), (0.0, 1.0)]),
            FULL,
            "all points are on the axis",
        ),
        (
            line(&[(1.0, 0.0), (-1.0, 1.0)]),
            FULL,
            "point 2 has a negative distance from the axis, draw only one half",
        ),
        (
            line(&[(1.0, 0.0), (1.0, 1.0)]),
            Lathe {
                angle: 400.0,
                ..FULL
            },
            "the angle must be larger than 0 and at most 360",
        ),
        (
            shifted(&circle(0.2, 12).unwrap(), 1.0, 0.0),
            FULL,
            "the lines that close the outline towards the axis would cross it, use caps = false, \
             or closed = true if it returns to its first point",
        ),
    ] {
        assert_eq!(lathe(&outline, shape).unwrap_err().to_string(), expected);
    }
}

fn station(outline: Vec<DVec2>, z: f64) -> Station {
    Station {
        outline,
        place: DAffine3::from_translation(DVec3::Z * z),
    }
}

#[test]
fn outlines_are_connected() {
    let square = rectangle(DVec2::splat(2.0)).unwrap();
    let ring = circle(1.0, 24).unwrap();
    let duct = [station(square.clone(), 0.0), station(ring.clone(), 1.0)];
    let mut backwards = duct.to_vec();
    backwards.reverse();
    for stations in [&duct[..], &backwards] {
        let mesh = loft(stations, 1, true).unwrap();
        solid(&mesh);
        assert_eq!(counts(&mesh), [48, 72, 26]);
        assert_eq!(tags(&mesh), [("end", 1), ("side", 24), ("start", 1)]);
        // The start is the first one in the list
        let start = center(&mesh, &faces(&mesh, "start"));
        same(start, stations[0].place.translation);
        // Nothing is twisted
        assert!(mesh.volume() > 3.3, "{}", mesh.volume());
    }

    // A smooth body with a tip at each end
    let hull = [
        station(vec![DVec2::ZERO], 0.0),
        station(ring.clone(), 1.0),
        station(shifted(&ring, 0.0, 0.2), 2.0),
        station(vec![DVec2::ZERO], 3.0),
    ];
    let mesh = loft(&hull, 4, true).unwrap();
    solid(&mesh);
    assert_eq!(counts(&mesh)[2], 12 * 24);
    assert_eq!(tags(&mesh), [("side", 288)]);

    for (stations, expected) in [
        (&duct[..1], "at least 2 sections are needed"),
        (
            &[duct[0].clone(), hull[0].clone(), duct[1].clone()],
            "section 2 is a single point, only the ends can be tips",
        ),
        (
            &[duct[0].clone(), station(square[..2].to_vec(), 2.0)],
            "section 2: the outline needs at least 3 points, got 2",
        ),
        (
            &[hull[0].clone(), hull[3].clone()],
            "at least one section needs an outline",
        ),
    ] {
        assert_eq!(loft(stations, 1, true).unwrap_err().to_string(), expected);
    }
}
