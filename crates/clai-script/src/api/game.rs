//! Functions that prepare models for game engines.

use super::files;
use crate::call::{Call, Fail, Ret};
use crate::registry::{Default, Func, Kind, On, Options, Param, Topic};
use clai_io::{App, Layout};
use clai_mesh::glam::DAffine3;
use clai_mesh::{Hulls, Mesh, Reducer};
use clai_scene::{NodeId, Scene, Transform};
use std::collections::HashMap;
use std::sync::Arc;

pub const TOPIC: Topic = Topic {
    name: "game",
    doc: "Fewer triangles, levels of detail and collision hulls. Finish the model \
          first: export_game makes everything again from the current state, and the scene keeps \
          only the model itself. Put the parts of one prop below one object. Before you reduce \
          the model itself, try it with a duplicate and look at both.",
    is_special: true,
    example: "",
    funcs: FUNCS,
};

const ERROR: Param = Param::with(
    "error",
    Kind::Num,
    Default::Num(0.05),
    "how much larger than the shape the hulls may be, 0.05 is 5 % of its volume",
);

const VERTS: Param = Param::with(
    "verts",
    Kind::Int,
    Default::Int(32),
    "largest number of vertices of a hull",
);

const ENGINES: &[&str] = &["unity", "godot", "unreal"];

/// Levels of detail must not differ more from the object, relative to its size.
const MAX_ERROR: f64 = 0.1;
/// A level of detail that saves less is useless.
const WORTH: f64 = 0.9;
const MAX_LEVELS: usize = 8;
const MAX_HULLS: u32 = 256;

const FUNCS: &[Func] = &[
    Func {
        on: On::Object,
        name: "reduce",
        params: &[],
        options: Options {
            list: None,
            groups: &[&[
                Param::optional("tris", Kind::Int, "how many triangles may remain"),
                Param::optional(
                    "error",
                    Kind::Num,
                    "how far the surface may move, as a length",
                ),
            ]],
        },
        returns: "object",
        doc: "Removes the details that matter least, from the object and everything below it, \
              until the number of triangles or the error is reached. Borders of your own tags, such \
              as mat.wood, and of texture coordinates stay, and closed meshes stay closed. Do it at \
              the end, since loops and the edges of bevels are gone afterwards.",
        example: r#"local ball = sphere("ball", {r = 0.5, seg = 48})
ball:duplicate("far"):move({1.5, 0, 0}):reduce({tris = 200})
ball:reduce({error = 0.002})
print(ball:stats().triangles)"#,
        run: reduce,
    },
    Func {
        on: On::Object,
        name: "hulls",
        params: &[Param::with(
            "max",
            Kind::Int,
            Default::Int(8),
            "largest number of hulls",
        )],
        options: Options {
            list: None,
            groups: &[&[ERROR, VERTS]],
        },
        returns: "list of objects",
        doc: "Creates convex hulls around the object and everything below it, as engines need them \
              for collisions. They are new objects in the same place, named like table_hull1. \
              export_game makes its own, so delete these after a look at them.",
        example: r#"local table = box("table", {1, 0.05, 1, at = {0, 0.7, 0}})
for x = -1, 1, 2 do
  table:union(box("leg" .. x, {0.05, 0.7, 0.9, at = {x * 0.4, 0.35, 0}}))
end
print(#table:hulls(4))"#,
        run: hulls,
    },
    Func {
        on: On::Global,
        name: "export_game",
        params: &[
            Param::required("path", Kind::Text, "file name with extension"),
            Param::optional(
                "objects",
                Kind::Objects,
                "each of them gets its own levels and hulls, together with everything below it, all \
                 objects without a parent if missing",
            ),
        ],
        options: Options {
            list: None,
            groups: &[&[
                Param::optional(
                    "lods",
                    Kind::Nums,
                    "triangles of each further level, up to 1 as a part of all, above as a number, \
                     {0.5, 0.25, 0.1} if missing, {} for none",
                ),
                Param::with(
                    "hulls",
                    Kind::Int,
                    Default::Int(8),
                    "largest number of collision hulls of each object, 0 for none",
                ),
                ERROR,
                VERTS,
                Param::with(
                    "engine",
                    Kind::Choice(ENGINES),
                    Default::Text("unity"),
                    "sets the axes and the unit as for export, and how the hulls are named: \
                     table_col1, table_col1-convcolonly or UCX_table_LOD0_01",
                ),
            ]],
        },
        returns: "text",
        doc: "Writes objects like export does, with levels of detail and collision hulls. An \
              object table becomes a group with table_LOD0, table_LOD1 and so on, and its hulls. \
              Levels that would save less than a tenth are left out. Returns what each object got.",
        example: r#"local vase = lathe("vase", {{0, 0}, {0.1, 0}, {0.15, 0.2}, {0.05, 0.3}, {0, 0.3}})
print(export_game("vase.glb"))
export_game("vase_godot.glb", vase, {lods = {}, hulls = 1, engine = "godot"})"#,
        run: export_game,
    },
];

/// The meshes of an object and everything below it, relative to the object.
struct Parts {
    /// Every node that has a mesh, and the number of the mesh.
    nodes: Vec<(NodeId, usize)>,
    /// Each mesh only once, with its first place.
    meshes: Vec<(Arc<Mesh>, DAffine3)>,
    /// All places.
    places: Vec<DAffine3>,
    /// The scale of the object in the scene.
    scale: DAffine3,
}

impl Parts {
    fn new(scene: &Scene, object: NodeId) -> Result<Self, Fail> {
        let world = scene.world(object)?;
        let (scale, _, _) = world.to_scale_rotation_translation();
        let mut parts = Self {
            nodes: Vec::new(),
            meshes: Vec::new(),
            places: Vec::new(),
            scale: DAffine3::from_scale(scale),
        };
        let mut place_of: HashMap<NodeId, DAffine3> = HashMap::new();
        for id in scene.subtree(object)? {
            let node = scene.node(id)?;
            let above = node.parent().and_then(|parent| place_of.get(&parent));
            let place = match above {
                Some(above) => *above * node.transform().to_affine(),
                None => DAffine3::IDENTITY,
            };
            place_of.insert(id, place);
            let Some(mesh) = node.mesh().filter(|mesh| mesh.face_count() > 0) else {
                continue;
            };
            let known = parts.meshes.iter();
            let known = known.take_while(|(other, _)| !Arc::ptr_eq(other, mesh));
            let index = known.count();
            if index == parts.meshes.len() {
                parts.meshes.push((mesh.clone(), place));
            }
            parts.nodes.push((id, index));
            parts.places.push(place);
        }
        if parts.nodes.is_empty() {
            let name = scene.node(object)?.name();
            return Err(Fail(format!("'{name}' has no faces")));
        }
        Ok(parts)
    }

    /// The same for objects that get the same levels and hulls.
    fn key(&self) -> Vec<u64> {
        let meshes = self.nodes.iter().map(|&(_, mesh)| &self.meshes[mesh].0);
        let meshes = meshes.map(|mesh| Arc::as_ptr(mesh) as u64);
        let places = self.places.iter().flat_map(DAffine3::to_cols_array);
        // The scale is calculated, so it has rounding errors
        let scale = self.scale.to_cols_array();
        let scale = scale.map(|n| (n * 1e6).round().to_bits());
        let places = places.map(f64::to_bits);
        meshes.chain(places).chain(scale).collect()
    }

    fn reducer(&self) -> Reducer<'_> {
        let mut counts = vec![0; self.meshes.len()];
        for &(_, mesh) in &self.nodes {
            counts[mesh] += 1;
        }
        let meshes = self.meshes.iter().zip(counts);
        Reducer::new(meshes.map(|((mesh, place), count)| (&**mesh, self.scale * *place, count)))
    }

    fn hulls(&self, hulls: Hulls) -> Result<Vec<Arc<Mesh>>, Fail> {
        let meshes = self.nodes.iter().zip(&self.places);
        let meshes = meshes.map(|(&(_, mesh), place)| {
            let mut mesh = Mesh::clone(&self.meshes[mesh].0);
            mesh.transform(place);
            mesh
        });
        let hulls = hulls.around(&meshes.collect::<Vec<Mesh>>())?;
        Ok(hulls.into_iter().map(Arc::new).collect())
    }
}

fn reduce(call: &mut Call) -> Result<Ret, Fail> {
    let object = call.object()?;
    let triangles: Option<u32> = call.args.opt("tris")?;
    let error: Option<f64> = call.args.opt("error")?;
    if triangles.is_none() && error.is_none() {
        return Err(Fail::new("give 'tris', 'error' or both"));
    }
    let scene = &mut call.state.scene;
    let parts = Parts::new(scene, object)?;
    let reducer = parts.reducer().keep_all();
    let triangles = triangles.unwrap_or(0) as usize;
    let (meshes, _) = reducer.reduce(triangles, error.unwrap_or(f64::INFINITY))?;
    let meshes: Vec<Option<Arc<Mesh>>> = meshes.into_iter().map(|m| m.map(Arc::new)).collect();
    for &(id, mesh) in &parts.nodes {
        if let Some(mesh) = &meshes[mesh] {
            scene.set_mesh(id, Some(mesh.clone()))?;
        }
    }
    Ok(Ret::Object(object))
}

/// The options for hulls, `None` if there should not be any.
fn hull_options(call: &Call, max: &str) -> Result<Option<Hulls>, Fail> {
    let max: u32 = call.args.get(max)?;
    if max > MAX_HULLS {
        return Err(Fail(format!("at most {MAX_HULLS} hulls are possible")));
    }
    let verts: u32 = call.args.get("verts")?;
    if !(4..=255).contains(&verts) {
        return Err(Fail(format!("'verts' must be from 4 to 255, got {verts}")));
    }
    let hulls = Hulls {
        max: max as usize,
        error: call.args.get("error")?,
        verts: verts as usize,
    };
    Ok((max > 0).then_some(hulls))
}

fn hulls(call: &mut Call) -> Result<Ret, Fail> {
    let object = call.object()?;
    let Some(options) = hull_options(call, "max")? else {
        return Err(Fail::new("'max' must be at least 1"));
    };
    let scene = &mut call.state.scene;
    let hulls = Parts::new(scene, object)?.hulls(options)?;
    let node = scene.node(object)?;
    let (name, parent, transform) = (node.name().to_owned(), node.parent(), node.transform());
    let mut objects = Vec::new();
    for (i, mesh) in hulls.into_iter().enumerate() {
        let name = scene.free_name(&format!("{name}_hull{}", i + 1));
        let hull = scene.add(&name, Some(mesh))?;
        scene.attach(hull, parent, transform)?;
        objects.push(hull);
    }
    Ok(Ret::objects(objects))
}

/// What an object gets in addition.
#[derive(Clone)]
struct Extras {
    /// The meshes of each further level, `None` for parts that are too small there.
    levels: Vec<Vec<Option<Arc<Mesh>>>>,
    /// The triangles of all levels.
    counts: Vec<usize>,
    hulls: Vec<Arc<Mesh>>,
}

impl Extras {
    fn new(parts: &Parts, lods: &[f64], hulls: Option<Hulls>) -> Result<Self, Fail> {
        let reducer = parts.reducer();
        let all = reducer.triangles();
        let (mut levels, mut counts) = (Vec::new(), vec![all]);
        for &lod in lods {
            let triangles = match lod <= 1.0 {
                true => lod * all as f64,
                false => lod,
            };
            let (meshes, _) = reducer.reduce(triangles as usize, MAX_ERROR * reducer.size())?;
            let nodes = parts
                .nodes
                .iter()
                .filter_map(|&(_, mesh)| meshes[mesh].as_ref());
            let count: usize = nodes.map(Mesh::triangle_count).sum();
            let last = counts.last().copied().unwrap_or(all);
            if count as f64 <= WORTH * last as f64 {
                levels.push(meshes.into_iter().map(|m| m.map(Arc::new)).collect());
                counts.push(count);
            }
        }
        let hulls = hulls.map(|hulls| parts.hulls(hulls)).transpose()?;
        Ok(Self {
            levels,
            counts,
            hulls: hulls.unwrap_or_default(),
        })
    }

    /// Adds them to a scene. Returns the object that contains everything.
    fn add(
        &self,
        scene: &mut Scene,
        object: NodeId,
        parts: &Parts,
        engine: &str,
    ) -> Result<NodeId, Fail> {
        let node = scene.node(object)?;
        let name = node.name().to_owned();
        let (parent, transform) = (node.parent(), node.transform());
        let subtree = scene.subtree(object)?;
        // Made before the object gets another name, which is a part of the names below it
        let mut levels = vec![object];
        for (i, meshes) in self.levels.iter().enumerate() {
            let copy = scene.copy(&subtree, &format!("{name}_LOD{}", i + 1), false)?;
            // Both are in the same order
            let copies: HashMap<NodeId, NodeId> =
                subtree.iter().copied().zip(scene.subtree(copy)?).collect();
            for (id, mesh) in &parts.nodes {
                scene.set_mesh(copies[id], meshes[*mesh].clone())?;
            }
            // Children come after their parents
            for id in subtree.iter().skip(1).rev().map(|id| copies[id]) {
                if scene.mesh(id).is_err() && scene.children(Some(id)).is_empty() {
                    scene.remove(id)?;
                }
            }
            levels.push(copy);
        }
        let (mut whole, mut shown) = (object, name.clone());
        if levels.len() > 1 {
            shown = format!("{name}_LOD0");
            scene.rename(object, &shown)?;
            whole = scene.add(&name, None)?;
            scene.attach(whole, parent, transform)?;
            for level in levels {
                scene.attach(level, Some(whole), Transform::IDENTITY)?;
            }
        }
        for (i, hull) in self.hulls.iter().enumerate() {
            let i = i + 1;
            let name = match engine {
                "godot" => format!("{name}_col{i}-convcolonly"),
                "unreal" => format!("UCX_{shown}_{i:02}"),
                _ => format!("{name}_col{i}"),
            };
            let hull = scene.add(&name, Some(hull.clone()))?;
            scene.attach(hull, Some(whole), Transform::IDENTITY)?;
        }
        Ok(whole)
    }

    fn describe(&self, name: &str) -> String {
        let mut parts: Vec<String> = Vec::new();
        for (i, count) in self.counts.iter().enumerate() {
            parts.push(format!("LOD{i} {count}"));
        }
        let hulls = match self.hulls.len() {
            0 => String::new(),
            1 => ", 1 hull".to_owned(),
            count => format!(", {count} hulls"),
        };
        format!("{name}: {} triangles{hulls}", parts.join(", "))
    }
}

fn levels(call: &Call) -> Result<Vec<f64>, Fail> {
    let lods: Option<Vec<f64>> = call.args.opt("lods")?;
    let lods = lods.unwrap_or_else(|| vec![0.5, 0.25, 0.1]);
    if lods.len() > MAX_LEVELS {
        return Err(Fail(format!("at most {MAX_LEVELS} levels are possible")));
    }
    match lods.iter().find(|&&lod| lod <= 0.0) {
        Some(_) => Err(Fail::new("'lods' must be larger than 0")),
        None => Ok(lods),
    }
}

fn export_game(call: &mut Call) -> Result<Ret, Fail> {
    let path: String = call.args.get("path")?;
    let (lods, hulls) = (levels(call)?, hull_options(call, "hulls")?);
    let engine: String = call.args.get("engine")?;
    let mut scene = call.state.scene.clone();
    let objects: Option<Vec<NodeId>> = call.args.opt("objects")?;
    let objects = objects.unwrap_or_else(|| scene.children(None));
    // An object below another one belongs to that
    let mut roots: Vec<NodeId> = Vec::new();
    for &id in &objects {
        let others = objects.iter().filter(|&&other| other != id);
        let mut below = others.filter_map(|&other| scene.subtree(other).ok());
        if !roots.contains(&id) && !below.any(|below| below.contains(&id)) {
            roots.push(id);
        }
    }

    // Instances get the same ones
    let mut known: HashMap<Vec<u64>, Extras> = HashMap::new();
    let (mut whole, mut lines) = (Vec::new(), Vec::new());
    for id in roots {
        let parts = Parts::new(&scene, id)?;
        let key = parts.key();
        let extras = match known.get(&key) {
            Some(extras) => extras.clone(),
            None => Extras::new(&parts, &lods, hulls)?,
        };
        lines.push(extras.describe(scene.node(id)?.name()));
        whole.push(extras.add(&mut scene, id, &parts, &engine)?);
        known.insert(key, extras);
    }
    let layout = Layout {
        app: App::of(&engine),
        ..Layout::default()
    };
    let files = files::convert(call.state, &path, &scene, &whole, layout)?;
    files::write(call.state, &path, files)?;
    files::warn_about_faults(call.state, &objects);
    Ok(Ret::Text(lines.join("\n")))
}
