//! Reading COLLADA.

use crate::color::from_srgb;
use crate::space::Space;
use crate::surface::Surface;
use crate::text::numbers;
use crate::tree::{Above, Tree};
use crate::xml::Element;
use crate::{Imported, IoError, materials};
use clai_mesh::Mesh;
use clai_mesh::glam::{DAffine3, DMat4, DQuat, DVec2, DVec3, DVec4};
use clai_scene::{Scene, Transform};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

/// Nodes can contain themselves through references.
const MAX_DEPTH: usize = 200;

pub fn import(scene: &mut Scene, name: &str, bytes: &[u8]) -> Result<(Imported, Space), IoError> {
    let file = Element::read(bytes)?;
    if file.name != "COLLADA" {
        return Err(IoError::new("this is not a COLLADA file"));
    }
    let mut ids = HashMap::new();
    collect(&file, &mut ids);
    let used = file.find(&["scene", "instance_visual_scene"]);
    let used = used.and_then(|instance| instance.attribute("url"));
    let used = used.and_then(|url| ids.get(url.trim_start_matches('#')).copied());
    let used = used.or_else(|| file.find(&["library_visual_scenes", "visual_scene"]));
    let used = used.ok_or_else(|| IoError::new("the file has no scene"))?;

    let mut importer = Importer {
        ids,
        tree: Tree::new(scene, name),
        meshes: HashMap::new(),
        left_out: BTreeMap::new(),
    };
    for node in used.all("node") {
        importer.node(None, node, 0)?;
    }
    let mut imported = importer.tree.finish()?;
    let counts: Vec<(usize, &str)> = importer
        .left_out
        .iter()
        .map(|(what, n)| (*n, *what))
        .collect();
    imported.warnings.extend(crate::left_out(&counts));
    Ok((imported, space(&file)))
}

fn collect<'a>(element: &'a Element, ids: &mut HashMap<&'a str, &'a Element>) {
    if let Some(id) = element.attribute("id") {
        ids.entry(id).or_insert(element);
    }
    for child in &element.children {
        collect(child, ids);
    }
}

fn space(file: &Element) -> Space {
    let unit = file.find(&["asset", "unit"]);
    let unit = unit.and_then(|unit| unit.attribute("meter")?.trim().parse().ok());
    let unit = unit
        .filter(|unit: &f64| unit.is_finite() && *unit > 0.0)
        .unwrap_or(1.0);
    let up = file.find(&["asset", "up_axis"]).map(|up| up.text.trim());
    match up {
        Some("X_UP") => Space::from_axes(DVec3::NEG_Y, DVec3::X, DVec3::Z, unit),
        Some("Z_UP") => Space::z_up(unit),
        _ => Space::y_up(unit),
    }
}

/// Where a mesh is stored, and the names of its materials.
type Source = (String, Vec<Option<String>>);

struct Importer<'a> {
    ids: HashMap<&'a str, &'a Element>,
    tree: Tree<'a>,
    /// Several objects can share a mesh.
    meshes: HashMap<Source, Option<Arc<Mesh>>>,
    left_out: BTreeMap<&'static str, usize>,
}

fn has_geometry(element: &Element) -> bool {
    element.name.starts_with("instance_") || element.children.iter().any(has_geometry)
}

/// The numbers in an element, an error if there are not enough.
fn values<const N: usize>(element: &Element) -> Result<[f64; N], IoError> {
    let found = numbers(element.text.split_whitespace());
    found.ok_or_else(|| IoError(format!("'{}' needs {N} numbers", element.name)))
}

/// The transform of a node. Its parts are kept if it has not more than one of each, in the
/// usual order.
fn place(node: &Element) -> Result<Result<Transform, DAffine3>, IoError> {
    let mut matrix = DAffine3::IDENTITY;
    let mut parts = Some(Transform::IDENTITY);
    let mut last = 0;
    for step in &node.children {
        let (order, affine) = match &step.name[..] {
            "translate" => {
                let translation = DVec3::from_array(values(step)?);
                if let Some(parts) = &mut parts {
                    parts.translation += translation;
                }
                (1, DAffine3::from_translation(translation))
            }
            "rotate" => {
                let [x, y, z, angle] = values(step)?;
                let axis = DVec3::new(x, y, z).try_normalize().unwrap_or(DVec3::Y);
                let rotation = DQuat::from_axis_angle(axis, angle.to_radians());
                if let Some(parts) = &mut parts {
                    parts.rotation = (parts.rotation * rotation).normalize();
                }
                (2, DAffine3::from_quat(rotation))
            }
            "scale" => {
                let scale = DVec3::from_array(values(step)?);
                if let Some(parts) = &mut parts {
                    parts.scale *= scale;
                }
                (3, DAffine3::from_scale(scale))
            }
            "matrix" => {
                let rows = DMat4::from_cols_array(&values(step)?).transpose();
                (4, DAffine3::from_mat4(rows))
            }
            _ => continue,
        };
        if order < last || order == 4 {
            parts = None;
        }
        last = order;
        matrix *= affine;
    }
    Ok(parts.ok_or(matrix))
}

impl<'a> Importer<'a> {
    fn refer(&self, url: Option<&str>) -> Option<&'a Element> {
        self.ids.get(url?.strip_prefix('#')?).copied()
    }

    fn leave_out(&mut self, what: &'static str) {
        *self.left_out.entry(what).or_default() += 1;
    }

    fn node(
        &mut self,
        above: Option<Above>,
        node: &'a Element,
        depth: usize,
    ) -> Result<(), IoError> {
        if depth > MAX_DEPTH {
            return Err(IoError(format!(
                "objects are nested deeper than {MAX_DEPTH}"
            )));
        }
        if node.attribute("type") == Some("JOINT") && !has_geometry(node) {
            self.leave_out("skeletons");
            return Ok(());
        }
        let name = node.attribute("name").or_else(|| node.attribute("id"));
        let name = self.tree.free_name(name);

        // Meshes, with what moves them additionally
        let mut instances = Vec::new();
        for child in &node.children {
            let target = self.refer(child.attribute("url"));
            match &child.name[..] {
                "instance_geometry" => {
                    instances.extend(target.map(|target| (child, target, DAffine3::IDENTITY)));
                }
                "instance_controller" => {
                    self.leave_out("skins");
                    let skin = target.and_then(|controller| controller.find(&["skin"]));
                    let shape = skin.and_then(|skin| self.refer(skin.attribute("source")));
                    let matrix = skin.and_then(|skin| skin.find(&["bind_shape_matrix"]));
                    let matrix = match matrix {
                        Some(matrix) => DMat4::from_cols_array(&values(matrix)?).transpose(),
                        None => DMat4::IDENTITY,
                    };
                    let matrix = DAffine3::from_mat4(matrix);
                    instances.extend(shape.map(|shape| (child, shape, matrix)));
                }
                "instance_camera" => self.leave_out("cameras"),
                "instance_light" => self.leave_out("lights"),
                _ => {}
            }
        }
        // The only mesh belongs to the node itself
        let own = match instances[..] {
            [(instance, geometry, matrix)] if matrix == DAffine3::IDENTITY => {
                instances.clear();
                self.mesh(instance, geometry, &name)?
            }
            _ => None,
        };
        let id = match place(node)? {
            Ok(transform) => self.tree.add_at(above, &name, transform, own)?,
            Err(matrix) => self.tree.add(above, &name, matrix, own)?,
        };
        for (instance, geometry, matrix) in instances {
            let name = self
                .tree
                .free_name(geometry.attribute("name").or(Some(&name)));
            let mesh = self.mesh(instance, geometry, &name)?;
            self.tree.add(Some(id), &name, matrix, mesh)?;
        }
        for child in &node.children {
            let below = match &child.name[..] {
                "node" => Some(child),
                "instance_node" => self.refer(child.attribute("url")),
                _ => None,
            };
            if let Some(below) = below {
                self.node(Some(id), below, depth + 1)?;
            }
        }
        Ok(())
    }

    /// The name of the material that an object has in the place of a symbol.
    fn material(&self, instance: &'a Element, symbol: &'a str) -> &'a str {
        let bound = instance.find(&["bind_material", "technique_common"]);
        let mut bound = bound.iter().flat_map(|list| list.all("instance_material"));
        let bound = bound.find(|material| material.attribute("symbol") == Some(symbol));
        let target = bound.and_then(|material| self.refer(material.attribute("target")));
        let name = target.and_then(|material| {
            let name = material.attribute("name").filter(|name| !name.is_empty());
            name.or_else(|| material.attribute("id"))
        });
        name.unwrap_or(symbol)
    }

    /// `None` if the mesh has no faces.
    fn mesh(
        &mut self,
        instance: &'a Element,
        geometry: &'a Element,
        name: &str,
    ) -> Result<Option<Arc<Mesh>>, IoError> {
        let Some(mesh) = geometry.find(&["mesh"]) else {
            self.leave_out("curved surfaces");
            return Ok(None);
        };
        let lists: Vec<&Element> = mesh.children.iter().filter(|list| is_faces(list)).collect();
        let symbols = lists.iter().map(|list| list.attribute("material"));
        let names = symbols.map(|symbol| Some(self.material(instance, symbol?).to_owned()));
        let id = geometry.attribute("id").unwrap_or_default().to_owned();
        let source = (id, names.collect::<Vec<_>>());
        if let Some(known) = self.meshes.get(&source) {
            return Ok(known.clone());
        }

        let mut surface = Surface::default();
        for (list, material) in lists.into_iter().zip(&source.1) {
            if list.children.iter().any(|child| child.name == "ph") {
                self.leave_out("lists of faces with holes");
            }
            let added = self.faces(&mut surface, mesh, list, material.as_deref());
            added.map_err(|IoError(message)| IoError(format!("{name}: {message}")))?;
        }
        let built = surface.into_mesh(name, &mut self.tree.imported.warnings)?;
        let built = (built.face_count() > 0).then(|| Arc::new(built));
        self.meshes.insert(source, built.clone());
        Ok(built)
    }

    /// Adds a list of faces.
    fn faces(
        &self,
        surface: &mut Surface,
        mesh: &'a Element,
        list: &'a Element,
        material: Option<&str>,
    ) -> Result<(), IoError> {
        let mut inputs: Vec<(&str, usize, Values)> = Vec::new();
        let mut stride = 1;
        for input in list.all("input") {
            let offset = input
                .attribute("offset")
                .and_then(|n| n.trim().parse().ok());
            let offset: usize = offset.unwrap_or(0);
            stride = stride.max(offset.saturating_add(1));
            let semantic = input.attribute("semantic").unwrap_or_default();
            if semantic == "VERTEX" {
                // Everything in there has the number of the point
                let vertices = mesh.find(&["vertices"]).ok_or_else(missing)?;
                for input in vertices.all("input") {
                    let semantic = input.attribute("semantic").unwrap_or_default();
                    if let Some(values) = self.values(semantic, input)? {
                        inputs.push((semantic, offset, values));
                    }
                }
            } else if let Some(values) = self.values(semantic, input)? {
                inputs.push((semantic, offset, values));
            }
        }
        // The first one counts if there are several sets
        let layer = |wanted: &str| {
            let mut inputs = inputs.iter();
            let found = inputs.find(|(semantic, ..)| *semantic == wanted);
            found.map(|(_, offset, values)| (*offset, values))
        };
        let (at, points) = layer("POSITION").ok_or_else(missing)?;
        // All lists of a mesh share its points
        if surface.polygons.points.is_empty() {
            let places = (0..points.count()).map(|i| points.at(i).map(DVec3::from_array));
            surface.polygons.points = places.collect::<Option<_>>().ok_or_else(missing)?;
        }
        let (normals, uvs, colors) = (layer("NORMAL"), layer("TEXCOORD"), layer("COLOR"));
        let (corners, faces) = faces(list, stride)?;
        for face in faces {
            let corner = |c: usize, offset: usize| corners.get(c * stride + offset).copied();
            let numbers = face.iter().map(|&c| corner(c, at));
            let numbers: Vec<usize> = numbers.collect::<Option<_>>().ok_or_else(missing)?;
            if numbers.iter().any(|number| *number >= points.count()) {
                return Err(missing());
            }
            let number = surface.polygons.face(numbers.iter().map(|n| *n as u32));
            for c in face {
                let normal = normals.and_then(|(offset, list)| list.at(corner(c, offset)?));
                surface.normals.push(normal.map(DVec3::from_array));
                let uv = uvs.and_then(|(offset, list)| list.at(corner(c, offset)?));
                surface.uvs.push(uv.map(DVec2::from_array));
                let color = colors.and_then(|(offset, list)| {
                    let index = corner(c, offset)?;
                    let color = list.at(index).map(DVec4::from_array);
                    color.or_else(|| Some(DVec3::from_array(list.at(index)?).extend(1.0)))
                });
                surface.colors.push(color.map(from_srgb));
            }
            if let Some(tag) = material.and_then(materials::tag) {
                surface.tag(&tag, number);
            }
        }
        Ok(())
    }

    /// The values to which an input refers, `None` if they are of no use here.
    fn values(&self, semantic: &str, input: &Element) -> Result<Option<Values>, IoError> {
        if !["POSITION", "NORMAL", "TEXCOORD", "COLOR"].contains(&semantic) {
            return Ok(None);
        }
        let source = self.refer(input.attribute("source")).ok_or_else(missing)?;
        let accessor = source.find(&["technique_common", "accessor"]);
        let accessor = accessor.ok_or_else(missing)?;
        let array = self.refer(accessor.attribute("source"));
        let array = array.or_else(|| source.find(&["float_array"]));
        let array = array.ok_or_else(missing)?;
        let number = |name: &str| accessor.attribute(name)?.trim().parse::<usize>().ok();
        let list = array.text.split_whitespace().map(str::parse);
        let list: Result<Vec<f64>, _> = list.collect();
        let used = accessor
            .all("param")
            .filter(|param| param.attribute("name").is_some());
        let stride = number("stride").unwrap_or(1).max(1);
        Ok(Some(Values {
            numbers: list.map_err(|_| IoError::new("the file has invalid numbers"))?,
            offset: number("offset").unwrap_or(0),
            stride,
            size: match used.count() {
                0 => stride,
                count => count.min(stride),
            },
        }))
    }
}

fn missing() -> IoError {
    IoError::new("the file is damaged: values of a mesh are missing")
}

struct Values {
    numbers: Vec<f64>,
    offset: usize,
    stride: usize,
    /// How many of the numbers in each step are used.
    size: usize,
}

impl Values {
    fn count(&self) -> usize {
        self.numbers.len().saturating_sub(self.offset) / self.stride
    }

    fn at<const N: usize>(&self, index: usize) -> Option<[f64; N]> {
        let start = index.checked_mul(self.stride)?.checked_add(self.offset)?;
        let values = self.numbers.get(start..start.checked_add(N)?)?;
        let is_valid = N <= self.size && values.iter().all(|n| n.is_finite());
        is_valid.then(|| values.try_into().ok())?
    }
}

fn is_faces(element: &Element) -> bool {
    let kinds = ["triangles", "polylist", "polygons", "trifans", "tristrips"];
    kinds.contains(&&element.name[..])
}

fn integers(element: &Element) -> Result<Vec<usize>, IoError> {
    let numbers = element.text.split_whitespace().map(str::parse);
    let numbers: Result<Vec<usize>, _> = numbers.collect();
    numbers.map_err(|_| IoError::new("the file has invalid numbers"))
}

/// The numbers of all corners, and the corners of each face.
fn faces(list: &Element, stride: usize) -> Result<(Vec<usize>, Vec<Vec<usize>>), IoError> {
    let (mut corners, mut faces) = (Vec::new(), Vec::new());
    let mut start = 0;
    let holes = list.all("ph").filter_map(|outline| outline.find(&["p"]));
    for outline in list.all("p").chain(holes) {
        corners.extend(integers(outline)?);
        let end = corners.len() / stride;
        // Otherwise the next outline would start at the wrong place
        corners.truncate(end * stride);
        match &list.name[..] {
            "polygons" => faces.push((start..end).collect()),
            "trifans" => faces.extend((start + 2..end).map(|c| vec![start, c - 1, c])),
            "tristrips" => faces.extend((start + 2..end).map(|c| match (c - start) % 2 {
                0 => vec![c - 2, c - 1, c],
                _ => vec![c - 1, c - 2, c],
            })),
            "triangles" => {
                faces.extend(
                    (start..end)
                        .step_by(3)
                        .map(|c| (c..(c + 3).min(end)).collect()),
                );
            }
            _ => {
                let counts = list.find(&["vcount"]).map(integers).transpose()?;
                let mut next = start;
                for count in counts.unwrap_or_default() {
                    let after = next.checked_add(count).filter(|after| *after <= end);
                    let after = after.ok_or_else(missing)?;
                    faces.push((next..after).collect());
                    next = after;
                }
            }
        }
        start = end;
    }
    Ok((corners, faces))
}
