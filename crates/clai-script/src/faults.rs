//! Faults of meshes, described for agents.

use crate::format::{Entry, list, number};
use clai_mesh::{Bodies, Fault, Finding, Mesh};
use clai_scene::{NodeId, Scene};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Objects and everything below them that has a mesh, each only once.
pub fn with_meshes(scene: &Scene, objects: &[NodeId]) -> Vec<NodeId> {
    let below = objects.iter().filter_map(|&id| scene.subtree(id).ok());
    let mut seen = HashSet::new();
    let below = below.flatten().filter(|id| seen.insert(*id));
    below.filter(|&id| scene.mesh(id).is_ok()).collect()
}

/// The faults of objects and of everything below them.
pub fn search(scene: &Scene, objects: &[NodeId], strict: bool) -> Vec<(NodeId, Finding)> {
    // Instances have the same mesh
    let mut known: HashMap<*const Mesh, Vec<Finding>> = HashMap::new();
    let mut found = Vec::new();
    for id in with_meshes(scene, objects) {
        let Some(mesh) = scene.node(id).ok().and_then(|node| node.mesh()) else {
            continue;
        };
        let findings = known
            .entry(Arc::as_ptr(mesh))
            .or_insert_with(|| mesh.lint(strict));
        found.extend(findings.iter().map(|finding| (id, finding.clone())));
    }
    found
}

/// Objects that touch each other, but nothing that stands on the ground.
pub struct Floating {
    pub objects: Vec<NodeId>,
    /// Whether the objects float completely, and not only pieces of them.
    pub is_whole: bool,
    size: f64,
    pub nearest: Option<(NodeId, f64)>,
}

/// Parts that have no contact with the others, among objects and everything below them.
pub fn floating(scene: &Scene, objects: &[NodeId]) -> Vec<Floating> {
    let objects = with_meshes(scene, objects);
    let mut bodies = Bodies::default();
    for &id in &objects {
        if let (Ok(mesh), Ok(world)) = (scene.mesh(id), scene.world(id)) {
            bodies.add(mesh, &world);
        }
    }
    let found = bodies.floating().into_iter().map(|floating| Floating {
        objects: floating.bodies.iter().map(|&i| objects[i]).collect(),
        is_whole: floating.is_whole,
        size: floating.size,
        nearest: floating.nearest.map(|(i, gap)| (objects[i], gap)),
    });
    found.collect()
}

/// A part whose gap is larger, relative to its size, was probably put there on purpose.
const MISSED: f64 = 0.25;

/// Most names in a line about objects that float together.
const MAX_NAMES: usize = 3;

impl Floating {
    pub fn names(&self, scene: &Scene) -> String {
        let names = self.objects.iter().take(MAX_NAMES);
        let names = names.filter_map(|&id| scene.node(id).ok().map(|node| node.name()));
        let mut text = names.collect::<Vec<_>>().join(", ");
        if self.objects.len() > MAX_NAMES {
            text.push_str(&format!(" and {} more", self.objects.len() - MAX_NAMES));
        }
        match self.is_whole {
            true => text,
            false => format!("a piece of {text}"),
        }
    }

    /// What stands after the names.
    pub fn describe(&self, scene: &Scene) -> String {
        let verb = match self.is_whole && self.objects.len() > 1 {
            true => "float",
            false => "floats",
        };
        let nearest = self.nearest.and_then(|(id, gap)| {
            let name = match self.objects[..] == [id] {
                true => "the rest",
                false => scene.node(id).ok()?.name(),
            };
            Some(format!(", {} from {name}", number(gap)))
        });
        verb.to_owned() + &nearest.unwrap_or_default()
    }
}

/// One line for each fault and each part that just misses another one. Objects that differ only
/// in their numbers share one.
pub fn lines(scene: &Scene, objects: &[NodeId], max_lines: usize) -> Vec<String> {
    let found = search(scene, objects, false);
    let mut floating = floating(scene, objects);
    floating.retain(|part| {
        part.nearest
            .is_some_and(|(_, gap)| gap < MISSED * part.size)
    });
    let names: Vec<String> = floating.iter().map(|part| part.names(scene)).collect();
    let faults = found.iter().filter_map(|(id, finding)| {
        Some(Entry {
            prefix: "! ",
            name: scene.node(*id).ok()?.name(),
            text: describe(scene, *id, finding),
        })
    });
    let floating = floating.iter().zip(&names).map(|(part, name)| Entry {
        prefix: "! ",
        name,
        text: part.describe(scene),
    });
    list(&faults.chain(floating).collect::<Vec<_>>(), max_lines)
}

pub fn name(fault: Fault) -> &'static str {
    match fault {
        Fault::Loose => "loose",
        Fault::Seam => "seam",
        Fault::Hole(_) => "hole",
        Fault::Inverted => "inverted",
        Fault::Degenerate => "degenerate",
        Fault::Double => "double",
        Fault::Crossing => "crossing",
        Fault::Bent => "bent",
        Fault::Faceted(_) => "faceted",
        Fault::Shading => "shading",
        Fault::Sliver => "sliver",
        Fault::Pole => "pole",
        Fault::Ngon => "ngon",
    }
}

/// What is wrong and how to remove it.
pub fn describe(scene: &Scene, object: NodeId, finding: &Finding) -> String {
    let count = scene.mesh(object).map(|mesh| mesh.count(&finding.part));
    let count = count.ok().and_then(Result::ok).unwrap_or(0);
    let some = |one: &str, many: &str| match count {
        1 => format!("1 {one}"),
        _ => format!("{count} {many}"),
    };
    let faces = || some("face", "faces");
    let edges = || some("edge", "edges");
    match finding.fault {
        Fault::Loose => format!("{} without faces: repair()", some("vertex", "vertices")),
        Fault::Seam => format!("{} in the same place but not connected: repair()", edges()),
        Fault::Hole(holes) => {
            let holes = match holes {
                1 => "1 hole".to_owned(),
                _ => format!("{holes} holes"),
            };
            format!(
                "{holes} with {}, the back of the faces is visible: fill() or solidify()",
                edges()
            )
        }
        Fault::Inverted => format!("{} inside out: repair()", faces()),
        Fault::Degenerate => format!("{} without area: repair()", faces()),
        Fault::Double => format!(
            "{} on each other in the same plane, they flicker: repair() if one is a copy, otherwise union() or move it",
            faces()
        ),
        Fault::Crossing => format!("{} cut through the surface they belong to", faces()),
        Fault::Bent => format!("{} not flat: repair() divides them", faces()),
        Fault::Faceted(angle) => format!(
            "{} of a round side look hard at {angle:.0} degrees: more seg or shade()",
            edges()
        ),
        Fault::Shading => format!("{} with wrong normals: repair() or shade()", faces()),
        Fault::Sliver => format!(
            "{} like needles on a round side",
            some("triangle", "triangles")
        ),
        Fault::Pole => format!(
            "{} with very uneven faces around it on a round side",
            some("vertex", "vertices")
        ),
        Fault::Ngon => format!("{} with more than 4 corners", faces()),
    }
}
