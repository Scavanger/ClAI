//! The `.clai` project format, which keeps a scene without loss.
//!
//! A project is a ZIP archive with `scene.json` and one file with numbers for each mesh.
//! Meshes are stored as in [`Parts`], so the format does not depend on how the kernel stores
//! them. All numbers are little-endian.

use crate::IoError;
use clai_mesh::attr::Values;
use clai_mesh::glam::{DAffine3, DQuat, DVec2, DVec3, DVec4};
use clai_mesh::{CurvedSurface, Domain, Mesh, Parts, SurfaceKind};
use clai_scene::{NodeId, Scene, Transform};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::io::{Cursor, Read, Write};
use std::sync::Arc;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

/// Increase it when older versions of ClAI would misread new files.
const VERSION: u64 = 1;
const SCENE_FILE: &str = "scene.json";
/// Limits the damage a manipulated file can do.
const MAX_FILE_SIZE: u64 = 4 << 30;

#[derive(Serialize, Deserialize)]
struct SceneData {
    format: String,
    version: u64,
    nodes: Vec<NodeData>,
    meshes: Vec<MeshData>,
}

#[derive(Serialize, Deserialize)]
struct NodeData {
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parent: Option<usize>,
    translation: [f64; 3],
    rotation: [f64; 4],
    scale: [f64; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mesh: Option<usize>,
    /// The same number for all instances of an object.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    link: Option<usize>,
}

/// Describes the content of the file with the numbers.
#[derive(Serialize, Deserialize)]
struct MeshData {
    points: u64,
    corners: u64,
    edges: u64,
    faces: u64,
    tag_names: Vec<String>,
    tag_sets: Vec<Vec<u32>>,
    layers: Vec<LayerData>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    surfaces: Vec<SurfaceData>,
}

/// A round surface that faces stand for.
#[derive(Serialize, Deserialize)]
struct SurfaceData {
    kind: KindName,
    /// Radius of the tube of a torus.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tube: Option<f64>,
    /// The columns of the transform.
    frame: [f64; 12],
    /// Groups of faces as the number of the first one and how many there are.
    faces: Vec<[u32; 2]>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum KindName {
    Cylinder,
    Cone,
    Sphere,
    Torus,
}

#[derive(Serialize, Deserialize)]
struct LayerData {
    domain: DomainName,
    name: String,
    r#type: String,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum DomainName {
    Vert,
    Corner,
    Edge,
    Face,
}

fn mesh_file(index: usize) -> String {
    format!("meshes/{index}.bin")
}

/// Turns a scene into the content of a project file.
pub fn save(scene: &Scene) -> Result<Vec<u8>, IoError> {
    let positions: HashMap<NodeId, usize> = scene
        .iter()
        .enumerate()
        .map(|(i, (id, _))| (id, i))
        .collect();
    let mut meshes: Vec<&Arc<Mesh>> = Vec::new();
    let mut mesh_index: HashMap<*const Mesh, usize> = HashMap::new();
    let mut links: HashMap<u32, usize> = HashMap::new();
    let mut nodes = Vec::new();
    for (_, node) in scene.iter() {
        let transform = node.transform();
        let mesh = node.mesh().map(|mesh| {
            *mesh_index.entry(Arc::as_ptr(mesh)).or_insert_with(|| {
                meshes.push(mesh);
                meshes.len() - 1
            })
        });
        nodes.push(NodeData {
            name: node.name().to_owned(),
            parent: node.parent().and_then(|p| positions.get(&p).copied()),
            translation: transform.translation.to_array(),
            rotation: transform.rotation.to_array(),
            scale: transform.scale.to_array(),
            mesh,
            link: node.link().map(|link| {
                let next = links.len();
                *links.entry(link).or_insert(next)
            }),
        });
    }

    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default();
    let mut descriptions = Vec::new();
    for (i, mesh) in meshes.iter().enumerate() {
        let parts = mesh.to_parts();
        archive
            .start_file(mesh_file(i), options)
            .map_err(IoError::new)?;
        archive.write_all(&numbers(&parts)).map_err(IoError::new)?;
        descriptions.push(describe(parts));
    }
    let data = SceneData {
        format: "clai".to_owned(),
        version: VERSION,
        nodes,
        meshes: descriptions,
    };
    archive
        .start_file(SCENE_FILE, options)
        .map_err(IoError::new)?;
    serde_json::to_writer(&mut archive, &data).map_err(IoError::new)?;
    Ok(archive.finish().map_err(IoError::new)?.into_inner())
}

fn describe(parts: Parts) -> MeshData {
    let layer = |(domain, name, values): (Domain, String, Values)| LayerData {
        domain: match domain {
            Domain::Vert => DomainName::Vert,
            Domain::Corner => DomainName::Corner,
            Domain::Edge => DomainName::Edge,
            Domain::Face => DomainName::Face,
        },
        name,
        r#type: values.type_name().to_owned(),
    };
    MeshData {
        points: parts.points.len() as u64,
        corners: parts.corners.len() as u64,
        edges: parts.edge_tags.len() as u64,
        faces: parts.sizes.len() as u64,
        tag_names: parts.tag_names,
        tag_sets: parts.tag_sets,
        layers: parts.layers.into_iter().map(layer).collect(),
        surfaces: parts.surfaces.into_iter().map(SurfaceData::new).collect(),
    }
}

impl SurfaceData {
    fn new((surface, list): (CurvedSurface, Vec<u32>)) -> Self {
        let (kind, tube) = match surface.kind {
            SurfaceKind::Cylinder => (KindName::Cylinder, None),
            SurfaceKind::Cone => (KindName::Cone, None),
            SurfaceKind::Sphere => (KindName::Sphere, None),
            SurfaceKind::Torus(tube) => (KindName::Torus, Some(tube)),
        };
        let groups = list.chunk_by(|a, b| a + 1 == *b);
        Self {
            kind,
            tube,
            frame: surface.frame.to_cols_array(),
            faces: groups.map(|g| [g[0], g.len() as u32]).collect(),
        }
    }

    fn surface(&self, face_count: u64) -> Result<(CurvedSurface, Vec<u32>), IoError> {
        let kind = match self.kind {
            KindName::Cylinder => SurfaceKind::Cylinder,
            KindName::Cone => SurfaceKind::Cone,
            KindName::Sphere => SurfaceKind::Sphere,
            KindName::Torus => SurfaceKind::Torus(self.tube.ok_or_else(missing_part)?),
        };
        let mut list = Vec::new();
        // In ascending order, so the list cannot become longer than the number of faces
        let mut end = 0;
        for &[first, count] in &self.faces {
            let (first, count) = (u64::from(first), u64::from(count));
            if first < end || first + count > face_count {
                return Err(missing_part());
            }
            end = first + count;
            list.extend(first as u32..end as u32);
        }
        let frame = DAffine3::from_cols_array(&self.frame);
        Ok((CurvedSurface { kind, frame }, list))
    }
}

fn numbers(parts: &Parts) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut floats = |values: &[f64]| {
        values
            .iter()
            .for_each(|v| bytes.extend_from_slice(&v.to_le_bytes()));
    };
    parts.points.iter().for_each(|p| floats(&p.to_array()));
    for list in [
        &parts.sizes,
        &parts.corners,
        &parts.vert_tags,
        &parts.edge_tags,
        &parts.face_tags,
    ] {
        bytes.extend(list.iter().flat_map(|v| v.to_le_bytes()));
    }
    for (_, _, values) in &parts.layers {
        put_values(&mut bytes, values);
    }
    bytes
}

fn put_values(bytes: &mut Vec<u8>, values: &Values) {
    let floats = |v: &[f64]| -> Vec<u8> { v.iter().flat_map(|v| v.to_le_bytes()).collect() };
    match values {
        Values::Bool(v) => bytes.extend(v.iter().map(|&v| u8::from(v))),
        Values::Int(v) => bytes.extend(v.iter().flat_map(|v| v.to_le_bytes())),
        Values::Int4(v) => bytes.extend(v.iter().flatten().flat_map(|v| v.to_le_bytes())),
        Values::Float(v) => bytes.extend(floats(v)),
        Values::Vec2(v) => bytes.extend(v.iter().flat_map(|v| floats(&v.to_array()))),
        Values::Vec3(v) => bytes.extend(v.iter().flat_map(|v| floats(&v.to_array()))),
        Values::Vec4(v) => bytes.extend(v.iter().flat_map(|v| floats(&v.to_array()))),
    }
}

/// Reads the content of a project file.
pub fn open(bytes: &[u8]) -> Result<Scene, IoError> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))
        .map_err(|_| IoError::new("this is not a ClAI project"))?;
    let json = read_file(&mut archive, SCENE_FILE, MAX_FILE_SIZE)?;
    let damaged = |error: serde_json::Error| IoError(format!("the project is damaged: {error}"));
    // The version comes first, because newer files may look different
    let json: serde_json::Value = serde_json::from_slice(&json).map_err(damaged)?;
    if json["format"] != "clai" {
        return Err(IoError::new("this is not a ClAI project"));
    }
    if json["version"].as_u64().is_none_or(|v| v > VERSION) {
        return Err(IoError::new(
            "the project was saved by a newer version of ClAI, please update",
        ));
    }
    let data: SceneData = serde_json::from_value(json).map_err(damaged)?;

    let mut meshes = Vec::new();
    for (i, description) in data.meshes.into_iter().enumerate() {
        let size = description.size().filter(|&size| size <= MAX_FILE_SIZE);
        let size = size.ok_or_else(|| IoError::new("a mesh of the project is too large"))?;
        let numbers = read_file(&mut archive, &mesh_file(i), size)?;
        let parts = description.parts(&numbers)?;
        meshes.push(Arc::new(Mesh::from_parts(parts).map_err(IoError::new)?));
    }

    let mut scene = Scene::new();
    let mut ids = Vec::new();
    for node in &data.nodes {
        let mesh = match node.mesh {
            Some(index) => Some(meshes.get(index).cloned().ok_or_else(missing_part)?),
            None => None,
        };
        ids.push(scene.add(&node.name, mesh).map_err(IoError::new)?);
    }
    for (node, &id) in data.nodes.iter().zip(&ids) {
        let parent = match node.parent {
            Some(index) => Some(*ids.get(index).ok_or_else(missing_part)?),
            None => None,
        };
        let transform = Transform {
            translation: DVec3::from_array(node.translation),
            rotation: DQuat::from_array(node.rotation),
            scale: DVec3::from_array(node.scale),
        };
        scene.attach(id, parent, transform).map_err(IoError::new)?;
    }
    let mut links: BTreeMap<usize, (Option<usize>, Vec<NodeId>)> = BTreeMap::new();
    for (node, &id) in data.nodes.iter().zip(&ids) {
        if let Some(link) = node.link {
            let (mesh, nodes) = links.entry(link).or_insert((node.mesh, Vec::new()));
            if *mesh != node.mesh {
                return Err(IoError::new(
                    "the project is damaged: linked objects with different meshes",
                ));
            }
            nodes.push(id);
        }
    }
    for (_, nodes) in links.values() {
        scene.link(nodes).map_err(IoError::new)?;
    }
    Ok(scene)
}

fn missing_part() -> IoError {
    IoError::new("the project is damaged: a part is missing")
}

/// Reads one file of the archive, which must not be larger than announced.
fn read_file(
    archive: &mut ZipArchive<Cursor<&[u8]>>,
    name: &str,
    limit: u64,
) -> Result<Vec<u8>, IoError> {
    let file = archive.by_name(name).map_err(|_| missing_part())?;
    let mut content = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut content)
        .map_err(|error| IoError(format!("the project is damaged: {error}")))?;
    if content.len() as u64 > limit {
        return Err(IoError::new("the project is damaged: a part is too large"));
    }
    Ok(content)
}

/// Reads numbers one after the other.
struct Numbers<'a>(&'a [u8]);

impl Numbers<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], IoError> {
        let (first, rest) = self.0.split_first_chunk().ok_or_else(missing_part)?;
        self.0 = rest;
        Ok(*first)
    }

    fn list<T>(
        &mut self,
        count: u64,
        mut item: impl FnMut(&mut Self) -> Result<T, IoError>,
    ) -> Result<Vec<T>, IoError> {
        (0..count).map(|_| item(self)).collect()
    }

    fn indices(&mut self, count: u64) -> Result<Vec<u32>, IoError> {
        self.list(count, |n| Ok(u32::from_le_bytes(n.take()?)))
    }

    fn int(&mut self) -> Result<i32, IoError> {
        Ok(i32::from_le_bytes(self.take()?))
    }

    fn floats<const N: usize>(&mut self) -> Result<[f64; N], IoError> {
        let mut values = [0.0; N];
        for value in &mut values {
            *value = f64::from_le_bytes(self.take()?);
        }
        Ok(values)
    }

    fn values(&mut self, kind: &str, count: u64) -> Result<Values, IoError> {
        Ok(match kind {
            "bool" => Values::Bool(self.list(count, |n| Ok(n.take::<1>()? != [0]))?),
            "int" => Values::Int(self.list(count, Self::int)?),
            "int4" => {
                Values::Int4(self.list(count, |n| Ok([n.int()?, n.int()?, n.int()?, n.int()?]))?)
            }
            "float" => Values::Float(self.list(count, |n| Ok(n.floats::<1>()?[0]))?),
            "vec2" => Values::Vec2(self.list(count, |n| n.floats().map(DVec2::from_array))?),
            "vec3" => Values::Vec3(self.list(count, |n| n.floats().map(DVec3::from_array))?),
            "vec4" => Values::Vec4(self.list(count, |n| n.floats().map(DVec4::from_array))?),
            _ => return Err(unknown_type(kind)),
        })
    }
}

fn unknown_type(kind: &str) -> IoError {
    IoError(format!("the project is damaged: unknown type '{kind}'"))
}

impl MeshData {
    fn count(&self, domain: DomainName) -> u64 {
        match domain {
            DomainName::Vert => self.points,
            DomainName::Corner => self.corners,
            DomainName::Edge => self.edges,
            DomainName::Face => self.faces,
        }
    }

    /// Number of bytes the numbers must have, `None` if it is absurdly large.
    fn size(&self) -> Option<u64> {
        let indices = [
            self.faces,
            self.corners,
            self.points,
            self.edges,
            self.faces,
        ];
        let mut size = self.points.checked_mul(24)?;
        for count in indices {
            size = size.checked_add(count.checked_mul(4)?)?;
        }
        for layer in &self.layers {
            let bytes = match &*layer.r#type {
                "bool" => 1,
                "int" => 4,
                "float" => 8,
                "int4" | "vec2" => 16,
                "vec3" => 24,
                _ => 32,
            };
            size = size.checked_add(self.count(layer.domain).checked_mul(bytes)?)?;
        }
        Some(size)
    }

    fn parts(self, bytes: &[u8]) -> Result<Parts, IoError> {
        // Checked first, so that a wrong count does not reserve much memory
        if self.size() != Some(bytes.len() as u64) {
            return Err(missing_part());
        }
        let mut numbers = Numbers(bytes);
        let points = numbers.list(self.points, |n| n.floats().map(DVec3::from_array))?;
        let sizes = numbers.indices(self.faces)?;
        let corners = numbers.indices(self.corners)?;
        let vert_tags = numbers.indices(self.points)?;
        let edge_tags = numbers.indices(self.edges)?;
        let face_tags = numbers.indices(self.faces)?;
        let mut layers = Vec::new();
        for layer in &self.layers {
            let domain = match layer.domain {
                DomainName::Vert => Domain::Vert,
                DomainName::Corner => Domain::Corner,
                DomainName::Edge => Domain::Edge,
                DomainName::Face => Domain::Face,
            };
            let values = numbers.values(&layer.r#type, self.count(layer.domain))?;
            layers.push((domain, layer.name.clone(), values));
        }
        let surfaces = self.surfaces.iter();
        let surfaces = surfaces.map(|surface| surface.surface(self.faces));
        let surfaces = surfaces.collect::<Result<_, _>>()?;
        Ok(Parts {
            points,
            sizes,
            corners,
            tag_names: self.tag_names,
            tag_sets: self.tag_sets,
            vert_tags,
            edge_tags,
            face_tags,
            layers,
            surfaces,
        })
    }
}
