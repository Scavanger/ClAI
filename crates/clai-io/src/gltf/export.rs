//! Writing glTF.

use crate::hierarchy::entries;
use crate::materials::Materials;
use crate::vertices::{Vertices, has_layer};
use crate::{IoError, OutputFile};
use clai_mesh::glam::DVec3;
use clai_mesh::{Mesh, attr};
use clai_scene::{NodeId, Scene, Transform};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::Arc;

const FLOAT: u32 = 5126;
const UNSIGNED_SHORT: u32 = 5123;
const UNSIGNED_INT: u32 = 5125;
const VERTEX_DATA: u32 = 34962;
const INDEX_DATA: u32 = 34963;

pub fn export(
    scene: &Scene,
    objects: &[NodeId],
    name: &str,
    binary: bool,
) -> Result<Vec<OutputFile>, IoError> {
    let entries = entries(scene, objects)?;
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); entries.len()];
    let mut roots = Vec::new();
    for (i, entry) in entries.iter().enumerate() {
        match entry.parent {
            Some(parent) => children[parent].push(i),
            None => roots.push(i),
        }
    }
    let mut file = Writer::default();
    let mut nodes = Vec::with_capacity(entries.len());
    // Nodes that share a mesh also do so in the file
    let mut meshes: HashMap<*const Mesh, usize> = HashMap::new();
    for (object, children) in entries.iter().zip(children) {
        let name = object.node.name();
        let mut entry = Map::new();
        entry.insert("name".to_owned(), name.into());
        write_transform(object.transform, &mut entry);
        if !children.is_empty() {
            entry.insert("children".to_owned(), children.into());
        }
        if let Some(mesh) = object.mesh() {
            let mesh_index = match meshes.get(&Arc::as_ptr(mesh)) {
                Some(&index) => index,
                None => {
                    let index = file.mesh(name, mesh)?;
                    meshes.insert(Arc::as_ptr(mesh), index);
                    index
                }
            };
            entry.insert("mesh".to_owned(), mesh_index.into());
        }
        nodes.push(Value::Object(entry));
    }
    file.finish(name, binary, nodes, roots)
}

fn write_transform(transform: Transform, entry: &mut Map<String, Value>) {
    let Transform {
        translation,
        rotation,
        scale,
    } = transform;
    if translation != DVec3::ZERO {
        entry.insert("translation".to_owned(), json!(translation.to_array()));
    }
    if rotation != Transform::IDENTITY.rotation {
        entry.insert("rotation".to_owned(), json!(rotation.to_array()));
    }
    if scale != DVec3::ONE {
        entry.insert("scale".to_owned(), json!(scale.to_array()));
    }
}

/// Collects binary data and its description.
#[derive(Default)]
struct Writer {
    data: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
    meshes: Vec<Value>,
    materials: Materials,
}

impl Writer {
    fn mesh(&mut self, name: &str, mesh: &Mesh) -> Result<usize, IoError> {
        let mut vertices = Vertices::default();
        let vertex_of = vertices.add(name, mesh)?;
        // One part for each material
        let mut parts: Vec<(Option<usize>, Vec<u32>)> = Vec::new();
        for f in mesh.faces() {
            let material = self.materials.of(mesh, f);
            let known = parts.iter().position(|(other, _)| *other == material);
            let part = known.unwrap_or_else(|| {
                parts.push((material, Vec::new()));
                parts.len() - 1
            });
            for triangle in mesh.triangulate(f) {
                let triangle = triangle.map(|h| vertex_of[h.index()]);
                parts[part].1.extend(triangle);
            }
        }
        if has_layer(mesh, attr::UV0) {
            // The origin of texture coordinates is at the top in glTF
            vertices.uvs.iter_mut().for_each(|[_, v]| *v = 1.0 - *v);
        }

        let mut primitives = Vec::with_capacity(parts.len());
        for (material, indices) in &parts {
            let mut primitive = match parts.len() {
                1 => self.primitive(mesh, &vertices, indices),
                _ => {
                    let (vertices, indices) = vertices.used_by(indices);
                    self.primitive(mesh, &vertices, &indices)
                }
            };
            if let Some(material) = material {
                primitive["material"] = (*material).into();
            }
            primitives.push(primitive);
        }
        self.meshes
            .push(json!({ "name": name, "primitives": primitives }));
        Ok(self.meshes.len() - 1)
    }

    /// Triangles with the same material. The mesh tells which values they have.
    fn primitive(&mut self, mesh: &Mesh, vertices: &Vertices, indices: &[u32]) -> Value {
        let Vertices {
            positions,
            normals,
            uvs,
            colors,
        } = vertices;
        let mut attributes = Map::new();
        let bound = |start: f32, pick: fn(f32, f32) -> f32| {
            let all = positions.iter();
            all.fold([start; 3], |a, b| zip(a, *b, pick))
        };
        let position = self.floats(positions, "VEC3");
        self.accessors[position]["min"] = json!(bound(f32::MAX, f32::min));
        self.accessors[position]["max"] = json!(bound(f32::MIN, f32::max));
        attributes.insert("POSITION".to_owned(), position.into());
        let normal = self.floats(normals, "VEC3");
        attributes.insert("NORMAL".to_owned(), normal.into());
        if has_layer(mesh, attr::UV0) {
            let uv = self.floats(uvs, "VEC2");
            attributes.insert("TEXCOORD_0".to_owned(), uv.into());
        }
        if has_layer(mesh, attr::COLOR) {
            let color = self.floats(colors, "VEC4");
            attributes.insert("COLOR_0".to_owned(), color.into());
        }
        // The highest value of each type is reserved
        let indices = if positions.len() <= usize::from(u16::MAX) {
            let bytes = indices.iter().flat_map(|&i| (i as u16).to_le_bytes());
            self.accessor(bytes, INDEX_DATA, UNSIGNED_SHORT, "SCALAR", indices.len())
        } else {
            let bytes = indices.iter().flat_map(|i| i.to_le_bytes());
            self.accessor(bytes, INDEX_DATA, UNSIGNED_INT, "SCALAR", indices.len())
        };
        json!({ "attributes": attributes, "indices": indices })
    }

    fn floats<const N: usize>(&mut self, values: &[[f32; N]], shape: &str) -> usize {
        let bytes = values.iter().flatten().flat_map(|n| n.to_le_bytes());
        self.accessor(bytes, VERTEX_DATA, FLOAT, shape, values.len())
    }

    fn accessor(
        &mut self,
        bytes: impl Iterator<Item = u8>,
        target: u32,
        component: u32,
        shape: &str,
        count: usize,
    ) -> usize {
        let start = self.data.len();
        self.data.extend(bytes);
        let length = self.data.len() - start;
        // Every value has to start at a multiple of its size
        self.data.resize(self.data.len().next_multiple_of(4), 0);
        self.views.push(json!({
            "buffer": 0,
            "byteOffset": start,
            "byteLength": length,
            "target": target,
        }));
        self.accessors.push(json!({
            "bufferView": self.views.len() - 1,
            "componentType": component,
            "count": count,
            "type": shape,
        }));
        self.accessors.len() - 1
    }

    fn finish(
        self,
        name: &str,
        binary: bool,
        nodes: Vec<Value>,
        roots: Vec<usize>,
    ) -> Result<Vec<OutputFile>, IoError> {
        let mut root = json!({
            "asset": {
                "version": "2.0",
                "generator": concat!("ClAI ", env!("CARGO_PKG_VERSION")),
            },
            "scene": 0,
            "scenes": [{ "nodes": roots }],
            "nodes": nodes,
        });
        let has_data = !self.data.is_empty();
        let data_name = format!("{}.bin", name.strip_suffix(".gltf").unwrap_or(name));
        if has_data {
            let mut buffer = json!({ "byteLength": self.data.len() });
            if !binary {
                buffer["uri"] = encode_uri(&data_name).into();
            }
            root["buffers"] = json!([buffer]);
            root["bufferViews"] = self.views.into();
            root["accessors"] = self.accessors.into();
            root["meshes"] = self.meshes.into();
        }
        if !self.materials.names.is_empty() {
            // They have no colour yet. Without the last value they would look like metal.
            let materials = self.materials.names.iter();
            let materials = materials.map(
                |name| json!({ "name": name, "pbrMetallicRoughness": { "metallicFactor": 0.0 } }),
            );
            root["materials"] = materials.collect();
        }
        let main = |bytes| OutputFile {
            name: name.to_owned(),
            bytes,
        };
        if binary {
            let json = serde_json::to_vec(&root).map_err(IoError::new)?;
            return Ok(vec![main(pack(json, self.data)?)]);
        }
        let json = serde_json::to_vec_pretty(&root).map_err(IoError::new)?;
        let mut files = vec![main(json)];
        if has_data {
            files.push(OutputFile {
                name: data_name,
                bytes: self.data,
            });
        }
        Ok(files)
    }
}

fn zip(a: [f32; 3], b: [f32; 3], pick: fn(f32, f32) -> f32) -> [f32; 3] {
    [0, 1, 2].map(|i| pick(a[i], b[i]))
}

/// Puts the description and the data into one binary file.
fn pack(mut json: Vec<u8>, data: Vec<u8>) -> Result<Vec<u8>, IoError> {
    json.resize(json.len().next_multiple_of(4), b' ');
    let mut chunks = vec![(b"JSON", json)];
    if !data.is_empty() {
        chunks.push((b"BIN\0", data));
    }
    let length = 12 + chunks.iter().map(|(_, c)| 8 + c.len()).sum::<usize>();
    let length = u32::try_from(length)
        .map_err(|_| IoError::new("the file would be larger than 4 GB, use .gltf instead"))?;
    let mut file = Vec::with_capacity(length as usize);
    file.extend(b"glTF");
    file.extend(2u32.to_le_bytes());
    file.extend(length.to_le_bytes());
    for (kind, chunk) in chunks {
        file.extend((chunk.len() as u32).to_le_bytes());
        file.extend(kind);
        file.extend(chunk);
    }
    Ok(file)
}

fn encode_uri(name: &str) -> String {
    let is_plain = |b: u8| b.is_ascii_alphanumeric() || b"-._~".contains(&b);
    let encode = |b: u8| {
        if is_plain(b) {
            char::from(b).to_string()
        } else {
            format!("%{b:02X}")
        }
    };
    name.bytes().map(encode).collect()
}
