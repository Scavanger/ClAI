//! Reading glTF.

use super::data;
use crate::surface::Surface;
use crate::{Imported, IoError};
use clai_mesh::Mesh;
use clai_mesh::glam::{DAffine3, DMat4, DQuat, DVec2, DVec3, DVec4};
use clai_scene::{NodeId, Scene, Transform};
use gltf::json::validation::Validate;
use gltf::mesh::Mode;
use gltf::{Document, Gltf, Node, Semantic};
use std::collections::HashMap;
use std::sync::Arc;

/// Extensions that change how meshes are stored. Files that require others lose at most
/// some looks.
const UNREADABLE: [&str; 3] = [
    "KHR_draco_mesh_compression",
    "EXT_meshopt_compression",
    "KHR_meshopt_compression",
];

pub fn import(
    scene: &mut Scene,
    name: &str,
    bytes: &[u8],
    read: &mut dyn FnMut(&str) -> Result<Vec<u8>, IoError>,
) -> Result<Imported, IoError> {
    let mut file = Gltf::from_slice_without_validation(bytes)
        .map_err(|e| IoError(format!("this is not a valid glTF file: {e}")))?;
    check(&file.document)?;
    let buffers = data::buffers(&mut file, read)?;
    let mut importer = Importer {
        scene,
        name,
        buffers,
        meshes: HashMap::new(),
        result: Imported::default(),
    };
    importer.nodes(&file.document)?;
    let mut result = importer.result;
    if result.roots.is_empty() {
        return Err(IoError::new("the file has no objects"));
    }
    result.warnings.extend(left_out(&file.document));
    Ok(result)
}

fn check(document: &Document) -> Result<(), IoError> {
    let mut required = document.extensions_required();
    if let Some(extension) = required.find(|e| UNREADABLE.contains(e)) {
        return Err(IoError(format!(
            "the meshes are compressed with {extension}, save the file without compression"
        )));
    }
    let root = document.clone().into_json();
    // The validation below looks up these indices without checking them
    let primitives = root.meshes.iter().flat_map(|mesh| &mesh.primitives);
    let mut attributes = primitives.flat_map(|primitive| primitive.attributes.values());
    if attributes.any(|index| index.value() >= root.accessors.len()) {
        return Err(IoError::new("a mesh refers to a missing accessor"));
    }
    let mut problem = None;
    root.validate(&root, gltf::json::Path::new, &mut |path, error| {
        let path = path().to_string();
        // Extensions are checked above, and the bounds of points are not needed
        let is_harmless = path.starts_with("extensionsRequired")
            || path.ends_with(".min")
            || path.ends_with(".max");
        if problem.is_none() && !is_harmless {
            problem = Some(format!("this is not a valid glTF file: {path}: {error}"));
        }
    });
    problem.map_or(Ok(()), |problem| Err(IoError(problem)))
}

/// What ClAI does not read yet.
fn left_out(document: &Document) -> Option<String> {
    let morphed = document.meshes().flat_map(|mesh| mesh.primitives());
    let counts = [
        (document.materials().count(), "materials"),
        (document.textures().count(), "textures"),
        (document.skins().count(), "skins"),
        (document.animations().count(), "animations"),
        (document.cameras().count(), "cameras"),
        (
            morphed.filter(|p| p.morph_targets().count() > 0).count(),
            "meshes with morph targets",
        ),
    ];
    let present: Vec<String> = counts
        .iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, what)| format!("{count} {what}"))
        .collect();
    (!present.is_empty()).then(|| format!("not imported: {}", present.join(", ")))
}

struct Importer<'a> {
    scene: &'a mut Scene,
    name: &'a str,
    buffers: Vec<Vec<u8>>,
    /// Meshes by index, so that several nodes can share one.
    meshes: HashMap<usize, Option<Arc<Mesh>>>,
    result: Imported,
}

impl Importer<'_> {
    fn nodes(&mut self, document: &Document) -> Result<(), IoError> {
        let scene = document
            .default_scene()
            .or_else(|| document.scenes().next());
        let mut queue: Vec<(Node, Option<NodeId>)> = match scene {
            Some(scene) => scene.nodes().map(|node| (node, None)).collect(),
            None => {
                let mut is_child = vec![false; document.nodes().count()];
                for child in document.nodes().flat_map(|node| node.children()) {
                    is_child[child.index()] = true;
                }
                let roots = document.nodes().filter(|node| !is_child[node.index()]);
                roots.map(|node| (node, None)).collect()
            }
        };
        let mut seen = vec![false; document.nodes().count()];
        let mut next = 0;
        while let Some((node, parent)) = queue.get(next).cloned() {
            next += 1;
            if std::mem::replace(&mut seen[node.index()], true) {
                return Err(IoError(format!(
                    "node {} has several parents",
                    node.index()
                )));
            }
            let id = self.node(&node, parent)?;
            if parent.is_none() {
                self.result.roots.push(id);
            }
            queue.extend(node.children().map(|child| (child, Some(id))));
        }
        Ok(())
    }

    fn node(&mut self, node: &Node, parent: Option<NodeId>) -> Result<NodeId, IoError> {
        let wanted = node.name().filter(|name| !name.trim().is_empty());
        let mesh_name = node.mesh().and_then(|mesh| mesh.name().map(str::to_owned));
        let wanted = wanted.map(str::to_owned).or(mesh_name);
        let name = self.scene.free_name(wanted.as_deref().unwrap_or(self.name));
        let mesh = match node.mesh() {
            Some(mesh) => match self.meshes.get(&mesh.index()) {
                Some(known) => known.clone(),
                None => {
                    let new = self.mesh(&mesh, &name)?.map(Arc::new);
                    self.meshes.insert(mesh.index(), new.clone());
                    new
                }
            },
            None => None,
        };
        let id = self.scene.add(&name, mesh).map_err(IoError::new)?;
        self.scene.set_parent(id, parent).map_err(IoError::new)?;
        let transform = transform(node).unwrap_or_else(|| {
            let warning = format!("{name}: skewed or flat transform ignored");
            self.result.warnings.push(warning);
            Transform::IDENTITY
        });
        self.scene
            .set_transform(id, transform)
            .map_err(IoError::new)?;
        Ok(id)
    }

    /// `None` if the mesh has no triangles.
    fn mesh(&mut self, mesh: &gltf::Mesh, name: &str) -> Result<Option<Mesh>, IoError> {
        let mut surface = Surface::default();
        // glTF stores a point once for each normal it has. Without joining them again the
        // surface would fall apart into single patches.
        let mut points: HashMap<[u64; 3], u32> = HashMap::new();
        let mut skipped = 0;
        for primitive in mesh.primitives() {
            let mode = primitive.mode();
            let Some(accessor) = primitive.get(&Semantic::Positions) else {
                continue;
            };
            if !matches!(
                mode,
                Mode::Triangles | Mode::TriangleStrip | Mode::TriangleFan
            ) {
                skipped += 1;
                continue;
            }
            let positions: Vec<[f64; 3]> = data::read(&accessor, &self.buffers)?;
            let count = positions.len();
            let optional = |semantic: Semantic| primitive.get(&semantic);
            let normals: Vec<[f64; 3]> = match optional(Semantic::Normals) {
                Some(accessor) => data::read(&accessor, &self.buffers)?,
                None => Vec::new(),
            };
            let uvs: Vec<[f64; 2]> = match optional(Semantic::TexCoords(0)) {
                Some(accessor) => data::read(&accessor, &self.buffers)?,
                None => Vec::new(),
            };
            let colors: Vec<[f64; 4]> = match optional(Semantic::Colors(0)) {
                Some(accessor) if accessor.dimensions() == gltf::accessor::Dimensions::Vec3 => {
                    let colors: Vec<[f64; 3]> = data::read(&accessor, &self.buffers)?;
                    colors.into_iter().map(|[r, g, b]| [r, g, b, 1.0]).collect()
                }
                Some(accessor) => data::read(&accessor, &self.buffers)?,
                None => Vec::new(),
            };
            let indices: Vec<usize> = match primitive.indices() {
                Some(accessor) => data::read::<1>(&accessor, &self.buffers)?
                    .into_iter()
                    .map(|[index]| index as usize)
                    .collect(),
                None => (0..count).collect(),
            };
            if let Some(wrong) = indices.iter().find(|&&index| index >= count) {
                return Err(IoError(format!(
                    "{name}: index {wrong} exceeds the {count} points"
                )));
            }

            let point_of: Vec<u32> = positions
                .iter()
                .map(|p| {
                    // Zero and minus zero are the same place
                    let key = p.map(|n| (n + 0.0).to_bits());
                    let polygons = &mut surface.polygons;
                    let new = || polygons.point(DVec3::from_array(*p));
                    *points.entry(key).or_insert_with(new)
                })
                .collect();
            let tag = primitive
                .material()
                .name()
                .map(|name| format!("mat.{name}"));
            for triangle in triangles(mode, &indices) {
                let face = surface.polygons.face(triangle.map(|i| point_of[i]));
                for i in triangle {
                    let normal = normals.get(i).copied().map(DVec3::from_array);
                    surface.normals.push(normal);
                    // The origin of texture coordinates is at the bottom in ClAI
                    let uv = uvs.get(i).map(|&[u, v]| DVec2::new(u, 1.0 - v));
                    surface.uvs.push(uv);
                    let color = colors.get(i).copied().map(DVec4::from_array);
                    surface.colors.push(color);
                }
                if let Some(tag) = &tag {
                    surface.tag(tag, face);
                }
            }
        }
        if skipped > 0 {
            let warning = format!("{name}: {skipped} sets of points or lines skipped");
            self.result.warnings.push(warning);
        }
        let mesh = surface.into_mesh(name, &mut self.result.warnings)?;
        Ok((mesh.face_count() > 0).then_some(mesh))
    }
}

fn triangles(mode: Mode, indices: &[usize]) -> Vec<[usize; 3]> {
    let strip = |(i, w): (usize, &[usize])| {
        // Every second triangle of a strip runs the other way round
        if i % 2 == 0 {
            [w[0], w[1], w[2]]
        } else {
            [w[1], w[0], w[2]]
        }
    };
    match mode {
        Mode::TriangleStrip => indices.windows(3).enumerate().map(strip).collect(),
        Mode::TriangleFan => match indices {
            [center, rest @ ..] => rest.windows(2).map(|w| [*center, w[0], w[1]]).collect(),
            [] => Vec::new(),
        },
        _ => indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| [t[0], t[1], t[2]])
            .collect(),
    }
}

fn transform(node: &Node) -> Option<Transform> {
    let transform = match node.transform() {
        gltf::scene::Transform::Matrix { matrix } => {
            let matrix = DMat4::from_cols_array_2d(&matrix.map(|column| column.map(f64::from)));
            Transform::from_affine(&DAffine3::from_mat4(matrix))?
        }
        gltf::scene::Transform::Decomposed {
            translation,
            rotation,
            scale,
        } => Transform {
            translation: DVec3::from_array(translation.map(f64::from)),
            rotation: DQuat::from_array(rotation.map(f64::from)).normalize(),
            scale: DVec3::from_array(scale.map(f64::from)),
        },
    };
    transform.is_valid().then_some(transform)
}
