//! Functions that mirror, repeat or thicken whole objects.

use crate::call::{Call, Fail, Ret, Selected};
use crate::registry::{Default, Func, Kind, On, Options, Param, Topic};
use clai_mesh::glam::{DAffine3, DQuat, DVec3};
use clai_mesh::{Curve, Follow, Mesh, Selection};
use clai_scene::{NodeId, Scene, Transform};
use std::collections::HashMap;
use std::collections::hash_map::Entry;

pub const TOPIC: Topic = Topic {
    name: "modify",
    doc: "Repeat, join or thicken whole objects. Positions and axes are relative to the parent, as in \
          object:move. Symmetric and repeated parts need to be built only once. Lists of copies \
          can be given to subtract as cutters. With join, pieces that touch are connected. With \
          linked, an edit of one copy changes all of them.",
    is_special: true,
    example: r#"-- One half of a tray with a handle, then the other half. The walls get a thickness at the end
local tray = box("tray", {0.2, 0.05, 0.3, at = {0.1, 0.025, 0}})
tray:faces("top"):delete()
tray:faces("right"):inset(0.015):extrude(0.02)
tray:mirror("x")
tray:solidify(0.003)
-- Four feet in a circle, and a mirrored copy as a separate object
cylinder("foot1", {r = 0.01, h = 0.01, at = {0.15, -0.004, 0.1}}):array_around(4, {angle = 360})
box("clip", {0.02, 0.01, 0.04, at = {0.21, 0.05, 0}}):mirror("x", {name = "clip2"})"#,
    funcs: FUNCS,
};

/// More would be a mistake in the script.
const MAX_COPIES: u32 = 1000;
pub const MAX_PLACES: usize = 5000;

const COUNT: Param = Param::required("count", Kind::Int, "number of objects, this one included");

const WELD: Param = Param::with(
    "weld",
    Kind::Num,
    Default::Num(0.0001),
    "largest distance between vertices that become one where the parts of a mesh meet",
);

pub const LINKED: Param = Param::with(
    "linked",
    Kind::Bool,
    Default::Bool(false),
    "make instances, as object:instance does",
);

const JOIN: &[Param] = &[
    Param::with(
        "join",
        Kind::Bool,
        Default::Bool(false),
        "make one mesh and return this object instead of a list, without copies of what is below it",
    ),
    WELD,
    LINKED,
];

const FUNCS: &[Func] = &[
    Func {
        on: On::Object,
        name: "mirror",
        params: &[Param::required(
            "side",
            Kind::Choice(&["x", "y", "z", "-x", "-y", "-z"]),
            "direction from the mirror plane to the side that is copied, \"x\" makes the left side \
             like the right one",
        )],
        options: Options {
            list: None,
            groups: &[&[
                Param::with(
                    "at",
                    Kind::Num,
                    Default::Num(0.0),
                    "position of the plane on this axis",
                ),
                WELD,
                Param::optional(
                    "name",
                    Kind::Text,
                    "leave the object as it is and create a mirrored copy of it and everything \
                     below it with this name",
                ),
                LINKED,
            ]],
        },
        returns: "object",
        doc: "Makes the object symmetric: one side replaces the other one, and both are joined at \
              the plane. An object that is on one side only gets its other half. With a name, it \
              creates a separate object for the other side instead.",
        example: r#"local hull = box("hull", {0.5, 0.4, 2, at = {0.25, 0, 0}})
hull:faces("right"):inset(0.1):extrude(-0.05)
hull:mirror("x")
cylinder("wheel", {r = 0.2, h = 0.1, at = {0.6, -0.2, 0.7}, rot = {0, 0, 90}}):mirror("x", {name = "wheel2"})"#,
        run: mirror,
    },
    Func {
        on: On::Object,
        name: "array",
        params: &[
            COUNT,
            Param::required("step", Kind::Vec3, "distance from each object to the next"),
        ],
        options: Options {
            list: None,
            groups: &[JOIN],
        },
        returns: "list of objects",
        doc: "Repeats the object in a straight line. Copies get the next free numbers as names, \
              and the list starts with the object itself.",
        example: r#"local wall = box("wall", {2, 1, 0.1})
wall:subtract(box("slot1", {0.1, 0.6, 1, at = {-0.8, 0, 0}}):array(9, {0.2, 0, 0}))
box("stair", {1, 0.2, 0.3, at = {3, 0.1, 0}}):array(8, {0, 0.2, -0.3})"#,
        run: |call| {
            let step: DVec3 = call.args.get("step")?;
            if step == DVec3::ZERO {
                return Err(Fail::new("'step' must not be zero"));
            }
            let count = count(call)?;
            repeat(call, |first| {
                let place = |i: u32| Transform {
                    translation: first.translation + step * f64::from(i),
                    ..first
                };
                (0..count).map(place).collect()
            })
        },
    },
    Func {
        on: On::Object,
        name: "array_around",
        params: &[COUNT],
        options: Options {
            list: None,
            groups: &[
                &[
                    Param::with(
                        "axis",
                        Kind::Choice(&["x", "y", "z"]),
                        Default::Text("y"),
                        "direction of the axis",
                    ),
                    Param::with("around", Kind::Vec3, Default::Zero3, "point on the axis"),
                    Param::with(
                        "angle",
                        Kind::Num,
                        Default::Num(360.0),
                        "degrees from the first to the last object, a full circle has equal gaps \
                         everywhere",
                    ),
                    Param::with(
                        "rise",
                        Kind::Num,
                        Default::Num(0.0),
                        "distance along the axis from each object to the next, for spirals",
                    ),
                ],
                JOIN,
            ],
        },
        returns: "list of objects",
        doc: "Repeats the object in a circle around an axis, for bolts, spokes and teeth. Names and \
              list are like those of array.",
        example: r#"local hub = cylinder("hub", {r = 0.2, h = 0.05})
hub:subtract(cylinder("hole1", {r = 0.02, h = 1, at = {0.15, 0, 0}}):array_around(6))
box("step1", {1, 0.05, 0.3, at = {1.5, 0, 0}}):array_around(12, {angle = 270, rise = 0.18})"#,
        run: |call| {
            let count = count(call)?;
            let axis = axis(&call.args.get::<String>("axis")?);
            let around: DVec3 = call.args.get("around")?;
            let (angle, rise): (f64, f64) = (call.args.get("angle")?, call.args.get("rise")?);
            if angle == 0.0 {
                return Err(Fail::new("'angle' must not be zero"));
            }
            let gaps = match angle.abs() < 360.0 {
                true => (count - 1).max(1),
                false => count,
            };
            repeat(call, |first| {
                let place = |i: u32| {
                    let part = f64::from(i) / f64::from(gaps);
                    let turn = DQuat::from_axis_angle(axis, (angle * part).to_radians());
                    let arm = first.translation - around;
                    Transform {
                        translation: around + turn * arm + axis * (rise * f64::from(i)),
                        rotation: (turn * first.rotation).normalize(),
                        ..first
                    }
                };
                // Without a turn, the first one keeps its exact values
                std::iter::once(first)
                    .chain((1..count).map(place))
                    .collect()
            })
        },
    },
    Func {
        on: On::Object,
        name: "array_along",
        params: &[Param::required(
            "points",
            Kind::Points,
            "path for the position of the objects",
        )],
        options: Options {
            list: None,
            groups: &[
                &[
                    Param::optional("count", Kind::Int, "number of objects, this one included"),
                    Param::optional(
                        "distance",
                        Kind::Num,
                        "use as many objects as fit at about this distance instead",
                    ),
                    Param::with(
                        "smooth",
                        Kind::Bool,
                        Default::Bool(false),
                        "a smooth curve through the points instead of straight lines",
                    ),
                    Param::with(
                        "closed",
                        Kind::Bool,
                        Default::Bool(false),
                        "whether the path returns to its first point",
                    ),
                    Param::with(
                        "turn",
                        Kind::Choice(&["path", "upright", "none"]),
                        Default::Text("path"),
                        "whether +Z of the objects follows the path, only to the sides, or not at \
                         all",
                    ),
                ],
                JOIN,
            ],
        },
        returns: "list of objects",
        doc: "Places the object and its copies at equal distances along a path, for fences, rivets \
              and chains. The object itself moves to the first point. Names and list are like \
              those of array.",
        example: r#"local path = {{0, 0, 0}, {2, 0, 1}, {4, 0, 0}, {5, 0, -3}}
box("post1", {0.1, 1, 0.1, anchor = "bottom"}):array_along(path, {distance = 0.8, smooth = true})
local frame = {{0, 1, 0}, {1, 1, 0}, {1, 2, 0}, {0, 2, 0}}
sphere("bulb1", {r = 0.03}):array_along(frame, {count = 16, closed = true})"#,
        run: array_along,
    },
    Func {
        on: On::Object,
        name: "pivot",
        params: &[Param::required(
            "point",
            Kind::Vec3,
            "new position of the object in scene coordinates",
        )],
        options: Options::NONE,
        returns: "object",
        doc: "Moves the point around which the object turns and scales, without moving the object \
              or anything below it, for example to a hinge.",
        example: r#"local lid = box("lid", {0.4, 0.02, 0.3, at = {0, 0.3, 0}})
lid:pivot({0, 0.29, -0.15}):rotate({-60, 0, 0})"#,
        run: |call| {
            let id = call.object()?;
            call.state.scene.move_origin(id, call.args.get("point")?)?;
            Ok(Ret::Object(id))
        },
    },
    Func {
        on: On::Object,
        name: "join",
        params: &[Param::required(
            "others",
            Kind::Objects,
            "one or several objects, which are deleted",
        )],
        options: Options::NONE,
        returns: "selection",
        doc: "Puts the meshes of other objects into this one without cutting anything, so that many \
              loose parts become one object. All faces keep their tags. It is fast, but use union \
              for a body without hidden faces. Returns the faces of the others.",
        example: r#"local stool = cylinder("stool", {r = 0.2, h = 0.04, at = {0, 0.45, 0}})
stool:join(cylinder("leg1", {r = 0.02, h = 0.45, at = {0.14, 0.22, 0}}):array_around(3))"#,
        run: join,
    },
    Func {
        on: On::Object,
        name: "instance",
        params: &[Param::required(
            "name",
            Kind::Text,
            "unique name of the copy",
        )],
        options: Options::NONE,
        returns: "object",
        doc: "Copies the object with everything below it like duplicate, but every later edit of a \
              mesh changes the original and all of its instances. Place, rotation and scale are \
              independent.",
        example: r#"local window = box("window1", {1, 1.2, 0.1})
window:instance("window2"):move({2, 0, 0})
window:faces("front"):inset(0.08):extrude(-0.04)"#,
        run: |call| {
            let (id, name) = (call.object()?, call.args.get::<String>("name")?);
            let scene = &mut call.state.scene;
            let nodes = scene.subtree(id)?;
            Ok(Ret::Object(scene.copy(&nodes, &name, true)?))
        },
    },
    Func {
        on: On::Object,
        name: "unlink",
        params: &[],
        options: Options::NONE,
        returns: "object",
        doc: "Makes an instance and everything below it independent, so that it can be edited \
              without the others.",
        example: r#"local posts = box("post1", {0.1, 1, 0.1}):array(5, {1, 0, 0}, {linked = true})
posts[5]:unlink():faces("top"):extrude(0.2)"#,
        run: |call| {
            let id = call.object()?;
            let scene = &mut call.state.scene;
            for node in scene.subtree(id)? {
                scene.unlink(node)?;
            }
            Ok(Ret::Object(id))
        },
    },
    Func {
        on: On::Object,
        name: "solidify",
        params: &[Param::required(
            "thickness",
            Kind::Num,
            "distance between both surfaces in scene units",
        )],
        options: Options {
            list: None,
            groups: &[&[Param::with(
                "side",
                Kind::Choice(&["inside", "outside", "center"]),
                Default::Text("inside"),
                "where the material is added, inside keeps the outer size",
            )]],
        },
        returns: "inside, rim",
        doc: "Gives an open surface a thickness, for cups, pipes, sheets and housings. Returns the \
              new faces on the inside and around the openings, which have the tags inside and rim. \
              Bevel afterwards.",
        example: r#"local cup = cylinder("cup", {r = 0.04, h = 0.1, seg = 32})
cup:faces("top"):delete()
local inside, rim = cup:solidify(0.004)
rim:outline():bevel(0.001, {seg = 2})"#,
        run: solidify,
    },
];

fn axis(name: &str) -> DVec3 {
    match name.trim_start_matches('-') {
        "x" => DVec3::X,
        "z" => DVec3::Z,
        _ => DVec3::Y,
    }
}

fn mirror(call: &mut Call) -> Result<Ret, Fail> {
    let object = call.object()?;
    let side: String = call.args.get("side")?;
    let (at, weld): (f64, f64) = (call.args.get("at")?, call.args.get("weld")?);
    let axis = axis(&side);
    let scene = &mut call.state.scene;
    let transform = scene.node(object)?.transform();
    let is_linked = call.args.get("linked")?;
    if let Some(name) = call.args.opt::<String>("name")? {
        let image = DAffine3::from_translation(axis * (2.0 * at))
            * DAffine3::from_scale(DVec3::ONE - 2.0 * axis);
        let image = Transform::from_affine(&(image * transform.to_affine()))
            .ok_or_else(|| Fail::new("internal error: a mirrored object is skewed"))?;
        let nodes = scene.subtree(object)?;
        let copy = scene.copy(&nodes, &name, is_linked)?;
        scene.set_transform(copy, image)?;
        return Ok(Ret::Object(copy));
    }
    if is_linked {
        return Err(Fail::new("'linked' needs a 'name' for the other object"));
    }
    let normal = if side.starts_with('-') { -axis } else { axis };
    let mut mesh = scene.mesh_mut(object)?;
    mesh.edit_in(&transform.to_affine(), |mesh| {
        mesh.mirror(axis * at, normal, weld)
    })?;
    Ok(Ret::Object(object))
}

fn join(call: &mut Call) -> Result<Ret, Fail> {
    let object = call.object()?;
    let others: Vec<NodeId> = call.args.get("others")?;
    if others.contains(&object) {
        return Err(Fail::new("an object cannot be joined with itself"));
    }
    let scene = &mut call.state.scene;
    let inverse = scene.world(object)?.inverse();
    let mut mesh = Mesh::clone(scene.mesh(object)?);
    let mut selection = Selection::of_faces(&mesh, []);
    for other in others {
        let mut part = Mesh::clone(scene.mesh(other)?);
        part.transform(&(inverse * scene.world(other)?));
        selection = selection.union(&mesh.join(&part)?)?;
        remove_alone(scene, other)?;
    }
    *scene.mesh_mut(object)? = mesh;
    Ok(Ret::Selection(Selected { object, selection }))
}

/// Deletes an object, but not what is below it.
pub fn remove_alone(scene: &mut Scene, object: NodeId) -> Result<(), Fail> {
    let parent = scene.node(object)?.parent();
    for child in scene.children(Some(object)) {
        scene.set_parent(child, parent)?;
    }
    scene.remove(object)?;
    Ok(())
}

fn array_along(call: &mut Call) -> Result<Ret, Fail> {
    let points: Vec<DVec3> = call.args.get("points")?;
    let curve = Curve::new(&points, call.args.get("closed")?, call.args.get("smooth")?)?;
    let count = match (call.args.opt("count")?, call.args.opt::<f64>("distance")?) {
        (Some(count), None) => count,
        (None, Some(distance)) if distance > 0.0 => curve.count_for(distance),
        (None, Some(_)) => return Err(Fail::new("'distance' must be larger than zero")),
        _ => return Err(Fail::new("give either 'count' or 'distance'")),
    };
    check_count(count)?;
    let follow = match call.args.get::<String>("turn")?.as_str() {
        "upright" => Follow::Upright,
        "none" => Follow::Never,
        _ => Follow::Path,
    };
    repeat(call, |first| {
        let places = curve.spread(count, follow).into_iter();
        let place = |(point, turn): (DVec3, DQuat)| Transform {
            translation: point,
            rotation: (turn * first.rotation).normalize(),
            ..first
        };
        places.map(place).collect()
    })
}

fn solidify(call: &mut Call) -> Result<Ret, Fail> {
    let object = call.object()?;
    let thickness = call.args.get("thickness")?;
    let outward = match call.args.get::<String>("side")?.as_str() {
        "outside" => 1.0,
        "center" => 0.5,
        _ => 0.0,
    };
    let world = call.state.scene.world(object)?;
    let mut mesh = call.state.scene.mesh_mut(object)?;
    let was_closed = mesh.is_closed();
    let shell = mesh.edit_in(&world, |mesh| mesh.solidify(thickness, outward))?;
    drop(mesh);
    if was_closed {
        let name = call.state.scene.node(object)?.name();
        let warning = format!(
            "solidify: '{name}' has no opening, so its inside cannot be seen. Delete faces first if \
             there should be one"
        );
        call.state.warnings.push(warning);
    }
    let parts = [shell.inside, shell.rim];
    let parts = parts.map(|selection| Ret::Selection(Selected { object, selection }));
    Ok(Ret::Several(parts.into()))
}

fn count(call: &Call) -> Result<u32, Fail> {
    let count = call.args.get("count")?;
    check_count(count)?;
    Ok(count)
}

fn check_count(count: u32) -> Result<(), Fail> {
    match (1..=MAX_COPIES).contains(&count) {
        true => Ok(()),
        false => Err(Fail(format!(
            "the number of objects must be from 1 to {MAX_COPIES}, got {count}"
        ))),
    }
}

/// Puts the object in the first place and copies in the others, as objects or in its mesh.
fn repeat(call: &mut Call, places: impl FnOnce(Transform) -> Vec<Transform>) -> Result<Ret, Fail> {
    let object = call.object()?;
    let (join, weld): (bool, f64) = (call.args.get("join")?, call.args.get("weld")?);
    let is_linked = call.args.get("linked")?;
    if join && is_linked {
        return Err(Fail::new("use either 'join' or 'linked'"));
    }
    let scene = &mut call.state.scene;
    let places = places(scene.node(object)?.transform());
    let [first, others @ ..] = &places[..] else {
        return Err(Fail::new("internal error: no places"));
    };
    scene.set_transform(object, *first)?;
    if join {
        let first = first.to_affine();
        let back = first.inverse();
        let others: Vec<DAffine3> = others.iter().map(|t| t.to_affine() * back).collect();
        let mut mesh = scene.mesh_mut(object)?;
        mesh.edit_in(&first, |mesh| mesh.repeat(&others, weld))?;
        return Ok(Ret::Object(object));
    }
    let mut objects = vec![object];
    let mut copies = Copies::new(scene, object, is_linked)?;
    for place in others {
        let copy = copies.next(scene)?;
        scene.set_transform(copy, *place)?;
        objects.push(copy);
    }
    Ok(Ret::objects(objects))
}

/// Puts copies of objects below a group, each in its own place. Unless the originals are kept, each
/// of them is its own first copy.
pub fn put_copies(
    scene: &mut Scene,
    group: NodeId,
    places: &[(NodeId, Transform)],
    [keep, is_linked]: [bool; 2],
) -> Result<(), Fail> {
    if places.len() > MAX_PLACES {
        return Err(Fail(format!(
            "the number of copies must be at most {MAX_PLACES}, got {}",
            places.len()
        )));
    }
    let mut copies: HashMap<NodeId, Copies> = HashMap::new();
    for (object, place) in places {
        let copy = match copies.entry(*object) {
            Entry::Vacant(entry) => {
                let copies = entry.insert(Copies::new(scene, *object, is_linked)?);
                match keep {
                    true => copies.next(scene)?,
                    false => *object,
                }
            }
            Entry::Occupied(mut entry) => entry.get_mut().next(scene)?,
        };
        scene.attach(copy, Some(group), *place)?;
    }
    Ok(())
}

/// Makes copies of an object with names like bolt2 and bolt3, for both bolt and bolt1.
struct Copies {
    base: String,
    number: u64,
    /// The object and everything below it.
    nodes: Vec<NodeId>,
    is_linked: bool,
}

impl Copies {
    fn new(scene: &Scene, object: NodeId, is_linked: bool) -> Result<Self, Fail> {
        let name = scene.node(object)?.name();
        let base = name.trim_end_matches(|c: char| c.is_ascii_digit());
        // Too many digits for a number are a part of the name
        let (base, number) = match name[base.len()..].parse() {
            Ok(number) if number < u64::MAX / 2 => (base, number),
            _ => (name, 1),
        };
        Ok(Self {
            base: base.to_owned(),
            number,
            nodes: scene.subtree(object)?,
            is_linked,
        })
    }

    fn next(&mut self, scene: &mut Scene) -> Result<NodeId, Fail> {
        loop {
            self.number += 1;
            let name = format!("{}{}", self.base, self.number);
            if scene.find(&name).is_none() {
                return Ok(scene.copy(&self.nodes, &name, self.is_linked)?);
            }
        }
    }
}
