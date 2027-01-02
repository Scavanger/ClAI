//! Short descriptions of scenes and objects.

use crate::api::shapes::degrees;
use crate::args;
use crate::call::Fail;
use crate::faults;
use crate::format::{Entry, list, more, names, number, share, summary, vector, without_numbers};
use clai_mesh::glam::{DAffine3, DVec3};
use clai_mesh::{Bounds, Domain, Element, Mesh, Selection, TagQuery};
use clai_scene::{Node, NodeId, Scene};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

const MAX_LINES: usize = 50;
const MAX_TAGS: usize = 40;
const MAX_FAULTS: usize = 10;
const ELEMENTS: [Element; 3] = [Element::Face, Element::Edge, Element::Vert];

/// The object with this name. The error suggests a similar one.
pub fn find(scene: &Scene, name: &str) -> Result<NodeId, String> {
    args::find(name, scene).map_err(|Fail(message)| message)
}

/// The faces of an object that match a tag query, or the edges or vertices if no face does.
pub fn find_part(scene: &Scene, object: NodeId, query: &str) -> Result<Selection, String> {
    let text = |error: &dyn std::error::Error| error.to_string();
    let mesh = scene.mesh(object).map_err(|e| text(&e))?;
    let query: TagQuery = query.parse().map_err(|e| text(&e))?;
    let parts = ELEMENTS.map(|element| mesh.select(element, &query));
    let is_empty = |part: &Selection| mesh.count(part).is_ok_and(|count| count == 0);
    parts.into_iter().find(|p| !is_empty(p)).ok_or_else(|| {
        let name = scene.node(object).map_or("", |node| node.name());
        let tags = ELEMENTS.map(|element| tag_names(mesh, element));
        let [faces, edges, verts] = &tags;
        let all: Vec<&str> = [faces, edges, verts]
            .into_iter()
            .flatten()
            .copied()
            .collect();
        format!(
            "nothing in '{name}' has these tags, there is: {}",
            all.join(", ")
        )
    })
}

fn tag_names(mesh: &Mesh, element: Element) -> Vec<&str> {
    let counts = mesh.tag_counts(element).into_iter();
    counts.map(|(tag, _)| tag).take(MAX_TAGS).collect()
}

pub(crate) fn triangles(mesh: &Mesh) -> usize {
    let corners = mesh.faces().map(|f| mesh.face_halves(f).count());
    corners.map(|n| n.saturating_sub(2)).sum()
}

fn extent(bounds: Bounds) -> String {
    let [size, min, max] = [bounds.size(), bounds.min, bounds.max].map(vector);
    format!("size {size}, from {min} to {max}")
}

/// All objects of a scene, children indented, and their faults.
pub fn scene(scene: &Scene) -> String {
    if scene.is_empty() {
        return "the scene is empty".to_owned();
    }
    let meshes = || scene.iter().filter_map(|(_, node)| node.mesh());
    let faces: usize = meshes().map(|mesh| mesh.face_count()).sum();
    let tris: usize = meshes().map(|mesh| triangles(mesh)).sum();
    let mut header = format!("{} objects, {faces}f, {tris} triangles", scene.len());
    if let Ok(Some(bounds)) = scene.bounds(scene.iter().map(|(id, _)| id)) {
        header.push_str(&format!(", {}", extent(bounds)));
    }

    let mut lines = vec![header];
    lines.extend(tree(scene));
    lines.extend(faults::lines(scene, &scene.children(None), MAX_FAULTS));
    lines.join("\n")
}

type Named<'a> = (NodeId, &'a Node);

/// Objects that differ only in the numbers of their names share a line if everything below
/// them is the same as well. Then only the children of the first one are listed.
fn tree(scene: &Scene) -> Vec<String> {
    let mut children: HashMap<Option<NodeId>, Vec<Named>> = HashMap::new();
    for (id, node) in scene.iter() {
        children.entry(node.parent()).or_default().push((id, node));
    }
    let below = |id| children.get(&id).map_or(&[][..], Vec::as_slice);

    // Parents before their children. A recursion could need too much stack
    let mut order: Vec<Named> = below(None).to_vec();
    let mut next = 0;
    while next < order.len() {
        order.extend(below(Some(order[next].0)));
        next += 1;
    }
    let mut texts: HashMap<NodeId, String> = HashMap::new();
    let mut hashes: HashMap<NodeId, u64> = HashMap::new();
    for &(id, node) in order.iter().rev() {
        let size = size_of(scene, id).map(|size| format!(", {}", vector(size)));
        let text = summary(node) + &size.unwrap_or_default();
        let mut hasher = DefaultHasher::new();
        without_numbers(node.name()).hash(&mut hasher);
        text.hash(&mut hasher);
        for (child, _) in below(Some(id)) {
            hashes.get(child).hash(&mut hasher);
        }
        hashes.insert(id, hasher.finish());
        texts.insert(id, text);
    }

    let mut lines = Vec::new();
    let mut shown = 0;
    // The next line last, with its depth and the number of objects like the first one
    let mut open: Vec<(Vec<Named>, usize, usize)> = Vec::new();
    let roots = shared(below(None), &hashes).into_iter().rev();
    open.extend(roots.map(|nodes| (nodes, 0, 1)));
    while let Some((nodes, depth, times)) = open.pop() {
        if lines.len() == MAX_LINES {
            lines.push(more(scene.len() - shown));
            break;
        }
        let times = times * nodes.len();
        shown += times;
        let (id, first) = nodes[0];
        let last = nodes[nodes.len() - 1].1;
        let names = names(first.name(), last.name(), nodes.len());
        let text = texts.get(&id).map_or("", String::as_str);
        lines.push(format!("{}{names} {text}", "  ".repeat(depth)));
        let children = shared(below(Some(id)), &hashes).into_iter().rev();
        open.extend(children.map(|nodes| (nodes, depth + 1, times)));
    }
    lines
}

/// Puts equal siblings together.
fn shared<'a>(siblings: &[Named<'a>], hashes: &HashMap<NodeId, u64>) -> Vec<Vec<Named<'a>>> {
    let groups = share(siblings.iter().map(|(id, _)| hashes.get(id)));
    let nodes = |members: Vec<usize>| members.into_iter().map(|i| siblings[i]).collect();
    groups.into_iter().map(nodes).collect()
}

/// Size of an object along its own axes. A group is as large as everything in it.
fn size_of(scene: &Scene, id: NodeId) -> Option<DVec3> {
    let world = scene.world(id).ok()?;
    let (scale, _, _) = world.to_scale_rotation_translation();
    if let Some(mesh) = scene.node(id).ok()?.mesh() {
        return Some(mesh.bounds()?.size() * scale.abs());
    }
    let mut result: Option<Bounds> = None;
    for below in scene.subtree(id).ok()? {
        let Ok(mesh) = scene.mesh(below) else {
            continue;
        };
        let to_group = world.inverse() * scene.world(below).ok()?;
        let points = mesh
            .verts()
            .map(|v| to_group.transform_point3(mesh.point(v)));
        if let Some(bounds) = Bounds::of(points) {
            result = Some(result.map_or(bounds, |r| r.union(bounds)));
        }
    }
    Some(result?.size() * scale.abs())
}

/// Everything worth knowing about one object, with the faults of everything below it. Measures
/// are in scene coordinates.
pub fn object(scene: &Scene, id: NodeId) -> Result<String, String> {
    let node = scene.node(id).map_err(|error| error.to_string())?;
    let mut lines = vec![format!("{} {}", node.name(), summary(node))];
    if let Some(mesh) = node.mesh() {
        let world = scene.world(id).map_err(|error| error.to_string())?;
        lines[0].push_str(&format!(", {} triangles", triangles(mesh)));
        lines.extend(mesh_lines(mesh, &world));
    } else {
        let below = scene.subtree(id).map_err(|error| error.to_string())?;
        if let Ok(Some(bounds)) = scene.bounds(below) {
            lines.push(extent(bounds));
        }
    }

    let transform = node.transform();
    let turn = degrees(transform.rotation);
    let mut place = Vec::new();
    if transform.translation != DVec3::ZERO {
        place.push(format!("at {}", vector(transform.translation)));
    }
    if turn.length() > 1e-9 {
        place.push(format!("rot {}", vector(turn)));
    }
    if transform.scale != DVec3::ONE {
        place.push(format!("scale {}", vector(transform.scale)));
    }
    if let Some(parent) = node.parent().and_then(|parent| scene.node(parent).ok()) {
        place.push(format!("parent {}", parent.name()));
    }
    if !place.is_empty() {
        lines.push(place.join(", "));
    }
    let others = scene.instances(id).map_err(|error| error.to_string())?;
    if !others.is_empty() {
        lines.push("edits also change:".to_owned());
        let others = entries(scene, &others, |_| String::new());
        lines.extend(list(&others, MAX_LINES));
    }
    let children = scene.children(Some(id));
    let children = entries(scene, &children, summary);
    if !children.is_empty() {
        lines.push("children:".to_owned());
        lines.extend(list(&children, MAX_LINES));
    }
    lines.extend(faults::lines(scene, &[id], MAX_FAULTS));
    Ok(lines.join("\n"))
}

fn entries<'a>(
    scene: &'a Scene,
    nodes: &[NodeId],
    text: impl Fn(&Node) -> String,
) -> Vec<Entry<'a>> {
    let nodes = nodes.iter().filter_map(|&id| scene.node(id).ok());
    let entry = |node: &'a Node| Entry {
        prefix: "  ",
        name: node.name(),
        text: text(node),
    };
    nodes.map(entry).collect()
}

fn mesh_lines(mesh: &Mesh, world: &DAffine3) -> Vec<String> {
    let mut lines = Vec::new();
    let mut moved = mesh.clone();
    moved.transform(world);
    if let Some(bounds) = moved.bounds() {
        lines.push(extent(bounds));
    }
    let mut measures = format!("area {}", number(moved.area()));
    if mesh.is_closed() {
        measures.push_str(&format!(", volume {}", number(moved.volume())));
    } else {
        let borders = mesh.edges().filter(|&e| mesh.is_border(e)).count();
        measures.push_str(&format!(", {borders} border edges"));
    }
    lines.push(measures);

    let mut sizes = [0; 3];
    for f in mesh.faces() {
        sizes[mesh.face_halves(f).count().clamp(3, 5) - 3] += 1;
    }
    let sizes = sizes.iter().zip(["triangles", "quads", "n-gons"]);
    let sizes: Vec<String> = sizes
        .filter(|(count, _)| **count > 0)
        .map(|(count, name)| format!("{count} {name}"))
        .collect();
    if !sizes.is_empty() {
        lines.push(format!("faces: {}", sizes.join(", ")));
    }
    for element in ELEMENTS {
        let counts = mesh.tag_counts(element);
        let mut tags: Vec<String> = counts
            .iter()
            .take(MAX_TAGS)
            .map(|(tag, count)| format!("{tag} {count}"))
            .collect();
        if counts.len() > MAX_TAGS {
            tags.push(format!("... {} more", counts.len() - MAX_TAGS));
        }
        if !tags.is_empty() {
            lines.push(format!("{element} tags: {}", tags.join(", ")));
        }
    }
    if let Some(stats) = clai_uv::Stats::of(&moved) {
        lines.push(texture(&stats));
    }
    let layers: Vec<&str> = [Domain::Vert, Domain::Corner, Domain::Edge, Domain::Face]
        .into_iter()
        .flat_map(|domain| mesh.attrs(domain).iter().map(|(name, _)| name))
        .collect();
    if !layers.is_empty() {
        lines.push(format!("layers: {}", layers.join(", ")));
    }
    lines
}

/// How the texture coordinates fit.
fn texture(stats: &clai_uv::Stats) -> String {
    let mut text = format!("uv: {} islands", stats.islands);
    if stats.repeats && stats.density > 0.0 {
        text.push_str(&format!(
            ", repeats every {} m",
            number(1.0 / stats.density)
        ));
    } else {
        let pixels = 1024.0 * stats.density;
        text.push_str(&format!(
            ", {:.0} % of the image, {} px per m if it has 1024",
            100.0 * stats.coverage,
            number(pixels.round())
        ));
    }
    text.push_str(&format!(", stretch {:.2}", stats.stretch));
    if stats.unmapped > 0 {
        text.push_str(&format!(", {} faces without uv", stats.unmapped));
    }
    text
}
