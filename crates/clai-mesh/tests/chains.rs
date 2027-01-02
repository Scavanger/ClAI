//! Random chains of operations keep the mesh valid and the tags consistent.

mod common;

use clai_mesh::glam::{DAffine3, DQuat, DVec3, EulerRot, dvec3};
use clai_mesh::primitives::{cylinder, torus};
use clai_mesh::{
    Bevel, Boolean, Deform, Direction, Domain, EditError, Element, FaceId, Keep, Mesh, Motion,
    Path, Seam, Selection, attr,
};
use common::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use std::collections::{BTreeMap, BTreeSet};

/// More than this only takes time.
const MAX_FACES: usize = 3000;

/// Tags for surfaces that did not exist before.
const NEW: [&str; 7] = ["wall", "rim", "fill", "bridge", "bevel", "cut", "inside"];

/// Random numbers that decide what a step does.
#[derive(Clone, Debug)]
struct Step {
    operation: usize,
    element: usize,
    choice: usize,
    seed: usize,
    count: u32,
    size: f64,
    direction: [f64; 3],
}

fn steps() -> impl Strategy<Value = Vec<Step>> {
    let step = (
        0..OPERATIONS.len(),
        0usize..3,
        0usize..7,
        any::<u32>(),
        1u32..5,
        0.01f64..1.0,
        prop::array::uniform3(-1.0f64..1.0),
    );
    let step = step.prop_map(
        |(operation, element, choice, seed, count, size, direction)| Step {
            operation,
            element,
            choice,
            seed: seed as usize,
            count,
            size,
            direction,
        },
    );
    prop::collection::vec(step, 1..9)
}

/// What an operation has to preserve.
#[derive(Clone, Copy, PartialEq)]
enum Rule {
    /// Faces that remain keep their tags, others have the tags of an old one or a new surface.
    Pieces,
    /// The same, and a closed mesh stays closed.
    Closed,
    /// Joined faces only keep the tags that all of them have.
    Joins,
}

type Operation = fn(&mut Mesh, &Selection, &Step) -> Result<Vec<Selection>, EditError>;

const OPERATIONS: &[(&str, Rule, Operation)] = &[
    ("extrude", Rule::Closed, |mesh, faces, step| {
        let direction = match step.count {
            1 => Direction::Each,
            2 => Direction::Along(step.direction()),
            _ => Direction::Normals,
        };
        let raised = mesh.extrude(faces, step.direction[0], direction)?;
        Ok(vec![raised.caps, raised.walls])
    }),
    ("extrude along", Rule::Closed, |mesh, faces, step| {
        let start = center(mesh, faces);
        let path = Path {
            points: (1..=step.count)
                .map(|i| start + step.direction() * f64::from(i) * step.size)
                .collect(),
            twist: step.direction[0] * 90.0,
            scale: step.size + 0.5,
        };
        let raised = mesh.extrude_along(faces, &path)?;
        Ok(vec![raised.caps, raised.walls])
    }),
    ("inset", Rule::Closed, |mesh, faces, step| {
        let width = step.size * 0.3;
        let raised = mesh.inset(faces, width, step.direction[1] * 0.2, step.count == 1)?;
        Ok(vec![raised.caps, raised.walls])
    }),
    ("delete", Rule::Pieces, |mesh, parts, _| {
        mesh.delete(parts)?;
        Ok(Vec::new())
    }),
    ("dissolve", Rule::Joins, |mesh, parts, _| {
        Ok(vec![mesh.dissolve(parts)?])
    }),
    ("merge", Rule::Joins, |mesh, parts, step| {
        Ok(vec![mesh.merge(parts, step.size * 0.5)?])
    }),
    ("collapse", Rule::Joins, |mesh, parts, _| {
        Ok(vec![mesh.collapse(parts)?])
    }),
    ("fill", Rule::Closed, |mesh, edges, step| {
        // Most random edges are not at a border
        let all = borders(mesh);
        let edges = if step.count > 2 { &all } else { edges };
        Ok(vec![mesh.fill(edges)?])
    }),
    ("bridge", Rule::Pieces, |mesh, parts, step| {
        // Random parts rarely form two separate lines
        let all = mesh.select_all(Element::Face);
        let ends = [step.seed, step.seed / 7].map(|seed| nth(mesh, &all, seed));
        let ends = ends[0].union(&ends[1])?;
        let parts = if step.choice > 2 { &ends } else { parts };
        Ok(vec![mesh.bridge(parts, step.count)?])
    }),
    ("loop cut", Rule::Closed, |mesh, edges, step| {
        let at = |i| f64::from(i) / f64::from(step.count + 1);
        let at: Vec<f64> = (1..=step.count).map(at).collect();
        Ok(vec![mesh.loop_cut(edges, &at)?])
    }),
    ("cut", Rule::Closed, |mesh, faces, step| {
        let point = center(mesh, faces);
        let cut = mesh.plane_cut(faces, point, step.direction(), Keep::Both, false)?;
        Ok(vec![cut.edges, cut.caps])
    }),
    ("cut off", Rule::Pieces, |mesh, _, step| {
        let all = mesh.select_all(Element::Face);
        let point = center(mesh, &all) + step.direction() * 0.3;
        let keep = if step.count > 2 {
            Keep::Front
        } else {
            Keep::Back
        };
        let cut = mesh.plane_cut(&all, point, step.direction(), keep, step.count % 2 == 0)?;
        Ok(vec![cut.edges, cut.caps])
    }),
    ("split", Rule::Pieces, |mesh, parts, _| {
        mesh.split(parts)?;
        Ok(Vec::new())
    }),
    ("triangulate", Rule::Closed, |mesh, faces, _| {
        Ok(vec![mesh.split_into_triangles(faces)?])
    }),
    ("to quads", Rule::Closed, |mesh, faces, step| {
        Ok(vec![mesh.join_triangles(faces, step.size * 90.0)?])
    }),
    ("bevel", Rule::Closed, |mesh, parts, step| {
        let shape = Bevel {
            width: step.size * 0.4,
            segments: step.count,
            profile: 0.1 + step.size * 0.8,
        };
        Ok(vec![mesh.bevel(parts, shape)?.faces])
    }),
    ("boolean", Rule::Closed, |mesh, parts, step| {
        let mut other = match step.choice {
            0..3 => cube(step.count),
            _ => cylinder(0.3, 2.0, 6, 1, true).unwrap(),
        };
        let all = other.select_all(Element::Face);
        other.add_tag(&all, "cut").unwrap();
        let place = center(mesh, parts) + step.direction() * 0.5;
        other.transform(&DAffine3::from_translation(place));
        let operation = match step.count {
            1 => Boolean::Union,
            2 => Boolean::Intersect,
            _ => Boolean::Subtract,
        };
        mesh.boolean(&[other], operation)
    }),
    ("subdivide", Rule::Closed, |mesh, _, step| {
        mesh.subdivide(1, step.count % 2 == 0)?;
        Ok(Vec::new())
    }),
    ("crease", Rule::Closed, |mesh, edges, step| {
        mesh.set_crease(edges, step.size)?;
        Ok(Vec::new())
    }),
    ("support", Rule::Closed, |mesh, edges, step| {
        Ok(vec![mesh.support(edges, step.size * 0.3)?.0])
    }),
    ("mirror", Rule::Closed, |mesh, parts, step| {
        let point = center(mesh, parts);
        mesh.mirror(point, step.direction(), step.size * 0.01)?;
        Ok(Vec::new())
    }),
    ("repeat", Rule::Closed, |mesh, _, step| {
        // Often exactly as far as the mesh is long, so that the copies touch
        let size = mesh.bounds().unwrap().size();
        let by = match step.choice {
            0..3 => DVec3::AXES[step.choice] * size,
            _ => step.direction(),
        };
        let place = |i| DAffine3::from_translation(by * f64::from(i));
        let places: Vec<DAffine3> = (1..=step.count.min(2)).map(place).collect();
        mesh.repeat(&places, step.size * 0.01)?;
        Ok(Vec::new())
    }),
    ("repair", Rule::Joins, |mesh, _, step| {
        let was_closed = mesh.is_closed();
        mesh.repair((step.count > 2).then_some(step.size * 0.1))?;
        assert!(mesh.is_closed() || !was_closed);
        Ok(Vec::new())
    }),
    ("reduce", Rule::Closed, |mesh, _, step| {
        let triangles = mesh.triangle_count() * step.count as usize / 5;
        mesh.reduce(triangles, step.size)?;
        Ok(Vec::new())
    }),
    ("solidify", Rule::Closed, |mesh, _, step| {
        let outward = f64::from(step.count % 3) / 2.0;
        let shell = mesh.solidify(step.size * 0.1, outward)?;
        assert!(mesh.is_closed());
        Ok(vec![shell.inside, shell.rim])
    }),
    ("wrap", Rule::Closed, |mesh, _, step| {
        let target = match step.choice {
            0..2 => cylinder(0.6, 3.0, 9, 1, step.count > 1).unwrap(),
            2..4 => torus(1.0, 0.4, 16, 8).unwrap(),
            _ => cube(2),
        };
        let z = step.direction().normalize();
        let turn = DQuat::from_rotation_arc(DVec3::Z, z);
        let frame = DAffine3::from_rotation_translation(turn, z * 2.0);
        mesh.wrap(&target, &frame, step.size * 0.1)?;
        Ok(Vec::new())
    }),
    ("move", Rule::Closed, |mesh, parts, step| {
        let around = center(mesh, parts);
        let [x, y, z] = step.direction;
        let motion = match step.count {
            1 => Motion::Move(step.direction() * 0.3),
            2 => Motion::Rotate {
                turn: DQuat::from_euler(EulerRot::XYZ, x, y, z),
                around,
            },
            _ => Motion::Scale {
                factor: DVec3::ONE + step.direction() * 0.5,
                around,
            },
        };
        mesh.move_by(parts, motion, step.size)?;
        Ok(Vec::new())
    }),
    ("deform", Rule::Closed, |mesh, _, step| {
        let deform = match step.count {
            1 => Deform::Twist(step.direction[0] * 90.0),
            2 => Deform::Taper(step.size + 0.3),
            _ => Deform::Bend {
                angle: step.direction[0] * 90.0,
                toward: DVec3::X,
                is_centered: false,
            },
        };
        mesh.deform(DVec3::Y, [0.0, step.size], deform)?;
        Ok(Vec::new())
    }),
];

impl Step {
    fn direction(&self) -> DVec3 {
        DVec3::from_array(self.direction)
    }

    /// Selects something in one of several ways, such as a single face or a region.
    fn select(&self, mesh: &Mesh) -> Selection {
        let element = [Element::Vert, Element::Edge, Element::Face][self.element];
        let all = mesh.select_all(element);
        let one = |seed: usize| nth(mesh, &all, seed);
        match self.choice {
            0 => one(self.seed),
            1 => one(self.seed).union(&one(self.seed / 7)).unwrap(),
            2 => mesh.grow(&one(self.seed), self.count).unwrap(),
            3 => all.pick(|i| (i * 2_654_435_761 + self.seed) >> 7 & 3 == 0),
            4 if element == Element::Edge => mesh.edge_loops(&one(self.seed)).unwrap(),
            4 => {
                let counts = mesh.tag_counts(Element::Face);
                let tags: Vec<&str> = counts.iter().map(|(tag, _)| *tag).collect();
                match tags.get(self.seed % tags.len().max(1)) {
                    Some(tag) => mesh.convert(&faces(mesh, tag), element).unwrap(),
                    None => all,
                }
            }
            5 => mesh.convert(&borders(mesh), element).unwrap(),
            _ => all,
        }
    }
}

/// One element of a selection.
fn nth(mesh: &Mesh, selection: &Selection, seed: usize) -> Selection {
    let count = count(mesh, selection).max(1);
    selection
        .each()
        .nth(seed % count)
        .unwrap_or_else(|| selection.clone())
}

type Tags = BTreeSet<String>;

fn tags(mesh: &Mesh) -> BTreeMap<FaceId, Tags> {
    let tags = |f: FaceId| mesh.face_tags(f).map(str::to_owned).collect();
    mesh.faces().map(|f| (f, tags(f))).collect()
}

/// Everything that must not change when an operation fails.
fn snapshot(mesh: &Mesh) -> (Vec<DVec3>, Vec<Vec<usize>>, BTreeMap<FaceId, Tags>) {
    let points = mesh.verts().map(|v| mesh.point(v)).collect();
    let corners = |f| mesh.face_verts(f).map(|v| v.index()).collect();
    (points, mesh.faces().map(corners).collect(), tags(mesh))
}

fn start(shape: u32) -> Mesh {
    let mut mesh = match shape {
        0..3 => cube(shape + 1),
        3 => cylinder(0.5, 1.0, 7, 2, true).unwrap(),
        4 => torus(1.0, 0.3, 6, 5).unwrap(),
        _ => sheet(3),
    };
    // Every operation also has to keep the layers complete
    lay_flat(&mut mesh);
    let sharp = sharp(&mesh);
    mesh.set_seam(&sharp, Seam::Cut).unwrap();
    let normals = mesh.corner_normals();
    let layer = mesh.attrs_mut(Domain::Corner).ensure::<DVec3>(attr::NORMAL);
    layer.unwrap().copy_from_slice(&normals);
    if mesh.tag_counts(Element::Face).is_empty() {
        let all = mesh.select_all(Element::Face);
        mesh.add_tag(&all, "round").unwrap();
    }
    mesh
}

fn run(shape: u32, steps: &[Step]) {
    let mut mesh = start(shape);
    // An early selection stays usable all the time
    let early = mesh.select_all(Element::Face).pick(|i| i % 2 == 0);
    for step in steps {
        if mesh.face_count() == 0 || mesh.face_count() > MAX_FACES {
            return;
        }
        let selection = step.select(&mesh);
        let (name, rule, operation) = OPERATIONS[step.operation];
        if count(&mesh, &selection) == 0 {
            continue;
        }
        let before = snapshot(&mesh);
        let was_closed = mesh.is_closed();
        // As scripts do, in the coordinates of the scene
        let [x, y, z] = step.direction;
        let world = DAffine3::from_scale_rotation_translation(
            dvec3(1.0 + x * 0.5, 1.0, if y < -0.5 { -1.0 } else { 1.0 }),
            DQuat::from_rotation_y(z),
            step.direction(),
        );
        let result = mesh.edit_in(&world, |mesh| operation(mesh, &selection, step));
        assert_eq!(mesh.validate(), Ok(()), "{name}");
        assert!(mesh.verts().all(|v| mesh.point(v).is_finite()), "{name}");
        let uvs = mesh.uvs().unwrap();
        assert!(uvs.iter().all(|uv| uv.is_finite()), "{name}");
        let returned = match result {
            Ok(returned) => returned,
            Err(error) => {
                assert_eq!(snapshot(&mesh), before, "{name} failed: {error}");
                continue;
            }
        };
        for selection in returned.iter().chain([&early, &selection]) {
            let count = mesh.count(selection).unwrap();
            assert_eq!(
                selection.each().filter(|s| mesh.count(s) == Ok(1)).count(),
                count
            );
        }
        assert!(
            !was_closed || rule != Rule::Closed || mesh.is_closed(),
            "{name}"
        );

        let old = &before.2;
        let after = tags(&mesh);
        for (f, tags) in &after {
            let is_new = || tags.iter().any(|tag| NEW.contains(&tag.as_str()));
            let is_known = match (old.get(f), rule) {
                (Some(old), Rule::Joins) => tags.is_subset(old),
                (Some(old), _) => tags == old,
                (None, Rule::Joins) => old.values().any(|old| tags.is_subset(old)),
                (None, _) => old.values().any(|old| tags == old) || is_new(),
            };
            assert!(
                is_known,
                "{name}: {f:?} has {tags:?}, before {:?}",
                old.get(f)
            );
        }
        for (tag, count) in mesh.tag_counts(Element::Face) {
            assert_eq!(
                after.values().filter(|tags| tags.contains(tag)).count(),
                count
            );
            assert_eq!(common::count(&mesh, &faces(&mesh, tag)), count);
        }
    }
    let sizes = counts(&mesh);
    mesh.compact();
    assert_eq!(counts(&mesh), sizes);
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 400,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn chains_keep_the_mesh_valid(shape in 0u32..6, steps in steps()) {
        run(shape, &steps);
    }
}

/// Without this, a wrong setup could refuse everything and the test above would prove nothing.
#[test]
fn every_operation_succeeds_sometimes() {
    let mut runner = proptest::test_runner::TestRunner::deterministic();
    let mut successes = vec![0; OPERATIONS.len()];
    for i in 0..5000 {
        let steps = steps().new_tree(&mut runner).unwrap().current();
        let step = &steps[0];
        let mut mesh = start(i % 6);
        let selection = step.select(&mesh);
        if count(&mesh, &selection) > 0 {
            let result = OPERATIONS[step.operation].2(&mut mesh, &selection, step);
            successes[step.operation] += usize::from(result.is_ok());
        }
    }
    for ((name, ..), successes) in OPERATIONS.iter().zip(successes) {
        assert!(successes >= 10, "{name} succeeded only {successes} times");
    }
}
