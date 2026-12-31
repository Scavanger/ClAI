//! Short descriptions of scenes and objects.

use crate::api::shapes::degrees;
use crate::args;
use crate::call::Fail;
use crate::format::{Entry, list, number, summary, vector, without_numbers};
use clai_mesh::glam::{DAffine3, DVec3};
use clai_mesh::{Bounds, Domain, Element, Mesh, Selection, TagQuery};
use clai_scene::{NodeId, Scene};

const MAX_LINES: usize = 50;
const MAX_TAGS: usize = 40;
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

fn triangles(mesh: &Mesh) -> usize {
    let corners = mesh.faces().map(|f| mesh.face_halves(f).count());
    corners.map(|n| n.saturating_sub(2)).sum()
}

fn extent(bounds: Bounds) -> String {
    let [size, min, max] = [bounds.size(), bounds.min, bounds.max].map(vector);
    format!("size {size}, from {min} to {max}")
}

/// All objects of a scene with one line each. Children are indented.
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

    let mut entries = Vec::new();
    // The next object last, with its depth
    let mut open: Vec<(NodeId, usize)> = Vec::new();
    open.extend(scene.children(None).into_iter().rev().map(|id| (id, 0)));
    while let Some((id, depth)) = open.pop() {
        let children = scene.children(Some(id));
        open.extend(children.into_iter().rev().map(|child| (child, depth + 1)));
        let Ok(node) = scene.node(id) else {
            continue;
        };
        let size = match size_of(scene, id) {
            Some(size) => format!(", {}", vector(size)),
            None => String::new(),
        };
        let parent = node.parent().and_then(|parent| scene.node(parent).ok());
        entries.push(Entry {
            prefix: "  ".repeat(depth),
            name: node.name(),
            text: summary(node) + &size,
            scope: parent.map_or(String::new(), |parent| without_numbers(parent.name())),
        });
    }
    let mut lines = list(&entries, MAX_LINES);
    lines.insert(0, header);
    lines.join("\n")
}

/// Size of an object, or of everything in a group.
fn size_of(scene: &Scene, id: NodeId) -> Option<DVec3> {
    let ids = match scene.node(id).ok()?.mesh() {
        Some(_) => vec![id],
        None => scene.subtree(id).ok()?,
    };
    Some(scene.bounds(ids).ok()??.size())
}

/// Everything worth knowing about one object. Measures are in scene coordinates.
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
    let children = scene.children(Some(id));
    let children: Vec<Entry> = children
        .iter()
        .filter_map(|&child| scene.node(child).ok())
        .map(|child| Entry {
            prefix: "  ".to_owned(),
            name: child.name(),
            text: summary(child),
            scope: String::new(),
        })
        .collect();
    if !children.is_empty() {
        lines.push("children:".to_owned());
        lines.extend(list(&children, MAX_LINES));
    }
    Ok(lines.join("\n"))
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
    let layers: Vec<&str> = [Domain::Vert, Domain::Corner, Domain::Edge, Domain::Face]
        .into_iter()
        .flat_map(|domain| mesh.attrs(domain).iter().map(|(name, _)| name))
        .collect();
    if !layers.is_empty() {
        lines.push(format!("layers: {}", layers.join(", ")));
    }
    lines
}
