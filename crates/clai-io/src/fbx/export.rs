//! Writing FBX.

use super::AXES;
use super::binary::{self, FILE_ID, Record, TIME, Value};
use crate::color::to_srgb;
use crate::hierarchy::{Entry, entries};
use crate::materials::Materials;
use crate::space::Space;
use crate::{IoError, OutputFile};
use clai_mesh::glam::{DVec2, DVec3, DVec4, EulerRot};
use clai_mesh::{Domain, Mesh, attr};
use clai_scene::{NodeId, Scene};
use std::collections::HashMap;
use std::sync::Arc;

/// The scene itself, to which objects without a parent are connected.
const ROOT: i64 = 0;
const DOCUMENT: i64 = 1;
/// Objects count on from here.
const FIRST: i64 = 1000;
/// Materials have no colour yet. This is what Maya gives to new ones.
const GREY: f64 = 0.5;

pub fn export(
    scene: &Scene,
    objects: &[NodeId],
    name: &str,
    space: Space,
) -> Result<Vec<OutputFile>, IoError> {
    let mut writer = Writer {
        next: FIRST,
        objects: Vec::new(),
        connections: Vec::new(),
        materials: Materials::default(),
        material_ids: Vec::new(),
        counts: HashMap::new(),
    };
    writer.scene(&entries(scene, objects)?);
    let file = binary::file(&writer.finish(space))?;
    Ok(vec![OutputFile {
        name: name.to_owned(),
        bytes: file,
    }])
}

struct Writer {
    next: i64,
    objects: Vec<Record>,
    connections: Vec<Record>,
    materials: Materials,
    /// The numbers of the materials in the file.
    material_ids: Vec<i64>,
    /// How many objects of each kind there are.
    counts: HashMap<&'static str, i32>,
}

/// One entry of a list of properties.
fn property<const N: usize>(
    name: &str,
    kind: &str,
    label: &str,
    flags: &str,
    values: [Value; N],
) -> Record {
    let record = Record::new("P")
        .with(name)
        .with(kind)
        .with(label)
        .with(flags);
    values.into_iter().fold(record, Record::with)
}

fn vector(name: &str, kind: &str, flags: &str, value: DVec3) -> Record {
    property(name, kind, "", flags, value.to_array().map(Value::from))
}

fn int(name: &str, value: i32) -> Record {
    property(name, "int", "Integer", "", [value.into()])
}

fn properties(records: impl IntoIterator<Item = Record>) -> Record {
    Record::new("Properties70").records(records)
}

impl Writer {
    /// Starts an object. `kind` is the name of the record, `class` that of the object.
    fn object(&mut self, kind: &'static str, class: &str, name: &str, sub: &str) -> (i64, Record) {
        *self.counts.entry(kind).or_default() += 1;
        self.next += 1;
        let id = self.next;
        let record = Record::new(kind).with(id);
        (id, record.with(format!("{name}\0\x01{class}")).with(sub))
    }

    fn connect(&mut self, child: i64, parent: i64) {
        let record = Record::new("C").with("OO").with(child).with(parent);
        self.connections.push(record);
    }

    fn scene(&mut self, entries: &[Entry]) {
        let mut ids: Vec<i64> = Vec::new();
        // Objects that share a mesh also do so in the file
        let mut meshes: HashMap<*const Mesh, (i64, Vec<i64>)> = HashMap::new();
        for entry in entries {
            let name = entry.node.name();
            let sub = if entry.mesh().is_some() {
                "Mesh"
            } else {
                "Null"
            };
            let (id, model) = self.object("Model", "Model", name, sub);
            let (z, y, x) = entry.transform.rotation.to_euler(EulerRot::ZYX);
            let degrees = DVec3::new(x, y, z).map(f64::to_degrees);
            let place = [
                // Scale, rotation and translation are applied one after the other, as in ClAI
                property("InheritType", "enum", "", "", [1.into()]),
                int("DefaultAttributeIndex", 0),
                vector(
                    "Lcl Translation",
                    "Lcl Translation",
                    "A",
                    entry.transform.translation,
                ),
                vector("Lcl Rotation", "Lcl Rotation", "A", degrees),
                vector("Lcl Scaling", "Lcl Scaling", "A", entry.transform.scale),
            ];
            let model = model.field("Version", 232).record(properties(place));
            let model = model.field("Shading", true).field("Culling", "CullingOff");
            self.objects.push(model);
            self.connect(id, entry.parent.map_or(ROOT, |parent| ids[parent]));
            ids.push(id);

            let Some(mesh) = entry.mesh() else {
                let (null, record) = self.object("NodeAttribute", "NodeAttribute", name, "Null");
                self.objects.push(record.field("TypeFlags", "Null"));
                self.connect(null, id);
                continue;
            };
            let (geometry, materials) = match meshes.get(&Arc::as_ptr(mesh)) {
                Some(known) => known.clone(),
                None => {
                    let new = self.mesh(name, mesh);
                    meshes.insert(Arc::as_ptr(mesh), new.clone());
                    new
                }
            };
            self.connect(geometry, id);
            for material in materials {
                self.connect(material, id);
            }
        }
    }

    /// Returns the numbers of the mesh and of its materials.
    fn mesh(&mut self, name: &str, mesh: &Mesh) -> (i64, Vec<i64>) {
        let mut own = Materials::default();
        let face_materials = own.of_all(mesh);
        let materials = own.names.iter().map(|name| self.material(name)).collect();

        let mut vert_index = vec![0; mesh.verts().last().map_or(0, |v| v.index() + 1)];
        let mut points = Vec::new();
        for (i, v) in mesh.verts().enumerate() {
            vert_index[v.index()] = i as i32;
            points.extend(mesh.point(v).to_array());
        }
        // In the order in which the file has the corners
        let halves: Vec<_> = mesh.faces().flat_map(|f| mesh.face_halves(f)).collect();
        let normals = mesh.corner_normals();
        let mut corner_of = vec![None; normals.len()];
        for (i, h) in halves.iter().enumerate() {
            corner_of[h.index()] = Some(i as i32);
        }
        let mut corners = Vec::with_capacity(halves.len());
        for f in mesh.faces() {
            corners.extend(mesh.face_verts(f).map(|v| vert_index[v.index()]));
            // The last corner of a face is stored as a negative number
            if let Some(last) = corners.last_mut() {
                *last = -*last - 1;
            }
        }
        let edges = mesh.edges().filter_map(|e| {
            let corner = e.halves().into_iter().find_map(|h| corner_of[h.index()]);
            corner.map(|corner| (corner, i32::from(!mesh.looks_hard(e))))
        });
        let (edges, smoothing): (Vec<i32>, Vec<i32>) = edges.unzip();

        let corner_values = halves.iter().flat_map(|h| normals[h.index()].to_array());
        let corner_values: Vec<f64> = corner_values.collect();
        let mut layers = vec![
            layer("LayerElementNormal", 101, "", "ByPolygonVertex", "Direct")
                .field("Normals", corner_values),
            layer("LayerElementSmoothing", 102, "", "ByEdge", "Direct")
                .field("Smoothing", smoothing),
        ];
        let attrs = mesh.attrs(Domain::Corner);
        if let Some(uvs) = attrs.get::<DVec2>(attr::UV0) {
            let uvs = halves.iter().map(|h| uvs[h.index()].to_array());
            let (values, indices) = indexed(uvs);
            layers.push(
                layer(
                    "LayerElementUV",
                    101,
                    "UVMap",
                    "ByPolygonVertex",
                    "IndexToDirect",
                )
                .field("UV", values)
                .field("UVIndex", indices),
            );
        }
        if let Some(colors) = attrs.get::<DVec4>(attr::COLOR) {
            let colors = halves.iter().map(|h| to_srgb(colors[h.index()]).to_array());
            let (values, indices) = indexed(colors);
            layers.push(
                layer(
                    "LayerElementColor",
                    101,
                    "Color",
                    "ByPolygonVertex",
                    "IndexToDirect",
                )
                .field("Colors", values)
                .field("ColorIndex", indices),
            );
        }
        if let Some(numbers) = face_materials {
            let numbers: Vec<i32> = numbers.into_iter().map(|n| n as i32).collect();
            layers.push(
                layer(
                    "LayerElementMaterial",
                    101,
                    "",
                    "ByPolygon",
                    "IndexToDirect",
                )
                .field("Materials", numbers),
            );
        }

        let used = layers.iter().map(|layer| {
            Record::new("LayerElement")
                .field("Type", layer.name())
                .field("TypedIndex", 0)
        });
        let used = Record::new("Layer")
            .with(0)
            .field("Version", 100)
            .records(used);
        let (id, geometry) = self.object("Geometry", "Geometry", name, "Mesh");
        let geometry = geometry
            .record(properties([]))
            .field("GeometryVersion", 124)
            .field("Vertices", points)
            .field("PolygonVertexIndex", corners)
            .field("Edges", edges)
            .records(layers)
            .record(used);
        self.objects.push(geometry);
        (id, materials)
    }

    fn material(&mut self, name: &str) -> i64 {
        let number = self.materials.number(name);
        if let Some(&id) = self.material_ids.get(number) {
            return id;
        }
        let (id, material) = self.object("Material", "Material", name, "");
        let color = DVec3::splat(GREY);
        let material = material
            .field("Version", 102)
            .field("ShadingModel", "lambert")
            .field("MultiLayer", 0)
            .record(properties([vector("DiffuseColor", "Color", "A", color)]));
        self.objects.push(material);
        self.material_ids.push(id);
        id
    }

    fn finish(self, space: Space) -> Vec<Record> {
        let creator = concat!("ClAI ", env!("CARGO_PKG_VERSION"));
        let time = [
            "Year",
            "Month",
            "Day",
            "Hour",
            "Minute",
            "Second",
            "Millisecond",
        ];
        let time = time.into_iter().zip([1970, 1, 1, 10, 0, 0, 0]);
        let time = time.fold(
            Record::new("CreationTimeStamp").field("Version", 1000),
            |record, (name, value)| record.field(name, value),
        );
        let header = Record::new("FBXHeaderExtension")
            .field("FBXHeaderVersion", 1003)
            .field("FBXVersion", 7400)
            .field("EncryptionType", 0)
            .record(time)
            .field("Creator", creator);

        let axes = AXES.into_iter().zip(space.axes()).flat_map(|(name, axis)| {
            let [x, y, _] = axis.abs().to_array();
            let number = if x > 0.5 {
                0
            } else if y > 0.5 {
                1
            } else {
                2
            };
            let sign = axis.element_sum().signum() as i32;
            [int(name, number), int(&format!("{name}Sign"), sign)]
        });
        // The format counts in centimetres
        let unit = Value::from(space.unit() * 100.0);
        let unit = property("UnitScaleFactor", "double", "Number", "", [unit]);
        let settings = Record::new("GlobalSettings")
            .field("Version", 1000)
            .record(properties(axes.chain([unit])));

        let document = Record::new("Document")
            .with(DOCUMENT)
            .with("Scene")
            .with("Scene")
            .field("RootNode", ROOT);
        let mut kinds: Vec<(&str, i32)> = self.counts.into_iter().collect();
        kinds.push(("GlobalSettings", 1));
        kinds.sort_unstable();
        let total: i32 = kinds.iter().map(|(_, count)| count).sum();
        let kinds = kinds.into_iter().map(|(kind, count)| {
            let record = Record::new("ObjectType").with(kind);
            record.field("Count", count)
        });
        vec![
            header,
            Record::new("FileId").with(Value::Bytes(FILE_ID.to_vec())),
            Record::new("CreationTime").with(TIME),
            Record::new("Creator").with(creator),
            settings,
            Record::new("Documents").field("Count", 1).record(document),
            Record::new("References"),
            Record::new("Definitions")
                .field("Version", 100)
                .field("Count", total)
                .records(kinds),
            Record::new("Objects").records(self.objects),
            Record::new("Connections").records(self.connections),
        ]
    }
}

fn layer(kind: &'static str, version: i32, name: &str, mapping: &str, reference: &str) -> Record {
    Record::new(kind)
        .with(0)
        .field("Version", version)
        .field("Name", name)
        .field("MappingInformationType", mapping)
        .field("ReferenceInformationType", reference)
}

/// Different values, one after the other, and the number of the value for each entry.
fn indexed<const N: usize>(values: impl Iterator<Item = [f64; N]>) -> (Vec<f64>, Vec<i32>) {
    let mut known: HashMap<[u64; N], i32> = HashMap::new();
    let (mut list, mut indices) = (Vec::new(), Vec::new());
    for value in values {
        let next = known.len() as i32;
        indices.push(*known.entry(value.map(f64::to_bits)).or_insert_with(|| {
            list.extend(value);
            next
        }));
    }
    (list, indices)
}
