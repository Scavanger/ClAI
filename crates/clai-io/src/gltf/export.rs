//! Writing glTF.

use crate::{IoError, OutputFile, with_children};
use clai_mesh::glam::{DVec2, DVec3, DVec4, Vec3};
use clai_mesh::{Domain, HalfId, Mesh, attr};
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
    let ids = with_children(scene, objects)?;
    if ids.is_empty() {
        return Err(IoError::new("there are no objects to export"));
    }
    let index: HashMap<NodeId, usize> = ids.iter().enumerate().map(|(i, &id)| (id, i)).collect();
    let mut file = Writer::default();
    let mut nodes = Vec::with_capacity(ids.len());
    let mut roots = Vec::new();
    // Nodes that share a mesh also do so in the file
    let mut meshes: HashMap<*const Mesh, usize> = HashMap::new();
    for (i, &id) in ids.iter().enumerate() {
        let node = scene.node(id).map_err(IoError::new)?;
        let mut entry = Map::new();
        entry.insert("name".to_owned(), node.name().into());
        let is_root = node
            .parent()
            .is_none_or(|parent| !index.contains_key(&parent));
        let transform = if is_root {
            roots.push(i);
            let world = scene.world(id).map_err(IoError::new)?;
            Transform::from_affine(&world).ok_or_else(|| {
                IoError(format!(
                    "'{}' is skewed by its parent and cannot be exported alone",
                    node.name()
                ))
            })?
        } else {
            node.transform()
        };
        write_transform(transform, &mut entry);
        let children: Vec<usize> = scene
            .children(Some(id))
            .iter()
            .filter_map(|child| index.get(child).copied())
            .collect();
        if !children.is_empty() {
            entry.insert("children".to_owned(), children.into());
        }
        if let Some(mesh) = node.mesh().filter(|mesh| mesh.face_count() > 0) {
            let mesh_index = match meshes.get(&Arc::as_ptr(mesh)) {
                Some(&index) => index,
                None => {
                    let index = file.mesh(node.name(), mesh)?;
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
}

/// All values of one vertex as bits, to find equal ones.
type VertexKey = (u32, [u32; 3], [u32; 2], [u32; 4]);

impl Writer {
    fn mesh(&mut self, name: &str, mesh: &Mesh) -> Result<usize, IoError> {
        let normals = mesh.corner_normals();
        let corner_attrs = mesh.attrs(Domain::Corner);
        let uvs = corner_attrs.get::<DVec2>(attr::UV0);
        let colors = corner_attrs.get::<DVec4>(attr::COLOR);

        let mut vertices: HashMap<VertexKey, u32> = HashMap::new();
        let mut positions: Vec<[f32; 3]> = Vec::new();
        let mut normal_values: Vec<[f32; 3]> = Vec::new();
        let mut uv_values: Vec<[f32; 2]> = Vec::new();
        let mut color_values: Vec<[f32; 4]> = Vec::new();
        let mut indices: Vec<u32> = Vec::new();
        let mut vertex = |h: HalfId| {
            let v = mesh.start(h);
            // Zero and minus zero are the same place
            let normal = (normals[h.index()].as_vec3() + Vec3::ZERO).normalize_or(Vec3::Y);
            let normal = normal.to_array();
            // The origin of texture coordinates is at the top in glTF
            let uv = uvs.map_or([0.0; 2], |uvs| {
                let uv = uvs[h.index()];
                [uv.x as f32, (1.0 - uv.y) as f32]
            });
            let color = colors.map_or([0.0; 4], |colors| {
                colors[h.index()]
                    .as_vec4()
                    .clamp(Default::default(), clai_mesh::glam::Vec4::ONE)
                    .to_array()
            });
            let key = (
                v.index() as u32,
                normal.map(f32::to_bits),
                uv.map(f32::to_bits),
                color.map(f32::to_bits),
            );
            *vertices.entry(key).or_insert_with(|| {
                positions.push(mesh.point(v).as_vec3().to_array());
                normal_values.push(normal);
                uv_values.push(uv);
                color_values.push(color);
                positions.len() as u32 - 1
            })
        };
        for f in mesh.faces() {
            for triangle in mesh.triangulate(f) {
                indices.extend(triangle.map(&mut vertex));
            }
        }
        if positions.iter().flatten().any(|n| !n.is_finite()) {
            return Err(IoError(format!("'{name}' is too large for this format")));
        }

        let mut attributes = Map::new();
        let bounds = (
            positions
                .iter()
                .fold([f32::MAX; 3], |a, b| zip(a, *b, f32::min)),
            positions
                .iter()
                .fold([f32::MIN; 3], |a, b| zip(a, *b, f32::max)),
        );
        let position = self.floats(&positions, "VEC3");
        self.accessors[position]["min"] = json!(bounds.0);
        self.accessors[position]["max"] = json!(bounds.1);
        attributes.insert("POSITION".to_owned(), position.into());
        let normal = self.floats(&normal_values, "VEC3");
        attributes.insert("NORMAL".to_owned(), normal.into());
        if uvs.is_some() {
            let uv = self.floats(&uv_values, "VEC2");
            attributes.insert("TEXCOORD_0".to_owned(), uv.into());
        }
        if colors.is_some() {
            let color = self.floats(&color_values, "VEC4");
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
        self.meshes.push(json!({
            "name": name,
            "primitives": [{ "attributes": attributes, "indices": indices }],
        }));
        Ok(self.meshes.len() - 1)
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
