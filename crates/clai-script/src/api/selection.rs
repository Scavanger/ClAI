//! Functions of selections.

use super::bounds_fields;
use crate::call::{Call, Fail, Ret, Selected};
use crate::registry::{Default, Func, Kind, On, Options, Param, Topic, suggest};
use clai_mesh::glam::{DVec2, DVec3};
use clai_mesh::{Element, Filter, Measurement, Mesh, Selection, SelectionError, TagQuery};
use clai_scene::NodeId;
use mlua::Function;

pub const TOPIC: Topic = Topic {
    name: "selection",
    doc: "Tag, measure and combine faces, edges and vertices. Positions are in scene \
          coordinates.",
    is_special: false,
    example: "",
    funcs: FUNCS,
};

const TAG: &[Param] = &[Param::required(
    "tag",
    Kind::Text,
    "letters, digits, _ - and .",
)];

pub const QUERY: &[Param] = &[Param::optional(
    "query",
    Kind::Text,
    "tag or tag query, all if missing",
)];

const FILTER: &[Param] = &[
    Param::optional("normal", Kind::Vec3, "direction the elements face"),
    Param::with(
        "within",
        Kind::Num,
        Default::Num(30.0),
        "largest angle to that direction in degrees",
    ),
    Param::optional("x", Kind::Range, "elements that lie completely between"),
    Param::optional("y", Kind::Range, "the same for the height"),
    Param::optional("z", Kind::Range, "the same for the depth"),
    Param::optional("border", Kind::Bool, "whether they are on an open border"),
    Param::optional("near", Kind::Vec3, "only the one closest to this point"),
];

const SHARP: &[Param] = &[Param::optional(
    "sharp",
    Kind::Num,
    "smallest angle in degrees between the two faces, 0 if they are flat",
)];

const ANY: &[Param] = &[Param::with(
    "any",
    Kind::Bool,
    Default::Bool(false),
    "also elements that are only partly selected",
)];

/// Conditions for faces and vertices.
pub const FILTERS: Options = Options {
    list: None,
    groups: &[FILTER],
};

pub const EDGE_FILTERS: Options = Options {
    list: None,
    groups: &[SHARP, FILTER],
};

const STEPS: &[Param] = &[Param::with(
    "steps",
    Kind::Int,
    Default::Int(1),
    "how often",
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
            let mut mesh = call.state.scene.mesh_mut(selected.object)?;
            mesh.add_tag(&selected.selection, &tag)?;
            Ok(Ret::Selection(selected))
        },
    },
    Func {
        on: On::Selection,
        name: "untag",
        params: &[Param::optional("tag", Kind::Text, "all tags if missing")],
        options: Options::NONE,
        returns: "selection",
        doc: "Removes a tag.",
        example: r#"box("crate", 1):faces("top"):untag("top")"#,
        run: |call| {
            let tag: Option<String> = call.args.opt("tag")?;
            let selected = call.selected()?.clone();
            let mut mesh = call.state.scene.mesh_mut(selected.object)?;
            let element = selected.selection.element();
            let all = || {
                let counts = mesh.tag_counts(element).into_iter();
                counts.map(|(tag, _)| tag.to_owned()).collect()
            };
            let tags: Vec<String> = tag.map_or_else(all, |tag| vec![tag]);
            for tag in tags {
                mesh.remove_tag(&selected.selection, &tag)?;
            }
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
        params: QUERY,
        options: Options {
            list: None,
            groups: &[ANY, FILTER],
        },
        returns: "selection",
        doc: "Selects the faces whose edges or vertices are all selected, or filters faces.",
        example: r#"local crate = box("crate", 1)
print(#crate:faces("top"):verts():faces({any = true}))"#,
        run: |call| convert(call, Element::Face),
    },
    Func {
        on: On::Selection,
        name: "edges",
        params: QUERY,
        options: Options {
            list: None,
            groups: &[ANY, SHARP, FILTER],
        },
        returns: "selection",
        doc: "Selects the edges of the faces, or the edges with both vertices selected, or filters \
              edges.",
        example: r#"local crate = box("crate", 1)
print(#(crate:faces("top"):edges() * crate:faces("front"):edges()))"#,
        run: |call| convert(call, Element::Edge),
    },
    Func {
        on: On::Selection,
        name: "verts",
        params: QUERY,
        options: Options {
            list: None,
            groups: &[FILTER],
        },
        returns: "selection",
        doc: "Selects the vertices of the faces or edges, or filters vertices.",
        example: r#"print(#box("crate", 1):faces("top"):verts())"#,
        run: |call| convert(call, Element::Vert),
    },
    Func {
        on: On::Selection,
        name: "where",
        params: &[Param::required(
            "test",
            Kind::Function,
            "gets each element with its center, normal, size and bounds, and its number, returns \
             true to keep it",
        )],
        options: Options::NONE,
        returns: "selection",
        doc: "Keeps the elements for which a function returns true.",
        example: r#"local ball = sphere("ball", {r = 1})
ball:faces():where(function(f) return f.center.x > f.center.y end):tag("half")"#,
        run: |call| {
            let (object, test) = (call.selected()?.object, call.args.get::<Function>("test")?);
            let mesh = call.state.scene.mesh(object)?;
            let world = call.state.scene.world(object)?;
            let selection = &call.selected()?.selection;
            // Without elements that no longer exist
            let selection = mesh.convert(selection, selection.element())?;
            let mut elements = Vec::new();
            for element in selection.each() {
                elements.extend(mesh.measure(&element, &world)?);
            }
            Ok(Ret::Where {
                selected: Selected { object, selection },
                elements,
                test,
            })
        },
    },
    Func {
        on: On::Selection,
        name: "each",
        params: &[],
        options: Options::NONE,
        returns: "list of selections",
        doc: "Splits the selection into one for each element, for loops.",
        example: r#"for i, face in box("crate", 1):faces("side"):each() do
  sphere("knob" .. i, {r = 0.05, at = face:center()})
end"#,
        run: |call| {
            let selected = call.selected()?;
            let mesh = call.state.scene.mesh(selected.object)?;
            let selection = &selected.selection;
            let selection = mesh.convert(selection, selection.element())?;
            let each = selection.each().map(|selection| {
                Ret::Selection(Selected {
                    object: selected.object,
                    selection,
                })
            });
            Ok(Ret::List(each.collect()))
        },
    },
    Func {
        on: On::Selection,
        name: "loop",
        params: &[],
        options: Options::NONE,
        returns: "selection",
        doc: "Continues each edge straight on in both directions, across vertices with four edges. \
              Border edges follow the border.",
        example: r#"local can = cylinder("can", {r = 0.1, h = 0.3, hseg = 3})
can:edges({near = {0, 0.05, 0.1}}):loop():tag("ring")"#,
        run: |call| walk(call, Mesh::edge_loops),
    },
    Func {
        on: On::Selection,
        name: "ring",
        params: &[],
        options: Options::NONE,
        returns: "selection",
        doc: "Continues each edge to the opposite edges of the quads next to it, like the rungs of \
              a ladder.",
        example: r#"print(#box("crate", 1):edges({near = {0.5, 0, 0.5}}):ring())"#,
        run: |call| walk(call, Mesh::edge_rings),
    },
    Func {
        on: On::Selection,
        name: "grow",
        params: STEPS,
        options: Options::NONE,
        returns: "selection",
        doc: "Adds the neighbours, which are all elements that share a vertex.",
        example: r#"print(#sphere("ball", {r = 1}):faces("top"):grow(2))"#,
        run: |call| {
            let steps = call.args.get("steps")?;
            walk(call, |mesh, selection| mesh.grow(selection, steps))
        },
    },
    Func {
        on: On::Selection,
        name: "shrink",
        params: STEPS,
        options: Options::NONE,
        returns: "selection",
        doc: "Removes the outermost elements. It is the opposite of grow.",
        example: r#"print(#sphere("ball", {r = 1}):faces("upper"):shrink(2))"#,
        run: |call| {
            let steps = call.args.get("steps")?;
            walk(call, |mesh, selection| mesh.shrink(selection, steps))
        },
    },
    Func {
        on: On::Selection,
        name: "outline",
        params: &[],
        options: Options::NONE,
        returns: "selection",
        doc: "Selects the edges around the faces.",
        example: r#"box("crate", {1, 1, 1, seg = 2}):faces("top"):outline():tag("rim")"#,
        run: |call| walk(call, Mesh::outline),
    },
    Func {
        on: On::Selection,
        name: "connected",
        params: &[Param::with(
            "angle",
            Kind::Num,
            Default::Num(180.0),
            "faces only spread across edges up to this angle",
        )],
        options: Options::NONE,
        returns: "selection",
        doc: "Adds everything that is connected with the selection.",
        example: r#"local can = cylinder("can", {r = 0.1, h = 0.3})
print(#can:faces({near = {0, 0, 0.1}}):connected(30))"#,
        run: |call| {
            let angle = call.args.get("angle")?;
            walk(call, |mesh, selection| mesh.connected(selection, angle))
        },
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
            if normal == DVec3::ZERO {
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
    let any = call.args.opt("any")?.unwrap_or(false);
    let mut selection = match any {
        true => mesh.touching(&selected.selection, element)?,
        false => mesh.convert(&selected.selection, element)?,
    };
    if let Some(query) = query(call, selected.object, element)? {
        selection = selection.intersection(&mesh.select(element, &query))?;
    }
    let object = selected.object;
    filtered(call, Selected { object, selection })
}

/// Selects other elements of the same mesh.
fn walk(
    call: &mut Call,
    step: impl FnOnce(&Mesh, &Selection) -> Result<Selection, SelectionError>,
) -> Result<Ret, Fail> {
    let selected = call.selected()?;
    let mesh = call.state.scene.mesh(selected.object)?;
    Ok(Ret::Selection(Selected {
        object: selected.object,
        selection: step(mesh, &selected.selection)?,
    }))
}

/// Applies the options in [`FILTERS`] or [`EDGE_FILTERS`].
pub fn filtered(call: &Call, selected: Selected) -> Result<Ret, Fail> {
    let args = &call.args;
    let mut filter = Filter {
        sharp: args.opt("sharp")?,
        border: args.opt("border")?,
        near: args.opt("near")?,
        ..Filter::default()
    };
    if let Some(direction) = args.opt::<DVec3>("normal")? {
        if direction == DVec3::ZERO {
            return Err(Fail::new("the normal must not be zero"));
        }
        filter.normal = Some((direction, args.get("within")?));
    }
    for (range, name) in filter.ranges.iter_mut().zip(["x", "y", "z"]) {
        *range = args.opt::<DVec2>(name)?.map(|range| range.to_array());
        if range.is_some_and(|[low, high]| low > high) {
            return Err(Fail(format!("'{name}': the smaller number comes first")));
        }
    }
    if filter == Filter::default() {
        return Ok(Ret::Selection(selected));
    }
    let world = call.state.scene.world(selected.object)?;
    let mesh = call.state.scene.mesh(selected.object)?;
    Ok(Ret::Selection(Selected {
        object: selected.object,
        selection: mesh.filter(&selected.selection, &filter, &world)?,
    }))
}

/// The tag query of a call, if there is one.
pub fn query(call: &Call, object: NodeId, element: Element) -> Result<Option<TagQuery>, Fail> {
    match call.args.opt::<String>("query")? {
        Some(text) => tag_query(call, object, element, &text).map(Some),
        None => Ok(None),
    }
}

/// A tag query for elements of an object, which must have all of its tags.
pub fn tag_query(
    call: &Call,
    object: NodeId,
    element: Element,
    text: &str,
) -> Result<TagQuery, Fail> {
    let query: TagQuery = text.parse()?;
    let mesh = call.state.scene.mesh(object)?;
    check_names(mesh, element, &query, call.state.scene.node(object)?.name())?;
    Ok(query)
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

fn measure(call: &Call) -> Result<Measurement, Fail> {
    let selected = call.selected()?;
    let scene = &call.state.scene;
    let world = scene.world(selected.object)?;
    let measured = scene.mesh(selected.object)?;
    measured
        .measure(&selected.selection, &world)?
        .ok_or_else(|| Fail::new("the selection is empty"))
}
