//! Functions that create objects.

use crate::call::{Call, Fail, Ret};
use crate::registry::{Default, Func, Kind, On, Options, Param, Topic};
use clai_mesh::glam::{DAffine3, DQuat, DVec3, EulerRot};
use clai_mesh::primitives;
use clai_mesh::{Mesh, Polygons};
use clai_scene::{NodeId, Transform};
use std::sync::Arc;

pub const TOPIC: Topic = Topic {
    name: "shapes",
    doc: "Create objects. The first value is a name that no other object has.",
    is_special: false,
    funcs: FUNCS,
};

pub const NAME: Param = Param::required("name", Kind::Text, "unique name of the object");

pub const PLACE: &[Param] = &[
    Param::with(
        "at",
        Kind::Vec3,
        Default::Zero3,
        "position, relative to the parent",
    ),
    Param::with(
        "rot",
        Kind::Vec3,
        Default::Zero3,
        "degrees around X, then Y, then Z",
    ),
    Param::optional("parent", Kind::Object, "object this one moves with"),
];

pub const ANCHOR: &[Param] = &[Param::with(
    "anchor",
    Kind::Choice(&["center", "bottom", "top"]),
    Default::Text("center"),
    "part of the shape that is placed at the position",
)];

pub const CAPS: Param = Param::with(
    "caps",
    Kind::Bool,
    Default::Bool(true),
    "whether the ends are closed",
);
pub const SEG: Param = Param::with(
    "seg",
    Kind::Int,
    Default::Int(32),
    "number of segments around the axis",
);
const HSEG: Param = Param::with(
    "hseg",
    Kind::Int,
    Default::Int(1),
    "number of segments along the height",
);

const FUNCS: &[Func] = &[
    Func {
        on: On::Global,
        name: "box",
        params: &[NAME],
        options: Options {
            list: Some("size"),
            groups: &[
                &[
                    Param::required("size", Kind::Size3, "width, height and depth"),
                    Param::with(
                        "seg",
                        Kind::Ints3,
                        Default::Int(1),
                        "number of segments along each axis",
                    ),
                ],
                PLACE,
                ANCHOR,
            ],
        },
        returns: "object",
        doc: "Creates a box with the face tags right (+X), left, top, bottom, front (+Z), back, and \
              side for all but top and bottom.",
        example: r#"box("crate", {1, 0.6, 0.6, seg = {4, 2, 2}, anchor = "bottom"})"#,
        run: |call| {
            let mesh = primitives::cuboid(call.args.get("size")?, call.args.get("seg")?);
            add_shape(call, mesh)
        },
    },
    Func {
        on: On::Global,
        name: "plane",
        params: &[NAME],
        options: Options {
            list: Some("size"),
            groups: &[
                &[Param::required("size", Kind::Size2, "width and depth")],
                PLACE,
            ],
        },
        returns: "object",
        doc: "Creates a flat rectangle with one face that looks up. Its tag is top, those of the \
              edges are front, back, right and left.",
        example: r#"plane("floor", {4, 3})"#,
        run: |call| {
            let mesh = primitives::grid(call.args.get("size")?, [1, 1]);
            add_shape(call, mesh)
        },
    },
    Func {
        on: On::Global,
        name: "grid",
        params: &[NAME],
        options: Options {
            list: Some("size"),
            groups: &[
                &[
                    Param::required("size", Kind::Size2, "width and depth"),
                    Param::required("seg", Kind::Ints2, "number of faces along each side"),
                ],
                PLACE,
            ],
        },
        returns: "object",
        doc: "Creates a flat rectangle that is divided into faces. Tags are the same as for plane.",
        example: r#"grid("ground", {10, 10, seg = 20})"#,
        run: |call| {
            let mesh = primitives::grid(call.args.get("size")?, call.args.get("seg")?);
            add_shape(call, mesh)
        },
    },
    Func {
        on: On::Global,
        name: "cylinder",
        params: &[NAME],
        options: Options {
            list: None,
            groups: &[
                &[
                    Param::required("r", Kind::Num, "radius"),
                    Param::required("h", Kind::Num, "height"),
                    SEG,
                    HSEG,
                    CAPS,
                ],
                PLACE,
                ANCHOR,
            ],
        },
        returns: "object",
        doc: "Creates a cylinder along Y with the face tags side, top and bottom.",
        example: r#"cylinder("wheel", {r = 0.3, h = 0.1, rot = {0, 0, 90}})"#,
        run: |call| {
            let mesh = primitives::cylinder(
                call.args.get("r")?,
                call.args.get("h")?,
                call.args.get("seg")?,
                call.args.get("hseg")?,
                call.args.get("caps")?,
            );
            add_shape(call, mesh)
        },
    },
    Func {
        on: On::Global,
        name: "cone",
        params: &[NAME],
        options: Options {
            list: None,
            groups: &[
                &[
                    Param::required("r", Kind::Num, "radius at the bottom"),
                    Param::with("r2", Kind::Num, Default::Num(0.0), "radius at the top"),
                    Param::required("h", Kind::Num, "height"),
                    SEG,
                    HSEG,
                    CAPS,
                ],
                PLACE,
                ANCHOR,
            ],
        },
        returns: "object",
        doc: "Creates a cone or truncated cone along Y with the face tags side, top and bottom.",
        example: r#"cone("lampshade", {r = 0.2, r2 = 0.12, h = 0.2, caps = false})"#,
        run: |call| {
            let mesh = primitives::cone(
                [call.args.get("r")?, call.args.get("r2")?],
                call.args.get("h")?,
                call.args.get("seg")?,
                call.args.get("hseg")?,
                call.args.get("caps")?,
            );
            add_shape(call, mesh)
        },
    },
    Func {
        on: On::Global,
        name: "sphere",
        params: &[NAME],
        options: Options {
            list: None,
            groups: &[
                &[
                    Param::required("r", Kind::Num, "radius"),
                    SEG,
                    Param::with(
                        "rings",
                        Kind::Int,
                        Default::Int(16),
                        "number of segments from pole to pole",
                    ),
                ],
                PLACE,
                ANCHOR,
            ],
        },
        returns: "object",
        doc: "Creates a sphere around the Y axis with the face tags upper, lower, and top and \
              bottom at the poles.",
        example: r#"sphere("ball", {r = 0.11, at = {0, 0.11, 0}})"#,
        run: |call| {
            let mesh = primitives::sphere(
                call.args.get("r")?,
                call.args.get("seg")?,
                call.args.get("rings")?,
            );
            add_shape(call, mesh)
        },
    },
    Func {
        on: On::Global,
        name: "torus",
        params: &[NAME],
        options: Options {
            list: None,
            groups: &[
                &[
                    Param::required("r", Kind::Num, "radius to the middle of the tube"),
                    Param::required("tube", Kind::Num, "radius of the tube"),
                    Param::with(
                        "seg",
                        Kind::Int,
                        Default::Int(48),
                        "number of segments around the axis",
                    ),
                    Param::with(
                        "tseg",
                        Kind::Int,
                        Default::Int(16),
                        "number of segments around the tube",
                    ),
                ],
                PLACE,
                ANCHOR,
            ],
        },
        returns: "object",
        doc: "Creates a ring around the Y axis with the face tags outer, inner, upper and lower.",
        example: r#"torus("tyre", {r = 0.3, tube = 0.08, rot = {90, 0, 0}})"#,
        run: |call| {
            let mesh = primitives::torus(
                call.args.get("r")?,
                call.args.get("tube")?,
                call.args.get("seg")?,
                call.args.get("tseg")?,
            );
            add_shape(call, mesh)
        },
    },
    Func {
        on: On::Global,
        name: "prism",
        params: &[NAME],
        options: Options {
            list: None,
            groups: &[
                &[
                    Param::required("n", Kind::Int, "number of sides"),
                    Param::required("r", Kind::Num, "distance of the corners from the axis"),
                    Param::required("h", Kind::Num, "height"),
                    CAPS,
                ],
                PLACE,
                ANCHOR,
            ],
        },
        returns: "object",
        doc: "Creates a regular prism along Y, for example a hexagonal nut, with the face tags top, \
              bottom, side, and side1, side2 and so on, from the front side towards +X.",
        example: r#"prism("nut", {n = 6, r = 0.01, h = 0.008})"#,
        run: |call| {
            let mesh = primitives::prism(
                call.args.get("n")?,
                call.args.get("r")?,
                call.args.get("h")?,
                call.args.get("caps")?,
            );
            add_shape(call, mesh)
        },
    },
    Func {
        on: On::Global,
        name: "mesh",
        params: &[NAME],
        options: Options {
            list: None,
            groups: &[
                &[
                    Param::required("verts", Kind::Points, "the points"),
                    Param::required(
                        "faces",
                        Kind::Corners,
                        "for each face the numbers of its points, starting at 1, \
                         counter-clockwise as seen from outside",
                    ),
                ],
                PLACE,
            ],
        },
        returns: "object",
        doc: "Creates an object from points and faces. Places where more than two faces meet at \
              an edge are cut open.",
        example: r#"mesh("wedge", {
  verts = {{0, 0, 0}, {1, 0, 0}, {0, 1, 0}, {0, 0, 1}, {1, 0, 1}, {0, 1, 1}},
  faces = {{4, 5, 6}, {1, 3, 2}, {1, 2, 5, 4}, {2, 3, 6, 5}, {3, 1, 4, 6}},
})"#,
        run: |call| {
            let mut polygons = Polygons::default();
            polygons.points = call.args.get("verts")?;
            let faces: Vec<Vec<u32>> = call.args.get("faces")?;
            let count = polygons.points.len();
            for (i, face) in faces.into_iter().enumerate() {
                if let Some(wrong) = face.iter().find(|&&p| p == 0 || p as usize > count) {
                    let face = i + 1;
                    return Err(Fail(format!(
                        "face {face} uses point {wrong}, but the points are numbered 1 to {count}"
                    )));
                }
                polygons.face(face.into_iter().map(|p| p - 1));
            }
            let mesh = Mesh::from_polygons(&polygons)?.mesh;
            if mesh.face_count() == 0 {
                return Err(Fail::new("no face has three different points"));
            }
            add(call, Some(mesh))
        },
    },
    Func {
        on: On::Global,
        name: "group",
        params: &[
            NAME,
            Param::optional("objects", Kind::Objects, "objects to put into the group"),
        ],
        options: Options {
            list: None,
            groups: &[PLACE],
        },
        returns: "object",
        doc: "Creates an object without a mesh that other objects move with. The objects keep \
              their place in the scene.",
        example: r#"local a = box("seat", {0.4, 0.05, 0.4, at = {0, 0.45, 0}})
local b = box("back", {0.4, 0.5, 0.05, at = {0, 0.7, -0.2}})
group("chair", {a, b}):move({2, 0, 0})"#,
        run: |call| {
            let objects: Vec<NodeId> = call.args.opt("objects")?.unwrap_or_default();
            let group = add(call, None)?;
            if let Ret::Object(id) = group {
                for object in objects {
                    call.state.scene.set_parent(object, Some(id))?;
                }
            }
            Ok(group)
        },
    },
];

/// Creates an object in the place that the options say.
pub fn add_shape<E: std::error::Error>(
    call: &mut Call,
    mesh: Result<Mesh, E>,
) -> Result<Ret, Fail> {
    let mut mesh = mesh?;
    let anchor: Option<String> = call.args.opt("anchor")?;
    if let Some(bounds) = mesh.bounds() {
        let up = match anchor.as_deref() {
            Some("bottom") => -bounds.min.y,
            Some("top") => -bounds.max.y,
            _ => 0.0,
        };
        if up != 0.0 {
            mesh.transform(&DAffine3::from_translation(DVec3::Y * up));
        }
    }
    add(call, Some(mesh))
}

pub fn add(call: &mut Call, mesh: Option<Mesh>) -> Result<Ret, Fail> {
    let name: String = call.args.get("name")?;
    let transform = Transform {
        translation: call.args.get("at")?,
        rotation: rotation(call.args.get("rot")?),
        ..Transform::IDENTITY
    };
    let scene = &mut call.state.scene;
    let id = scene.add(&name, mesh.map(Arc::new))?;
    scene.attach(id, call.args.opt("parent")?, transform)?;
    Ok(Ret::Object(id))
}

/// Creates an object without a mesh at the origin.
pub fn add_group(call: &mut Call) -> Result<NodeId, Fail> {
    let name: String = call.args.get("name")?;
    Ok(call.state.scene.add(&name, None)?)
}

/// From degrees around the fixed axes X, then Y, then Z.
pub fn rotation(degrees: DVec3) -> DQuat {
    let [x, y, z] = degrees.to_array().map(f64::to_radians);
    DQuat::from_euler(EulerRot::ZYX, z, y, x)
}

/// The opposite of [`rotation`].
pub fn degrees(rotation: DQuat) -> DVec3 {
    let (z, y, x) = rotation.to_euler(EulerRot::ZYX);
    DVec3::new(x, y, z).map(f64::to_degrees)
}
