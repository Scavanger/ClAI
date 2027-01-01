//! Functions that combine solid objects.

use crate::call::{Call, Fail, Ret, Selected};
use crate::registry::{Default, Func, Kind, On, Options, Param, Topic};
use clai_mesh::{Boolean, Mesh, Selection};
use clai_scene::{NodeId, Scene};

pub const TOPIC: Topic = Topic {
    name: "boolean",
    doc: "Combine closed objects. They return the faces that come from the others.",
    is_special: false,
    funcs: FUNCS,
};

const OTHERS: &[Param] = &[Param::required(
    "others",
    Kind::Objects,
    "one or several objects, all at once is faster and cleaner",
)];

const KEEP: Options = Options {
    list: None,
    groups: &[&[Param::with(
        "keep",
        Kind::Bool,
        Default::Bool(false),
        "whether the others stay in the scene, otherwise they are deleted and objects below \
         them move to their parents",
    )]],
};

const FUNCS: &[Func] = &[
    Func {
        on: On::Object,
        name: "subtract",
        params: OTHERS,
        options: KEEP,
        returns: "selection",
        doc: "Cuts other objects out of this one, for holes, slots and recesses. The new faces \
              have the tag cut and the tags that you gave the others, but no names such as top. \
              Cutters should stick out where they shall cut through.",
        example: r#"local crate = box("crate", {1, 0.6, 0.6})
local drill = cylinder("drill", {r = 0.1, h = 1, rot = {90, 0, 0}})
crate:subtract(drill):outline():bevel(0.01)"#,
        run: |call| combine(call, Boolean::Subtract),
    },
    Func {
        on: On::Object,
        name: "union",
        params: OTHERS,
        options: KEEP,
        returns: "selection",
        doc: "Joins other objects with this one and removes everything inside. All faces keep \
              their tags. Faces in one plane stay separate until you dissolve them.",
        example: r#"local mug = cylinder("mug", {r = 0.04, h = 0.1})
mug:union(torus("handle", {r = 0.025, tube = 0.006, at = {0.045, 0, 0}, rot = {90, 0, 0}}))"#,
        run: |call| combine(call, Boolean::Union),
    },
    Func {
        on: On::Object,
        name: "intersect",
        params: OTHERS,
        options: KEEP,
        returns: "selection",
        doc: "Keeps only what this object has in common with all others. Faces of the others are \
              tagged like those of subtract.",
        example: r#"box("lens", {1, 1, 0.3}):intersect(sphere("ball", {r = 0.4}))"#,
        run: |call| combine(call, Boolean::Intersect),
    },
];

/// The mesh of an object that encloses a space.
fn solid(scene: &Scene, id: NodeId) -> Result<Mesh, Fail> {
    let mesh = scene.mesh(id)?;
    let name = scene.node(id)?.name();
    if !mesh.is_closed() {
        return Err(Fail(format!(
            "'{name}' is not closed, close it with object:edges({{border = true}}):fill() first"
        )));
    }
    if mesh.volume() < 0.0 {
        return Err(Fail(format!(
            "'{name}' is inside out, turn it with object:flip() first"
        )));
    }
    Ok(Mesh::clone(mesh))
}

fn combine(call: &mut Call, operation: Boolean) -> Result<Ret, Fail> {
    let object = call.object()?;
    let keep: bool = call.args.get("keep")?;
    let mut others: Vec<NodeId> = Vec::new();
    for other in call.args.get::<Vec<NodeId>>("others")? {
        if !others.contains(&other) {
            others.push(other);
        }
    }
    if others.is_empty() {
        return Err(Fail::new("'others' contains no objects"));
    }
    if others.contains(&object) {
        return Err(Fail::new("an object cannot be combined with itself"));
    }
    let scene = &mut call.state.scene;
    let mut mesh = solid(scene, object)?;
    let inverse = scene.world(object)?.inverse();
    let mut solids = Vec::with_capacity(others.len());
    for &other in &others {
        let mut mesh = solid(scene, other)?;
        mesh.transform(&(inverse * scene.world(other)?));
        solids.push(mesh);
    }
    let parts = mesh.boolean(&solids, operation)?;

    let name = scene.node(object)?.name();
    for (&other, part) in others.iter().zip(&parts) {
        let other = scene.node(other)?.name();
        let warning = match operation {
            Boolean::Subtract => format!("'{other}' cuts nothing out of '{name}'"),
            Boolean::Union => format!("'{other}' adds nothing to '{name}', it is inside"),
            Boolean::Intersect => continue,
        };
        if mesh.count(part)? == 0 {
            call.state.warnings.push(warning);
        }
    }
    let mut selection = Selection::of_faces(&mesh, []);
    for part in &parts {
        selection = selection.union(part)?;
    }
    if !keep {
        for other in others {
            let parent = scene.node(other)?.parent();
            for child in scene.children(Some(other)) {
                scene.set_parent(child, parent)?;
            }
            scene.remove(other)?;
        }
    }
    *scene.mesh_mut(object)? = mesh;
    Ok(Ret::Selection(Selected { object, selection }))
}
