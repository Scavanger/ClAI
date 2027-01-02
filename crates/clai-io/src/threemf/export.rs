//! Writing 3MF.

use super::{MODEL_FILE, MODEL_TYPE};
use crate::materials::Materials;
use crate::text::Num;
use crate::{IoError, OutputFile, bodies};
use clai_mesh::Mesh;
use clai_mesh::glam::DAffine3;
use clai_scene::{NodeId, Scene};
use quick_xml::escape::escape;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::{Cursor, Write as _};
use std::sync::Arc;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>
</Types>
"#;

/// Materials have no colour yet, but the format wants one.
const COLOR: &str = "#B4B4B4";
/// The number of the list of materials. Objects count on from here.
const MATERIALS: usize = 1;

pub fn export(scene: &Scene, objects: &[NodeId], name: &str) -> Result<Vec<OutputFile>, IoError> {
    let mut writer = Writer {
        materials: Materials::default(),
        objects: String::new(),
        next: MATERIALS + 1,
        meshes: HashMap::new(),
    };
    let mut items = String::new();
    for nodes in bodies(scene, objects)? {
        let parts = nodes.into_iter().map(|id| writer.part(scene, id));
        let parts = parts.collect::<Result<Vec<String>, IoError>>()?;
        let item = match &parts[..] {
            [part] => part.clone(),
            // Programs for 3D printing move the parts of one object together
            _ => writer.group(&parts)?,
        };
        writeln!(items, "<item {item}/>")?;
    }

    let mut materials = String::new();
    if !writer.materials.names.is_empty() {
        writeln!(materials, r#"<basematerials id="{MATERIALS}">"#)?;
        for name in &writer.materials.names {
            let name = escape(name);
            writeln!(materials, r#"<base name="{name}" displaycolor="{COLOR}"/>"#)?;
        }
        writeln!(materials, "</basematerials>")?;
    }
    let model = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xml:lang="en-US" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">
<metadata name="Application">ClAI {}</metadata>
<resources>
{materials}{}</resources>
<build>
{items}</build>
</model>
"#,
        env!("CARGO_PKG_VERSION"),
        writer.objects
    );
    let relations = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Target="/{MODEL_FILE}" Id="rel0" Type="{MODEL_TYPE}"/>
</Relationships>
"#
    );

    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    for (file, content) in [
        ("[Content_Types].xml", CONTENT_TYPES),
        ("_rels/.rels", &relations),
        (MODEL_FILE, &model),
    ] {
        let started = archive.start_file(file, SimpleFileOptions::default());
        started.map_err(IoError::new)?;
        archive
            .write_all(content.as_bytes())
            .map_err(IoError::new)?;
    }
    Ok(vec![OutputFile {
        name: name.to_owned(),
        bytes: archive.finish().map_err(IoError::new)?.into_inner(),
    }])
}

struct Writer {
    materials: Materials,
    objects: String,
    /// The next free number of an object.
    next: usize,
    /// Numbers of the meshes that are already in the file.
    meshes: HashMap<*const Mesh, usize>,
}

impl Writer {
    /// Adds the mesh of a node. Returns the attributes that refer to it in its place.
    fn part(&mut self, scene: &Scene, id: NodeId) -> Result<String, IoError> {
        let (node, mesh, world) = (scene.node(id)?, scene.mesh(id)?, scene.world(id)?);
        // Some programs would show a mirrored mesh inside out
        if world.matrix3.determinant() < 0.0 {
            let mut mesh = Mesh::clone(mesh);
            mesh.transform(&world);
            let number = self.mesh(node.name(), &mesh)?;
            return Ok(format!(r#"objectid="{number}""#));
        }
        let number = match self.meshes.get(&Arc::as_ptr(mesh)) {
            Some(&number) => number,
            None => {
                let number = self.mesh(node.name(), mesh)?;
                self.meshes.insert(Arc::as_ptr(mesh), number);
                number
            }
        };
        let mut attributes = format!(r#"objectid="{number}""#);
        if world != DAffine3::IDENTITY {
            let numbers = world.to_cols_array().map(|n| Num(n).to_string());
            write!(attributes, r#" transform="{}""#, numbers.join(" "))?;
        }
        Ok(attributes)
    }

    fn number(&mut self) -> usize {
        self.next += 1;
        self.next - 1
    }

    fn mesh(&mut self, name: &str, mesh: &Mesh) -> Result<usize, IoError> {
        let number = self.number();
        let text = &mut self.objects;
        let name = escape(name);
        writeln!(text, r#"<object id="{number}" type="model" name="{name}">"#)?;
        writeln!(text, "<mesh>\n<vertices>")?;
        let mut index = vec![0; mesh.verts().last().map_or(0, |v| v.index() + 1)];
        for (i, v) in mesh.verts().enumerate() {
            index[v.index()] = i;
            let [x, y, z] = mesh.point(v).to_array().map(Num);
            writeln!(text, r#"<vertex x="{x}" y="{y}" z="{z}"/>"#)?;
        }
        writeln!(text, "</vertices>\n<triangles>")?;
        for f in mesh.faces() {
            let material = self.materials.of(mesh, f);
            for triangle in mesh.triangulate(f) {
                let [a, b, c] = triangle.map(|h| index[mesh.start(h).index()]);
                write!(text, r#"<triangle v1="{a}" v2="{b}" v3="{c}""#)?;
                if let Some(material) = material {
                    write!(text, r#" pid="{MATERIALS}" p1="{material}""#)?;
                }
                writeln!(text, "/>")?;
            }
        }
        writeln!(text, "</triangles>\n</mesh>\n</object>")?;
        Ok(number)
    }

    /// Joins parts to one object.
    fn group(&mut self, parts: &[String]) -> Result<String, IoError> {
        let number = self.number();
        let text = &mut self.objects;
        writeln!(text, r#"<object id="{number}" type="model">"#)?;
        writeln!(text, "<components>")?;
        for part in parts {
            writeln!(text, "<component {part}/>")?;
        }
        writeln!(text, "</components>\n</object>")?;
        Ok(format!(r#"objectid="{number}""#))
    }
}
