//! STL: triangles without anything else. Files are binary or text.

use crate::space::Space;
use crate::surface::Surface;
use crate::text::numbers;
use crate::vertices::too_large;
use crate::{Imported, IoError, OutputFile, placed, with_faces};
use clai_mesh::glam::{DVec3, Vec3};
use clai_scene::{NodeId, Scene};
use std::sync::Arc;

/// The format has no unit, but programs for 3D printing expect millimetres and Z up.
pub const SPACE: Space = Space::z_up(0.001);

/// Must not start with "solid", because text files do.
const HEADER: &[u8] = b"ClAI, millimetres, Z up";
const HEADER_SIZE: usize = 80;
const TRIANGLE_SIZE: usize = 50;

pub fn export(scene: &Scene, objects: &[NodeId], name: &str) -> Result<Vec<OutputFile>, IoError> {
    let mut count: u32 = 0;
    let mut bytes = HEADER.to_vec();
    bytes.resize(HEADER_SIZE + 4, 0);
    for id in with_faces(scene, objects)? {
        let mesh = placed(scene, id)?;
        for triangle in mesh.faces().flat_map(|f| mesh.triangulate(f)) {
            let points = triangle.map(|h| mesh.point(mesh.start(h)).as_vec3());
            if !points.iter().all(|p| p.is_finite()) {
                let node = scene.node(id).map_err(IoError::new)?;
                return Err(too_large(node.name()));
            }
            let [a, b, c] = points;
            let normal = (b - a).cross(c - a).normalize_or_zero() + Vec3::ZERO;
            for value in [normal, a, b, c].iter().flat_map(|v| v.to_array()) {
                bytes.extend(value.to_le_bytes());
            }
            bytes.extend([0; 2]);
            count = count
                .checked_add(1)
                .ok_or_else(|| IoError::new("there are too many triangles for this format"))?;
        }
    }
    bytes[HEADER_SIZE..HEADER_SIZE + 4].copy_from_slice(&count.to_le_bytes());
    Ok(vec![OutputFile {
        name: name.to_owned(),
        bytes,
    }])
}

pub fn import(scene: &mut Scene, name: &str, bytes: &[u8]) -> Result<Imported, IoError> {
    // Some binary files start with "solid" as well, so the size decides first
    let count = bytes.get(HEADER_SIZE..).and_then(<[u8]>::first_chunk);
    let count = count.map(|bytes| u32::from_le_bytes(*bytes) as usize);
    let size = count.and_then(|count| count.checked_mul(TRIANGLE_SIZE));
    let size = size.and_then(|size| size.checked_add(HEADER_SIZE + 4));
    let is_text = bytes.trim_ascii_start().starts_with(b"solid");
    let solids = match (size, count) {
        (Some(size), Some(count)) if size == bytes.len() || size < bytes.len() && !is_text => {
            vec![binary(&bytes[HEADER_SIZE + 4..], count)]
        }
        _ if is_text => text(&String::from_utf8_lossy(bytes))?,
        (Some(_), Some(count)) => {
            return Err(IoError(format!(
                "the file is too short for its {count} triangles"
            )));
        }
        _ => return Err(IoError::new("this is not an STL file")),
    };
    let mut result = Imported::default();
    for (solid, surface) in solids {
        let name = scene.free_name(solid.as_deref().unwrap_or(name));
        let mesh = surface.into_mesh(&name, &mut result.warnings)?;
        if mesh.face_count() > 0 {
            let id = scene.add(&name, Some(Arc::new(mesh)));
            result.roots.push(id.map_err(IoError::new)?);
        }
    }
    if result.roots.is_empty() {
        return Err(IoError::new("the file has no faces"));
    }
    Ok(result)
}

/// The triangles of one part of a file and its name.
type Solid = (Option<String>, Surface);

fn binary(bytes: &[u8], count: usize) -> Solid {
    let mut surface = Surface::default();
    for triangle in bytes.as_chunks::<TRIANGLE_SIZE>().0.iter().take(count) {
        // The normal comes first. It follows from the points.
        let values = triangle[12..48].as_chunks::<4>().0;
        let values: Vec<f64> = values
            .iter()
            .map(|bytes| f64::from(f32::from_le_bytes(*bytes)))
            .collect();
        let corners = values.as_chunks().0.iter().map(|&p| DVec3::from_array(p));
        let corners: Vec<u32> = corners.map(|p| surface.joined_point(p)).collect();
        surface.polygons.face(corners);
    }
    (None, surface)
}

fn text(text: &str) -> Result<Vec<Solid>, IoError> {
    let mut solids: Vec<Solid> = Vec::new();
    let mut corners: Vec<u32> = Vec::new();
    for (number, line) in text.lines().enumerate() {
        let mut words = line.split_whitespace();
        let fail = |problem: &str| IoError(format!("line {}: {problem}", number + 1));
        let keyword = words.next().unwrap_or_default().to_ascii_lowercase();
        if keyword == "solid" {
            let name = line.trim_start()[keyword.len()..].trim();
            let name = Some(name.to_owned()).filter(|name| !name.is_empty());
            solids.push((name, Surface::default()));
            continue;
        }
        let Some((_, surface)) = solids.last_mut() else {
            continue;
        };
        match &*keyword {
            "vertex" => {
                let point = numbers(words).ok_or_else(|| fail("a point needs 3 numbers"))?;
                corners.push(surface.joined_point(DVec3::from_array(point)));
            }
            "endloop" => {
                if corners.len() < 3 {
                    return Err(fail("a face needs 3 points"));
                }
                surface.polygons.face(corners.drain(..));
            }
            _ => {}
        }
    }
    Ok(solids)
}
