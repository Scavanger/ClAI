//! Functions that find and remove faults.

use crate::call::{Call, Fail, Ret, Selected};
use crate::faults;
use crate::registry::{Default, Func, Kind, On, Options, Param, Topic};
use clai_mesh::{Mesh, Repaired};
use clai_scene::NodeId;

pub const TOPIC: Topic = Topic {
    name: "check",
    doc: "Find and repair faults. Inspecting a scene and exporting it report faults on their own.",
    is_special: true,
    funcs: FUNCS,
};

const OBJECTS: Param = Param::optional(
    "objects",
    Kind::Objects,
    "objects to check with everything below them, all if missing",
);

const FUNCS: &[Func] = &[
    Func {
        on: On::Global,
        name: "lint",
        params: &[OBJECTS],
        options: Options {
            list: None,
            groups: &[&[Param::with(
                "strict",
                Kind::Bool,
                Default::Bool(false),
                "also what is only a problem sometimes: faceted, sliver, pole and ngon",
            )]],
        },
        returns: "list of {fault, text, part}",
        doc: "Searches for faults of meshes. The list is empty if there are none. The fault is \
              loose, seam, hole, inverted, degenerate, double, crossing, bent, faceted, shading, \
              sliver, pole or ngon, and the part is a selection.",
        example: r#"local tray = box("tray", {0.4, 0.05, 0.3})
tray:faces("top"):delete()
for _, found in lint(tray) do
  print(found.text)
  if found.fault == "hole" then found.part:fill() end
end"#,
        run: |call| {
            let objects = objects(call)?;
            let scene = &call.state.scene;
            let found = faults::search(scene, &objects, call.args.get("strict")?);
            let found = found.into_iter().map(|(object, finding)| {
                let name = scene.node(object).map_or("", |node| node.name());
                let text = format!("{name} {}", faults::describe(scene, object, &finding));
                let selection = finding.part;
                let fields = [
                    ("fault", Ret::Text(faults::name(finding.fault).to_owned())),
                    ("text", Ret::Text(text)),
                    ("part", Ret::Selection(Selected { object, selection })),
                ];
                Ret::Fields(fields.map(|(name, v)| (name.to_owned(), v)).into())
            });
            Ok(Ret::List(found.collect()))
        },
    },
    Func {
        on: On::Object,
        name: "repair",
        params: &[],
        options: Options {
            list: None,
            groups: &[&[Param::optional(
                "distance",
                Kind::Num,
                "also closes gaps between borders up to this width",
            )]],
        },
        returns: "{seams, turned, copies, ...}",
        doc: "Connects borders that lie on each other, turns faces outwards, divides bent faces, \
              calculates wrong normals again, and removes loose vertices, faces without area and \
              copies in the same place. Also works for everything below the object. Returns how \
              many seams, turned, copies, degenerate, bent, shaded and loose elements there were.",
        example: r#"local crate = box("crate", 1)
crate:faces("top"):split()
crate:flip()
print(crate:repair())"#,
        run: repair,
    },
];

/// The objects to check, which are all if none are given.
fn objects(call: &Call) -> Result<Vec<NodeId>, Fail> {
    let objects = call.args.opt("objects")?;
    Ok(objects.unwrap_or_else(|| call.state.scene.children(None)))
}

fn repair(call: &mut Call) -> Result<Ret, Fail> {
    let object = call.object()?;
    let distance: Option<f64> = call.args.opt("distance")?;
    let scene = &mut call.state.scene;
    let mut sum = Repaired::default();
    let mut is_group = true;
    for id in scene.subtree(object)? {
        let Ok(mesh) = scene.mesh(id) else {
            continue;
        };
        is_group = false;
        let mut mesh = Mesh::clone(mesh);
        let world = scene.world(id)?;
        let done = mesh.edit_in(&world, |mesh| mesh.repair(distance))?;
        // Otherwise the object would count as edited
        if done != Repaired::default() {
            *scene.mesh_mut(id)? = mesh;
        }
        sum += done;
    }
    if is_group {
        return Err(Fail::new("the object has no mesh to repair"));
    }
    let counts = [
        ("seams", sum.seams),
        ("turned", sum.turned),
        ("copies", sum.copies),
        ("degenerate", sum.degenerate),
        ("bent", sum.bent),
        ("shaded", sum.shaded),
        ("loose", sum.loose),
    ];
    let counts = counts.into_iter().filter(|(_, count)| *count > 0);
    let counts = counts.map(|(name, count)| (name.to_owned(), Ret::count(count)));
    Ok(Ret::Fields(counts.collect()))
}
