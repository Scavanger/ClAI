//! Reading 3MF.

use super::{MODEL_FILE, MODEL_TYPE};
use crate::archive::{self, Archive, MAX_FILE_SIZE};
use crate::space::Space;
use crate::surface::Surface;
use crate::text::numbers;
use crate::tree::{Above, Tree};
use crate::{Imported, IoError, materials};
use clai_mesh::Mesh;
use clai_mesh::glam::{DAffine3, DVec3};
use clai_scene::Scene;
use quick_xml::XmlVersion;
use quick_xml::events::{BytesStart, Event};
use quick_xml::reader::Reader;
use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;
use zip::ZipArchive;

/// Objects cannot be nested deeper. A limit is needed, because they may contain each other.
const MAX_DEPTH: usize = 32;

pub fn import(scene: &mut Scene, name: &str, bytes: &[u8]) -> Result<(Imported, Space), IoError> {
    let archive = ZipArchive::new(Cursor::new(bytes));
    let mut archive = archive.map_err(|_| IoError::new("this is not a 3MF file"))?;
    let root = model_file(&mut archive)?;
    let mut package = Package {
        archive,
        models: HashMap::new(),
        meshes: HashMap::new(),
        tree: Tree::new(scene, name),
    };
    package.load(&root)?;
    let model = package.models.get_mut(&root).ok_or_else(missing)?;
    let (items, unit) = (std::mem::take(&mut model.items), model.unit);
    for item in items {
        package.place(None, &root, item, 0)?;
    }
    let mut imported = package.tree.finish()?;
    let skipped: usize = package.models.values().map(|model| model.colors).sum();
    if skipped > 0 {
        let warning = format!("not imported: {skipped} groups of colours or textures");
        imported.warnings.push(warning);
    }
    Ok((imported, Space::z_up(unit)))
}

fn missing() -> IoError {
    IoError::new("the file is damaged: a part is missing")
}

/// The name of the file with the model, which the relations of the archive tell.
fn model_file(archive: &mut Archive) -> Result<String, IoError> {
    let mut found = None;
    if let Some(relations) = archive::read(archive, "_rels/.rels", MAX_FILE_SIZE)? {
        elements(&relations, |step| {
            if let Step::Start("Relationship", element) = step
                && attribute(element, "Type")?.as_deref() == Some(MODEL_TYPE)
            {
                found = attribute(element, "Target")?;
            }
            Ok(())
        })?;
    }
    let found = found.as_deref().unwrap_or(MODEL_FILE);
    Ok(found.trim_start_matches('/').to_owned())
}

enum Step<'a> {
    Start(&'a str, &'a BytesStart<'a>),
    End(&'a str),
}

/// Goes through all elements of an XML file. Names have no prefix.
fn elements(
    bytes: &[u8],
    mut visit: impl FnMut(Step) -> Result<(), IoError>,
) -> Result<(), IoError> {
    let damaged = |error: &dyn std::fmt::Display| IoError(format!("the file is damaged: {error}"));
    let text = std::str::from_utf8(bytes).map_err(|error| damaged(&error))?;
    let mut reader = Reader::from_str(text);
    loop {
        match reader.read_event().map_err(|error| damaged(&error))? {
            Event::Start(element) => {
                visit(Step::Start(element.local_name().as_ref(), &element))?;
            }
            Event::Empty(element) => {
                let name = element.local_name();
                visit(Step::Start(name.as_ref(), &element))?;
                visit(Step::End(name.as_ref()))?;
            }
            Event::End(element) => visit(Step::End(element.local_name().as_ref()))?,
            Event::Eof => return Ok(()),
            _ => {}
        }
    }
}

/// An attribute by its name without prefix.
fn attribute(element: &BytesStart, name: &str) -> Result<Option<String>, IoError> {
    for attribute in element.attributes().with_checks(false) {
        let attribute = attribute.map_err(|error| {
            let element = element.local_name();
            IoError(format!(
                "the file is damaged: {}: {error}",
                element.as_ref()
            ))
        })?;
        if attribute.key.local_name().as_ref() == name {
            let value = attribute.normalized_value(XmlVersion::Implicit1_0);
            return Ok(Some(value.map_err(IoError::new)?.into_owned()));
        }
    }
    Ok(None)
}

fn required<T: std::str::FromStr>(element: &BytesStart, name: &str) -> Result<T, IoError> {
    let value = attribute(element, name)?;
    value
        .and_then(|value| value.trim().parse().ok())
        .ok_or_else(|| {
            let element = element.local_name();
            IoError(format!("'{}' has no valid '{name}'", element.as_ref()))
        })
}

fn optional<T: std::str::FromStr>(element: &BytesStart, name: &str) -> Result<Option<T>, IoError> {
    match attribute(element, name)? {
        Some(_) => required(element, name).map(Some),
        None => Ok(None),
    }
}

/// An object at some place.
#[derive(Clone)]
struct Reference {
    object: u32,
    /// The file with the object, if it is another one.
    file: Option<String>,
    place: DAffine3,
}

impl Reference {
    fn read(element: &BytesStart) -> Result<Self, IoError> {
        let place = match attribute(element, "transform")? {
            Some(text) => {
                let numbers = numbers(text.split_whitespace());
                let numbers =
                    numbers.ok_or_else(|| IoError::new("a transform needs 12 numbers"))?;
                DAffine3::from_cols_array(&numbers)
            }
            None => DAffine3::IDENTITY,
        };
        let file = attribute(element, "path")?;
        Ok(Self {
            object: required(element, "objectid")?,
            file: file.map(|file| file.trim_start_matches('/').to_owned()),
            place,
        })
    }
}

struct Triangle {
    points: [u32; 3],
    /// The number of a list and the place in there.
    material: Option<(u32, u32)>,
}

#[derive(Default)]
struct Object {
    name: Option<String>,
    /// Supports for printing are no part of the model.
    is_support: bool,
    points: Vec<DVec3>,
    triangles: Vec<Triangle>,
    parts: Vec<Reference>,
}

/// One file with objects.
struct Model {
    /// Length in metres.
    unit: f64,
    objects: HashMap<u32, Object>,
    /// Names of materials by the number of their list.
    materials: HashMap<u32, Vec<String>>,
    /// How many groups of colours or textures there are.
    colors: usize,
    items: Vec<Reference>,
}

impl Model {
    fn read(bytes: &[u8]) -> Result<Self, IoError> {
        let mut model = Self {
            unit: 0.001,
            objects: HashMap::new(),
            materials: HashMap::new(),
            colors: 0,
            items: Vec::new(),
        };
        let mut object = (0, Object::default());
        // Material of triangles that have none
        let mut usual: (Option<u32>, Option<u32>) = (None, None);
        let mut list = 0;
        elements(bytes, |step| {
            let (name, element) = match step {
                Step::Start(name, element) => (name, element),
                Step::End("object") => {
                    let (number, object) = std::mem::take(&mut object);
                    model.objects.insert(number, object);
                    return Ok(());
                }
                Step::End(_) => return Ok(()),
            };
            match name {
                "model" => model.unit = unit(attribute(element, "unit")?.as_deref())?,
                "basematerials" => {
                    list = required(element, "id")?;
                    model.materials.insert(list, Vec::new());
                }
                "base" => {
                    let name = attribute(element, "name")?.unwrap_or_default();
                    model.materials.entry(list).or_default().push(name);
                }
                "colorgroup" | "texture2dgroup" => model.colors += 1,
                "object" => {
                    let kind = attribute(element, "type")?;
                    let new = Object {
                        name: attribute(element, "name")?,
                        is_support: matches!(kind.as_deref(), Some("support" | "solidsupport")),
                        ..Object::default()
                    };
                    object = (required(element, "id")?, new);
                    usual = (optional(element, "pid")?, optional(element, "pindex")?);
                }
                "vertex" => {
                    let [x, y, z] = ["x", "y", "z"].map(|name| required(element, name));
                    object.1.points.push(DVec3::new(x?, y?, z?));
                }
                "triangle" => {
                    let [a, b, c] = ["v1", "v2", "v3"].map(|name| required(element, name));
                    let list = optional(element, "pid")?.or(usual.0);
                    let index = optional(element, "p1")?.or(usual.1);
                    object.1.triangles.push(Triangle {
                        points: [a?, b?, c?],
                        material: list.zip(index),
                    });
                }
                "component" => object.1.parts.push(Reference::read(element)?),
                "item" => model.items.push(Reference::read(element)?),
                _ => {}
            }
            Ok(())
        })?;
        Ok(model)
    }
}

fn unit(name: Option<&str>) -> Result<f64, IoError> {
    Ok(match name.unwrap_or("millimeter") {
        "micron" => 1e-6,
        "millimeter" => 0.001,
        "centimeter" => 0.01,
        "inch" => 0.0254,
        "foot" => 0.3048,
        "meter" => 1.0,
        other => return Err(IoError(format!("the file has the unknown unit '{other}'"))),
    })
}

struct Package<'a> {
    archive: Archive<'a>,
    models: HashMap<String, Model>,
    /// Meshes by file and number, so that several objects can share one.
    meshes: HashMap<(String, u32), Arc<Mesh>>,
    tree: Tree<'a>,
}

impl Package<'_> {
    fn load(&mut self, file: &str) -> Result<(), IoError> {
        if !self.models.contains_key(file) {
            let bytes = archive::read(&mut self.archive, file, MAX_FILE_SIZE)?;
            let model = Model::read(&bytes.ok_or_else(missing)?)?;
            self.models.insert(file.to_owned(), model);
        }
        Ok(())
    }

    /// Adds an object and its parts to the scene.
    fn place(
        &mut self,
        above: Option<Above>,
        file: &str,
        reference: Reference,
        depth: usize,
    ) -> Result<(), IoError> {
        if depth > MAX_DEPTH {
            return Err(IoError::new(
                "the objects of the file are nested too deeply",
            ));
        }
        let file = reference.file.as_deref().unwrap_or(file);
        self.load(file)?;
        let object = self.models.get(file);
        let object = object.and_then(|model| model.objects.get(&reference.object));
        let object = object.ok_or_else(missing)?;
        if object.is_support {
            return Ok(());
        }
        let name = self.tree.free_name(object.name.as_deref());
        let parts = object.parts.clone();
        let mesh = match object.triangles.is_empty() {
            true => None,
            false => Some(self.mesh(file, reference.object, &name)?),
        };
        if mesh.is_none() && parts.is_empty() {
            return Ok(());
        }
        let node = self.tree.add(above, &name, reference.place, mesh)?;
        for part in parts {
            self.place(Some(node), file, part, depth + 1)?;
        }
        Ok(())
    }

    fn mesh(&mut self, file: &str, number: u32, name: &str) -> Result<Arc<Mesh>, IoError> {
        let key = (file.to_owned(), number);
        if let Some(mesh) = self.meshes.get(&key) {
            return Ok(mesh.clone());
        }
        let model = self.models.get(file).ok_or_else(missing)?;
        let object = model.objects.get(&number).ok_or_else(missing)?;
        let mut surface = Surface::default();
        surface.polygons.points.clone_from(&object.points);
        for triangle in &object.triangles {
            let face = surface.polygons.face(triangle.points);
            let name = triangle.material.and_then(|(list, index)| {
                let names = model.materials.get(&list)?;
                names.get(index as usize)
            });
            if let Some(tag) = name.and_then(|name| materials::tag(name)) {
                surface.tag(&tag, face);
            }
        }
        let mesh = surface.into_mesh(name, &mut self.tree.imported.warnings)?;
        let mesh = Arc::new(mesh);
        self.meshes.insert(key, mesh.clone());
        Ok(mesh)
    }
}
