//! Functions that find and remove faults.

use crate::api::files;
use crate::call::{Call, Fail, Ret, Selected};
use crate::faults;
use crate::format::{names, number, share, vector, without_numbers};
use crate::inspect::triangles;
use crate::registry::{Default, Func, Kind, On, Options, Param, Topic};
use clai_mesh::glam::DVec3;
use clai_mesh::{Mesh, Overlap, Repaired, Volumes};
use clai_render::{Reference, View};
use clai_scene::{NodeId, Scene};
use std::rc::Rc;

pub const TOPIC: Topic = Topic {
    name: "check",
    doc: "Find and repair faults, check sizes and contact, and compare with an image. Inspecting a \
          scene and exporting it report faults and floating parts on their own. If an outline \
          differs from an image, correct width/height first and then the largest area.",
    is_special: true,
    example: "",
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
    Func {
        on: On::Global,
        name: "floating",
        params: &[OBJECTS],
        options: Options::NONE,
        returns: "list of {objects, distance, nearest}",
        doc: "Finds parts that hang in the air, because they touch neither the lowest part nor the \
              height 0. Objects that hold each other are one part. Gaps \
              below 0.15 % of the size count as contact.",
        example: r#"box("table", {1, 0.7, 1, anchor = "bottom"})
box("book", {0.2, 0.03, 0.3, at = {0, 0.75, 0}})
for _, part in floating() do
  print(part.objects[1], part.distance, part.nearest)
end"#,
        run: |call| {
            let objects = objects(call)?;
            let found = faults::floating(&call.state.scene, &objects).into_iter();
            let found = found.map(|part| {
                let mut fields = vec![("objects".to_owned(), Ret::objects(part.objects))];
                if let Some((nearest, gap)) = part.nearest {
                    fields.push(("distance".to_owned(), Ret::Num(gap)));
                    fields.push(("nearest".to_owned(), Ret::Object(nearest)));
                }
                Ret::Fields(fields)
            });
            Ok(Ret::List(found.collect()))
        },
    },
    Func {
        on: On::Global,
        name: "overlaps",
        params: &[OBJECTS],
        options: Options {
            list: None,
            groups: &[&[Param::with(
                "depth",
                Kind::Num,
                Default::Num(0.0),
                "only overlaps that are deeper",
            )]],
        },
        returns: "list of {a, b, depth, center}",
        doc: "Finds pairs of objects that reach into each other, the deepest first. The depth is \
              the smallest side of the box around the common space, and missing if one of them is \
              open.",
        example: r#"local fender = box("fender", {0.3, 0.3, 0.6})
local wheel = cylinder("wheel", {r = 0.3, h = 0.2, at = {0.2, 0, 0}, rot = {0, 0, 90}})
for _, found in overlaps({fender, wheel}, {depth = 0.01}) do
  print(found.a:name(), found.b:name(), found.depth)
end"#,
        run: |call| {
            let (objects, depth) = (objects(call)?, call.args.get("depth")?);
            let found = overlaps(&call.state.scene, &objects, depth).into_iter();
            let found = found.map(|([a, b], overlap)| {
                let mut fields = vec![
                    ("a".to_owned(), Ret::Object(a)),
                    ("b".to_owned(), Ret::Object(b)),
                    ("center".to_owned(), Ret::Vec3(overlap.center)),
                ];
                if let Some(depth) = overlap.depth {
                    fields.push(("depth".to_owned(), Ret::Num(depth)));
                }
                Ret::Fields(fields)
            });
            Ok(Ret::List(found.collect()))
        },
    },
    Func {
        on: On::Global,
        name: "expect",
        params: &[OBJECTS],
        options: Options {
            list: None,
            groups: &[&[
                Param::optional("tris", Kind::Int, "largest number of triangles"),
                Param::optional("size", Kind::Size3, "size of the box around everything"),
                Param::with(
                    "tolerance",
                    Kind::Num,
                    Default::Num(0.01),
                    "how much the size may differ, as a part of its largest side",
                ),
                Param::with(
                    "connected",
                    Kind::Bool,
                    Default::Bool(false),
                    "whether nothing may float",
                ),
                Param::optional(
                    "overlap",
                    Kind::Num,
                    "how deep objects may reach into each other",
                ),
                Param::with(
                    "clean",
                    Kind::Bool,
                    Default::Bool(false),
                    "whether meshes must have no faults",
                ),
            ]],
        },
        returns: "true or false",
        doc: "Checks what the model shall be like, and returns whether it is. Everything that \
              differs is a warning. To undo the whole script in that case, write \
              assert(expect(...)).",
        example: r#"box("seat", {0.4, 0.04, 0.4, at = {0, 0.43, 0}})
cylinder("leg", {r = 0.03, h = 0.415, seg = 16, anchor = "bottom"})
expect({size = {0.4, 0.45, 0.4}, tris = 500, connected = true, clean = true})"#,
        run: expect,
    },
    Func {
        on: On::Global,
        name: "compare",
        params: &[
            Param::required("path", Kind::Text, "PNG, JPEG or WebP file"),
            OBJECTS,
        ],
        options: Options {
            list: None,
            groups: &[&[Param::with(
                "view",
                Kind::Text,
                Default::Text("front"),
                "direction of the image, a name or angles as in the view tool",
            )]],
        },
        returns: "score, text",
        doc: "Compares the outline of the model with an image of the real object, which needs a \
              plain or transparent background. Position and size do not matter, only the form. \
              The score is the common part of both areas, from 0 to 1, and the text says where \
              they differ. A script can try several values and keep the best one.",
        example: r#"local best = {score = 0}
for width = 0.2, 1, 0.1 do
  local body = box("body", {width, 1, 0.2})
  local score, text = compare("photo.png", body, {view = "front"})
  if score > best.score then best = {score = score, width = width, text = text} end
  body:delete()
end
print(best)"#,
        run: compare,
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

/// Objects that reach into each other, the deepest first. Open ones come last.
fn overlaps(scene: &Scene, objects: &[NodeId], depth: f64) -> Vec<([NodeId; 2], Overlap)> {
    let objects = faults::with_meshes(scene, objects);
    let mut volumes = Volumes::default();
    for (i, &id) in objects.iter().enumerate() {
        if let (Ok(mesh), Ok(world)) = (scene.mesh(id), scene.world(id)) {
            volumes.add(i, mesh, &world);
        }
    }
    let mut found = volumes.overlaps();
    // Without the rounding errors of positions
    found.retain(|overlap| overlap.depth.is_none_or(|d| d > depth + 1e-9));
    found.sort_by_key(|overlap| -(overlap.depth.unwrap_or(0.0) * 1e9).round() as i64);
    let found = found.into_iter();
    found
        .map(|overlap| (overlap.bodies.map(|i| objects[i]), overlap))
        .collect()
}

fn compare(call: &mut Call) -> Result<Ret, Fail> {
    let path: String = call.args.get("path")?;
    let view: View = call.args.get::<String>("view")?.parse()?;
    let objects = faults::with_meshes(&call.state.scene, &objects(call)?);
    let reference = match call.state.references.get(&path) {
        Some(reference) => Rc::clone(reference),
        None => {
            let bytes = files::read(call.state, &path)?;
            let reference = Reference::read(&bytes);
            let reference = reference.map_err(|error| Fail(format!("'{path}': {error}")))?;
            let reference = Rc::new(reference);
            let known = &mut call.state.references;
            known.insert(path, Rc::clone(&reference));
            reference
        }
    };
    let found = clai_render::compare(&call.state.scene, Some(&objects), view, &reference)?;
    let text = Ret::Text(found.to_string());
    Ok(Ret::Several(vec![Ret::Num(found.score), text]))
}

/// Warnings of the same kind that one call may cause.
const MAX_LINES: usize = 3;

fn expect(call: &mut Call) -> Result<Ret, Fail> {
    let objects = objects(call)?;
    let (args, scene) = (&call.args, &call.state.scene);
    let mut problems: Vec<String> = Vec::new();
    if let Some(budget) = args.opt::<u32>("tris")? {
        problems.extend(over_budget(scene, &objects, budget));
    }
    if let Some(wanted) = args.opt::<DVec3>("size")? {
        let below = faults::with_meshes(scene, &objects);
        let bounds = scene.bounds(below)?;
        let size = bounds.map_or(DVec3::ZERO, |bounds| bounds.size());
        let most = args.get::<f64>("tolerance")? * wanted.max_element();
        if !(size - wanted).abs().cmple(DVec3::splat(most)).all() {
            let (size, wanted) = (vector(size), vector(wanted));
            problems.push(format!("the size is {size}, not {wanted}"));
        }
    }
    if args.get("connected")? {
        let parts = faults::floating(scene, &objects).into_iter();
        let parts = parts.map(|part| format!("{} {}", part.names(scene), part.describe(scene)));
        problems.extend(some(parts.collect()));
    }
    if let Some(depth) = args.opt::<f64>("overlap")? {
        let found = overlaps(scene, &objects, depth).into_iter();
        let found = found.map(|(pair, overlap)| {
            let [a, b] = pair.map(|id| scene.node(id).map_or("", |node| node.name()));
            let depth = overlap.depth.map(|depth| format!(" by {}", number(depth)));
            format!("{a} and {b} overlap{}", depth.unwrap_or_default())
        });
        problems.extend(some(found.collect()));
    }
    if args.get("clean")? {
        let found = faults::search(scene, &objects, false).into_iter();
        let found = found.map(|(id, finding)| {
            let name = scene.node(id).map_or("", |node| node.name());
            format!("{name} {}", faults::describe(scene, id, &finding))
        });
        problems.extend(some(found.collect()));
    }
    let is_met = problems.is_empty();
    let problems = problems.into_iter();
    let problems = problems.map(|problem| format!("expect: {problem}"));
    call.state.warnings.extend(problems);
    Ok(Ret::Bool(is_met))
}

/// The first lines and how many more there are.
fn some(mut lines: Vec<String>) -> Vec<String> {
    if let Some(rest) = lines.len().checked_sub(MAX_LINES).filter(|rest| *rest > 0) {
        lines.truncate(MAX_LINES);
        if let Some(last) = lines.last_mut() {
            last.push_str(&format!(", and {rest} more like this"));
        }
    }
    lines
}

/// Names the objects that need the most triangles if there are too many.
fn over_budget(scene: &Scene, objects: &[NodeId], budget: u32) -> Option<String> {
    let objects = faults::with_meshes(scene, objects);
    let nodes = objects.iter().filter_map(|&id| scene.node(id).ok());
    let counted = nodes.filter_map(|node| Some((node.name(), triangles(node.mesh()?))));
    let counted: Vec<(&str, usize)> = counted.collect();
    let sum: usize = counted.iter().map(|(_, count)| count).sum();
    if sum <= budget as usize {
        return None;
    }
    let groups = share(counted.iter().map(|(name, _)| without_numbers(name)));
    let mut groups: Vec<(String, usize)> = groups
        .into_iter()
        .map(|members| {
            let (first, last) = (counted[members[0]].0, counted[members[members.len() - 1]].0);
            let sum = members.iter().map(|&i| counted[i].1).sum();
            (names(first, last, members.len()), sum)
        })
        .collect();
    groups.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    let most = groups.iter().take(MAX_LINES);
    let most: Vec<String> = most
        .map(|(name, count)| format!("{name} {count}"))
        .collect();
    Some(format!(
        "{sum} triangles instead of up to {budget}, most of them in {}",
        most.join(", ")
    ))
}
