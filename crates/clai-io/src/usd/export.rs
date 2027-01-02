//! Writing USD.

use super::SHAPE;
use crate::hierarchy::{Entry, entries};
use crate::materials::{GREY, Materials};
use crate::space::Space;
use crate::vertices::indexed;
use crate::{Format, IoError, OutputFile};
use clai_mesh::glam::{DVec2, DVec3, DVec4};
use clai_mesh::{Domain, Mesh, attr};
use clai_scene::{NodeId, Scene};
use openusd::gf;
use openusd::sdf::{
    ChildrenKey, Data, FieldKey, ListOp, Path, PathListOp, Reference, SpecType, Specifier,
    TokenListOp, Variability,
};
use openusd::tf::Token;
use openusd::usda::TextWriter;
use openusd::usdc::CrateWriter;
use openusd::usdz::ArchiveWriter;
use openusd::vt::Value;
use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::sync::Arc;

pub fn export(
    scene: &Scene,
    objects: &[NodeId],
    format: Format,
    name: &str,
    space: Space,
) -> Result<Vec<OutputFile>, IoError> {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let mut writer = Writer::default();
    writer.scene(&entries(scene, objects)?, stem, space)?;
    let data = writer.finish();

    let mut bytes = Cursor::new(Vec::new());
    match format {
        Format::Usda => TextWriter::write(&data, &mut bytes).map_err(IoError::new)?,
        _ => CrateWriter::write(&data, &mut bytes).map_err(IoError::new)?,
    }
    if format == Format::Usdz {
        let mut archive = ArchiveWriter::new(Cursor::new(Vec::new()));
        let content = format!("{}.usdc", identifier(stem));
        let added = archive.add_layer(&content, bytes.get_ref());
        added.map_err(IoError::new)?;
        bytes = archive.finish().map_err(IoError::new)?;
    }
    Ok(vec![OutputFile {
        name: name.to_owned(),
        bytes: bytes.into_inner(),
    }])
}

/// A name without the characters that USD does not allow. Newer versions allow more, but older
/// ones would not open the file.
fn identifier(name: &str) -> String {
    let allowed = |c: char| if c.is_ascii_alphanumeric() { c } else { '_' };
    let name: String = name.chars().map(allowed).collect();
    match name.starts_with(|c: char| !c.is_ascii_digit()) {
        true => name,
        false => format!("_{name}"),
    }
}

#[derive(Default)]
struct Writer {
    data: Data,
    /// The names of what is directly below each object, in the order of the file.
    children: HashMap<Path, Vec<Token>>,
    /// The names of the properties of each object.
    properties: HashMap<Path, Vec<Token>>,
    /// Where meshes are, so that other objects can refer to them.
    meshes: HashMap<*const Mesh, Path>,
    /// The materials by name.
    materials: HashMap<String, Path>,
    /// Where materials are put.
    looks: Option<Path>,
}

fn vec3(v: DVec3) -> gf::Vec3f {
    v.as_vec3().to_array().into()
}

fn token(text: &str) -> Value {
    Value::Token(text.into())
}

impl Writer {
    fn scene(&mut self, entries: &[Entry], stem: &str, space: Space) -> Result<(), IoError> {
        // Other files refer to a single object that contains everything
        let roots = entries
            .iter()
            .filter(|entry| entry.parent.is_none())
            .count();
        let whole = match roots {
            1 => None,
            _ => Some(self.prim(&Path::abs_root(), stem, "Xform")?),
        };
        let has_children: HashSet<usize> = entries.iter().filter_map(|e| e.parent).collect();
        let mut paths: Vec<Path> = Vec::new();
        for (i, entry) in entries.iter().enumerate() {
            let parent = match entry.parent {
                Some(parent) => paths[parent].clone(),
                None => whole.clone().unwrap_or_else(Path::abs_root),
            };
            let name = entry.node.name();
            // Only objects at the end of a branch are meshes themselves
            let is_mesh = !has_children.contains(&i) && !parent.is_abs_root();
            let mesh = entry.mesh();
            let path = match mesh {
                Some(mesh) if is_mesh => self.mesh(&parent, name, mesh)?,
                _ => self.prim(&parent, name, "Xform")?,
            };
            self.transform(&path, entry)?;
            if let Some(mesh) = mesh.filter(|_| !is_mesh) {
                let shape = format!("{}{SHAPE}", path.name().unwrap_or_default());
                self.mesh(&path, &shape, mesh)?;
            }
            paths.push(path);
        }

        let root = whole.or(paths.into_iter().next());
        let root = root.as_ref().and_then(Path::name).unwrap_or_default();
        let root = token(root);
        let up = if space.axes()[1].y > 0.5 { "Y" } else { "Z" };
        let layer = self
            .data
            .create_spec(Path::abs_root(), SpecType::PseudoRoot);
        layer.add(FieldKey::DefaultPrim, root);
        layer.add("metersPerUnit", Value::Double(space.unit()));
        layer.add("upAxis", token(up));
        Ok(())
    }

    /// Adds an object with a free name that is as close as possible to the wanted one.
    fn prim(&mut self, parent: &Path, name: &str, kind: &str) -> Result<Path, IoError> {
        let wanted = identifier(name);
        let siblings = self.children.entry(parent.clone()).or_default();
        let mut free = wanted.clone();
        let mut number = 1;
        while siblings.iter().any(|other| other.as_str() == free) {
            number += 1;
            free = format!("{wanted}_{number}");
        }
        siblings.push(free.as_str().into());
        let path = parent.append_child(&free).map_err(IoError::new)?;
        let spec = self.data.create_spec(path.clone(), SpecType::Prim);
        spec.add(FieldKey::Specifier, Value::Specifier(Specifier::Def));
        spec.add(FieldKey::TypeName, token(kind));
        if free != name {
            spec.add(FieldKey::DisplayName, Value::String(name.to_owned()));
        }
        Ok(path)
    }

    fn field(&mut self, path: &Path, key: FieldKey, value: Value) {
        if let Some(spec) = self.data.spec_mut(path) {
            spec.add(key, value);
        }
    }

    fn property(&mut self, prim: &Path, name: &str, kind: SpecType) -> Result<Path, IoError> {
        let path = prim.append_property(name).map_err(IoError::new)?;
        let names = self.properties.entry(prim.clone()).or_default();
        names.push(name.into());
        self.data.create_spec(path.clone(), kind);
        Ok(path)
    }

    fn attribute(
        &mut self,
        prim: &Path,
        name: &str,
        kind: &str,
        value: impl Into<Option<Value>>,
    ) -> Result<Path, IoError> {
        let path = self.property(prim, name, SpecType::Attribute)?;
        self.field(&path, FieldKey::TypeName, token(kind));
        if let Some(value) = value.into() {
            self.field(&path, FieldKey::Default, value);
        }
        Ok(path)
    }

    /// An attribute that cannot be animated.
    fn uniform(
        &mut self,
        prim: &Path,
        name: &str,
        kind: &str,
        value: Value,
    ) -> Result<(), IoError> {
        let path = self.attribute(prim, name, kind, value)?;
        let uniform = Value::Variability(Variability::Uniform);
        self.field(&path, FieldKey::Variability, uniform);
        Ok(())
    }

    /// An attribute with one value for each corner.
    fn corners(
        &mut self,
        prim: &Path,
        name: &str,
        kind: &str,
        values: Value,
        indices: Option<Vec<i32>>,
    ) -> Result<(), IoError> {
        let path = self.attribute(prim, name, kind, values)?;
        if let Some(spec) = self.data.spec_mut(&path) {
            spec.add("interpolation", token("faceVarying"));
        }
        if let Some(indices) = indices {
            let name = format!("{name}:indices");
            self.attribute(prim, &name, "int[]", Value::IntVec(indices))?;
        }
        Ok(())
    }

    fn transform(&mut self, prim: &Path, entry: &Entry) -> Result<(), IoError> {
        let (transform, rotation) = (entry.transform, entry.rotation());
        let translation = Value::Vec3d(transform.translation.to_array().into());
        let steps = [
            ("xformOp:translate", "double3", translation),
            ("xformOp:rotateXYZ", "float3", Value::Vec3f(vec3(rotation))),
            (
                "xformOp:scale",
                "float3",
                Value::Vec3f(vec3(transform.scale)),
            ),
        ];
        let order = steps.iter().map(|(name, ..)| Token::from(*name)).collect();
        for (name, kind, value) in steps {
            self.attribute(prim, name, kind, value)?;
        }
        self.uniform(prim, "xformOpOrder", "token[]", Value::TokenVec(order))
    }

    fn mesh(&mut self, parent: &Path, name: &str, mesh: &Arc<Mesh>) -> Result<Path, IoError> {
        let prim = self.prim(parent, name, "Mesh")?;
        // Objects that share a mesh refer to the first one. Only the transform is their own.
        if let Some(first) = self.meshes.get(&Arc::as_ptr(mesh)) {
            let reference = Reference {
                prim_path: first.clone(),
                ..Reference::default()
            };
            let references = Value::ReferenceListOp(ListOp::prepended([reference]));
            self.field(&prim, FieldKey::References, references);
            return Ok(prim);
        }
        self.meshes.insert(Arc::as_ptr(mesh), prim.clone());

        let mut vert_index = vec![0; mesh.verts().last().map_or(0, |v| v.index() + 1)];
        let mut points: Vec<gf::Vec3f> = Vec::new();
        for (i, v) in mesh.verts().enumerate() {
            vert_index[v.index()] = i as i32;
            points.push(vec3(mesh.point(v)));
        }
        let counts = mesh.faces().map(|f| mesh.face_halves(f).count() as i32);
        let corners = mesh.faces().flat_map(|f| mesh.face_verts(f));
        let corners = corners.map(|v| vert_index[v.index()]).collect();
        let halves: Vec<_> = mesh.faces().flat_map(|f| mesh.face_halves(f)).collect();
        let normals = mesh.corner_normals();
        let normals = halves.iter().map(|h| vec3(normals[h.index()])).collect();

        if let Some(bounds) = mesh.bounds() {
            let extent = vec![vec3(bounds.min), vec3(bounds.max)];
            self.attribute(&prim, "extent", "float3[]", Value::Vec3fVec(extent))?;
        }
        let counts = Value::IntVec(counts.collect());
        self.attribute(&prim, "faceVertexCounts", "int[]", counts)?;
        self.attribute(&prim, "faceVertexIndices", "int[]", Value::IntVec(corners))?;
        self.attribute(&prim, "points", "point3f[]", Value::Vec3fVec(points))?;
        self.corners(
            &prim,
            "normals",
            "normal3f[]",
            Value::Vec3fVec(normals),
            None,
        )?;
        // Otherwise programs would round the mesh off
        self.uniform(&prim, "subdivisionScheme", "token", token("none"))?;

        let attrs = mesh.attrs(Domain::Corner);
        if let Some(uvs) = attrs.get::<DVec2>(attr::UV0) {
            let uvs = halves.iter().map(|h| uvs[h.index()].to_array());
            let (values, indices) = indexed(uvs);
            let values = values.into_iter().map(|uv| uv.map(|n| n as f32).into());
            let values = Value::Vec2fVec(values.collect());
            self.corners(&prim, "primvars:st", "texCoord2f[]", values, Some(indices))?;
        }
        if let Some(colors) = attrs.get::<DVec4>(attr::COLOR) {
            let colors: Vec<DVec4> = halves.iter().map(|h| colors[h.index()]).collect();
            let (values, indices) = indexed(colors.iter().map(|c| c.truncate().to_array()));
            let values = values
                .into_iter()
                .map(|color| color.map(|n| n as f32).into());
            let values = Value::Vec3fVec(values.collect());
            let name = "primvars:displayColor";
            self.corners(&prim, name, "color3f[]", values, Some(indices))?;
            if colors.iter().any(|color| color.w != 1.0) {
                let (values, indices) = indexed(colors.iter().map(|color| [color.w]));
                let values = values.into_iter().map(|[alpha]| alpha as f32).collect();
                let name = "primvars:displayOpacity";
                self.corners(
                    &prim,
                    name,
                    "float[]",
                    Value::FloatVec(values),
                    Some(indices),
                )?;
            }
        }
        self.materials(&prim, mesh)?;
        Ok(prim)
    }

    fn materials(&mut self, prim: &Path, mesh: &Mesh) -> Result<(), IoError> {
        let mut own = Materials::default();
        let Some(numbers) = own.of_all(mesh) else {
            return Ok(());
        };
        if let [name] = &own.names[..] {
            return self.bind(prim, name);
        }
        for (number, name) in own.names.iter().enumerate() {
            let faces = numbers.iter().enumerate();
            let faces = faces.filter(|(_, other)| **other == number);
            let faces = faces.map(|(face, _)| face as i32).collect();
            let subset = self.prim(prim, name, "GeomSubset")?;
            self.uniform(&subset, "elementType", "token", token("face"))?;
            self.uniform(&subset, "familyName", "token", token("materialBind"))?;
            self.attribute(&subset, "indices", "int[]", Value::IntVec(faces))?;
            self.bind(&subset, name)?;
        }
        let name = "subsetFamily:materialBind:familyType";
        self.uniform(prim, name, "token", token("partition"))
    }

    /// Gives a material to a mesh or to some of its faces.
    fn bind(&mut self, prim: &Path, name: &str) -> Result<(), IoError> {
        let material = match self.materials.get(name) {
            Some(known) => known.clone(),
            None => self.material(name)?,
        };
        let schema = TokenListOp::prepended([Token::from("MaterialBindingAPI")]);
        self.field(prim, FieldKey::ApiSchemas, Value::TokenListOp(schema));
        let binding = self.property(prim, "material:binding", SpecType::Relationship)?;
        let target = Value::PathListOp(PathListOp::explicit([material]));
        self.field(&binding, FieldKey::TargetPaths, target);
        let uniform = Value::Variability(Variability::Uniform);
        self.field(&binding, FieldKey::Variability, uniform);
        Ok(())
    }

    fn material(&mut self, name: &str) -> Result<Path, IoError> {
        let looks = match &self.looks {
            Some(looks) => looks.clone(),
            None => {
                // Below the first object, so that the materials come along if others refer to it
                let root = self.children.get(&Path::abs_root());
                let root = root.and_then(|names| names.first().cloned());
                let root = root.map(|name| Path::abs_root().append_child(name.as_str()));
                let root = root.ok_or_else(|| IoError::new("there is no object for materials"))?;
                let looks = self.prim(&root.map_err(IoError::new)?, "Looks", "Scope")?;
                self.looks = Some(looks.clone());
                looks
            }
        };
        let material = self.prim(&looks, name, "Material")?;
        let shader = self.prim(&material, "Surface", "Shader")?;
        let kind = token("UsdPreviewSurface");
        self.uniform(&shader, "info:id", "token", kind)?;
        let grey = Value::Vec3f(vec3(DVec3::splat(GREY)));
        self.attribute(&shader, "inputs:diffuseColor", "color3f", grey)?;
        let output = self.attribute(&shader, "outputs:surface", "token", None)?;
        let surface = self.attribute(&material, "outputs:surface", "token", None)?;
        let source = Value::PathListOp(PathListOp::explicit([output]));
        self.field(&surface, FieldKey::ConnectionPaths, source);
        self.materials.insert(name.to_owned(), material.clone());
        Ok(material)
    }

    fn finish(mut self) -> Data {
        let lists = [
            (self.children, ChildrenKey::PrimChildren),
            (self.properties, ChildrenKey::PropertyChildren),
        ];
        for (names, key) in lists {
            for (path, names) in names {
                if let Some(spec) = self.data.spec_mut(&path) {
                    spec.add(key, Value::TokenVec(names));
                }
            }
        }
        self.data
    }
}
