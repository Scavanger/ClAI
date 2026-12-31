//! Functions of selections.

use super::bounds_fields;
use crate::call::{Call, Fail, Ret, Selected};
use crate::registry::{Func, Kind, On, Options, Param, Topic};
use clai_mesh::{Element, Measurement};

pub const TOPIC: Topic = Topic {
    name: "selection",
    doc: "Tag and measure faces, edges and vertices. Positions are in scene coordinates.",
    funcs: FUNCS,
};

const TAG: &[Param] = &[Param::required(
    "tag",
    Kind::Text,
    "letters, digits, _ - and .",
)];

const FUNCS: &[Func] = &[
    Func {
        on: On::Selection,
        name: "tag",
        params: TAG,
        options: Options::NONE,
        returns: "selection",
        doc: "Adds a tag. An element can have any number of tags.",
        example: r#"box("crate", 1):faces("front"):tag("panel")"#,
        run: |call| {
            let tag: String = call.args.get("tag")?;
            let selected = call.selected()?.clone();
            let mesh = call.state.scene.mesh_mut(selected.object)?;
            mesh.add_tag(&selected.selection, &tag)?;
            Ok(Ret::Selection(selected))
        },
    },
    Func {
        on: On::Selection,
        name: "untag",
        params: TAG,
        options: Options::NONE,
        returns: "selection",
        doc: "Removes a tag.",
        example: r#"box("crate", 1):faces("top"):untag("top")"#,
        run: |call| {
            let tag: String = call.args.get("tag")?;
            let selected = call.selected()?.clone();
            let mesh = call.state.scene.mesh_mut(selected.object)?;
            mesh.remove_tag(&selected.selection, &tag)?;
            Ok(Ret::Selection(selected))
        },
    },
    Func {
        on: On::Selection,
        name: "count",
        params: &[],
        options: Options::NONE,
        returns: "number",
        doc: "Returns the number of elements, like #selection.",
        example: r#"print(box("crate", 1):faces():count())"#,
        run: |call| {
            let selected = call.selected()?;
            let mesh = call.state.scene.mesh(selected.object)?;
            Ok(Ret::count(mesh.count(&selected.selection)?))
        },
    },
    Func {
        on: On::Selection,
        name: "faces",
        params: &[],
        options: Options::NONE,
        returns: "selection",
        doc: "Selects the faces whose edges or vertices are all selected.",
        example: r#"print(#box("crate", 1):faces("top"):verts():faces())"#,
        run: |call| convert(call, Element::Face),
    },
    Func {
        on: On::Selection,
        name: "edges",
        params: &[],
        options: Options::NONE,
        returns: "selection",
        doc: "Selects the edges of the faces, or the edges with both vertices selected.",
        example: r#"local crate = box("crate", 1)
print(#(crate:faces("top"):edges() * crate:faces("front"):edges()))"#,
        run: |call| convert(call, Element::Edge),
    },
    Func {
        on: On::Selection,
        name: "verts",
        params: &[],
        options: Options::NONE,
        returns: "selection",
        doc: "Selects the vertices of the faces or edges.",
        example: r#"print(#box("crate", 1):faces("top"):verts())"#,
        run: |call| convert(call, Element::Vert),
    },
    Func {
        on: On::Selection,
        name: "center",
        params: &[],
        options: Options::NONE,
        returns: "vector",
        doc: "Returns the centre of the area, the lines or the points.",
        example: r#"local crate = box("crate", 1)
sphere("knob", {r = 0.05, at = crate:faces("top"):center()})"#,
        run: |call| Ok(Ret::Vec3(measure(call)?.center)),
    },
    Func {
        on: On::Selection,
        name: "normal",
        params: &[],
        options: Options::NONE,
        returns: "vector",
        doc: "Returns the average direction the faces look in. It has the length 1.",
        example: r#"local top = box("crate", 1):faces("top")
box("lid", {1, 0.1, 1, at = top:center() + top:normal() * 0.05})"#,
        run: |call| {
            let normal = measure(call)?.normal;
            if normal == Default::default() {
                return Err(Fail::new("the directions cancel each other out"));
            }
            Ok(Ret::Vec3(normal))
        },
    },
    Func {
        on: On::Selection,
        name: "size",
        params: &[],
        options: Options::NONE,
        returns: "number",
        doc: "Returns the area of faces or the length of edges.",
        example: r#"print(box("crate", {1, 2, 3}):faces("top"):size())"#,
        run: |call| {
            if call.selected()?.selection.element() == Element::Vert {
                return Err(Fail::new("vertices have no size, use bounds()"));
            }
            Ok(Ret::Num(measure(call)?.size))
        },
    },
    Func {
        on: On::Selection,
        name: "bounds",
        params: &[],
        options: Options::NONE,
        returns: "{min, max, size, center}",
        doc: "Measures the box around the elements.",
        example: r#"print(box("crate", 1):faces("top"):bounds().min.y)"#,
        run: |call| Ok(bounds_fields(measure(call)?.bounds)),
    },
];

fn convert(call: &mut Call, element: Element) -> Result<Ret, Fail> {
    let selected = call.selected()?;
    let mesh = call.state.scene.mesh(selected.object)?;
    Ok(Ret::Selection(Selected {
        object: selected.object,
        selection: mesh.convert(&selected.selection, element)?,
    }))
}

fn measure(call: &Call) -> Result<Measurement, Fail> {
    let selected = call.selected()?;
    let scene = &call.state.scene;
    let world = scene.world(selected.object)?;
    let measured = scene.mesh(selected.object)?;
    measured
        .measure(&selected.selection, &world)?
        .ok_or_else(|| Fail::new("the selection is empty"))
}
