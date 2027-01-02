//! Functions for the whole scene.

use crate::args;
use crate::call::Ret;
use crate::registry::{Default, Func, Kind, On, Options, Param, Topic};
use clai_mesh::glam::DVec3;

pub const TOPIC: Topic = Topic {
    name: "scene",
    doc: "Find existing objects.",
    is_special: false,
    example: "",
    funcs: FUNCS,
};

const FUNCS: &[Func] = &[
    Func {
        on: On::Global,
        name: "get",
        params: &[Param::required("name", Kind::Text, "name of the object")],
        options: Options::NONE,
        returns: "object",
        doc: "Returns the object with this name. It is an error if there is none.",
        example: r#"box("crate", 1)
get("crate"):move({0, 1, 0})"#,
        run: |call| {
            let name: String = call.args.get("name")?;
            args::find(&name, &call.state.scene).map(Ret::Object)
        },
    },
    Func {
        on: On::Global,
        name: "find",
        params: &[Param::with(
            "pattern",
            Kind::Text,
            Default::Text("*"),
            "name in which * stands for any characters",
        )],
        options: Options::NONE,
        returns: "list of objects",
        doc: "Returns all objects whose name matches, in the order of creation.",
        example: r#"for i = 1, 3 do box("step" .. i, 1) end
for i, step in find("step*") do step:move({i, 0, 0}) end"#,
        run: |call| {
            let pattern: String = call.args.get("pattern")?;
            Ok(Ret::objects(call.state.scene.matching(&pattern)))
        },
    },
    Func {
        on: On::Global,
        name: "vec",
        params: &[
            Param::required("x", Kind::Num, "to the right"),
            Param::required("y", Kind::Num, "up"),
            Param::required("z", Kind::Num, "to the front"),
        ],
        options: Options::NONE,
        returns: "vector",
        doc: "Creates a vector for calculations. It has the fields x, y and z.",
        example: r#"local middle = (vec(0, 0, 0) + vec(1, 2, 3)) / 2
print(middle.y)"#,
        run: |call| {
            let args = &call.args;
            Ok(Ret::Vec3(DVec3::new(
                args.get("x")?,
                args.get("y")?,
                args.get("z")?,
            )))
        },
    },
];
