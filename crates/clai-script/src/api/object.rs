//! Functions of objects.

use super::bounds_fields;
use super::shapes::{degrees, rotation};
use crate::call::{Call, Fail, Ret, Selected};
use crate::registry::{Func, Kind, On, Options, Param, Topic, suggest};
use clai_mesh::glam::DVec3;
use clai_mesh::{Element, Mesh, TagQuery};
use clai_scene::Transform;

pub const TOPIC: Topic = Topic {
    name: "object",
    doc: "Move, measure and organise objects, and select parts of them.",
    funcs: FUNCS,
};

const QUERY: &[Param] = &[Param::optional(
    "query",
    Kind::Text,
    "tag or tag query, all if missing",
)];

const FUNCS: &[Func] = &[
    Func {
        on: On::Object,
        name: "name",
        params: &[],
        options: Options::NONE,
        returns: "text",
        doc: "Returns the name.",
        example: r#"print(box("crate", 1):name())"#,
        run: |call| {
            let node = call.state.scene.node(call.object()?)?;
            Ok(Ret::Text(node.name().to_owned()))
        },
    },
    Func {
        on: On::Object,
        name: "rename",
        params: &[Param::required("name", Kind::Text, "new unique name")],
        options: Options::NONE,
        returns: "object",
        doc: "Changes the name.",
        example: r#"box("crate", 1):rename("chest")"#,
        run: |call| {
            let (id, name) = (call.object()?, call.args.get::<String>("name")?);
            call.state.scene.rename(id, &name)?;
            Ok(Ret::Object(id))
        },
    },
    Func {
        on: On::Object,
        name: "move",
        params: &[Param::required(
            "by",
            Kind::Vec3,
            "distance along each axis",
        )],
        options: Options::NONE,
        returns: "object",
        doc: "Moves the object along the axes of its parent.",
        example: r#"box("crate", 1):move({0, 0.5, 0})"#,
        run: |call| {
            let by: DVec3 = call.args.get("by")?;
            change(call, |t| t.translation += by)
        },
    },
    Func {
        on: On::Object,
        name: "rotate",
        params: &[
            Param::required("degrees", Kind::Vec3, "degrees around X, then Y, then Z"),
            Param::optional(
                "around",
                Kind::Vec3,
                "fixed point relative to the parent, the position of the object if missing",
            ),
        ],
        options: Options::NONE,
        returns: "object",
        doc: "Turns the object further, around the axes of its parent.",
        example: r#"for i = 1, 6 do
  box("tooth" .. i, {0.1, 0.1, 0.2, at = {0, 0, 1}}):rotate({0, i * 60, 0}, {0, 0, 0})
end"#,
        run: |call| {
            let turn = rotation(call.args.get("degrees")?);
            let around: Option<DVec3> = call.args.opt("around")?;
            change(call, |t| {
                t.rotation = (turn * t.rotation).normalize();
                if let Some(center) = around {
                    t.translation = center + turn * (t.translation - center);
                }
            })
        },
    },
    Func {
        on: On::Object,
        name: "scale",
        params: &[Param::required(
            "factor",
            Kind::Size3,
            "factor for each axis or for all",
        )],
        options: Options::NONE,
        returns: "object",
        doc: "Scales the object further, along its own axes. A negative factor mirrors it.",
        example: r#"box("crate", 1):scale({2, 1, 1}):scale(0.5)"#,
        run: |call| {
            let factor: DVec3 = call.args.get("factor")?;
            change(call, |t| t.scale *= factor)
        },
    },
    Func {
        on: On::Object,
        name: "position",
        params: &[Param::optional("value", Kind::Vec3, "new position")],
        options: Options::NONE,
        returns: "object or vector",
        doc: "Sets the position relative to the parent, or returns it if no value is given.",
        example: r#"local crate = box("crate", 1):position({0, 0.5, 0})
print(crate:position())"#,
        run: |call| match call.args.opt::<DVec3>("value")? {
            Some(value) => change(call, |t| t.translation = value),
            None => Ok(Ret::Vec3(transform(call)?.translation)),
        },
    },
    Func {
        on: On::Object,
        name: "rotation",
        params: &[Param::optional(
            "degrees",
            Kind::Vec3,
            "degrees around X, then Y, then Z",
        )],
        options: Options::NONE,
        returns: "object or vector",
        doc: "Sets the rotation relative to the parent, or returns it if no value is given.",
        example: r#"local crate = box("crate", 1):rotation({0, 45, 0})
print(crate:rotation().y)"#,
        run: |call| match call.args.opt::<DVec3>("degrees")? {
            Some(value) => change(call, |t| t.rotation = rotation(value)),
            None => Ok(Ret::Vec3(degrees(transform(call)?.rotation))),
        },
    },
    Func {
        on: On::Object,
        name: "parent",
        params: &[Param::optional(
            "object",
            Kind::Object,
            "object this one shall move with",
        )],
        options: Options::NONE,
        returns: "object",
        doc: "Sets the parent without moving the object, or returns the parent or nil if no \
              value is given.",
        example: r#"local car = box("car", {2, 1, 4})
local wheel = cylinder("wheel", {r = 0.3, h = 0.2, at = {1, -0.5, 1}}):parent(car)
print(wheel:parent():name())"#,
        run: |call| {
            let id = call.object()?;
            match call.args.opt("object")? {
                Some(parent) => {
                    call.state.scene.set_parent(id, Some(parent))?;
                    Ok(Ret::Object(id))
                }
                None => {
                    let parent = call.state.scene.node(id)?.parent();
                    Ok(parent.map_or(Ret::Nothing, Ret::Object))
                }
            }
        },
    },
    Func {
        on: On::Object,
        name: "unparent",
        params: &[],
        options: Options::NONE,
        returns: "object",
        doc: "Detaches the object from its parent without moving it.",
        example: r#"local car = box("car", 1)
box("trailer", {1, 1, 2, parent = car}):unparent()"#,
        run: |call| {
            let id = call.object()?;
            call.state.scene.set_parent(id, None)?;
            Ok(Ret::Object(id))
        },
    },
    Func {
        on: On::Object,
        name: "children",
        params: &[],
        options: Options::NONE,
        returns: "list of objects",
        doc: "Returns the objects directly below this one.",
        example: r#"local car = box("car", 1)
box("door", {0.1, 1, 1, parent = car})
print(#car:children())"#,
        run: |call| {
            let id = call.object()?;
            Ok(Ret::objects(call.state.scene.children(Some(id))))
        },
    },
    Func {
        on: On::Object,
        name: "duplicate",
        params: &[Param::required(
            "name",
            Kind::Text,
            "unique name of the copy",
        )],
        options: Options::NONE,
        returns: "object",
        doc: "Copies the object with everything below it and returns the copy.",
        example: r#"box("post", {0.1, 1, 0.1}):duplicate("post2"):move({2, 0, 0})"#,
        run: |call| {
            let (id, name) = (call.object()?, call.args.get::<String>("name")?);
            Ok(Ret::Object(call.state.scene.duplicate(id, &name)?))
        },
    },
    Func {
        on: On::Object,
        name: "delete",
        params: &[],
        options: Options::NONE,
        returns: "",
        doc: "Deletes the object and everything below it.",
        example: r#"box("helper", 1):delete()"#,
        run: |call| {
            let id = call.object()?;
            call.state.scene.remove(id)?;
            Ok(Ret::Nothing)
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
    Func {
        on: On::Object,
        name: "flip",
        params: &[],
        options: Options::NONE,
        returns: "object",
        doc: "Turns all faces inside out.",
        example: r#"box("room", {4, 2.5, 5}):flip()"#,
        run: |call| {
            let id = call.object()?;
            call.state.scene.mesh_mut(id)?.flip();
            Ok(Ret::Object(id))
        },
    },
    Func {
        on: On::Object,
        name: "bounds",
        params: &[],
        options: Options::NONE,
        returns: "{min, max, size, center}",
        doc: "Measures the box around the object and everything below it, in scene coordinates.",
        example: r#"print(box("crate", {1, 0.6, 0.6}):bounds().size.x)"#,
        run: |call| {
            let id = call.object()?;
            let scene = &call.state.scene;
            let bounds = scene.bounds(scene.subtree(id)?)?;
            bounds
                .map(bounds_fields)
                .ok_or_else(|| Fail::new("the object has no mesh to measure"))
        },
    },
    Func {
        on: On::Object,
        name: "stats",
        params: &[],
        options: Options::NONE,
        returns: "{verts, edges, faces, tris, quads, ngons, closed, area, volume}",
        doc: "Counts the elements of the mesh and measures it in scene coordinates. The volume \
              is missing if the mesh is not closed, and negative if it is inside out.",
        example: r#"print(cylinder("can", {r = 0.03, h = 0.1}):stats())"#,
        run: |call| {
            let id = call.object()?;
            let world = call.state.scene.world(id)?;
            let mut mesh = Mesh::clone(call.state.scene.mesh(id)?);
            mesh.transform(&world);
            Ok(stats(&mesh))
        },
    },
    Func {
        on: On::Object,
        name: "tags",
        params: &[],
        options: Options::NONE,
        returns: "{faces, edges, verts}",
        doc: "Returns how many faces, edges and vertices have each tag.",
        example: r#"print(box("crate", 1):tags().faces.side)"#,
        run: |call| {
            let mesh = call.state.scene.mesh(call.object()?)?;
            let elements = [Element::Face, Element::Edge, Element::Vert];
            let fields = elements.map(|element| {
                let counts = mesh.tag_counts(element).into_iter();
                let counts = counts.map(|(tag, n)| (tag.to_owned(), Ret::count(n)));
                (element.plural().to_owned(), Ret::Fields(counts.collect()))
            });
            Ok(Ret::Fields(fields.into()))
        },
    },
    Func {
        on: On::Object,
        name: "faces",
        params: QUERY,
        options: Options::NONE,
        returns: "selection",
        doc: "Selects faces by tag.",
        example: r#"local crate = box("crate", {1, 1, 1, seg = 2})
print(#crate:faces("side & !front"))"#,
        run: |call| select(call, Element::Face),
    },
    Func {
        on: On::Object,
        name: "edges",
        params: QUERY,
        options: Options::NONE,
        returns: "selection",
        doc: "Selects edges by tag. The edges of tagged faces are faces(query):edges().",
        example: r#"plane("sheet", 1):edges("front"):tag("fold")"#,
        run: |call| select(call, Element::Edge),
    },
    Func {
        on: On::Object,
        name: "verts",
        params: QUERY,
        options: Options::NONE,
        returns: "selection",
        doc: "Selects vertices by tag. The vertices of tagged faces are faces(query):verts().",
        example: r#"print(#box("crate", 1):verts())"#,
        run: |call| select(call, Element::Vert),
    },
];

fn transform(call: &Call) -> Result<Transform, Fail> {
    Ok(call.state.scene.node(call.object()?)?.transform())
}

fn change(call: &mut Call, edit: impl FnOnce(&mut Transform)) -> Result<Ret, Fail> {
    let id = call.object()?;
    let mut transform = transform(call)?;
    edit(&mut transform);
    call.state.scene.set_transform(id, transform)?;
    Ok(Ret::Object(id))
}

fn stats(mesh: &Mesh) -> Ret {
    let mut sizes = [0; 3];
    for f in mesh.faces() {
        sizes[mesh.face_halves(f).count().clamp(3, 5) - 3] += 1;
    }
    let closed = mesh.is_closed();
    let mut fields = vec![
        ("verts", Ret::count(mesh.vert_count())),
        ("edges", Ret::count(mesh.edge_count())),
        ("faces", Ret::count(mesh.face_count())),
        ("tris", Ret::count(sizes[0])),
        ("quads", Ret::count(sizes[1])),
        ("ngons", Ret::count(sizes[2])),
        ("closed", Ret::Bool(closed)),
        ("area", Ret::Num(mesh.area())),
    ];
    if closed {
        fields.push(("volume", Ret::Num(mesh.volume())));
    }
    let fields = fields.into_iter();
    Ret::Fields(fields.map(|(name, v)| (name.to_owned(), v)).collect())
}

fn select(call: &mut Call, element: Element) -> Result<Ret, Fail> {
    let object = call.object()?;
    let mesh = call.state.scene.mesh(object)?;
    let selection = match call.args.opt::<String>("query")? {
        None => mesh.select_all(element),
        Some(text) => {
            let query: TagQuery = text.parse()?;
            check_names(mesh, element, &query, call.state.scene.node(object)?.name())?;
            mesh.select(element, &query)
        }
    };
    Ok(Ret::Selection(Selected { object, selection }))
}

/// A misspelt tag would otherwise select nothing without a warning.
fn check_names(mesh: &Mesh, element: Element, query: &TagQuery, object: &str) -> Result<(), Fail> {
    let tags = |element| mesh.tag_counts(element).into_iter().map(|(tag, _)| tag);
    for name in query.names() {
        if tags(element).any(|tag| tag == name) {
            continue;
        }
        let others = [Element::Face, Element::Edge, Element::Vert];
        let hint = if let Some(meant) = suggest(name, tags(element)) {
            format!(", did you mean '{meant}'?")
        } else if let Some(other) = others.into_iter().find(|&e| tags(e).any(|tag| tag == name)) {
            let (this, other) = (element.plural(), other.plural());
            format!(", but {other} have it: {other}(\"{name}\"):{this}()")
        } else {
            let all: Vec<&str> = tags(element).take(20).collect();
            match all.is_empty() {
                true => format!(", its {} have no tags", element.plural()),
                false => format!(", there is: {}", all.join(", ")),
            }
        };
        return Err(Fail(format!(
            "no {element} of '{object}' has the tag '{name}'{hint}"
        )));
    }
    Ok(())
}
