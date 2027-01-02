//! Writing COLLADA.

use crate::color::to_srgb;
use crate::hierarchy::{Entry, entries};
use crate::materials::{GREY, Materials};
use crate::space::Space;
use crate::text::Num;
use crate::vertices::indexed;
use crate::{IoError, OutputFile};
use clai_mesh::glam::{DVec2, DVec4};
use clai_mesh::{Domain, Mesh, attr};
use clai_scene::{NodeId, Scene};
use quick_xml::escape::escape;
use std::collections::HashMap;
use std::fmt::{Display, Write as _};
use std::sync::Arc;

/// Always the same, so that equal scenes give equal files.
const TIME: &str = "1970-01-01T00:00:00Z";

pub fn export(
    scene: &Scene,
    objects: &[NodeId],
    name: &str,
    space: Space,
) -> Result<Vec<OutputFile>, IoError> {
    let mut writer = Writer::default();
    writer.nodes(&entries(scene, objects)?)?;
    let bytes = writer.finish(space)?.into_bytes();
    Ok(vec![OutputFile {
        name: name.to_owned(),
        bytes,
    }])
}

#[derive(Default)]
struct Writer {
    geometries: String,
    nodes: String,
    materials: Materials,
    /// The numbers of the meshes that are already in the file, and of their materials.
    meshes: HashMap<*const Mesh, (usize, Vec<usize>)>,
}

/// One kind of values of a mesh, with the number of the value for each corner.
struct Layer {
    semantic: &'static str,
    id: String,
    numbers: Vec<i32>,
}

fn list(items: impl IntoIterator<Item = impl Display>) -> String {
    let items: Vec<String> = items.into_iter().map(|item| item.to_string()).collect();
    items.join(" ")
}

impl Writer {
    fn nodes(&mut self, entries: &[Entry]) -> Result<(), IoError> {
        let mut children: HashMap<Option<usize>, Vec<usize>> = HashMap::new();
        for (i, entry) in entries.iter().enumerate() {
            children.entry(entry.parent).or_default().push(i);
        }
        // What is left to write, the next one at the end. `None` closes a node.
        let mut rest: Vec<Option<usize>> = Vec::new();
        let roots = children.remove(&None).unwrap_or_default();
        rest.extend(roots.into_iter().rev().map(Some));
        while let Some(next) = rest.pop() {
            let Some(i) = next else {
                writeln!(self.nodes, "</node>")?;
                continue;
            };
            self.node(i, &entries[i])?;
            rest.push(None);
            let below = children.remove(&Some(i)).unwrap_or_default();
            rest.extend(below.into_iter().rev().map(Some));
        }
        Ok(())
    }

    /// Writes a node without its end.
    fn node(&mut self, number: usize, entry: &Entry) -> Result<(), IoError> {
        let name = escape(entry.node.name());
        let [x, y, z] = entry.rotation().to_array().map(Num);
        let translation = list(entry.transform.translation.to_array().map(Num));
        let scale = list(entry.transform.scale.to_array().map(Num));
        write!(
            self.nodes,
            r#"<node id="node{number}" name="{name}" type="NODE">
<translate sid="translate">{translation}</translate>
<rotate sid="rotateZ">0 0 1 {z}</rotate>
<rotate sid="rotateY">0 1 0 {y}</rotate>
<rotate sid="rotateX">1 0 0 {x}</rotate>
<scale sid="scale">{scale}</scale>
"#
        )?;
        let Some(mesh) = entry.mesh() else {
            return Ok(());
        };
        let (geometry, materials) = match self.meshes.get(&Arc::as_ptr(mesh)) {
            Some(known) => known.clone(),
            None => {
                let geometry = self.meshes.len();
                let materials = self.geometry(geometry, &name, mesh)?;
                let new = (geometry, materials);
                self.meshes.insert(Arc::as_ptr(mesh), new.clone());
                new
            }
        };
        let text = &mut self.nodes;
        writeln!(text, r##"<instance_geometry url="#mesh{geometry}">"##)?;
        if !materials.is_empty() {
            writeln!(text, "<bind_material><technique_common>")?;
            for number in materials {
                let id = format!("material{number}");
                writeln!(
                    text,
                    r##"<instance_material symbol="{id}" target="#{id}"/>"##
                )?;
            }
            writeln!(text, "</technique_common></bind_material>")?;
        }
        writeln!(text, "</instance_geometry>")?;
        Ok(())
    }

    /// Writes a mesh and returns the numbers of its materials.
    fn geometry(&mut self, number: usize, name: &str, mesh: &Mesh) -> Result<Vec<usize>, IoError> {
        let id = format!("mesh{number}");
        let text = &mut self.geometries;
        writeln!(text, r#"<geometry id="{id}" name="{name}"><mesh>"#)?;

        let mut vert_index = vec![0; mesh.verts().last().map_or(0, |v| v.index() + 1)];
        let mut points = Vec::new();
        for (i, v) in mesh.verts().enumerate() {
            vert_index[v.index()] = i as i32;
            points.push(mesh.point(v).to_array());
        }
        source(text, &format!("{id}-points"), ["X", "Y", "Z"], &points)?;
        let halves: Vec<_> = mesh.faces().flat_map(|f| mesh.face_halves(f)).collect();
        let corners = halves.iter().map(|&h| vert_index[mesh.start(h).index()]);
        let mut layers = vec![Layer {
            semantic: "VERTEX",
            id: format!("{id}-vertices"),
            numbers: corners.collect(),
        }];

        let normals = mesh.corner_normals();
        let (values, numbers) = indexed(halves.iter().map(|h| normals[h.index()].to_array()));
        let layer = Layer {
            semantic: "NORMAL",
            id: format!("{id}-normals"),
            numbers,
        };
        source(text, &layer.id, ["X", "Y", "Z"], &values)?;
        layers.push(layer);
        let attrs = mesh.attrs(Domain::Corner);
        if let Some(uvs) = attrs.get::<DVec2>(attr::UV0) {
            let (values, numbers) = indexed(halves.iter().map(|h| uvs[h.index()].to_array()));
            let layer = Layer {
                semantic: "TEXCOORD",
                id: format!("{id}-uvs"),
                numbers,
            };
            source(text, &layer.id, ["S", "T"], &values)?;
            layers.push(layer);
        }
        if let Some(colors) = attrs.get::<DVec4>(attr::COLOR) {
            let colors = halves.iter().map(|h| to_srgb(colors[h.index()]).to_array());
            let (values, numbers) = indexed(colors);
            let layer = Layer {
                semantic: "COLOR",
                id: format!("{id}-colors"),
                numbers,
            };
            source(text, &layer.id, ["R", "G", "B", "A"], &values)?;
            layers.push(layer);
        }
        writeln!(text, r#"<vertices id="{id}-vertices">"#)?;
        writeln!(
            text,
            r##"<input semantic="POSITION" source="#{id}-points"/>"##
        )?;
        writeln!(text, "</vertices>")?;

        // One list of faces for each material
        let mut own = Materials::default();
        let face_materials = own.of_all(mesh);
        let names = own.names.iter().map(|name| self.materials.number(name));
        let materials: Vec<usize> = names.collect();
        for part in 0..materials.len().max(1) {
            let (mut counts, mut numbers) = (Vec::new(), Vec::new());
            let mut start = 0;
            for (i, f) in mesh.faces().enumerate() {
                let corners = start..start + mesh.face_halves(f).count();
                start = corners.end;
                if face_materials.as_ref().is_some_and(|of| of[i] != part) {
                    continue;
                }
                counts.push(corners.len());
                numbers.extend(corners.flat_map(|c| layers.iter().map(move |l| l.numbers[c])));
            }
            write!(text, r#"<polylist count="{}""#, counts.len())?;
            if let Some(material) = materials.get(part) {
                write!(text, r#" material="material{material}""#)?;
            }
            writeln!(text, ">")?;
            for (offset, Layer { semantic, id, .. }) in layers.iter().enumerate() {
                let set = if *semantic == "TEXCOORD" {
                    r#" set="0""#
                } else {
                    ""
                };
                let input = format!(r##"semantic="{semantic}" source="#{id}" offset="{offset}""##);
                writeln!(text, "<input {input}{set}/>")?;
            }
            writeln!(text, "<vcount>{}</vcount>", list(counts))?;
            writeln!(text, "<p>{}</p>\n</polylist>", list(numbers))?;
        }
        writeln!(text, "</mesh></geometry>")?;
        Ok(materials)
    }

    fn finish(self, space: Space) -> Result<String, IoError> {
        let (mut effects, mut materials) = (String::new(), String::new());
        for (i, name) in self.materials.names.iter().enumerate() {
            let name = escape(name);
            writeln!(
                effects,
                r#"<effect id="effect{i}"><profile_COMMON><technique sid="common"><lambert>
<diffuse><color>{GREY} {GREY} {GREY} 1</color></diffuse>
</lambert></technique></profile_COMMON></effect>"#
            )?;
            writeln!(
                materials,
                r##"<material id="material{i}" name="{name}"><instance_effect url="#effect{i}"/></material>"##
            )?;
        }
        let mut libraries = String::new();
        for (name, content) in [
            ("effects", effects),
            ("materials", materials),
            ("geometries", self.geometries),
        ] {
            // Empty ones are not allowed
            if !content.is_empty() {
                writeln!(libraries, "<library_{name}>\n{content}</library_{name}>")?;
            }
        }
        let up = if space.axes()[1].y > 0.5 {
            "Y_UP"
        } else {
            "Z_UP"
        };
        let unit = Num(space.unit());
        let unit_name = match space.unit() {
            1.0 => "meter",
            0.01 => "centimeter",
            0.001 => "millimeter",
            _ => "unit",
        };
        Ok(format!(
            r##"<?xml version="1.0" encoding="utf-8"?>
<COLLADA xmlns="http://www.collada.org/2005/11/COLLADASchema" version="1.4.1">
<asset>
<contributor><authoring_tool>ClAI {}</authoring_tool></contributor>
<created>{TIME}</created>
<modified>{TIME}</modified>
<unit name="{unit_name}" meter="{unit}"/>
<up_axis>{up}</up_axis>
</asset>
{libraries}<library_visual_scenes>
<visual_scene id="scene" name="scene">
{}</visual_scene>
</library_visual_scenes>
<scene><instance_visual_scene url="#scene"/></scene>
</COLLADA>
"##,
            env!("CARGO_PKG_VERSION"),
            self.nodes
        ))
    }
}

fn source<const N: usize>(
    text: &mut String,
    id: &str,
    names: [&str; N],
    values: &[[f64; N]],
) -> Result<(), IoError> {
    let count = values.len();
    let numbers = list(values.iter().flatten().map(|n| Num(*n)));
    let total = count * N;
    writeln!(text, r#"<source id="{id}">"#)?;
    writeln!(
        text,
        r#"<float_array id="{id}-array" count="{total}">{numbers}</float_array>"#
    )?;
    write!(text, "<technique_common>")?;
    write!(
        text,
        r##"<accessor source="#{id}-array" count="{count}" stride="{N}">"##
    )?;
    for name in names {
        write!(text, r#"<param name="{name}" type="float"/>"#)?;
    }
    writeln!(text, "</accessor></technique_common>\n</source>")?;
    Ok(())
}
