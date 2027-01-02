//! Functions for texture coordinates.

use super::edit::{edit, select};
use crate::call::{Args, Call, Fail, Ret, This};
use crate::registry::{Default, Func, Kind, On, Options, Param, Topic};
use clai_mesh::glam::DAffine3;
use clai_mesh::{EditError, Element, Mesh, Seam, Selection};
use clai_scene::NodeId;
use clai_uv::{Projection, Shape};
use std::collections::HashSet;

pub const TOPIC: Topic = Topic {
    name: "uv",
    doc: "Lay the surface flat for a texture. Unwrap when the shape is done: later edits keep \
          the texture, but new faces only continue the one of their neighbours and may cover \
          other parts of the image. Check the result with the view mode checker, the squares \
          should be even.",
    is_special: true,
    example: r#"local crate = box("crate", {1, 0.6, 0.6, at = {0, 0.3, 0}})
crate:faces("front"):inset(0.08):extrude(-0.03):tag("panel")
crate:edges({sharp = 30}):bevel(0.01)
crate:unwrap()
-- A wall for bricks that repeat every metre
box("wall", {4, 2.5, 0.2, at = {0, 1.25, -2}}):project("box", {size = 1})"#,
    funcs: FUNCS,
};

const UNWRAP: Options = Options {
    list: None,
    groups: &[&[
        Param::optional(
            "size",
            Kind::Num,
            "length of one repetition of the texture in metres, for a texture that repeats. \
             Without it all islands are packed into one image without overlaps",
        ),
        Param::optional(
            "angle",
            Kind::Num,
            "cut at edges that bend more than this in degrees, instead of those that look hard",
        ),
        Param::with(
            "seams",
            Kind::Choice(&["auto", "only"]),
            Default::Text("auto"),
            "only cuts nothing but the edges that seam has marked",
        ),
        Param::with(
            "straighten",
            Kind::Bool,
            Default::Bool(true),
            "turns strips of quads, as on pipes, into rectangles",
        ),
        Param::with(
            "margin",
            Kind::Num,
            Default::Num(MARGIN),
            "space around each island as a part of the image",
        ),
    ]],
};

/// Four pixels in an image with a size of 1024.
const MARGIN: f64 = 0.004;

const SHAPE: &[Param] = &[Param::required(
    "shape",
    Kind::Choice(&["box", "plane", "cylinder", "sphere"]),
    "where the texture comes from. With box each face gets it from the side it looks to",
)];

const PROJECT: Options = Options {
    list: None,
    groups: &[&[
        Param::optional(
            "size",
            Kind::Num,
            "length of one repetition of the texture in metres. Without it the texture fits once",
        ),
        Param::optional(
            "axis",
            Kind::Vec3,
            "axis of a cylinder or sphere, or the direction that a plane looks to. Upwards or the \
             direction of the faces if missing",
        ),
    ]],
};

const FUNCS: &[Func] = &[
    Func {
        on: On::Object,
        name: "unwrap",
        params: &[],
        options: UNWRAP,
        returns: "object",
        doc: "Lays the surface flat with little distortion: cut at hard edges and behind round \
              bodies, and everything with the same scale. Cylinders and cones are unrolled \
              exactly. Of a group, each object gets its own image.",
        example: r#"cylinder("barrel", {r = 0.3, h = 0.9, seg = 32}):unwrap()
-- Boards with a wood texture that repeats every 2 metres
box("board", {2, 0.02, 0.1, at = {0, 1, 0}}):unwrap({size = 2})"#,
        run: |call| {
            let options = unwrap_options(&call.args)?;
            edit_all(call, |mesh, faces| {
                clai_uv::unwrap(mesh, faces, &options).map(drop)
            })
        },
    },
    Func {
        on: On::Selection,
        name: "unwrap",
        params: &[],
        options: UNWRAP,
        returns: "selection",
        doc: "Lays only these faces flat again. Without a size all islands are packed anew, and \
              the others keep their shape.",
        example: r#"local box1 = box("box1", 1):unwrap()
box1:faces("top"):extrude(0.5)
box1:faces("wall"):unwrap()"#,
        run: |call| {
            let options = unwrap_options(&call.args)?;
            select(call, |mesh, faces| {
                clai_uv::unwrap(mesh, faces, &options)?;
                Ok(faces.clone())
            })
        },
    },
    Func {
        on: On::Object,
        name: "project",
        params: SHAPE,
        options: PROJECT,
        returns: "object",
        doc: "Projects a texture onto the surface without cutting it apart, so sides may share \
              parts of the image. Best for textures that repeat: with a size, they continue from \
              one object to the next. Around a cylinder or sphere they fit a whole number of \
              times.",
        example: r#"box("floor", {6, 0.1, 4}):project("box", {size = 1})
sphere("globe", {r = 0.2, at = {0, 1, 0}}):project("sphere")"#,
        run: |call| {
            let projection = projection(&call.args)?;
            edit_all(call, |mesh, faces| {
                clai_uv::project(mesh, faces, &projection)
            })
        },
    },
    Func {
        on: On::Selection,
        name: "project",
        params: SHAPE,
        options: PROJECT,
        returns: "selection",
        doc: "Projects a texture onto the faces, for example a label or a screen.",
        example: r#"local can = cylinder("can", {r = 0.033, h = 0.12, seg = 32})
can:unwrap():faces("side"):project("cylinder")
local tv = box("tv", {1.2, 0.7, 0.05, at = {0, 1, 0}}):unwrap()
tv:faces("front"):inset(0.02):tag("screen"):project("plane")"#,
        run: |call| {
            let projection = projection(&call.args)?;
            select(call, |mesh, faces| {
                clai_uv::project(mesh, faces, &projection)?;
                Ok(faces.clone())
            })
        },
    },
    Func {
        on: On::Selection,
        name: "seam",
        params: &[Param::with(
            "kind",
            Kind::Choice(&["cut", "join", "auto"]),
            Default::Text("cut"),
            "join keeps both sides together, and auto lets unwrap decide again",
        )],
        options: Options::NONE,
        returns: "selection",
        doc: "Decides for edges, or for the outline of faces, whether unwrap cuts the texture \
              there.",
        example: r#"local pole = cylinder("pole", {r = 0.1, h = 2, seg = 16})
-- Cut on the right side instead of the back
pole:faces("side"):edges({near = {0.1, 0, 0}}):seam()
pole:unwrap()"#,
        run: |call| {
            let seam = match call.args.get::<String>("kind")?.as_str() {
                "cut" => Seam::Cut,
                "join" => Seam::Whole,
                _ => Seam::Auto,
            };
            edit(call, |mesh, selection| mesh.set_seam(selection, seam))?;
            match &call.this {
                This::Selection(selected) => Ok(Ret::Selection(selected.clone())),
                _ => Ok(Ret::Nothing),
            }
        },
    },
];

fn unwrap_options(args: &Args) -> Result<clai_uv::Options, Fail> {
    Ok(clai_uv::Options {
        angle: args.opt("angle")?,
        only_seams: args.get::<String>("seams")? == "only",
        straighten: args.get("straighten")?,
        margin: args.get("margin")?,
        size: args.opt("size")?,
    })
}

fn projection(args: &Args) -> Result<Projection, Fail> {
    let size: Option<f64> = args.opt("size")?;
    if size.is_some_and(|size| size <= 0.0) {
        return Err(Fail::new("the size must be larger than zero"));
    }
    Ok(Projection {
        shape: match args.get::<String>("shape")?.as_str() {
            "box" => Shape::Box,
            "plane" => Shape::Plane,
            "cylinder" => Shape::Cylinder,
            _ => Shape::Sphere,
        },
        axis: args.opt("axis")?,
        size,
    })
}

/// Changes all faces of an object, or of everything in a group, in the coordinates of the scene.
fn edit_all(
    call: &mut Call,
    operation: impl Fn(&mut Mesh, &Selection) -> Result<(), EditError>,
) -> Result<Ret, Fail> {
    let object = call.object()?;
    let scene = &mut call.state.scene;
    let mut done: HashSet<NodeId> = HashSet::new();
    for id in scene.subtree(object)? {
        if scene.node(id)?.mesh().is_none() || !done.insert(id) {
            continue;
        }
        // They share their mesh
        done.extend(scene.instances(id)?);
        let world: DAffine3 = scene.world(id)?;
        scene.mesh_mut(id)?.edit_in(&world, |mesh| {
            let faces = mesh.select_all(Element::Face);
            operation(mesh, &faces)
        })?;
    }
    if done.is_empty() {
        return Err(Fail::new("the group has no objects with faces"));
    }
    Ok(Ret::Object(object))
}
