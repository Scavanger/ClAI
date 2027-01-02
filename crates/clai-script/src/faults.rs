//! Faults of meshes, described for agents.

use crate::format::{Entry, list};
use clai_mesh::{Fault, Finding, Mesh};
use clai_scene::{NodeId, Scene};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// The faults of objects and of everything below them.
pub fn search(scene: &Scene, objects: &[NodeId], strict: bool) -> Vec<(NodeId, Finding)> {
    let below = objects.iter().filter_map(|&id| scene.subtree(id).ok());
    let mut seen = HashSet::new();
    let below = below.flatten().filter(|id| seen.insert(*id));
    // Instances have the same mesh
    let mut known: HashMap<*const Mesh, Vec<Finding>> = HashMap::new();
    let mut found = Vec::new();
    for id in below {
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

/// One line for each fault. Objects that differ only in their numbers share one.
pub fn lines(scene: &Scene, objects: &[NodeId], max_lines: usize) -> Vec<String> {
    let found = search(scene, objects, false);
    let entries = found.iter().filter_map(|(id, finding)| {
        Some(Entry {
            prefix: "! ",
            name: scene.node(*id).ok()?.name(),
            text: describe(scene, *id, finding),
        })
    });
    list(&entries.collect::<Vec<_>>(), max_lines)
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
            "{} on each other in the same plane, they flicker: move a part or use union()",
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
