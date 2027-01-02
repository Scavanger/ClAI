//! The objects of the scene as the window lists them, and their numbers.

use crate::sheets::numbers;
use clai_mesh::glam::DVec3;
use clai_mesh::{Bounds, Element, Mesh};
use clai_scene::{NodeId, Scene, SceneError};
use std::collections::{HashMap, HashSet};

/// One line of the list.
#[derive(Debug, PartialEq)]
pub struct Row {
    pub id: NodeId,
    pub name: String,
    /// Number of objects above it in the hierarchy.
    pub depth: usize,
    /// Hidden by the user, which also hides everything below it.
    pub is_hidden: bool,
    /// Neither this object nor one above it is hidden.
    pub is_shown: bool,
}

/// All objects with their children below them. Names are used for the hidden ones, because
/// ids change when a file is loaded again.
pub fn rows(scene: &Scene, hidden: &HashSet<String>) -> Vec<Row> {
    let mut children: HashMap<Option<NodeId>, Vec<NodeId>> = HashMap::new();
    for (id, node) in scene.iter() {
        children.entry(node.parent()).or_default().push(id);
    }
    let mut rows = Vec::new();
    // The next one last
    let mut open = vec![(None, 0, true)];
    while let Some((id, depth, mut is_shown)) = open.pop() {
        let mut below = 0;
        if let Some(id) = id
            && let Ok(node) = scene.node(id)
        {
            let is_hidden = hidden.contains(node.name());
            is_shown &= !is_hidden;
            below = depth + 1;
            rows.push(Row {
                id,
                name: node.name().to_owned(),
                depth,
                is_hidden,
                is_shown,
            });
        }
        let children = children.remove(&id).unwrap_or_default();
        open.extend(
            children
                .into_iter()
                .rev()
                .map(|c| (Some(c), below, is_shown)),
        );
    }
    rows
}

/// What some objects consist of.
#[derive(Debug, Default, PartialEq)]
pub struct Counts {
    pub objects: usize,
    pub vertices: usize,
    pub faces: usize,
    pub triangles: usize,
    pub size: DVec3,
}

impl Counts {
    pub fn of(scene: &Scene, objects: &[NodeId]) -> Self {
        let bounds = scene.bounds(objects.iter().copied()).ok().flatten();
        let mut counts = Self {
            size: bounds.map_or(DVec3::ZERO, Bounds::size),
            ..Self::default()
        };
        for mesh in objects.iter().filter_map(|&id| scene.mesh(id).ok()) {
            counts.objects += 1;
            counts.vertices += mesh.vert_count();
            counts.faces += mesh.face_count();
            // A face with n corners consists of n - 2 triangles
            let corners = |f| mesh.face_halves(f).count();
            counts.triangles += mesh
                .faces()
                .map(|f| corners(f).saturating_sub(2))
                .sum::<usize>();
        }
        counts
    }

    /// For example `8 vertices, 6 faces, 12 triangles`.
    pub fn summary(&self) -> String {
        let count = |number: usize, one: &str, many: &str| {
            let name = if number == 1 { one } else { many };
            format!("{} {name}", grouped(number))
        };
        [
            count(self.vertices, "vertex", "vertices"),
            count(self.faces, "face", "faces"),
            count(self.triangles, "triangle", "triangles"),
        ]
        .join(", ")
    }

    pub fn size(&self) -> String {
        let [x, y, z] = self.size.to_array().map(length);
        format!("{x} x {y} x {z} m")
    }
}

/// What the window says about the selected object.
#[derive(Debug, PartialEq)]
pub struct Details {
    pub lines: Vec<String>,
}

impl Details {
    pub fn of(scene: &Scene, id: NodeId) -> Result<Self, SceneError> {
        let below = scene.subtree(id)?;
        let counts = Counts::of(scene, &below);
        let mut lines = vec![counts.size(), counts.summary()];
        match scene.node(id)?.mesh() {
            Some(mesh) => {
                let kind = if mesh.is_closed() { "closed" } else { "open" };
                lines.push(format!("{kind} surface"));
                lines.extend(tags(mesh));
                if let Some(stats) = clai_uv::Stats::of(mesh) {
                    lines.push(format!("texture: {}", numbers(&stats)));
                }
                if counts.objects > 1 {
                    lines.push(format!("with {} objects below it", below.len() - 1));
                }
            }
            None => lines.push(format!("group of {} objects", below.len() - 1)),
        }
        let others = scene.instances(id)?.len();
        if others > 0 {
            lines.push(format!("edited together with {others} other instances"));
        }
        Ok(Self { lines })
    }
}

/// The names of the tags, faces first.
fn tags(mesh: &Mesh) -> Option<String> {
    const MAX: usize = 20;
    let mut names: Vec<&str> = Vec::new();
    for element in [Element::Face, Element::Edge, Element::Vert] {
        for (name, _) in mesh.tag_counts(element) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    let more = match names.len().saturating_sub(MAX) {
        0 => String::new(),
        more => format!(", +{more} more"),
    };
    names.truncate(MAX);
    (!names.is_empty()).then(|| format!("tags: {}{more}", names.join(", ")))
}

/// Puts commas between groups of three digits.
pub fn grouped(number: usize) -> String {
    let digits = number.to_string();
    let mut text = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// A length with up to four digits that say something.
fn length(value: f64) -> String {
    let before_point = if value > 0.0 {
        value.log10().floor()
    } else {
        0.0
    };
    let decimals = (3.0 - before_point).clamp(0.0, 9.0) as usize;
    let text = format!("{value:.decimals$}");
    match text.contains('.') {
        true => text.trim_end_matches('0').trim_end_matches('.').to_owned(),
        false => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clai_mesh::primitives;
    use std::sync::Arc;

    /// A group with a box and a sheet, and a box that was created before them.
    fn scene() -> Scene {
        let mut scene = Scene::new();
        let block = Arc::new(primitives::cuboid(DVec3::new(1.0, 0.5, 0.25), [1; 3]).unwrap());
        let sheet = primitives::grid(clai_mesh::glam::DVec2::ONE, [2; 2]).unwrap();
        scene.add("block", Some(block.clone())).unwrap();
        let group = scene.add("group", None).unwrap();
        let sheet = scene.add("sheet", Some(Arc::new(sheet))).unwrap();
        let inner = scene.add("inner", Some(block)).unwrap();
        scene.set_parent(inner, Some(group)).unwrap();
        scene.set_parent(sheet, Some(group)).unwrap();
        scene
    }

    #[test]
    fn children_are_listed_below_their_parents() {
        let hidden = HashSet::from(["group".to_owned()]);
        let rows = rows(&scene(), &hidden);
        let found: Vec<_> = rows
            .iter()
            .map(|r| (r.name.as_str(), r.depth, r.is_hidden, r.is_shown))
            .collect();
        assert_eq!(
            found,
            [
                ("block", 0, false, true),
                ("group", 0, true, false),
                ("sheet", 1, false, false),
                ("inner", 1, false, false),
            ]
        );
    }

    #[test]
    fn numbers_describe_the_objects() {
        let scene = scene();
        let ids: Vec<NodeId> = scene.iter().map(|(id, _)| id).collect();
        let all = Counts::of(&scene, &ids);
        assert_eq!(all.summary(), "25 vertices, 16 faces, 32 triangles");
        assert_eq!(all.objects, 3);
        let details = |name| Details::of(&scene, scene.find(name).unwrap()).unwrap();
        let block = details("block").lines;
        assert_eq!(block[0], "1 x 0.5 x 0.25 m");
        assert_eq!(block[2], "closed surface");
        assert!(block[3].starts_with("tags: ") && block[3].contains("front"));
        assert_eq!(details("sheet").lines[2], "open surface");
        assert_eq!(details("group").lines[2], "group of 2 objects");
    }

    #[test]
    fn numbers_are_easy_to_read() {
        for (number, text) in [
            (0, "0"),
            (999, "999"),
            (1000, "1,000"),
            (1234567, "1,234,567"),
        ] {
            assert_eq!(grouped(number), text);
        }
        for (value, text) in [
            (0.0, "0"),
            (0.441376, "0.4414"),
            (1.0, "1"),
            (120.0, "120"),
            (12345.6, "12346"),
            (0.0025, "0.0025"),
        ] {
            assert_eq!(length(value), text);
        }
    }
}
