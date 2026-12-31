//! Functions that change the shape of the selected part of a mesh.

use crate::call::{Call, Fail, Ret, Selected};
use crate::registry::{Default, Func, Kind, On, Options, Param, Topic};
use clai_mesh::glam::DVec3;
use clai_mesh::{Direction, EditError, Mesh, Path, Raised, Selection};
use clai_scene::NodeId;

pub const TOPIC: Topic = Topic {
    name: "edit",
    doc: "Change the shape of selected parts. Lengths and directions are in scene coordinates. \
          Selections stay valid after an edit, and parts of a face keep its tags.",
    funcs: FUNCS,
};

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
        options: Options::NONE,
        returns: "selection",
        doc: "Connects two holes with new faces, tagged bridge. For edges, select the borders of \
              both holes. Two groups of faces are removed first, which cuts a tunnel or joins two \
              parts. Returns the new faces.",
        example: r#"local frame = box("frame", {1, 1, 0.1})
frame:faces("front | back"):inset(0.1):bridge()"#,
        run: |call| select(call, Mesh::bridge),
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
