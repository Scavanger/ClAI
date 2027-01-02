//! Reading FBX with ufbx.

use crate::color::from_srgb;
use crate::space::{Space, absorb_scale};
use crate::surface::Surface;
use crate::tree::{Above, Tree};
use crate::{Imported, IoError, materials};
use clai_mesh::Mesh;
use clai_mesh::glam::{DQuat, DVec2, DVec3, DVec4};
use clai_scene::{Scene, Transform};
use std::collections::HashMap;
use std::sync::Arc;
use ufbx::{
    AllocatorOpts, CoordinateAxis, Exporter, FileFormat, GeometryTransformHandling,
    InheritModeHandling, LoadOpts,
};

/// Limits the damage a manipulated file can do.
const MAX_MEMORY: usize = 4 << 30;
const MAX_DEPTH: u32 = 200;

pub fn import(scene: &mut Scene, name: &str, bytes: &[u8]) -> Result<(Imported, Space), IoError> {
    let memory = || AllocatorOpts {
        memory_limit: MAX_MEMORY,
        ..AllocatorOpts::default()
    };
    let options = LoadOpts {
        temp_allocator: memory(),
        result_allocator: memory(),
        file_format: FileFormat::Fbx,
        node_depth_limit: MAX_DEPTH,
        ignore_animation: true,
        ignore_embedded: true,
        // Objects can have a second transform that only applies to their own mesh
        geometry_transform_handling: GeometryTransformHandling::ModifyGeometry,
        inherit_mode_handling: InheritModeHandling::Compensate,
        ..LoadOpts::default()
    };
    let file = ufbx::load_memory(bytes, options).map_err(|error| {
        let info = error.info();
        let separator = if info.is_empty() { "" } else { ": " };
        IoError(format!("{}{separator}{info}", &*error.description))
    })?;
    let mut importer = Importer {
        tree: Tree::new(scene, name),
        meshes: HashMap::new(),
    };
    for child in &file.root_node.children {
        importer.node(None, child)?;
    }
    let mut imported = importer.tree.finish()?;
    let counts = [
        (file.textures.len(), "textures"),
        (file.skin_deformers.len(), "skins"),
        (file.blend_deformers.len(), "blend shapes"),
        (file.anim_curves.len().min(1), "animation"),
        (file.cameras.len(), "cameras"),
        (file.lights.len(), "lights"),
        (file.nurbs_surfaces.len(), "curved surfaces"),
    ];
    imported.warnings.extend(crate::left_out(&counts));
    let space = space(&file.settings);
    // Blender writes its metres as a scale of each object
    if file.metadata.exporter == Exporter::BlenderBinary && space.unit() == 0.01 {
        absorb_scale(scene, &imported.roots, 100.0)?;
    }
    Ok((imported, space))
}

fn space(settings: &ufbx::SceneSettings) -> Space {
    let axes = &settings.axes;
    let axes = [axes.right, axes.up, axes.front].map(direction);
    let unit = match settings.unit_meters {
        unit if unit.is_finite() && unit > 0.0 => unit,
        _ => 0.01,
    };
    match axes {
        [Some(right), Some(up), Some(front)] => Space::from_axes(right, up, front, unit),
        _ => Space::y_up(unit),
    }
}

fn direction(axis: CoordinateAxis) -> Option<DVec3> {
    Some(match axis {
        CoordinateAxis::PositiveX => DVec3::X,
        CoordinateAxis::NegativeX => DVec3::NEG_X,
        CoordinateAxis::PositiveY => DVec3::Y,
        CoordinateAxis::NegativeY => DVec3::NEG_Y,
        CoordinateAxis::PositiveZ => DVec3::Z,
        CoordinateAxis::NegativeZ => DVec3::NEG_Z,
        CoordinateAxis::Unknown => return None,
    })
}

fn vec3(v: ufbx::Vec3) -> DVec3 {
    DVec3::new(v.x, v.y, v.z)
}

struct Importer<'a> {
    tree: Tree<'a>,
    /// Meshes by number and materials, so that several objects can share one.
    meshes: HashMap<(u32, Vec<String>), Option<Arc<Mesh>>>,
}

impl Importer<'_> {
    /// Adds a node and everything below it, which cannot be deeper than `MAX_DEPTH`.
    fn node(&mut self, above: Option<Above>, node: &ufbx::Node) -> Result<(), IoError> {
        let name = self.tree.free_name(Some(&node.element.name));
        let mesh = match &node.mesh {
            Some(mesh) => self.mesh(node, mesh, &name)?,
            None => None,
        };
        let ufbx::Transform {
            translation,
            rotation,
            scale,
        } = node.local_transform;
        let transform = Transform {
            translation: vec3(translation),
            rotation: DQuat::from_xyzw(rotation.x, rotation.y, rotation.z, rotation.w),
            scale: vec3(scale),
        };
        let id = self.tree.add_at(above, &name, transform, mesh)?;
        for child in &node.children {
            self.node(Some(id), child)?;
        }
        Ok(())
    }

    /// `None` if the mesh has no faces.
    fn mesh(
        &mut self,
        node: &ufbx::Node,
        mesh: &ufbx::Mesh,
        name: &str,
    ) -> Result<Option<Arc<Mesh>>, IoError> {
        // Each object can give its own materials to a mesh
        let materials = match node.materials.is_empty() {
            true => &mesh.materials,
            false => &node.materials,
        };
        let names = materials.into_iter().map(|m| m.element.name.to_string());
        let key = (mesh.element.typed_id, names.collect::<Vec<String>>());
        if let Some(known) = self.meshes.get(&key) {
            return Ok(known.clone());
        }

        let mut surface = Surface::default();
        surface.polygons.points = mesh.vertices.iter().map(|&p| vec3(p)).collect();
        let (normals, uvs, colors) = (&mesh.vertex_normal, &mesh.vertex_uv, &mesh.vertex_color);
        for (i, face) in mesh.faces.iter().enumerate() {
            if mesh.face_hole.get(i) == Some(&true) {
                continue;
            }
            let corners = face.index_begin as usize..(face.index_begin + face.num_indices) as usize;
            let points = corners.clone().map(|c| mesh.vertex_indices[c]);
            let number = surface.polygons.face(points);
            for c in corners {
                surface
                    .normals
                    .push(normals.exists.then(|| vec3(normals[c])));
                surface.uvs.push(uvs.exists.then(|| {
                    let uv = uvs[c];
                    DVec2::new(uv.x, uv.y)
                }));
                surface.colors.push(colors.exists.then(|| {
                    let color = colors[c];
                    from_srgb(DVec4::new(color.x, color.y, color.z, color.w))
                }));
            }
            let material = mesh.face_material.get(i);
            let material = material.and_then(|&m| key.1.get(m as usize));
            if let Some(tag) = material.and_then(|name| materials::tag(name)) {
                surface.tag(&tag, number);
            }
        }
        let built = surface.into_mesh(name, &mut self.tree.imported.warnings)?;
        let built = (built.face_count() > 0).then(|| Arc::new(built));
        self.meshes.insert(key, built.clone());
        Ok(built)
    }
}
