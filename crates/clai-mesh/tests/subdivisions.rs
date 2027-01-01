use clai_mesh::attr::{self, CREASE, Domain, UV0};
use clai_mesh::glam::{DAffine3, DVec2, DVec3, dvec2, dvec3};
use clai_mesh::{Element, Mesh, Selection, TagQuery, outline, primitives, sweep};

fn cube(size: f64) -> Mesh {
    primitives::cuboid(DVec3::splat(size), [1; 3]).unwrap()
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} is not {b}");
}

fn tagged(mesh: &Mesh, query: &str) -> Selection {
    mesh.select(Element::Face, &query.parse::<TagQuery>().unwrap())
}

fn edges_of(mesh: &Mesh, query: &str) -> Selection {
    mesh.convert(&tagged(mesh, query), Element::Edge).unwrap()
}

/// The point that is the farthest in a direction.
fn reach(mesh: &Mesh, direction: DVec3) -> f64 {
    let distances = mesh.verts().map(|v| mesh.point(v).dot(direction));
    distances.fold(f64::NEG_INFINITY, f64::max)
}

#[test]
fn faces_become_quads_in_the_same_place() {
    let mut mesh = cube(1.0);
    mesh.subdivide(2, false).unwrap();
    assert_eq!((mesh.vert_count(), mesh.face_count()), (98, 96));
    assert!(mesh.is_closed());
    close(mesh.volume(), 1.0);
    assert_eq!(mesh.count(&tagged(&mesh, "top")), Ok(16));

    // A triangle and a hexagon
    let mut mesh = primitives::prism(6, 1.0, 1.0, true).unwrap();
    let volume = mesh.volume();
    mesh.subdivide(1, false).unwrap();
    assert_eq!(mesh.face_count(), 6 * 4 + 2 * 6);
    close(mesh.volume(), volume);

    // The mean of the corners is outside of this face
    let line = [
        [0.0, 0.0],
        [5.0, 0.0],
        [5.0, 0.2],
        [0.2, 0.2],
        [0.2, 5.0],
        [0.0, 5.0],
    ];
    let line: Vec<DVec2> = line.iter().map(|&p| DVec2::from_array(p)).collect();
    let profile = outline::Profile::new(&line, &[]).unwrap();
    let mut mesh = sweep::extrude(&profile, 1.0).unwrap();
    let (volume, area) = (mesh.volume(), mesh.area());
    mesh.subdivide(2, false).unwrap();
    assert!(mesh.is_closed());
    close(mesh.volume(), volume);
    close(mesh.area(), area);
}

#[test]
fn smooth_surfaces_follow_catmull_and_clark() {
    let mut mesh = cube(2.0);
    mesh.subdivide(1, true).unwrap();
    close(reach(&mesh, dvec3(1.0, 1.0, 1.0)), 3.0 * 5.0 / 9.0);
    close(reach(&mesh, dvec3(1.0, 1.0, 0.0)), 1.5);
    close(reach(&mesh, DVec3::X), 1.0);
    assert!(mesh.is_closed());

    // Borders are smooth lines of their own
    let mut mesh = primitives::grid(dvec2(2.0, 2.0), [1, 1]).unwrap();
    mesh.subdivide(1, true).unwrap();
    close(reach(&mesh, dvec3(1.0, 0.0, 1.0)), 1.5);
    close(reach(&mesh, DVec3::X), 1.0);
    assert_eq!((mesh.vert_count(), mesh.face_count()), (9, 4));
}

#[test]
fn creases_keep_edges_sharp() {
    let round = |creased: &str, value: f64| {
        let mut mesh = cube(2.0);
        let edges = edges_of(&mesh, creased);
        mesh.set_crease(&edges, value).unwrap();
        mesh.subdivide(4, true).unwrap();
        mesh
    };
    close(round("top | bottom | side", 1.0).volume(), 8.0);
    let volumes: Vec<f64> = [0.0, 0.3, 0.6, 1.0]
        .map(|value| round("top | bottom", value).volume())
        .to_vec();
    assert!(volumes.is_sorted(), "{volumes:?}");
    // With both ends sharp, the sides become round and the ends stay flat
    let mesh = round("top | bottom", 1.0);
    close(reach(&mesh, DVec3::Y), 1.0);
    let top = tagged(&mesh, "top");
    let size = mesh.measure(&top, &DAffine3::IDENTITY).unwrap().unwrap();
    assert!(size.normal.distance(DVec3::Y) < 1e-9);
    assert!(reach(&mesh, dvec3(1.0, 0.0, 1.0)) < 1.6);

    // A small crease is used up after the first step
    let mut mesh = cube(2.0);
    let edges = mesh.select_all(Element::Edge);
    mesh.set_crease(&edges, 0.1_f64.sqrt()).unwrap();
    mesh.subdivide(1, true).unwrap();
    close(mesh.volume(), 8.0);
    let creases = mesh.attrs(Domain::Edge).get::<f64>(CREASE).unwrap();
    assert!(creases.iter().all(|&c| c < 1e-6));
}

#[test]
fn attributes_are_spread_over_the_new_faces() {
    let mut mesh = primitives::grid(dvec2(4.0, 2.0), [2, 1]).unwrap();
    let corners: Vec<_> = mesh.faces().flat_map(|f| mesh.face_halves(f)).collect();
    let flat = |p: DVec3| dvec2(p.x, p.z);
    for &h in &corners {
        let place = flat(mesh.point(mesh.start(h)));
        mesh.attrs_mut(Domain::Corner).ensure(UV0).unwrap()[h.index()] = place;
    }
    for v in mesh.verts().collect::<Vec<_>>() {
        let place = mesh.point(v);
        mesh.attrs_mut(Domain::Vert).ensure("place").unwrap()[v.index()] = place;
    }
    let normals = mesh.attrs_mut(Domain::Corner);
    normals.ensure::<DVec3>(attr::NORMAL).unwrap();
    mesh.subdivide(2, false).unwrap();
    assert_eq!(mesh.face_count(), 32);
    let uvs = mesh.attrs(Domain::Corner).get::<DVec2>(UV0).unwrap();
    for h in mesh.faces().flat_map(|f| mesh.face_halves(f)) {
        let place = flat(mesh.point(mesh.start(h)));
        assert!(uvs[h.index()].distance(place) < 1e-12);
    }
    let places = mesh.attrs(Domain::Vert).get::<DVec3>("place").unwrap();
    for v in mesh.verts() {
        assert!(places[v.index()].distance(mesh.point(v)) < 1e-12);
    }
    let normals = mesh.attrs(Domain::Corner).get::<DVec3>(attr::NORMAL);
    assert!(normals.is_none());
}

#[test]
fn supported_edges_stay_tight() {
    let rounded = |width: Option<f64>| {
        let mut mesh = cube(1.0);
        if let Some(width) = width {
            let edges = mesh.select_all(Element::Edge);
            let (faces, used) = mesh.support(&edges, width).unwrap();
            close(used, width);
            close(mesh.volume(), 1.0);
            assert!(mesh.is_closed() && mesh.count(&faces).unwrap() > 0);
            // The new faces belong to the sides where they are
            for side in ["top", "bottom", "left", "right", "front", "back"] {
                let faces = tagged(&mesh, side);
                let size = mesh.measure(&faces, &DAffine3::IDENTITY).unwrap().unwrap();
                close(size.size, 1.0);
            }
            assert_eq!(mesh.count(&tagged(&mesh, "bevel")), Ok(0));
        }
        mesh.subdivide(3, true).unwrap();
        mesh.volume()
    };
    let volumes = [None, Some(0.2), Some(0.05)].map(rounded);
    assert!(volumes.is_sorted(), "{volumes:?}");
    assert!(volumes[2] > 0.98 && volumes[0] < 0.7, "{volumes:?}");
}

#[test]
fn supports_keep_every_shape() {
    // An inner corner, a corner with other angles, and one where two edges continue each other
    let ell = [
        [0.0, 0.0],
        [4.0, 0.0],
        [4.0, 1.0],
        [1.0, 1.0],
        [1.0, 4.0],
        [0.0, 4.0],
    ];
    let kite = [[0.0, 0.0], [2.0, -1.0], [5.0, 0.0], [2.0, 2.0]];
    let house = [[0.0, 0.0], [1.0, 0.0], [2.0, 0.0], [2.0, 1.0], [0.0, 1.0]];
    for line in [&ell[..], &kite, &house] {
        let line: Vec<DVec2> = line.iter().map(|&p| DVec2::from_array(p)).collect();
        let profile = outline::Profile::new(&line, &[]).unwrap();
        let flat = sweep::extrude(&profile, 1.0).unwrap();
        for query in ["front", "side", "front | back | side", "back"] {
            let mut mesh = flat.clone();
            let edges = edges_of(&mesh, query);
            let (faces, used) = mesh.support(&edges, 0.1).unwrap();
            close(used, 0.1);
            assert!(mesh.is_closed() && mesh.count(&faces).unwrap() > 0);
            close(mesh.volume(), flat.volume());
            close(mesh.area(), flat.area());
            for side in ["front", "back", "side"] {
                let size = |mesh: &Mesh| {
                    let faces = tagged(mesh, side);
                    mesh.measure(&faces, &DAffine3::IDENTITY).unwrap().unwrap()
                };
                close(size(&mesh).size, size(&flat).size);
            }
            mesh.subdivide(1, false).unwrap();
            close(mesh.area(), flat.area());
        }
    }

    // The end of a line of edges, in the middle of a face
    let mut mesh = primitives::grid(dvec2(4.0, 4.0), [4, 4]).unwrap();
    let picked: Vec<_> = mesh
        .edges()
        .filter(|&e| {
            let [a, b] = mesh.edge_verts(e).map(|v| mesh.point(v));
            a.z == 0.0 && b.z == 0.0 && a.x.abs().max(b.x.abs()) < 1.5
        })
        .collect();
    let edges = Selection::of_edges(&mesh, picked);
    assert_eq!(mesh.count(&edges), Ok(2));
    mesh.add_tag(&edges, "line").unwrap();
    let (faces, used) = mesh.support(&edges, 9.0).unwrap();
    assert!(used < 1.0 && used > 0.9);
    assert_eq!(mesh.count(&faces), Ok(4));
    assert!(mesh.tag_counts(Element::Edge).contains(&("line", 2)));
    close(mesh.area(), 16.0);
}

#[test]
fn round_faces_forget_their_surface() {
    let mut mesh = primitives::cylinder(1.0, 1.0, 16, 1, true).unwrap();
    mesh.subdivide(1, false).unwrap();
    let side = tagged(&mesh, "side");
    assert_eq!(mesh.count(&side), Ok(64));
    mesh.subdivide(1, true).unwrap();
    assert!(mesh.is_closed());
}

#[test]
fn impossible_subdivisions_are_refused() {
    let mut mesh = cube(1.0);
    for levels in [0, 7] {
        let error = mesh.subdivide(levels, true).unwrap_err();
        assert_eq!(error.to_string(), "the level must be from 1 to 6");
    }
    let edges = mesh.select_all(Element::Edge);
    assert!(mesh.set_crease(&edges, 1.5).is_err());
    assert!(mesh.support(&edges, 0.0).is_err());
    let faces = mesh.select_all(Element::Face);
    assert!(mesh.set_crease(&faces, 1.0).is_err());
    let mut mesh = primitives::grid(dvec2(1.0, 1.0), [400, 400]).unwrap();
    let error = mesh.subdivide(3, true).unwrap_err();
    assert_eq!(
        error.to_string(),
        "this would create 10240000 faces, the limit is 4000000"
    );
}
