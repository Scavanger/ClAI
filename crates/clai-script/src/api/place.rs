//! Functions that put objects into their place.

use super::modify::LINKED;
use super::object::{change, hit_fields};
use super::shapes::{NAME, PLACE, add};
use crate::call::{Call, Fail, Module, Part, Ret, Selected, Target};
use crate::registry::{Default, Func, Kind, On, Options, Param, Topic};
use clai_mesh::glam::{DAffine3, DMat3, DQuat, DVec2, DVec3};
use clai_mesh::{Bounds, Element, Ground, Measurement};
use clai_scene::{NodeId, Scene, Transform};

pub const TOPIC: Topic = Topic {
    name: "place",
    doc: "Put objects onto, beside or against each other. Objects take everything below them along.",
    is_special: true,
    example: r#"local cabinet = box("sideboard", {1.2, 0.8, 0.4, anchor = "bottom"})
-- From above until it touches, and with its back against a side
cylinder("vase", {r = 0.05, h = 0.25}):place_on(cabinet, {at = {0.4, 0, 0}})
box("sign", {0.3, 0.1, 0.01}):place_on(cabinet:faces("front"), {side = "back"})
box("plinth", {1.1, 0.05, 0.35}):align(cabinet, {x = "center", y = "before", z = "min"})"#,
    funcs: FUNCS,
};

pub const OFFSET: Param = Param::with(
    "offset",
    Kind::Num,
    Default::Num(0.0),
    "distance from the surface, negative to sink in",
);

const SPIN: Param = Param::with(
    "spin",
    Kind::Num,
    Default::Num(0.0),
    "degrees around the direction away from the surface",
);

pub const KEEP: Param = Param::with(
    "keep",
    Kind::Bool,
    Default::Bool(false),
    "whether the originals stay where they are, otherwise they become the first copies",
);

const fn align_to(name: &'static str, doc: &'static str) -> Param {
    Param::optional(
        name,
        Kind::Choice(&["min", "center", "max", "before", "after"]),
        doc,
    )
}

const FUNCS: &[Func] = &[
    Func {
        on: On::Object,
        name: "place_on",
        params: &[Param::required(
            "target",
            Kind::Target,
            "what it shall stand on or lie against",
        )],
        options: Options {
            list: None,
            groups: &[&[
                Param::optional(
                    "at",
                    Kind::Vec3,
                    "place in scene coordinates, without it the object keeps its place above \
                     another object, or goes to the centre of faces",
                ),
                Param::optional(
                    "side",
                    Kind::Choice(&["bottom", "top", "back", "front", "left", "right", "origin"]),
                    "side of the object that touches the surface, for example back for a picture \
                     on a wall or top for a lamp below a ceiling. With origin, the surface goes \
                     through its position, for bolts with a shaft",
                ),
                SPIN,
                OFFSET,
                Param::with(
                    "sink",
                    Kind::Bool,
                    Default::Bool(false),
                    "go down until no point of the underside hangs in the air, for uneven ground",
                ),
            ]],
        },
        returns: "object",
        doc: "Puts the object onto another one or against faces. On an object, it comes from above \
              and stops where both touch, and it stays as it is turned. On faces, it turns so that \
              its underside or the given side touches them. Its front looks down then if it stands \
              on a wall.",
        example: r#"local desk = box("desk", {1.4, 0.75, 0.7, anchor = "bottom"})
local lamp = cylinder("lamp", {r = 0.08, h = 0.3}):place_on(desk, {at = {0.5, 0, -0.2}})
bolt("knob", {r = 0.01, head = "round"}):place_on(desk:faces("front"))
local wall = box("wall", {3, 2.5, 0.1, at = {0, 1.25, -0.5}})
box("picture", {0.6, 0.4, 0.03}):place_on(wall:faces("front"), {at = {0, 1.6, 0}, side = "back"})"#,
        run: place_on,
    },
    Func {
        on: On::Object,
        name: "attach",
        params: &[
            Param::required("own", Kind::Part, "faces of this object that shall touch"),
            Param::required("to", Kind::Target, "faces of the other object"),
        ],
        options: Options {
            list: None,
            groups: &[&[
                SPIN,
                OFFSET,
                Param::with(
                    "follow",
                    Kind::Bool,
                    Default::Bool(true),
                    "whether the other object becomes the parent",
                ),
            ]],
        },
        returns: "object",
        doc: "Moves and turns the object until its own faces lie against other ones, centre on \
              centre, and makes it move with the other object from then on.",
        example: r#"local trunk = pipe("trunk", {{0, 0, 0}, {0, 1, 0}, {0.5, 1.5, 0}}, {r = 0.1})
pipe("branch", {{0, 0, 0}, {0, 0.6, 0}, {0.3, 0.9, 0}}, {r = 0.1}):attach("start", trunk:faces("end"))"#,
        run: attach,
    },
    Func {
        on: On::Object,
        name: "align",
        params: &[Param::required(
            "to",
            Kind::Target,
            "what it is compared with",
        )],
        options: Options {
            list: None,
            groups: &[&[
                align_to(
                    "x",
                    "min, center and max bring the same sides or the middles in line, before and \
                     after put it next to the other one on the side of smaller or larger values",
                ),
                align_to("y", "the same for the height, after is on top"),
                align_to("z", "the same for the depth, after is in front"),
                Param::with(
                    "gap",
                    Kind::Num,
                    Default::Num(0.0),
                    "distance for before and after",
                ),
            ]],
        },
        returns: "object",
        doc: "Moves the object so that its bounding box lines up with that of another object or \
              selection. Axes that are not given stay as they are.",
        example: r#"local cabinet = box("cabinet", {0.8, 0.9, 0.5, at = {2, 0.45, 0}})
box("shelf", {0.4, 0.02, 0.3}):align(cabinet, {x = "after", y = "max", z = "min"})
box("lid", {0.8, 0.03, 0.5}):align(cabinet, {x = "center", y = "after", z = "center", gap = 0.002})"#,
        run: align,
    },
    Func {
        on: On::Object,
        name: "snap",
        params: &[Param::required(
            "step",
            Kind::Size3,
            "distance of the grid lines on each axis, 0 leaves an axis as it is",
        )],
        options: Options {
            list: None,
            groups: &[&[Param::with(
                "turn",
                Kind::Num,
                Default::Num(0.0),
                "also turn it to the next multiple of these degrees",
            )]],
        },
        returns: "object",
        doc: "Moves the position of the object to the next point of a grid, relative to the parent.",
        example: r#"local part = box("part", 1):move({1.9, 0, 0.3}):rotate({0, 85, 0}):snap(0.5, {turn = 90})
print(part:position(), part:rotation())"#,
        run: snap,
    },
    Func {
        on: On::Selection,
        name: "closest",
        params: &[Param::required(
            "point",
            Kind::Vec3,
            "any point in scene coordinates",
        )],
        options: Options::NONE,
        returns: "{face, point, normal, distance}",
        doc: "Finds the place on the selected faces that is closest to a point. The face is a \
              selection.",
        example: r#"local ball = sphere("ball", {r = 1})
local hit = ball:faces():closest({3, 2, 0})
print(hit.point, hit.normal)"#,
        run: |call| {
            let selected = call.selected()?;
            let object = selected.object;
            let mesh = call.state.scene.mesh(object)?;
            let world = call.state.scene.world(object)?;
            let hit = mesh.closest(&selected.selection, call.args.get("point")?, &world)?;
            let hit = hit.ok_or_else(|| Fail::new("the selection is empty"))?;
            Ok(hit_fields(object, mesh, hit))
        },
    },
    Func {
        on: On::Global,
        name: "distribute",
        params: &[
            Param::required("objects", Kind::Objects, "objects in their order"),
            Param::required("axis", Kind::Choice(&["x", "y", "z"]), "axis of the scene"),
        ],
        options: Options {
            list: None,
            groups: &[&[
                Param::optional(
                    "gap",
                    Kind::Num,
                    "distance between two of them, without it they fill the space",
                ),
                Param::optional(
                    "from",
                    Kind::Num,
                    "where the first one starts, its place now if missing",
                ),
                Param::optional(
                    "to",
                    Kind::Num,
                    "where the last one ends, its place now if missing",
                ),
            ]],
        },
        returns: "number",
        doc: "Puts objects of any size in a row with equal gaps, and returns the gap.",
        example: r#"local books = {}
for i, w in {0.03, 0.05, 0.02, 0.04} do books[i] = box("book" .. i, {w, 0.24, 0.17}) end
distribute(books, "x", {gap = 0.001})
print(distribute({box("a", 1), box("b", 2), box("c", 1)}, "z", {from = -4, to = 4}))"#,
        run: distribute,
    },
    Func {
        on: On::Global,
        name: "layout",
        params: &[
            NAME,
            Param::required(
                "rows",
                Kind::Rows,
                "a plan as seen from above, the first row is at the back. Each letter is a cell, \
                 spaces and dots are empty",
            ),
            Param::required(
                "modules",
                Kind::Modules,
                "the object for each letter, or {object, degrees} to turn it around Y",
            ),
        ],
        options: Options {
            list: None,
            groups: &[
                &[
                    Param::required("cell", Kind::Size2, "size of a cell"),
                    KEEP,
                    LINKED,
                ],
                PLACE,
            ],
        },
        returns: "object",
        doc: "Builds something from modules on a grid, for example rooms from parts of walls, and \
              returns a group with the copies. Its middle is at the position. The position of a \
              module comes to the middle of its cell, only its height is kept, so put a part that \
              belongs at the edge of its cell into a group.",
        example: r#"local wall = box("wall", {2, 2.5, 0.2, anchor = "bottom"})
local door = wall:duplicate("door")
door:subtract(box("hole", {0.9, 2, 1, anchor = "bottom"}))
local post = box("post", {0.2, 2.5, 0.2, anchor = "bottom"})
local corner = group("corner", {post, box("a", {1, 2.5, 0.2, at = {0.5, 1.25, 0}}), box("b", {0.2, 2.5, 1, at = {0, 1.25, 0.5}})})
layout("room", {
  "r--7",
  "|  |",
  "L-DJ",
}, {["-"] = wall, ["|"] = {wall, 90}, D = door, r = corner, L = {corner, 90}, J = {corner, 180}, ["7"] = {corner, 270}}, {cell = 2})"#,
        run: layout,
    },
];

/// The direction in which a side looks in the coordinates of the object.
fn direction(side: &str) -> DVec3 {
    match side {
        "top" => DVec3::Y,
        "back" => DVec3::NEG_Z,
        "front" => DVec3::Z,
        "left" => DVec3::NEG_X,
        "right" => DVec3::X,
        _ => DVec3::NEG_Y,
    }
}

/// How an object is turned if one of its sides lies against a surface.
fn turned(rotation: DQuat, normal: DVec3, side: &str) -> DQuat {
    let own = direction(side);
    let on_surface = |v: DVec3| v.reject_from_normalized(normal).try_normalize();
    let is_wall = normal.y.abs() < 0.99;
    let up = on_surface(DVec3::Y).unwrap_or(DVec3::NEG_Z);
    // A second direction decides about the turn on the surface
    let (second, goal) = match (own.y != 0.0, is_wall) {
        (true, true) => (DVec3::Z, -up),
        (true, false) => {
            let front = on_surface(rotation * DVec3::Z).or_else(|| on_surface(DVec3::Z));
            (DVec3::Z, front.unwrap_or(DVec3::X))
        }
        (false, true) => (DVec3::Y, up),
        (false, false) => (DVec3::Y, on_surface(DVec3::NEG_Z).unwrap_or(DVec3::X)),
    };
    let axes = |a: DVec3, b: DVec3| DMat3::from_cols(a, b, a.cross(b));
    DQuat::from_mat3(&(axes(-normal, goal) * axes(own, second).transpose())).normalize()
}

/// The meshes of an object and everything below it, without those of another one.
pub fn meshes_of(scene: &Scene, object: NodeId, without: &[NodeId]) -> Result<Vec<NodeId>, Fail> {
    let mut nodes = scene.subtree(object)?;
    nodes.retain(|id| !without.contains(id) && scene.mesh(*id).is_ok());
    if nodes.is_empty() {
        let name = scene.node(object)?.name();
        let besides = match without.contains(&object) {
            true => " besides the object itself",
            false => "",
        };
        return Err(Fail(format!("'{name}' has no mesh{besides}")));
    }
    Ok(nodes)
}

/// The surfaces of some objects, after moving them.
pub fn ground(scene: &Scene, nodes: &[NodeId], moved: &DAffine3) -> Result<Ground, Fail> {
    let mut triangles = Vec::new();
    for &id in nodes {
        let place = *moved * scene.world(id)?;
        triangles.extend(scene.mesh(id)?.triangles_in(None, &place)?);
    }
    Ok(Ground::new(triangles))
}

/// Where an object is on an axis that goes through its position: 0, or its middle if the position
/// is outside of it.
fn middle(points: &[DVec3], axis: DVec3) -> f64 {
    let along = points.iter().map(|p| p.dot(axis));
    let (low, high) = along.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), p| {
        (low.min(p), high.max(p))
    });
    let slack = 1e-6 * (high - low);
    match low - slack <= 0.0 && high + slack >= 0.0 {
        true => 0.0,
        false => (low + high) / 2.0,
    }
}

fn place_on(call: &mut Call) -> Result<Ret, Fail> {
    let object = call.object()?;
    let at: Option<DVec3> = call.args.opt("at")?;
    let side: Option<String> = call.args.opt("side")?;
    let spin = call.args.get::<f64>("spin")?.to_radians();
    let (offset, sink): (f64, bool) = (call.args.get("offset")?, call.args.get("sink")?);
    let target: Target = call.args.get("target")?;
    let scene = &mut call.state.scene;
    let own = meshes_of(scene, object, &[])?;
    if let Target::Faces(faces) = &target
        && own.contains(&faces.object)
    {
        return Err(Fail::new("an object cannot be placed on itself"));
    }

    let world = scene.world(object)?;
    let (scale, rotation, position) = world.to_scale_rotation_translation();
    let (normal, point) = match &target {
        Target::Object(_) => (DVec3::Y, at),
        Target::Faces(faces) => {
            let measured = measure(scene, faces)?;
            let mesh = scene.mesh(faces.object)?;
            let place = scene.world(faces.object)?;
            let wanted = at.unwrap_or(measured.center);
            let hit = mesh.closest(&faces.selection, wanted, &place)?;
            let hit = hit.ok_or_else(|| Fail::new("the selection is empty"))?;
            (hit.normal, Some(hit.point))
        }
    };
    let by_origin = side.as_deref() == Some("origin");
    let side = match (&target, side) {
        (Target::Faces(_), None) => Some("bottom".to_owned()),
        (_, side) => side,
    };
    let rotation = match side {
        Some(side) => turned(rotation, normal, &side),
        None => rotation,
    };
    let rotation = DQuat::from_axis_angle(normal, spin) * rotation;
    let upright = DAffine3::from_scale_rotation_translation(scale, rotation, DVec3::ZERO);
    // From the place in the scene now to the new one with the position at the origin
    let turn = upright * world.inverse();
    let mut points = Vec::new();
    for &id in &own {
        let place = turn * scene.world(id)?;
        let mesh = scene.mesh(id)?;
        points.extend(mesh.verts().map(|v| place.transform_point3(mesh.point(v))));
    }

    let position = match target {
        Target::Object(other) => {
            let others = meshes_of(scene, other, &scene.subtree(object)?)?;
            let mut position = position;
            if let Some(point) = point {
                position.x = point.x - middle(&points, DVec3::X);
                position.z = point.z - middle(&points, DVec3::Z);
            }
            let others = ground(scene, &others, &DAffine3::IDENTITY)?;
            let thing = ground(scene, &own, &(DAffine3::from_translation(position) * turn))?;
            let lift = match (by_origin, sink) {
                (true, _) => others
                    .height(position.x, position.z)
                    .map(|y| y - position.y),
                (_, true) => others.lift_sunk(&thing),
                _ => others.lift(&thing),
            };
            let Some(lift) = lift else {
                return Err(not_above(scene, object, &thing, other, &others));
            };
            position + DVec3::Y * (lift + offset)
        }
        Target::Faces(_) if sink => {
            return Err(Fail::new("'sink' needs an object as the target, not faces"));
        }
        Target::Faces(_) => {
            let lowest = points.iter().map(|p| p.dot(normal));
            let lowest = match by_origin {
                true => 0.0,
                false => lowest.fold(f64::INFINITY, f64::min),
            };
            let (a, b) = normal.any_orthonormal_pair();
            let aside = a * middle(&points, a) + b * middle(&points, b);
            point.unwrap_or_default() + normal * (offset - lowest) - aside
        }
    };
    scene.set_world(object, &(DAffine3::from_translation(position) * upright))?;
    Ok(Ret::Object(object))
}

fn not_above(
    scene: &Scene,
    object: NodeId,
    thing: &Ground,
    other: NodeId,
    others: &Ground,
) -> Fail {
    let name = |id| scene.node(id).map_or("", |node| node.name());
    let (object, other) = (name(object), name(other));
    let range = |bounds: Option<Bounds>| {
        bounds.map_or(String::new(), |b| {
            let (min, max) = (b.min, b.max);
            let number = crate::format::number;
            format!(
                "x {} to {}, z {} to {}",
                number(min.x),
                number(max.x),
                number(min.z),
                number(max.z)
            )
        })
    };
    Fail(format!(
        "'{object}' is not above '{other}' ({}), but at {}. Say where with 'at'",
        range(others.bounds()),
        range(thing.bounds())
    ))
}

fn measure(scene: &Scene, selected: &Selected) -> Result<Measurement, Fail> {
    if selected.selection.element() != Element::Face {
        let kind = selected.selection.element().plural();
        return Err(Fail(format!("faces are needed, not {kind}")));
    }
    let mesh = scene.mesh(selected.object)?;
    let world = scene.world(selected.object)?;
    let measured = mesh.measure(&selected.selection, &world)?;
    measured.ok_or_else(|| Fail::new("the selection is empty"))
}

fn attach(call: &mut Call) -> Result<Ret, Fail> {
    let object = call.object()?;
    let own = match call.args.get::<Part>("own")? {
        Part::Faces(faces) => faces,
        Part::Tags(tags) => {
            let query = super::selection::tag_query(call, object, Element::Face, &tags)?;
            let selection = call.state.scene.mesh(object)?.select(Element::Face, &query);
            Selected { object, selection }
        }
    };
    let Target::Faces(to) = call.args.get("to")? else {
        return Err(Fail::new("'to' must be faces, as in object:faces(\"top\")"));
    };
    let spin = call.args.get::<f64>("spin")?.to_radians();
    let (offset, follow): (f64, bool) = (call.args.get("offset")?, call.args.get("follow")?);
    let scene = &mut call.state.scene;
    let family = scene.subtree(object)?;
    if !family.contains(&own.object) {
        return Err(Fail::new("'own' must be faces of the object itself"));
    }
    if family.contains(&to.object) {
        return Err(Fail::new("an object cannot be attached to itself"));
    }
    let (from, goal) = (measure(scene, &own)?, measure(scene, &to)?);
    if from.normal == DVec3::ZERO || goal.normal == DVec3::ZERO {
        return Err(Fail::new(
            "the directions of the faces cancel each other out",
        ));
    }
    let turn = match from.normal.dot(goal.normal) > 1.0 - 1e-9 {
        // Half a turn is possible around any axis. This one keeps the object upright
        true => {
            let axis = DVec3::Y.reject_from_normalized(goal.normal).try_normalize();
            DQuat::from_axis_angle(axis.unwrap_or(DVec3::Z), std::f64::consts::PI)
        }
        false => DQuat::from_rotation_arc(from.normal, -goal.normal),
    };
    let turn = DQuat::from_axis_angle(goal.normal, spin) * turn;
    let moved = DAffine3::from_translation(goal.center + goal.normal * offset)
        * DAffine3::from_quat(turn)
        * DAffine3::from_translation(-from.center);
    let world = moved * scene.world(object)?;
    scene.set_world(object, &world)?;
    if follow {
        scene.set_parent(object, Some(to.object))?;
    }
    Ok(Ret::Object(object))
}

fn bounds_of(scene: &Scene, nodes: Vec<NodeId>) -> Result<Bounds, Fail> {
    let bounds = scene.bounds(nodes)?;
    bounds.ok_or_else(|| Fail::new("the object has no mesh to measure"))
}

fn align(call: &mut Call) -> Result<Ret, Fail> {
    let object = call.object()?;
    let target: Target = call.args.get("to")?;
    let gap: f64 = call.args.get("gap")?;
    let scene = &call.state.scene;
    let family = scene.subtree(object)?;
    let to = match target {
        Target::Object(other) => bounds_of(scene, meshes_of(scene, other, &family)?)?,
        Target::Faces(selected) => {
            let mesh = scene.mesh(selected.object)?;
            let world = scene.world(selected.object)?;
            let measured = mesh.measure(&selected.selection, &world)?;
            measured
                .ok_or_else(|| Fail::new("the selection is empty"))?
                .bounds
        }
    };
    let own = bounds_of(scene, family)?;
    let mut distance = DVec3::ZERO;
    let mut is_given = false;
    for (axis, name) in ["x", "y", "z"].into_iter().enumerate() {
        let Some(how) = call.args.opt::<String>(name)? else {
            continue;
        };
        is_given = true;
        distance[axis] = match how.as_str() {
            "min" => to.min[axis] - own.min[axis],
            "max" => to.max[axis] - own.max[axis],
            "before" => to.min[axis] - gap - own.max[axis],
            "after" => to.max[axis] + gap - own.min[axis],
            _ => to.center()[axis] - own.center()[axis],
        };
    }
    if !is_given {
        return Err(Fail::new("give at least one of 'x', 'y' and 'z'"));
    }
    call.state.scene.move_by(object, distance)?;
    Ok(Ret::Object(object))
}

fn snap(call: &mut Call) -> Result<Ret, Fail> {
    let (step, turn): (DVec3, f64) = (call.args.get("step")?, call.args.get("turn")?);
    if step.min_element() < 0.0 || turn < 0.0 {
        return Err(Fail::new("'step' and 'turn' must not be negative"));
    }
    let to_grid = |value: f64, step: f64| match step > 0.0 {
        true => (value / step).round() * step,
        false => value,
    };
    change(call, |t| {
        let p = t.translation.to_array();
        let p = [0, 1, 2].map(|axis| to_grid(p[axis], step[axis]));
        t.translation = DVec3::from_array(p);
        if turn > 0.0 {
            let degrees = super::shapes::degrees(t.rotation);
            t.rotation = super::shapes::rotation(degrees.map(|angle| to_grid(angle, turn)));
        }
    })
}

fn distribute(call: &mut Call) -> Result<Ret, Fail> {
    let objects: Vec<NodeId> = call.args.get("objects")?;
    let axis = match call.args.get::<String>("axis")?.as_str() {
        "x" => 0,
        "y" => 1,
        _ => 2,
    };
    let (gap, from, to): (Option<f64>, Option<f64>, Option<f64>) = (
        call.args.opt("gap")?,
        call.args.opt("from")?,
        call.args.opt("to")?,
    );
    let scene = &mut call.state.scene;
    let mut ranges = Vec::with_capacity(objects.len());
    for &object in &objects {
        let bounds = bounds_of(scene, scene.subtree(object)?)?;
        ranges.push((bounds.min[axis], bounds.max[axis]));
    }
    let ([(first, _), .., (_, last)], count) = (&ranges[..], ranges.len()) else {
        return Err(Fail::new("'objects' needs at least two objects"));
    };
    let sizes: f64 = ranges.iter().map(|(low, high)| high - low).sum();
    let gaps = (count - 1) as f64;
    let (start, gap) = match (gap, from, to) {
        (Some(_), Some(_), Some(_)) => {
            return Err(Fail::new("give only two of 'gap', 'from' and 'to'"));
        }
        (Some(gap), None, Some(to)) => (to - sizes - gaps * gap, gap),
        (Some(gap), from, None) => (from.unwrap_or(*first), gap),
        (None, from, to) => {
            let (from, to) = (from.unwrap_or(*first), to.unwrap_or(*last));
            (from, (to - from - sizes) / gaps)
        }
    };
    let mut next = start;
    for (&object, (low, high)) in objects.iter().zip(&ranges) {
        let mut distance = DVec3::ZERO;
        distance[axis] = next - low;
        scene.move_by(object, distance)?;
        next += high - low + gap;
    }
    if gap < -1e-9 {
        let gap = crate::format::number(-gap);
        let warning =
            format!("distribute: the objects overlap by {gap}, there is too little space");
        call.state.warnings.push(warning);
    }
    Ok(Ret::Num(gap))
}

fn layout(call: &mut Call) -> Result<Ret, Fail> {
    let rows: Vec<String> = call.args.get("rows")?;
    let modules: Vec<Module> = call.args.get("modules")?;
    let cell: DVec2 = call.args.get("cell")?;
    let copying = [call.args.get("keep")?, call.args.get("linked")?];
    if cell.min_element() <= 0.0 {
        return Err(Fail::new("'cell' must be larger than zero"));
    }
    let columns = rows
        .iter()
        .map(|row| row.chars().count())
        .max()
        .unwrap_or(0);
    let middle = DVec2::new(columns as f64 - 1.0, rows.len() as f64 - 1.0) / 2.0;
    let mut places: Vec<(NodeId, Transform)> = Vec::new();
    for (z, row) in rows.iter().enumerate() {
        for (x, letter) in row.chars().enumerate() {
            let Some(module) = modules.iter().find(|module| module.letter == letter) else {
                if letter == ' ' || letter == '.' {
                    continue;
                }
                let known: Vec<String> = modules.iter().map(|m| m.letter.to_string()).collect();
                return Err(Fail(format!(
                    "row {} has the letter '{letter}' without a module, there is: {}",
                    z + 1,
                    known.join(", ")
                )));
            };
            let own = call.state.scene.node(module.object)?.transform();
            let place = (DVec2::new(x as f64, z as f64) - middle) * cell;
            let turn = DQuat::from_rotation_y(module.degrees.to_radians());
            let transform = Transform {
                translation: DVec3::new(place.x, own.translation.y, place.y),
                rotation: (turn * own.rotation).normalize(),
                ..own
            };
            places.push((module.object, transform));
        }
    }
    for module in &modules {
        if places.iter().all(|(object, _)| *object != module.object) {
            let name = call.state.scene.node(module.object)?.name();
            let warning = format!("layout: '{name}' ({}) is not in the plan", module.letter);
            call.state.warnings.push(warning);
        }
    }
    let group = add(call, None)?;
    if let Ret::Object(group) = group {
        super::modify::put_copies(&mut call.state.scene, group, &places, copying)?;
    }
    Ok(group)
}
