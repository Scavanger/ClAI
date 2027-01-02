//! PLY: one mesh with values per vertex. Files are text or binary in both byte orders.

use crate::space::Space;
use crate::surface::Surface;
use crate::text::numbers;
use crate::vertices::{Vertices, has_layer};
use crate::{Imported, IoError, OutputFile, placed, with_faces};
use clai_mesh::attr;
use clai_mesh::glam::{DVec2, DVec3, DVec4};
use clai_scene::{NodeId, Scene};
use std::fmt::Write;
use std::sync::Arc;

/// The format has neither. Most programs expect Z up.
pub const SPACE: Space = Space::z_up(1.0);

pub fn export(scene: &Scene, objects: &[NodeId], name: &str) -> Result<Vec<OutputFile>, IoError> {
    let mut vertices = Vertices::default();
    let mut faces: Vec<Vec<u32>> = Vec::new();
    let (mut has_uvs, mut has_colors) = (false, false);
    for id in with_faces(scene, objects)? {
        let mesh = placed(scene, id)?;
        let node = scene.node(id).map_err(IoError::new)?;
        let vertex_of = vertices.add(node.name(), &mesh)?;
        has_uvs |= has_layer(&mesh, attr::UV0);
        has_colors |= has_layer(&mesh, attr::COLOR);
        for f in mesh.faces() {
            faces.push(mesh.face_halves(f).map(|h| vertex_of[h.index()]).collect());
        }
    }

    let is_large = faces.iter().any(|face| face.len() > usize::from(u8::MAX));
    let mut header =
        String::from("ply\nformat binary_little_endian 1.0\ncomment ClAI, metres, Z up\n");
    let count = vertices.positions.len();
    let mut lines = |text: std::fmt::Arguments| {
        header.write_fmt(text).map_err(IoError::new)?;
        header.push('\n');
        Ok::<(), IoError>(())
    };
    lines(format_args!("element vertex {count}"))?;
    let mut floats = vec!["x", "y", "z", "nx", "ny", "nz"];
    if has_uvs {
        floats.extend(["s", "t"]);
    }
    for property in floats {
        lines(format_args!("property float {property}"))?;
    }
    for color in ["red", "green", "blue", "alpha"] {
        if has_colors {
            lines(format_args!("property uchar {color}"))?;
        }
    }
    lines(format_args!("element face {}", faces.len()))?;
    let size = if is_large { "uint" } else { "uchar" };
    lines(format_args!("property list {size} uint vertex_indices"))?;
    lines(format_args!("end_header"))?;

    let mut bytes = header.into_bytes();
    for i in 0..count {
        let uv = if has_uvs { &vertices.uvs[i][..] } else { &[] };
        let values = vertices.positions[i].iter().chain(&vertices.normals[i]);
        bytes.extend(values.chain(uv).flat_map(|n| n.to_le_bytes()));
        if has_colors {
            let [r, g, b, a] = vertices.colors[i].map(f64::from);
            let color = [to_srgb(r), to_srgb(g), to_srgb(b), a];
            bytes.extend(color.map(|n| (n * 255.0).round() as u8));
        }
    }
    for face in faces {
        match is_large {
            true => bytes.extend((face.len() as u32).to_le_bytes()),
            false => bytes.push(face.len() as u8),
        }
        bytes.extend(face.iter().flat_map(|i| i.to_le_bytes()));
    }
    Ok(vec![OutputFile {
        name: name.to_owned(),
        bytes,
    }])
}

/// From the amount of light to the numbers in images and 8-bit colours.
fn to_srgb(linear: f64) -> f64 {
    match linear <= 0.003_130_8 {
        true => linear * 12.92,
        false => 1.055 * linear.powf(1.0 / 2.4) - 0.055,
    }
}

fn from_srgb(value: f64) -> f64 {
    match value <= 0.040_45 {
        true => value / 12.92,
        false => ((value + 0.055) / 1.055).powf(2.4),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Number {
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    F32,
    F64,
}

impl Number {
    fn of(name: &str) -> Option<Self> {
        Some(match name {
            "char" | "int8" => Self::I8,
            "uchar" | "uint8" => Self::U8,
            "short" | "int16" => Self::I16,
            "ushort" | "uint16" => Self::U16,
            "int" | "int32" => Self::I32,
            "uint" | "uint32" => Self::U32,
            "float" | "float32" => Self::F32,
            "double" | "float64" => Self::F64,
            _ => return None,
        })
    }

    /// The value of a full colour channel.
    fn full(self) -> f64 {
        match self {
            Self::I8 | Self::U8 => 255.0,
            Self::I16 | Self::U16 => 65535.0,
            _ => 1.0,
        }
    }
}

struct Property {
    name: String,
    kind: Number,
    /// Type of the number of entries, for lists only.
    list: Option<Number>,
}

struct Element {
    name: String,
    count: usize,
    properties: Vec<Property>,
}

/// The numbers after the header.
enum Body<'a> {
    Words(std::str::SplitAsciiWhitespace<'a>),
    Bytes { rest: &'a [u8], is_big: bool },
}

impl Body<'_> {
    /// `None` at the end or if there is something else.
    fn next(&mut self, kind: Number) -> Option<f64> {
        let (rest, is_big) = match self {
            Self::Words(words) => return numbers(words).map(|[n]| n),
            Self::Bytes { rest, is_big } => (rest, *is_big),
        };
        fn take<const N: usize>(rest: &mut &[u8], is_big: bool) -> Option<[u8; N]> {
            let (first, others) = rest.split_first_chunk::<N>()?;
            *rest = others;
            let mut first = *first;
            if is_big {
                first.reverse();
            }
            Some(first)
        }
        Some(match kind {
            Number::I8 => i8::from_le_bytes(take(rest, is_big)?).into(),
            Number::U8 => u8::from_le_bytes(take(rest, is_big)?).into(),
            Number::I16 => i16::from_le_bytes(take(rest, is_big)?).into(),
            Number::U16 => u16::from_le_bytes(take(rest, is_big)?).into(),
            Number::I32 => i32::from_le_bytes(take(rest, is_big)?).into(),
            Number::U32 => u32::from_le_bytes(take(rest, is_big)?).into(),
            Number::F32 => f32::from_le_bytes(take(rest, is_big)?).into(),
            Number::F64 => f64::from_le_bytes(take(rest, is_big)?),
        })
    }
}

fn header(bytes: &[u8]) -> Result<(Vec<Element>, Body<'_>), IoError> {
    let broken = |line: &str| IoError(format!("the header has an invalid line: {line}"));
    let mut elements: Vec<Element> = Vec::new();
    let mut format = None;
    let mut rest = bytes;
    let mut is_first = true;
    loop {
        let end = rest.iter().position(|&b| b == b'\n');
        let end = end.ok_or_else(|| IoError::new("the header of the file has no end"))?;
        let line = String::from_utf8_lossy(&rest[..end]);
        rest = &rest[end + 1..];
        let words: Vec<&str> = line.split_whitespace().collect();
        if std::mem::take(&mut is_first) {
            if words != ["ply"] {
                return Err(IoError::new("this is not a PLY file"));
            }
            continue;
        }
        match words[..] {
            ["format", name, _] => format = Some(name.to_owned()),
            ["element", name, count] => elements.push(Element {
                name: name.to_owned(),
                count: count.parse().map_err(|_| broken(&line))?,
                properties: Vec::new(),
            }),
            ["property", ref kind @ .., name] => {
                let (list, kind) = match kind {
                    ["list", list, kind] => (Some(Number::of(list)), Number::of(kind)),
                    [kind] => (None, Number::of(kind)),
                    _ => return Err(broken(&line)),
                };
                let element = elements.last_mut().ok_or_else(|| broken(&line))?;
                element.properties.push(Property {
                    name: name.to_owned(),
                    kind: kind.ok_or_else(|| broken(&line))?,
                    list: list.map(|l| l.ok_or_else(|| broken(&line))).transpose()?,
                });
            }
            ["end_header"] => break,
            ["comment" | "obj_info", ..] | [] => {}
            _ => return Err(broken(&line)),
        }
    }
    let body = match format.as_deref() {
        // Everything after a broken character is unreadable
        Some("ascii") => match std::str::from_utf8(rest) {
            Ok(text) => Body::Words(text.split_ascii_whitespace()),
            Err(_) => return Err(IoError::new("the file contains invalid characters")),
        },
        Some("binary_little_endian") => Body::Bytes {
            rest,
            is_big: false,
        },
        Some("binary_big_endian") => Body::Bytes { rest, is_big: true },
        _ => return Err(IoError::new("the file has an unknown encoding")),
    };
    Ok((elements, body))
}

/// Where the value of a vertex property belongs: point, normal, texture coordinate, colour.
fn slot(name: &str) -> Option<usize> {
    Some(match name {
        "x" => 0,
        "y" => 1,
        "z" => 2,
        "nx" => 3,
        "ny" => 4,
        "nz" => 5,
        "s" | "u" | "texture_u" | "texture_s" => 6,
        "t" | "v" | "texture_v" | "texture_t" => 7,
        "red" | "r" | "diffuse_red" => 8,
        "green" | "g" | "diffuse_green" => 9,
        "blue" | "b" | "diffuse_blue" => 10,
        "alpha" | "a" | "diffuse_alpha" => 11,
        _ => return None,
    })
}

#[derive(Default)]
struct Data {
    points: Vec<DVec3>,
    normals: Vec<DVec3>,
    uvs: Vec<DVec2>,
    colors: Vec<DVec4>,
    /// Vertices of each face, and its own texture coordinates if it has them.
    faces: Vec<(Vec<f64>, Vec<f64>)>,
}

impl Data {
    fn read(bytes: &[u8]) -> Result<Self, IoError> {
        let (elements, mut body) = header(bytes)?;
        let mut data = Self::default();
        for element in elements.iter().filter(|e| !e.properties.is_empty()) {
            for _ in 0..element.count {
                let row = data.row(element, &mut body);
                row.ok_or_else(|| {
                    let count = element.count;
                    IoError(format!(
                        "the file ends before its {count} {} entries",
                        element.name
                    ))
                })?;
            }
        }
        Ok(data)
    }

    fn row(&mut self, element: &Element, body: &mut Body) -> Option<()> {
        let is_vertex = element.name == "vertex";
        let mut values = [None; 12];
        let (mut corners, mut uvs) = (Vec::new(), Vec::new());
        for property in &element.properties {
            let Some(list) = property.list else {
                let value = body.next(property.kind)?;
                if let Some(slot) = slot(&property.name).filter(|_| is_vertex) {
                    let full = if slot < 8 { 1.0 } else { property.kind.full() };
                    values[slot] = Some(value / full);
                }
                continue;
            };
            let target = match &*property.name {
                "vertex_indices" | "vertex_index" => Some(&mut corners),
                "texcoord" => Some(&mut uvs),
                _ => None,
            };
            let count = body.next(list)?;
            let mut unused = Vec::new();
            let target = target.unwrap_or(&mut unused);
            for _ in 0..count as u64 {
                target.push(body.next(property.kind)?);
            }
        }
        if element.name == "face" {
            self.faces.push((corners, uvs));
        }
        if !is_vertex {
            return Some(());
        }
        let [x, y, z, nx, ny, nz, u, v, r, g, b, a] = values;
        let zero = |value: Option<f64>| value.unwrap_or_default();
        self.points.push(DVec3::new(zero(x), zero(y), zero(z)));
        if let (Some(x), Some(y), Some(z)) = (nx, ny, nz) {
            self.normals.push(DVec3::new(x, y, z));
        }
        if let (Some(u), Some(v)) = (u, v) {
            self.uvs.push(DVec2::new(u, v));
        }
        if let (Some(r), Some(g), Some(b)) = (r, g, b) {
            let [r, g, b] = [r, g, b].map(|n| from_srgb(n.clamp(0.0, 1.0)));
            self.colors.push(DVec4::new(r, g, b, a.unwrap_or(1.0)));
        }
        Some(())
    }
}

pub fn import(scene: &mut Scene, name: &str, bytes: &[u8]) -> Result<Imported, IoError> {
    let data = Data::read(bytes)?;
    if data.faces.is_empty() {
        let count = data.points.len();
        return Err(IoError(format!(
            "the file has no faces, only {count} points"
        )));
    }
    let mut surface = Surface::default();
    // Files store a point once for each normal it has
    let points: Vec<u32> = data
        .points
        .iter()
        .map(|&p| surface.joined_point(p))
        .collect();
    for (face, (corners, uvs)) in data.faces.iter().enumerate() {
        let mut polygon = Vec::with_capacity(corners.len());
        for (i, &corner) in corners.iter().enumerate() {
            let index = corner as usize;
            // Negative and broken numbers become other ones
            let point = points.get(index).filter(|_| index as f64 == corner);
            polygon.push(*point.ok_or_else(|| {
                let count = points.len();
                IoError(format!("face {face} refers to vertex {corner} of {count}"))
            })?);
            let own = uvs.get(2 * i..2 * i + 2).map(DVec2::from_slice);
            surface.uvs.push(own.or(data.uvs.get(index).copied()));
            surface.normals.push(data.normals.get(index).copied());
            surface.colors.push(data.colors.get(index).copied());
        }
        surface.polygons.face(polygon);
    }
    let mut result = Imported::default();
    let name = scene.free_name(name);
    let mesh = surface.into_mesh(&name, &mut result.warnings)?;
    if mesh.face_count() == 0 {
        return Err(IoError::new("the file has no faces"));
    }
    let id = scene.add(&name, Some(Arc::new(mesh)));
    result.roots.push(id.map_err(IoError::new)?);
    Ok(result)
}
