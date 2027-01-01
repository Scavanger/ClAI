//! Functions that tidy up or convert a mesh without changing its shape.

use super::edit::select;
use crate::call::Ret;
use crate::registry::{Default, Func, Kind, On, Options, Param, Topic};
use clai_mesh::Mesh;

pub const TOPIC: Topic = Topic {
    name: "cleanup",
    doc: "Join vertices, separate parts, convert between triangles and quads, and move scale into the mesh.",
    is_special: true,
    funcs: FUNCS,
};

const FUNCS: &[Func] = &[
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
        on: On::Object,
        name: "apply",
        params: &[],
        options: Options::NONE,
        returns: "object",
        doc: "Moves rotation and scale into the mesh, so that the object has none. Nothing \
              changes its place.",
        example: r#"box("crate", 1):scale({2, 1, 1}):apply()"#,
        run: |call| {
            let id = call.object()?;
            call.state.scene.apply_transform(id)?;
            Ok(Ret::Object(id))
        },
    },
];
