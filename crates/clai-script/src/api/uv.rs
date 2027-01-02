//! Functions for texture coordinates.

use super::edit::{edit, select};
use crate::call::{Args, Call, Fail, Ret, This};
use crate::registry::{Default, Func, Kind, On, Options, Param, Topic};
use clai_mesh::glam::{DAffine3, DVec2};
use clai_mesh::{EditError, Element, Mesh, Seam, Selection};
use clai_scene::NodeId;
use clai_uv::{Adjust, Image, Packing, Projection, Shape, Stack};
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
        IMAGE,
        PADDING,
    ]],
};

const IMAGE: Param = Param::with(
    "image",
    Kind::Int,
    Default::Int(1024),
    "width and height of the image in pixels",
);

const PADDING: Param = Param::with(
    "padding",
    Kind::Num,
    Default::Num(4.0),
    "space between islands in pixels, so that colours do not run into each other",
);

const PACK: Options = Options {
    list: None,
    groups: &[&[
        Param::optional(
            "image",
            Kind::Int,
            "width and height of the image in pixels, 1024 if missing, or as small as the \
             density allows",
        ),
        Param::optional(
            "density",
            Kind::Num,
            "pixels for each metre, as many as fit if missing. Games often use 512 for props \
             and 1024 for what is seen closely",
        ),
        PADDING,
        Param::with(
            "rotate",
            Kind::Bool,
            Default::Bool(true),
            "turns islands by 90 degrees if it saves space. Not for textures with a direction, \
             such as wood",
        ),
        Param::with(
            "by",
            Kind::Choice(&["all", "object", "material"]),
            Default::Text("all"),
            "what gets an image of its own: everything together, each of the given objects with \
             all below it, or each tag that starts with mat.",
        ),
        Param::with(
            "stack",
            Kind::Choice(&["none", "equal", "mirrored"]),
            Default::Text("none"),
            "islands with the same form share their pixels, which leaves more for all. With \
             mirrored also left and right sides, but then text on them is mirrored too",
        ),
        Param::with(
            "even",
            Kind::Bool,
            Default::Bool(true),
            "whether everywhere is the same density. Without it, islands of an object keep their \
             relative size, as set by adjust_uv",
        ),
    ]],
};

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
        name: "adjust_uv",
        params: &[],
        options: Options {
            list: None,
            groups: &[&[
                Param::optional(
                    "move",
                    Kind::Flat,
                    "way to the right and up, where 1 is the whole image",
                ),
                Param::optional(
                    "scale",
                    Kind::FlatSize,
                    "size in the image compared with before. With 2, a texture that repeats is \
                     half as large on the model",
                ),
                Param::with(
                    "turn",
                    Kind::Num,
                    Default::Num(0.0),
                    "degrees to the left around their middle",
                ),
            ]],
        },
        returns: "selection",
        doc: "Moves, scales and turns the place of faces in the image. Use it to shift a texture \
              that repeats, or to give important faces more pixels before pack with even = \
              false.",
        example: r#"local wall = box("wall", {3, 2.5, 0.2}):project("box", {size = 1})
-- The bricks start with half a stone
wall:faces("front"):adjust_uv({move = {0.125, 0}})
local radio = box("radio", {0.3, 0.2, 0.1, at = {0, 2, 0}}):unwrap()
radio:faces("front"):adjust_uv({scale = 2})
pack(radio, {even = false})"#,
        run: |call| {
            let args = &call.args;
            let change = Adjust {
                scale: args.opt("scale")?.unwrap_or(DVec2::ONE),
                turn: args.get("turn")?,
                shift: args.opt("move")?.unwrap_or(DVec2::ZERO),
            };
            select(call, |mesh, faces| {
                clai_uv::adjust(mesh, faces, &change)?;
                Ok(faces.clone())
            })
        },
    },
    Func {
        on: On::Global,
        name: "pack",
        params: &[Param::required(
            "objects",
            Kind::Objects,
            "objects with everything below them",
        )],
        options: PACK,
        returns: "{images, islands, stacked, image, used, density}",
        doc: "Lets objects share one image, so that an engine draws them at once. Everywhere is \
              the same number of pixels for each metre. What has no texture coordinates is \
              unwrapped first. Returns the size of the image, its used part, of which 0.8 is \
              good, and the pixels for each metre. If there are several images, these are the \
              largest size and the lowest other values.",
        example: r#"local barrel = cylinder("barrel", {r = 0.3, h = 0.9, seg = 32})
local crate = box("crate", {0.6, 0.6, 0.6, at = {1, 0, 0}})
print(pack({barrel, crate}, {image = 2048}))
-- All sides of the crate show the same boards
print(pack({barrel, crate}, {density = 512, stack = "equal"}))"#,
        run: pack,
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
        size: args.opt("size")?,
        packing: Packing {
            image: args.opt("image")?,
            padding: args.get("padding")?,
            ..Packing::default()
        },
    })
}

/// Lets objects share images.
fn pack(call: &mut Call) -> Result<Ret, Fail> {
    let args = &call.args;
    let packing = Packing {
        image: args.opt("image")?,
        padding: args.get("padding")?,
        rotate: args.get("rotate")?,
        density: args.opt("density")?,
        even: args.get("even")?,
        stack: match args.get::<String>("stack")?.as_str() {
            "equal" => Stack::Equal,
            "mirrored" => Stack::Mirrored,
            _ => Stack::None,
        },
    };
    let by: String = args.get("by")?;
    let objects: Vec<NodeId> = args.get("objects")?;
    let scene = &mut call.state.scene;
    let mut done: HashSet<NodeId> = HashSet::new();
    let (mut places, mut meshes, mut owners) = (Vec::new(), Vec::new(), Vec::new());
    for (owner, object) in objects.into_iter().enumerate() {
        for id in scene.subtree(object)? {
            let node = scene.node(id)?;
            let Some(mesh) = node.mesh().filter(|mesh| mesh.face_count() > 0) else {
                continue;
            };
            if !done.insert(id) {
                continue;
            }
            let world: DAffine3 = scene.world(id)?;
            let mut mesh = Mesh::clone(mesh);
            mesh.transform(&world);
            // They share their mesh
            done.extend(scene.instances(id)?);
            if mesh.uvs().is_none() {
                let faces = mesh.select_all(Element::Face);
                clai_uv::unwrap(&mut mesh, &faces, &clai_uv::Options::default())?;
            }
            places.push((id, world));
            meshes.push(mesh);
            owners.push(owner);
        }
    }
    if places.is_empty() {
        return Err(Fail::new("the objects have no faces"));
    }
    let image_of: Vec<Vec<usize>> = match by.as_str() {
        "material" => {
            let mut names: Vec<Option<String>> = Vec::new();
            let meshes = meshes.iter();
            let images = meshes.map(|mesh| {
                let mut images = Vec::new();
                for f in mesh.faces() {
                    let name = clai_io::material(mesh, f);
                    let known = names.iter().position(|other| other.as_deref() == name);
                    images.resize(f.index() + 1, 0);
                    images[f.index()] = known.unwrap_or_else(|| {
                        names.push(name.map(str::to_owned));
                        names.len() - 1
                    });
                }
                images
            });
            images.collect()
        }
        _ => Vec::new(),
    };
    let images = clai_uv::pack(
        &mut meshes,
        |mesh, f| match by.as_str() {
            "all" => 0,
            "object" => owners[mesh],
            _ => image_of[mesh][f.index()],
        },
        &packing,
    )?;
    for ((id, world), packed) in places.into_iter().zip(&meshes) {
        if let Some(uvs) = packed.uvs() {
            // A mirrored object has its corners in the same order only in the scene
            let mut mesh = scene.mesh_mut(id)?;
            mesh.edit_in(&world, |mesh| mesh.set_uvs(uvs))?;
        }
    }
    Ok(describe(&images.into_values().collect::<Vec<_>>()))
}

/// What the images have in common, for a script.
fn describe(images: &[Image]) -> Ret {
    let least = |value: fn(&Image) -> f64| images.iter().map(value).fold(f64::INFINITY, f64::min);
    let sum = |value: fn(&Image) -> usize| Ret::count(images.iter().map(value).sum());
    let largest = images.iter().map(|image| image.size).max().unwrap_or(0);
    let fields = [
        ("images", Ret::count(images.len())),
        ("islands", sum(|image| image.islands)),
        ("stacked", sum(|image| image.stacked)),
        ("image", Ret::count(largest as usize)),
        ("used", Ret::Num(least(|image| image.used))),
        ("density", Ret::Num(least(|image| image.density))),
    ];
    Ret::Fields(fields.map(|(name, v)| (name.to_owned(), v)).into())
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
