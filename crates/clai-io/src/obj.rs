//! Wavefront OBJ. Groups are the tags of faces, or the objects for programs that make an object
//! of each group.

use crate::materials::{GREY, Materials};
use crate::space::Space;
use crate::surface::Surface;
use crate::text::{Num, numbers};
use crate::{Imported, IoError, OutputFile, materials, placed, with_faces};
use clai_mesh::glam::{DVec2, DVec3};
use clai_mesh::{Domain, Mesh, attr};
use clai_scene::{NodeId, Scene};
use std::collections::HashMap;
use std::fmt::Write;
use std::sync::Arc;

/// Name of the group for faces without tags.
const NO_GROUP: &str = "default";

pub fn export(
    scene: &Scene,
    objects: &[NodeId],
    name: &str,
    space: Space,
    with_tags: bool,
) -> Result<Vec<OutputFile>, IoError> {
    let mut writer = Writer {
        text: String::new(),
        with_tags,
        materials: Materials::default(),
        material: None,
        points: 0,
        uvs: 0,
        normals: 0,
    };
    for id in with_faces(scene, objects)? {
        writer.object(scene.node(id)?.name(), &placed(scene, id)?)?;
    }
    let mut head = format!("# ClAI, {}\n", space.describe());
    let mut files = Vec::new();
    let materials = writer.materials.names;
    if !materials.is_empty() {
        let library = format!("{}.mtl", name.strip_suffix(".obj").unwrap_or(name));
        writeln!(head, "mtllib {library}")?;
        let materials = materials.iter();
        let materials = materials.map(|name| format!("newmtl {name}\nKd {GREY} {GREY} {GREY}\n"));
        files.push(OutputFile {
            name: library,
            bytes: materials.collect::<String>().into_bytes(),
        });
    }
    let main = OutputFile {
        name: name.to_owned(),
        bytes: (head + &writer.text).into_bytes(),
    };
    files.insert(0, main);
    Ok(files)
}

struct Writer {
    text: String,
    with_tags: bool,
    materials: Materials,
    /// The number of the current one. It also counts for the next objects.
    material: Option<usize>,
    /// Number of lines of each kind so far. Indices count through the whole file.
    points: usize,
    uvs: usize,
    normals: usize,
}

impl Writer {
    fn object(&mut self, name: &str, mesh: &Mesh) -> std::fmt::Result {
        writeln!(self.text, "o {name}")?;
        let mut points = HashMap::new();
        for v in mesh.verts() {
            let p = mesh.point(v);
            writeln!(self.text, "v {} {} {}", Num(p.x), Num(p.y), Num(p.z))?;
            self.points += 1;
            points.insert(v, self.points);
        }

        let halves = || mesh.faces().flat_map(|f| mesh.face_halves(f));
        let mut uv_lines = HashMap::new();
        let uvs = mesh.attrs(Domain::Corner).get::<DVec2>(attr::UV0);
        for uv in uvs.iter().flat_map(|uvs| halves().map(|h| uvs[h.index()])) {
            if let std::collections::hash_map::Entry::Vacant(line) = uv_lines.entry(key2(uv)) {
                writeln!(self.text, "vt {} {}", Num(uv.x), Num(uv.y))?;
                self.uvs += 1;
                line.insert(self.uvs);
            }
        }
        let mut normal_lines = HashMap::new();
        let normals = mesh.corner_normals();
        for n in halves().map(|h| normals[h.index()]) {
            if let std::collections::hash_map::Entry::Vacant(line) = normal_lines.entry(key3(n)) {
                let [x, y, z] = key3(n).map(|n| Num(n as f64 / NORMAL_STEPS));
                writeln!(self.text, "vn {x} {y} {z}")?;
                self.normals += 1;
                line.insert(self.normals);
            }
        }

        let mut group = String::new();
        if !self.with_tags {
            writeln!(self.text, "g {}", group_name(name))?;
        }
        // Without a name for the other faces, they would keep the material of the faces before
        let has_materials = self.material.is_some() || materials::has_any(mesh);
        for f in mesh.faces() {
            let material = materials::name(mesh, f);
            if has_materials {
                let name = material.unwrap_or(materials::NONE);
                let number = self.materials.number(name);
                if self.material != Some(number) {
                    writeln!(self.text, "usemtl {name}")?;
                    self.material = Some(number);
                }
            }
            let tags = mesh.face_tags(f).filter(|tag| {
                let is_material = material.is_some_and(|name| materials::is_tag(tag, name));
                self.with_tags && !is_material
            });
            let tags: Vec<&str> = tags.collect();
            let new_group = if tags.is_empty() {
                NO_GROUP.to_owned()
            } else {
                tags.join(" ")
            };
            // Faces before the first group have none
            if new_group != group && !(group.is_empty() && tags.is_empty()) {
                writeln!(self.text, "g {new_group}")?;
                group = new_group;
            }
            self.text.push('f');
            for h in mesh.face_halves(f) {
                write!(self.text, " {}/", points[&mesh.start(h)])?;
                if let Some(uvs) = uvs {
                    write!(self.text, "{}", uv_lines[&key2(uvs[h.index()])])?;
                }
                write!(self.text, "/{}", normal_lines[&key3(normals[h.index()])])?;
            }
            self.text.push('\n');
        }
        // Groups would continue in the next object
        if !group.is_empty() && group != NO_GROUP {
            writeln!(self.text, "g {NO_GROUP}")?;
        }
        Ok(())
    }
}

/// Words of a group are separate groups.
fn group_name(object: &str) -> String {
    object.split_whitespace().collect::<Vec<_>>().join("_")
}

fn key2(v: DVec2) -> [u64; 2] {
    v.to_array().map(f64::to_bits)
}

const NORMAL_STEPS: f64 = 1e5;

/// Rounded, so that equal directions with different rounding errors share a line.
fn key3(n: DVec3) -> [i64; 3] {
    n.to_array().map(|n| (n * NORMAL_STEPS).round() as i64)
}

/// Indices of point, texture coordinate and normal, `None` if there is none.
type Corner = (u32, Option<u32>, Option<u32>);

#[derive(Default)]
struct Object {
    name: Option<String>,
    corners: Vec<Corner>,
    /// Number of corners and index of the group of each face.
    faces: Vec<(usize, usize)>,
}

pub fn import(scene: &mut Scene, name: &str, bytes: &[u8]) -> Result<Imported, IoError> {
    let text = String::from_utf8_lossy(bytes);
    let mut points: Vec<DVec3> = Vec::new();
    let mut uvs: Vec<DVec2> = Vec::new();
    let mut normals: Vec<DVec3> = Vec::new();
    let mut objects = vec![Object::default()];
    // Tags of each group, the first one has none
    let mut groups: Vec<Vec<String>> = vec![Vec::new()];
    let mut group_tags: Vec<String> = Vec::new();
    let mut material: Option<String> = None;
    let mut skipped = 0;

    let mut lines = text.lines().enumerate();
    while let Some((number, line)) = lines.next() {
        let mut line = line.to_owned();
        while line.ends_with('\\') {
            line.pop();
            line.push(' ');
            line.push_str(lines.next().map_or("", |(_, line)| line));
        }
        let fail = |problem: &str| IoError(format!("line {}: {problem}", number + 1));
        let mut words = line.split_whitespace();
        let Some(keyword) = words.next() else {
            continue;
        };
        let rest = || line.trim_start()[keyword.len()..].trim().to_owned();
        match keyword {
            "v" => {
                let [x, y, z] = numbers(words).ok_or_else(|| fail("a point needs 3 numbers"))?;
                points.push(DVec3::new(x, y, z));
            }
            "vt" => {
                // The second number is optional
                let words = words.chain(["0"]);
                let [u, v] = numbers(words).ok_or_else(|| fail("numbers expected"))?;
                uvs.push(DVec2::new(u, v));
            }
            "vn" => {
                let [x, y, z] = numbers(words).ok_or_else(|| fail("a normal needs 3 numbers"))?;
                normals.push(DVec3::new(x, y, z));
            }
            "f" => {
                let counts = [points.len(), uvs.len(), normals.len()];
                let corners: Option<Vec<Corner>> =
                    words.map(|word| parse_corner(word, counts)).collect();
                let corners = corners.ok_or_else(|| fail("a face has a wrong index"))?;
                let object = objects.last_mut().ok_or_else(|| fail("no object"))?;
                object.faces.push((corners.len(), groups.len() - 1));
                object.corners.extend(corners);
            }
            "o" => objects.push(Object {
                name: Some(rest()),
                ..Object::default()
            }),
            "g" | "usemtl" => {
                if keyword == "g" {
                    let object = objects.last().and_then(|object| object.name.as_deref());
                    let object = object.map(group_name);
                    let names = words.filter(|&name| {
                        name != NO_GROUP && name != "off" && Some(name) != object.as_deref()
                    });
                    group_tags = names.map(str::to_owned).collect();
                } else {
                    material = Some(rest()).filter(|name| !name.is_empty());
                }
                let material = material.iter().filter_map(|name| materials::tag(name));
                groups.push(group_tags.iter().cloned().chain(material).collect());
            }
            "l" | "p" | "curv" | "curv2" | "surf" => skipped += 1,
            _ => {}
        }
    }

    let mut result = Imported::default();
    for object in objects {
        if object.faces.is_empty() {
            continue;
        }
        let name = scene.free_name(object.name.as_deref().unwrap_or(name));
        let surface = object.into_surface(&points, &uvs, &normals, &groups);
        let mesh = surface.into_mesh(&name, &mut result.warnings)?;
        let id = scene.add(&name, Some(Arc::new(mesh)));
        result.roots.push(id.map_err(IoError::new)?);
    }
    if result.roots.is_empty() {
        return Err(IoError::new("the file has no faces"));
    }
    if skipped > 0 {
        let warning = format!("{skipped} points, lines or curved surfaces skipped");
        result.warnings.push(warning);
    }
    Ok(result)
}

/// Reads `1`, `1/2`, `1//3` or `1/2/3`. Negative indices count backwards.
fn parse_corner(word: &str, counts: [usize; 3]) -> Option<Corner> {
    let mut parts = word.split('/');
    let mut next = |count: usize| -> Option<Option<u32>> {
        let Some(part) = parts.next().filter(|part| !part.is_empty()) else {
            return Some(None);
        };
        let index: i64 = part.parse().ok()?;
        let index = if index < 0 {
            count as i64 + index
        } else {
            index - 1
        };
        let in_range = (0..count as i64).contains(&index);
        in_range.then_some(Some(index as u32))
    };
    let corner = (next(counts[0])??, next(counts[1])?, next(counts[2])?);
    Some(corner)
}

impl Object {
    fn into_surface(
        self,
        points: &[DVec3],
        uvs: &[DVec2],
        normals: &[DVec3],
        groups: &[Vec<String>],
    ) -> Surface {
        let mut surface = Surface::default();
        // Points of the file to points of this object
        let mut used: HashMap<u32, u32> = HashMap::new();
        let mut corners = self.corners.iter();
        for (size, group) in self.faces {
            let mut face = Vec::with_capacity(size);
            for &(point, uv, normal) in corners.by_ref().take(size) {
                let polygons = &mut surface.polygons;
                let local = used.entry(point);
                face.push(*local.or_insert_with(|| polygons.point(points[point as usize])));
                surface.uvs.push(uv.map(|i| uvs[i as usize]));
                surface.normals.push(normal.map(|i| normals[i as usize]));
            }
            let face = surface.polygons.face(face);
            for tag in &groups[group] {
                surface.tag(tag, face);
            }
        }
        surface
    }
}
