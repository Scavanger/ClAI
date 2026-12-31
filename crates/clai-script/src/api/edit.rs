//! Functions that change the shape of the selected part of a mesh.

use super::shapes::rotation;
use crate::call::{Call, Fail, Ret, Selected};
use crate::format::number;
use crate::registry::{Default, Func, Kind, On, Options, Param, Topic};
use clai_mesh::glam::{DAffine3, DVec2, DVec3};
use clai_mesh::{
    Bevel, Deform, Direction, EditError, Element, Keep, Mesh, Motion, Path, Raised, Selection,
};
use clai_scene::NodeId;

pub const TOPIC: Topic = Topic {
    name: "edit",
    doc: "Change the shape of selected parts. Lengths and directions are in scene coordinates. \
          Selections stay valid after an edit, and parts of a face keep its tags.",
    funcs: FUNCS,
};

const PLANE: &[Param] = &[
    Param::required("point", Kind::Vec3, "any point on the plane"),
    Param::required("normal", Kind::Vec3, "direction perpendicular to it"),
];

const AROUND: Param = Param::optional(
    "around",
    Kind::Vec3,
    "fixed point in the scene, the centre of the selection if missing",
);

const FALLOFF: Options = Options {
    list: None,
    groups: &[&[Param::with(
        "falloff",
        Kind::Num,
        Default::Num(0.0),
        "distance up to which vertices nearby follow, less the farther away they are",
    )]],
};

const ALONG: &[Param] = &[
    Param::with(
        "axis",
        Kind::Choice(&["x", "y", "z"]),
        Default::Text("y"),
        "own axis from the lower to the upper end",
    ),
    Param::optional(
        "range",
        Kind::Range,
        "part of the length that changes its shape, {0, 1} if missing",
    ),
];

/// More would be a mistake in the script.
const MAX_CUTS: u32 = 1000;

const FUNCS: &[Func] = &[
    Func {
        on: On::Selection,
        name: "extrude",
        params: &[Param::required(
            "distance",
            Kind::Num,
            "how far, negative to push the faces in",
        )],
        options: Options {
            list: None,
            groups: &[&[
                Param::optional("dir", Kind::Vec3, "direction, along the normals if missing"),
                Param::with(
                    "each",
                    Kind::Bool,
                    Default::Bool(false),
                    "every face separately instead of connected faces together",
                ),
            ]],
        },
        returns: "selection, walls",
        doc: "Moves faces and connects them with their surroundings by new faces, tagged wall. \
              Returns the moved faces and the walls.",
        example: r#"local crate = box("crate", 1)
crate:faces("front"):inset(0.1):extrude(-0.05):tag("panel")
local cap, walls = crate:faces("top"):extrude(0.2)
walls:tag("rim")"#,
        run: |call| {
            let distance: f64 = call.args.get("distance")?;
            let direction = match (call.args.opt::<DVec3>("dir")?, call.args.get("each")?) {
                (Some(_), true) => return Err(Fail::new("use either 'dir' or 'each'")),
                (Some(direction), false) => Direction::Along(direction),
                (None, true) => Direction::Each,
                (None, false) => Direction::Normals,
            };
            raise(call, |mesh, faces| mesh.extrude(faces, distance, direction))
        },
    },
    Func {
        on: On::Selection,
        name: "extrude_along",
        params: &[Param::required(
            "points",
            Kind::Points,
            "scene coordinates that the centre of the faces moves through",
        )],
        options: Options {
            list: None,
            groups: &[&[
                Param::with(
                    "twist",
                    Kind::Num,
                    Default::Num(0.0),
                    "turn from the start to the end in degrees",
                ),
                Param::with(
                    "scale",
                    Kind::Num,
                    Default::Num(1.0),
                    "size at the end compared with the start",
                ),
            ]],
        },
        returns: "selection, walls",
        doc: "Extrudes faces along a line, for handles, pipes and horns. The faces turn with the \
              line. Returns the faces at the end and the walls.",
        example: r#"local pot = box("pot", {0.3, 0.2, 0.3, seg = 3})
local side = pot:faces("right", {near = {0.15, 0, 0}})
local from = side:center()
side:extrude_along({from + vec(0.08, 0, 0), from + vec(0.1, 0.05, 0)}, {scale = 0.8})"#,
        run: |call| {
            let path = Path {
                points: call.args.get("points")?,
                twist: call.args.get("twist")?,
                scale: call.args.get("scale")?,
            };
            if path.scale <= 0.0 {
                return Err(Fail::new("'scale' must be larger than zero"));
            }
            raise(call, |mesh, faces| mesh.extrude_along(faces, &path))
        },
    },
    Func {
        on: On::Selection,
        name: "inset",
        params: &[Param::required(
            "width",
            Kind::Num,
            "width of the new faces",
        )],
        options: Options {
            list: None,
            groups: &[&[
                Param::with(
                    "depth",
                    Kind::Num,
                    Default::Num(0.0),
                    "also moves the inner faces outwards, negative for inwards",
                ),
                Param::with(
                    "each",
                    Kind::Bool,
                    Default::Bool(false),
                    "every face separately instead of connected faces together",
                ),
            ]],
        },
        returns: "selection, rim",
        doc: "Shrinks faces and surrounds them with new faces, tagged rim. Returns the inner \
              faces and the rim.",
        example: r#"local door = box("door", {0.9, 2, 0.05})
door:faces("front"):inset(0.12, {depth = -0.01}):inset(0.05):extrude(0.01)"#,
        run: |call| {
            let (width, depth) = (call.args.get("width")?, call.args.get("depth")?);
            let each = call.args.get("each")?;
            raise(call, |mesh, faces| mesh.inset(faces, width, depth, each))
        },
    },
    Func {
        on: On::Selection,
        name: "delete",
        params: &[],
        options: Options::NONE,
        returns: "",
        doc: "Deletes the faces, or all faces that touch the edges or vertices.",
        example: r#"box("tray", {0.4, 0.05, 0.3}):faces("top"):delete()"#,
        run: |call| {
            edit(call, Mesh::delete)?;
            Ok(Ret::Nothing)
        },
    },
    Func {
        on: On::Selection,
        name: "dissolve",
        params: &[],
        options: Options::NONE,
        returns: "selection",
        doc: "Joins the faces next to the edges, around the vertices or in the selection, without \
              changing the shape. Returns the joined faces.",
        example: r#"local crate = box("crate", {1, 1, 1, seg = 4})
crate:faces("front"):dissolve()"#,
        run: |call| select(call, Mesh::dissolve),
    },
    Func {
        on: On::Selection,
        name: "merge",
        params: &[Param::with(
            "distance",
            Kind::Num,
            Default::Num(0.0001),
            "largest distance between vertices that become one",
        )],
        options: Options::NONE,
        returns: "selection",
        doc: "Joins vertices that are in the same place, for example after an import. Returns \
              the joined vertices.",
        example: r#"local crate = box("crate", 1)
print(#crate:verts():merge())"#,
        run: |call| {
            let distance = call.args.get("distance")?;
            select(call, |mesh, selection| mesh.merge(selection, distance))
        },
    },
    Func {
        on: On::Selection,
        name: "collapse",
        params: &[],
        options: Options::NONE,
        returns: "selection",
        doc: "Shrinks each connected part of the selection to one vertex in its middle. Returns \
              these vertices.",
        example: r#"box("roof", {4, 2, 3}):faces("top"):collapse()"#,
        run: |call| select(call, Mesh::collapse),
    },
    Func {
        on: On::Selection,
        name: "fill",
        params: &[],
        options: Options::NONE,
        returns: "selection",
        doc: "Closes the holes that the edges belong to with new faces, tagged fill. Returns them.",
        example: r#"local pipe = cylinder("pipe", {r = 0.1, h = 1, caps = false})
pipe:edges({border = true}):fill()"#,
        run: |call| select(call, Mesh::fill),
    },
    Func {
        on: On::Selection,
        name: "bridge",
        params: &[],
        options: Options {
            list: None,
            groups: &[&[Param::with(
                "seg",
                Kind::Int,
                Default::Int(1),
                "number of faces from one side to the other",
            )]],
        },
        returns: "selection",
        doc: "Connects two holes with new faces, tagged bridge. For edges, select the borders of \
              both holes. Two groups of faces are removed first, which cuts a tunnel or joins two \
              parts. Returns the new faces.",
        example: r#"local frame = box("frame", {1, 1, 0.1})
frame:faces("front | back"):inset(0.1):bridge()"#,
        run: |call| {
            let rows: u32 = call.args.get("seg")?;
            select(call, |mesh, selection| mesh.bridge(selection, rows.max(1)))
        },
    },
    Func {
        on: On::Selection,
        name: "bevel",
        params: &[Param::required(
            "width",
            Kind::Num,
            "distance of the new edges from the old ones",
        )],
        options: Options {
            list: None,
            groups: &[&[
                Param::with(
                    "seg",
                    Kind::Int,
                    Default::Int(1),
                    "number of faces across, 1 for a flat bevel, 4 or more look round",
                ),
                Param::with(
                    "profile",
                    Kind::Num,
                    Default::Num(0.5),
                    "0.5 is round, 0.25 flat, 1 keeps the old corner, less than 0.25 is hollow",
                ),
            ]],
        },
        returns: "selection",
        doc: "Replaces edges or vertices by narrow faces, tagged bevel, which also get the tags \
              of the edge. A width that does not fit is reduced, with a warning. Returns the new \
              faces. Bevel all edges that meet at a corner in one call.",
        example: r#"local crate = box("crate", 1)
crate:edges({sharp = 30}):bevel(0.02, {seg = 3})
box("table", {1, 0.04, 1}):faces("top"):outline():bevel(0.01)"#,
        run: |call| {
            let shape = Bevel {
                width: call.args.get("width")?,
                segments: call.args.get("seg")?,
                profile: call.args.get("profile")?,
            };
            let (object, bevelled) = edit(call, |mesh, selection| mesh.bevel(selection, shape))?;
            if bevelled.width < shape.width {
                let name = call.state.scene.node(object)?.name();
                let warning = format!(
                    "bevel: only a width of {} fits on {name}, not {}",
                    number(bevelled.width),
                    number(shape.width)
                );
                call.state.warnings.push(warning);
            }
            Ok(Ret::Selection(Selected {
                object,
                selection: bevelled.faces,
            }))
        },
    },
    Func {
        on: On::Selection,
        name: "loop_cut",
        params: &[Param::with(
            "count",
            Kind::Int,
            Default::Int(1),
            "number of cuts at equal distances",
        )],
        options: Options {
            list: None,
            groups: &[&[Param::optional(
                "at",
                Kind::Nums,
                "positions of the cuts instead, from 0 to 1 in the direction of +X, +Y or +Z",
            )]],
        },
        returns: "selection",
        doc: "Cuts across the edges and on through the rows of quads next to them, usually once \
              around the object. Returns the new edges.",
        example: r#"local post = box("post", {0.1, 1, 0.1})
post:edges({near = {0.05, 0, 0.05}}):loop_cut({at = {0.1, 0.9}})
post:faces("side", {y = {-0.4, 0.4}}):extrude(-0.02)"#,
        run: |call| {
            let count: u32 = call.args.get("count")?;
            let even = || {
                (1..=count)
                    .map(|i| f64::from(i) / (f64::from(count) + 1.0))
                    .collect()
            };
            let at: Vec<f64> = match call.args.opt("at")? {
                Some(at) => at,
                None if (1..=MAX_CUTS).contains(&count) => even(),
                None => return Err(Fail(format!("'count' must be from 1 to {MAX_CUTS}"))),
            };
            select(call, |mesh, edges| mesh.loop_cut(edges, &at))
        },
    },
    Func {
        on: On::Selection,
        name: "cut",
        params: PLANE,
        options: Options::NONE,
        returns: "selection",
        doc: "Cuts the faces where they cross a plane. Returns the edges on the plane.",
        example: r#"local wall = box("wall", {4, 2.5, 0.2})
wall:faces("front"):cut({0, 0.3, 0}, {0, 1, 0}):tag("line")"#,
        run: |call| {
            let (point, normal) = (call.args.get("point")?, call.args.get("normal")?);
            select(call, |mesh, faces| {
                let cut = mesh.plane_cut(faces, point, normal, Keep::Both, false)?;
                Ok(cut.edges)
            })
        },
    },
    Func {
        on: On::Object,
        name: "cut",
        params: PLANE,
        options: Options {
            list: None,
            groups: &[&[
                Param::with(
                    "keep",
                    Kind::Choice(&["both", "front", "back"]),
                    Default::Text("both"),
                    "what remains, the normal points to the front",
                ),
                Param::with(
                    "fill",
                    Kind::Bool,
                    Default::Bool(true),
                    "whether to close the cut if only one side remains",
                ),
            ]],
        },
        returns: "edges, fill",
        doc: "Cuts the whole object along a plane, and removes one side if wanted. The cut is \
              closed by faces with the tag fill. Returns the edges on the plane and these faces.",
        example: r#"local ball = sphere("bowl", {r = 0.2})
local rim, top = ball:cut({0, 0, 0}, {0, 1, 0}, {keep = "back"})
top:inset(0.02):extrude(-0.1)"#,
        run: |call| {
            let object = call.object()?;
            let (point, normal) = (call.args.get("point")?, call.args.get("normal")?);
            let keep = match call.args.get::<String>("keep")?.as_str() {
                "front" => Keep::Front,
                "back" => Keep::Back,
                _ => Keep::Both,
            };
            let fill = call.args.get("fill")?;
            let world = call.state.scene.world(object)?;
            let mesh = call.state.scene.mesh_mut(object)?;
            let all = mesh.select_all(Element::Face);
            let cut = mesh.edit_in(&world, |mesh| {
                mesh.plane_cut(&all, point, normal, keep, fill)
            })?;
            let parts = [cut.edges, cut.caps];
            let parts = parts.map(|selection| Ret::Selection(Selected { object, selection }));
            Ok(Ret::Several(parts.into()))
        },
    },
    Func {
        on: On::Selection,
        name: "split",
        params: &[],
        options: Options::NONE,
        returns: "selection",
        doc: "Cuts the mesh open along edges, or separates faces from the others, without moving \
              anything. Returns the same selection.",
        example: r#"local chest = box("chest", 1)
chest:faces("top"):split():move({0, 0.2, 0})"#,
        run: |call| {
            select(call, |mesh, selection| {
                mesh.split(selection)?;
                Ok(selection.clone())
            })
        },
    },
    Func {
        on: On::Selection,
        name: "triangulate",
        params: &[],
        options: Options::NONE,
        returns: "selection",
        doc: "Splits the faces into triangles and returns them.",
        example: r#"cylinder("can", {r = 0.1, h = 0.2}):faces("top"):triangulate()"#,
        run: |call| select(call, Mesh::split_into_triangles),
    },
    Func {
        on: On::Selection,
        name: "to_quads",
        params: &[Param::with(
            "angle",
            Kind::Num,
            Default::Num(40.0),
            "largest angle between two triangles in degrees",
        )],
        options: Options::NONE,
        returns: "selection",
        doc: "Joins pairs of triangles with the same tags to quads, for example after an import. \
              Returns the resulting faces.",
        example: r#"local crate = box("crate", 1)
crate:faces():triangulate():to_quads()"#,
        run: |call| {
            let angle = call.args.get("angle")?;
            select(call, |mesh, faces| mesh.join_triangles(faces, angle))
        },
    },
    Func {
        on: On::Selection,
        name: "move",
        params: &[Param::required(
            "by",
            Kind::Vec3,
            "distance along each axis of the scene",
        )],
        options: FALLOFF,
        returns: "selection",
        doc: "Moves the selected part. The faces around it stretch, use extrude to add new ones.",
        example: r#"local roof = box("roof", {4, 1, 6, seg = {2, 1, 1}})
roof:edges({near = {0, 0.5, 0}}):move({0, 1.5, 0})
local ground = grid("ground", {10, 10, seg = 40})
ground:verts({near = {2, 0, 1}}):move({0, 1, 0}, {falloff = 3})"#,
        run: |call| {
            let by = call.args.get("by")?;
            move_by(call, |_| Motion::Move(by))
        },
    },
    Func {
        on: On::Selection,
        name: "rotate",
        params: &[
            Param::required("degrees", Kind::Vec3, "degrees around X, then Y, then Z"),
            AROUND,
        ],
        options: FALLOFF,
        returns: "selection",
        doc: "Turns the selected part around the axes of the scene.",
        example: r#"local chest = box("chest", 1)
chest:faces("top"):rotate({0, 0, 10})"#,
        run: |call| {
            let turn = rotation(call.args.get("degrees")?);
            move_by(call, |around| Motion::Rotate { turn, around })
        },
    },
    Func {
        on: On::Selection,
        name: "scale",
        params: &[
            Param::required("factor", Kind::Size3, "factor for each axis or for all"),
            AROUND,
        ],
        options: FALLOFF,
        returns: "selection",
        doc: "Scales the selected part along the axes of the scene. A factor of 0 makes it flat.",
        example: r#"local vase = cylinder("vase", {r = 0.1, h = 0.4, seg = 24, hseg = 8})
vase:edges({y = {0.09, 0.11}}):scale({0.5, 1, 0.5}, {falloff = 0.15})
local rock = sphere("rock", {r = 0.5, at = {1, 0, 0}})
rock:verts({y = {-0.5, -0.3}}):scale({1, 0, 1})"#,
        run: |call| {
            let factor = call.args.get("factor")?;
            move_by(call, |around| Motion::Scale { factor, around })
        },
    },
    Func {
        on: On::Object,
        name: "bend",
        params: &[Param::required(
            "degrees",
            Kind::Num,
            "angle between both ends",
        )],
        options: Options {
            list: None,
            groups: &[
                &[
                    Param::optional(
                        "toward",
                        Kind::Vec3,
                        "own direction to which the upper end goes, +X if missing, +Y for the axis x",
                    ),
                    Param::with(
                        "center",
                        Kind::Bool,
                        Default::Bool(false),
                        "keep the middle in place instead of the lower end, so that both ends move",
                    ),
                ],
                ALONG,
            ],
        },
        returns: "object",
        doc: "Bends the object along one of its own axes. It needs enough edges across to become \
              round.",
        example: r#"local pipe = cylinder("pipe", {r = 0.05, h = 1, seg = 16, hseg = 12})
pipe:bend(90)
box("arch", {0.2, 3, 0.4, seg = {1, 24, 1}}):bend(180, {toward = {0, 0, 1}})"#,
        run: |call| {
            let angle = call.args.get("degrees")?;
            let toward = call.args.opt("toward")?;
            let is_centered = call.args.get("center")?;
            deform(call, "bend", |axis| Deform::Bend {
                angle,
                toward: toward.unwrap_or(if axis == DVec3::X { DVec3::Y } else { DVec3::X }),
                is_centered,
            })
        },
    },
    Func {
        on: On::Object,
        name: "twist",
        params: &[Param::required(
            "degrees",
            Kind::Num,
            "angle between both ends",
        )],
        options: Options {
            list: None,
            groups: &[ALONG],
        },
        returns: "object",
        doc: "Turns the upper end of the object around one of its own axes. It needs enough \
              edges across to become round.",
        example: r#"box("bar", {0.05, 1, 0.05, seg = {1, 30, 1}}):twist(360, {range = {0.2, 0.8}})"#,
        run: |call| {
            let angle = call.args.get("degrees")?;
            deform(call, "twist", |_| Deform::Twist(angle))
        },
    },
    Func {
        on: On::Object,
        name: "taper",
        params: &[Param::required(
            "factor",
            Kind::Num,
            "size of the upper end compared with now",
        )],
        options: Options {
            list: None,
            groups: &[ALONG],
        },
        returns: "object",
        doc: "Makes the object thinner or thicker towards the upper end of one of its own axes.",
        example: r#"box("leg", {0.06, 0.7, 0.06}):rotate({180, 0, 0}):taper(0.6)"#,
        run: |call| {
            let factor = call.args.get("factor")?;
            deform(call, "", |_| Deform::Taper(factor))
        },
    },
];

/// Edits the mesh of the selection in scene coordinates.
fn edit<R>(
    call: &mut Call,
    operation: impl FnOnce(&mut Mesh, &Selection) -> Result<R, EditError>,
) -> Result<(NodeId, R), Fail> {
    let selected = call.selected()?.clone();
    let world = call.state.scene.world(selected.object)?;
    let mesh = call.state.scene.mesh_mut(selected.object)?;
    if mesh.count(&selected.selection)? == 0 {
        return Err(Fail::new("the selection is empty"));
    }
    let result = mesh.edit_in(&world, |mesh| operation(mesh, &selected.selection))?;
    Ok((selected.object, result))
}

/// Edits the mesh and returns a part of it.
fn select(
    call: &mut Call,
    operation: impl FnOnce(&mut Mesh, &Selection) -> Result<Selection, EditError>,
) -> Result<Ret, Fail> {
    let (object, selection) = edit(call, operation)?;
    Ok(Ret::Selection(Selected { object, selection }))
}

fn raise(
    call: &mut Call,
    operation: impl FnOnce(&mut Mesh, &Selection) -> Result<Raised, EditError>,
) -> Result<Ret, Fail> {
    let (object, raised) = edit(call, operation)?;
    let parts = [raised.caps, raised.walls];
    let parts = parts.map(|selection| Ret::Selection(Selected { object, selection }));
    Ok(Ret::Several(parts.into()))
}

/// Moves the selected part. The motion gets the point that stays where it is.
fn move_by(call: &mut Call, motion: impl FnOnce(DVec3) -> Motion) -> Result<Ret, Fail> {
    let around = call.args.opt("around");
    let falloff = call.args.get("falloff")?;
    select(call, |mesh, selection| {
        let around = match around {
            Ok(Some(around)) => around,
            _ => {
                let measured = mesh.measure(selection, &DAffine3::IDENTITY)?;
                measured.map_or(DVec3::ZERO, |measured| measured.center)
            }
        };
        mesh.move_by(selection, motion(around), falloff)?;
        Ok(selection.clone())
    })
}

/// Deforms an object along one of its own axes. The name is for a warning if the object has
/// too few vertices for a round shape.
fn deform(call: &mut Call, name: &str, shape: impl FnOnce(DVec3) -> Deform) -> Result<Ret, Fail> {
    let object = call.object()?;
    let axis = match call.args.get::<String>("axis")?.as_str() {
        "x" => DVec3::X,
        "z" => DVec3::Z,
        _ => DVec3::Y,
    };
    let range = call.args.opt::<DVec2>("range")?;
    let range = range.map_or([0.0, 1.0], |range| range.to_array());
    // The own axes, but the size in the scene
    let world = call.state.scene.world(object)?;
    let size = world.to_scale_rotation_translation().0;
    let mesh = call.state.scene.mesh_mut(object)?;
    let is_round = name.is_empty() || mesh.has_sections(axis);
    mesh.edit_in(&DAffine3::from_scale(size), |mesh| {
        mesh.deform(axis, range, shape(axis))
    })?;
    if !is_round {
        let object = call.state.scene.node(object)?.name();
        let warning = format!(
            "{name}: {object} has no edges between both ends and stays angular, add some with \
             seg, hseg or loop_cut first"
        );
        call.state.warnings.push(warning);
    }
    Ok(Ret::Object(object))
}
