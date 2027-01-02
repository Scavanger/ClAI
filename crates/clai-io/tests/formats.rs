//! Tests of the file formats through the public interface.

use clai_io::{App, Format, Imported, IoError, Layout, OutputFile, Up, export, import};
use clai_mesh::glam::{DAffine3, DQuat, DVec2, DVec3, DVec4, dvec2, dvec3};
use clai_mesh::{Domain, Element, Mesh, Selection, attr, primitives};
use clai_scene::{NodeId, Scene, Transform};
use proptest::prelude::*;
use std::io::{Cursor, Read, Write};
use std::path::Path;
use std::sync::Arc;
use zip::{ZipArchive, ZipWriter};

/// A turned box with a smooth cylinder below it, and a copy of the cylinder.
fn sample() -> Scene {
    let mut scene = Scene::new();
    let mut mesh = primitives::cuboid(dvec3(1.0, 0.6, 0.3), [2, 1, 1]).unwrap();
    let halves: Vec<_> = mesh.faces().flat_map(|f| mesh.face_halves(f)).collect();
    let uvs = mesh.attrs_mut(Domain::Corner).ensure::<DVec2>(attr::UV0);
    let uvs = uvs.unwrap();
    for (i, h) in halves.iter().enumerate() {
        uvs[h.index()] = dvec2(0.25 * (i % 4) as f64, 0.1 * (i / 4) as f64);
    }
    let crate_ = scene.add("crate", Some(Arc::new(mesh))).unwrap();
    let cylinder = primitives::cylinder(0.1, 0.5, 16, 1, true).unwrap();
    let post = scene.add("post", Some(Arc::new(cylinder))).unwrap();
    scene.set_parent(post, Some(crate_)).unwrap();
    let transform = Transform {
        translation: dvec3(1.0, 2.0, 3.0),
        rotation: DQuat::from_rotation_y(0.5),
        scale: dvec3(2.0, 2.0, -2.0),
    };
    scene.set_transform(crate_, transform).unwrap();
    let copy = scene.duplicate(post, "post2").unwrap();
    let moved = Transform {
        translation: dvec3(0.5, 0.0, 0.0),
        ..Transform::IDENTITY
    };
    scene.set_transform(copy, moved).unwrap();
    scene
}

fn write(scene: &Scene, name: &str) -> Vec<OutputFile> {
    write_for(Layout::default(), scene, name)
}

fn write_for(layout: Layout, scene: &Scene, name: &str) -> Vec<OutputFile> {
    let format = Format::of(Path::new(name)).unwrap();
    let exported = export(scene, &scene.children(None), format, layout, name);
    exported.unwrap().files
}

fn read(files: &[OutputFile]) -> Result<(Scene, Imported), IoError> {
    read_from(Layout::default(), files)
}

fn read_from(layout: Layout, files: &[OutputFile]) -> Result<(Scene, Imported), IoError> {
    let mut scene = Scene::new();
    let format = Format::of(Path::new(&files[0].name)).unwrap();
    let mut others = |name: &str| {
        let file = files.iter().find(|file| file.name == name);
        Ok(file.expect("unknown file").bytes.clone())
    };
    let imported = import(
        &mut scene,
        format,
        layout,
        "file",
        &files[0].bytes,
        &mut others,
    )?;
    for (id, _) in scene.iter() {
        if let Ok(mesh) = scene.mesh(id) {
            mesh.validate().unwrap();
        }
    }
    Ok((scene, imported))
}

fn read_text(name: &str, text: &str) -> Result<(Scene, Imported), IoError> {
    read(&[OutputFile {
        name: name.to_owned(),
        bytes: text.as_bytes().to_vec(),
    }])
}

fn names(scene: &Scene) -> Vec<&str> {
    scene.iter().map(|(_, node)| node.name()).collect()
}

fn mesh<'a>(scene: &'a Scene, name: &str) -> &'a Arc<Mesh> {
    scene.mesh(scene.find(name).unwrap()).unwrap()
}

/// Compares sizes and volumes in scene coordinates.
fn assert_same_shape(a: &Scene, b: &Scene) {
    let measure = |scene: &Scene, id: NodeId| {
        let mut mesh = Mesh::clone(scene.mesh(id).unwrap());
        mesh.transform(&scene.world(id).unwrap());
        (mesh.bounds().unwrap(), mesh.volume(), mesh.is_closed())
    };
    assert_eq!(names(a), names(b));
    for (id, node) in a.iter() {
        let (bounds, volume, closed) = measure(a, id);
        let (other, other_volume, other_closed) = measure(b, b.find(node.name()).unwrap());
        assert!(bounds.min.distance(other.min) < 1e-6, "{}", node.name());
        assert!(bounds.max.distance(other.max) < 1e-6, "{}", node.name());
        assert!((volume - other_volume).abs() < 1e-6 && volume > 0.0);
        assert_eq!(closed, other_closed);
    }
}

#[test]
fn obj_keeps_polygons_tags_and_uvs() {
    let scene = sample();
    let files = write(&scene, "sample.obj");
    assert_eq!(files.len(), 1);
    let (copy, imported) = read(&files).unwrap();
    assert!(imported.warnings.is_empty(), "{:?}", imported.warnings);
    assert_eq!(imported.roots.len(), 3);
    assert_same_shape(&scene, &copy);
    for name in ["crate", "post"] {
        let (a, b) = (mesh(&scene, name), mesh(&copy, name));
        assert_eq!(a.face_count(), b.face_count());
        let sorted = |mesh: &Mesh| {
            let mut tags: Vec<(String, usize)> = mesh
                .tag_counts(Element::Face)
                .into_iter()
                .map(|(tag, count)| (tag.to_owned(), count))
                .collect();
            tags.sort();
            tags
        };
        assert_eq!(sorted(a), sorted(b));
        // The calculated normals were not stored
        let layers = b.attrs(Domain::Corner);
        assert!(layers.get::<DVec3>(attr::NORMAL).is_none());
    }
    let sum = |scene: &Scene| -> DVec2 {
        let mesh = mesh(scene, "crate");
        let uvs = mesh.attrs(Domain::Corner).get::<DVec2>(attr::UV0).unwrap();
        let halves = mesh.faces().flat_map(|f| mesh.face_halves(f));
        halves.map(|h| uvs[h.index()]).sum()
    };
    assert!(sum(&scene).distance(sum(&copy)) < 1e-9);
}

#[test]
fn obj_text_is_compact() {
    let mut scene = Scene::new();
    let plane = primitives::grid(dvec2(0.2, 0.6), [1, 1]).unwrap();
    scene.add("sheet", Some(Arc::new(plane))).unwrap();
    let files = write(&scene, "sheet.obj");
    let expected = "\
# ClAI, metres, Y up
o sheet
v -0.1 0 0.3
v 0.1 0 0.3
v -0.1 0 -0.3
v 0.1 0 -0.3
vn 0 1 0
g top
f 1//1 2//1 4//1 3//1
g default
";
    assert_eq!(String::from_utf8_lossy(&files[0].bytes), expected);
}

#[test]
fn obj_variants_are_read() {
    let text = "\
mtllib x.mtl
v 0 0 0
v 1 0 0 0.5 0.5 0.5
v 1 1 0
v 0 1 0
vt 0.5
usemtl dark wood
g left side
f 1/1 2/1 \\
  3/1
g
f -4 -2 -1
l 1 2
";
    let (scene, imported) = read_text("a.obj", text).unwrap();
    assert_eq!(names(&scene), ["file"]);
    assert_eq!(
        imported.warnings,
        ["1 points, lines or curved surfaces skipped"]
    );
    let mesh = mesh(&scene, "file");
    assert_eq!(
        [mesh.vert_count(), mesh.edge_count(), mesh.face_count()],
        [4, 5, 2]
    );
    assert_eq!(
        mesh.tag_counts(Element::Face),
        [("left", 1), ("side", 1), ("mat.dark_wood", 2)]
    );

    for (text, expected) in [
        ("v 0 0", "line 1: a point needs 3 numbers"),
        ("v 0 0 0\nf 1 2 3", "line 2: a face has a wrong index"),
        ("v 0 0 0\nf 1 0 1", "line 2: a face has a wrong index"),
        ("v 0 0 nan", "line 1: a point needs 3 numbers"),
        ("", "the file has no faces"),
    ] {
        assert_eq!(read_text("a.obj", text).unwrap_err().to_string(), expected);
    }
}

#[test]
fn obj_reports_repairs() {
    let mut text = String::new();
    for i in 0..5 {
        text += &format!("v 0 {} {}\n", i % 2, i);
    }
    text += "v 1 0 0\nf 1 2 3\nf 2 1 4\nf 1 2 5\nf 1 1 2\n";
    let (_, imported) = read_text("a.obj", &text).unwrap();
    assert_eq!(
        imported.warnings,
        [
            "file: 1 faces without area dropped, cut open at 1 edges with more than two faces or opposite orientation"
        ]
    );
}

#[test]
fn gltf_keeps_hierarchy_and_shared_meshes() {
    let scene = sample();
    let text = write(&scene, "my sample.gltf");
    assert_eq!(text[1].name, "my sample.bin");
    let json: serde_json::Value = serde_json::from_slice(&text[0].bytes).unwrap();
    assert_eq!(json["buffers"][0]["uri"], "my%20sample.bin");
    assert_eq!(json["meshes"].as_array().unwrap().len(), 2);

    let binary = write(&scene, "sample.glb");
    assert_eq!(binary.len(), 1);
    // The reader decodes the file name
    for files in [text, binary] {
        let (copy, imported) = read(&files).unwrap();
        assert!(imported.warnings.is_empty(), "{:?}", imported.warnings);
        assert_eq!(imported.roots.len(), 1);
        assert_same_shape(&scene, &copy);
        let parent = |scene: &Scene, name| {
            let node = scene.node(scene.find(name).unwrap()).unwrap();
            node.parent()
                .map(|id| scene.node(id).unwrap().name().to_owned())
        };
        assert_eq!(parent(&copy, "post2").as_deref(), Some("crate"));
        assert!(Arc::ptr_eq(mesh(&copy, "post"), mesh(&copy, "post2")));
        // Joined again to one closed surface, without stored normals
        let post = mesh(&copy, "post");
        assert_eq!([post.vert_count(), post.face_count()], [32, 60]);
        let layers = post.attrs(Domain::Corner);
        assert!(layers.get::<DVec3>(attr::NORMAL).is_none());
        assert!(
            mesh(&copy, "crate")
                .attrs(Domain::Corner)
                .get::<DVec2>(attr::UV0)
                .is_some()
        );
    }
}

#[test]
fn gltf_stores_each_vertex_once() {
    let mut scene = Scene::new();
    let cylinder = primitives::cylinder(1.0, 1.0, 32, 1, true).unwrap();
    scene.add("a", Some(Arc::new(cylinder))).unwrap();
    let files = write(&scene, "a.gltf");
    let json: serde_json::Value = serde_json::from_slice(&files[0].bytes).unwrap();
    // Each of the 64 points once for the side and once for the cap
    assert_eq!(json["accessors"][0]["count"], 128);
    assert_eq!(
        json["accessors"][0]["max"],
        serde_json::json!([1.0, 0.5, 1.0])
    );
    // 32 quads and two caps
    assert_eq!(json["accessors"][2]["count"], 3 * (64 + 2 * 30));
}

#[test]
fn custom_normals_and_colors_survive() {
    let mut scene = Scene::new();
    let mut plane = primitives::grid(DVec2::ONE, [1, 1]).unwrap();
    let halves: Vec<_> = plane.faces().flat_map(|f| plane.face_halves(f)).collect();
    let tilted = dvec3(0.0, 1.0, 1.0).normalize();
    for h in halves {
        let layers = plane.attrs_mut(Domain::Corner);
        layers.ensure::<DVec3>(attr::NORMAL).unwrap()[h.index()] = tilted;
        layers.ensure::<DVec4>(attr::COLOR).unwrap()[h.index()] = DVec4::new(1.0, 0.5, 0.0, 1.0);
    }
    scene.add("a", Some(Arc::new(plane))).unwrap();
    for name in ["a.glb", "a.obj"] {
        let (copy, _) = read(&write(&scene, name)).unwrap();
        let copy = mesh(&copy, "a");
        let layers = copy.attrs(Domain::Corner);
        let h = copy
            .face_halves(copy.faces().next().unwrap())
            .next()
            .unwrap();
        let normal = layers.get::<DVec3>(attr::NORMAL).unwrap()[h.index()];
        assert!(normal.distance(tilted) < 1e-4, "{normal}");
        if name == "a.glb" {
            let color = layers.get::<DVec4>(attr::COLOR).unwrap()[h.index()];
            assert_eq!(color, DVec4::new(1.0, 0.5, 0.0, 1.0));
        }
    }
}

#[test]
fn parts_of_a_scene_keep_their_place() {
    let scene = sample();
    let post = scene.find("post").unwrap();
    let files = export(
        &scene,
        &[post, post],
        Format::Glb,
        Layout::default(),
        "post.glb",
    )
    .unwrap()
    .files;
    let (copy, _) = read(&files).unwrap();
    assert_eq!(names(&copy), ["post"]);
    let center = |scene: &Scene| {
        let id = scene.find("post").unwrap();
        scene.bounds([id]).unwrap().unwrap().center()
    };
    assert!(center(&scene).distance(center(&copy)) < 1e-6);

    let empty = Scene::new();
    for (format, name) in [(Format::Glb, "a.glb"), (Format::Obj, "a.obj")] {
        assert!(export(&empty, &[], format, Layout::default(), name).is_err());
    }
}

#[test]
fn gltf_keeps_objects_below_skewing_parents() {
    let mut scene = sample();
    let [parent, child] = ["crate", "post"].map(|name| scene.find(name).unwrap());
    let set = |scene: &mut Scene, id, rotation, scale| {
        let transform = Transform {
            rotation,
            scale,
            ..Transform::IDENTITY
        };
        scene.set_transform(id, transform).unwrap();
    };
    set(&mut scene, parent, DQuat::IDENTITY, dvec3(3.0, 1.0, 1.0));
    set(&mut scene, child, DQuat::from_rotation_z(0.5), DVec3::ONE);
    let (copy, _) = read(&write(&scene, "a.glb")).unwrap();
    assert_same_shape(&scene, &copy);
}

#[test]
fn skewed_gltf_matrices_are_read() {
    let matrix = "\"matrix\": [1, 0, 0, 0, 1, 1, 0, 0, 0, 0, 1, 0, 5, 0, 0, 1]";
    let nodes = format!("\"nodes\": [{{\"name\": \"a\", {matrix}, \"children\": [1]}}");
    let text = EMBEDDED
        .replace("\"nodes\": [{\"mesh\": 0}", &nodes)
        .replace("\"scale\": [0, 1, 1]", "\"name\": \"b\"");
    let (scene, _) = read_text("a.gltf", &text).unwrap();
    assert_eq!(parent(&scene, "b").as_deref(), Some("a"));
    // The point (0, 1, 0) is pushed to the side
    let bounds = scene.bounds([scene.find("b").unwrap()]).unwrap().unwrap();
    assert_eq!(bounds.min, dvec3(5.0, 0.0, 0.0));
    assert_eq!(bounds.max, dvec3(6.0, 1.0, 0.0));
}

/// One triangle with quantized points, embedded data and a required extension that only
/// concerns the looks.
const EMBEDDED: &str = r#"{
  "asset": {"version": "2.0"},
  "extensionsUsed": ["KHR_mesh_quantization", "KHR_texture_transform"],
  "extensionsRequired": ["KHR_mesh_quantization", "KHR_texture_transform"],
  "nodes": [{"mesh": 0}, {"mesh": 0, "scale": [0, 1, 1]}],
  "materials": [
    {"name": "red paint", "pbrMetallicRoughness": {"baseColorFactor": [1, 0, 0, 1]}},
    {"name": "plain"}
  ],
  "meshes": [{"primitives": [
    {"attributes": {"POSITION": 0}, "material": 0},
    {"attributes": {"POSITION": 0}, "mode": 1}
  ]}],
  "accessors": [{"bufferView": 0, "componentType": 5120, "count": 3, "type": "VEC3",
                 "normalized": true, "min": [0, 0, 0], "max": [127, 127, 0]}],
  "bufferViews": [{"buffer": 0, "byteLength": 12, "byteStride": 4}],
  "buffers": [{"byteLength": 12, "uri": "data:application/octet-stream;base64,AAAAAH8AAAAAfwAA"}]
}"#;

#[test]
fn unusual_gltf_files_are_read() {
    let (scene, imported) = read_text("a.gltf", EMBEDDED).unwrap();
    assert_eq!(names(&scene), ["file", "file_2"]);
    let mesh = mesh(&scene, "file");
    assert_eq!(mesh.bounds().unwrap().size(), dvec3(1.0, 1.0, 0.0));
    assert_eq!(mesh.tag_counts(Element::Face), [("mat.red_paint", 1)]);
    assert_eq!(
        imported.warnings,
        [
            "file: 1 sets of points or lines skipped",
            "file_2: flat transform ignored",
            "not imported: 1 colours of materials",
        ]
    );
}

#[test]
fn broken_gltf_files_are_refused() {
    let error = |from: &str, to: &str| {
        assert!(EMBEDDED.contains(from), "{from}");
        let result = read_text("a.gltf", &EMBEDDED.replace(from, to));
        result.unwrap_err().to_string()
    };
    let damaged = "accessor 0 is damaged";
    assert_eq!(error("\"count\": 3", "\"count\": 4"), damaged);
    assert_eq!(error("\"byteStride\": 4", "\"byteOffset\": 4"), damaged);
    assert_eq!(
        error("[{\"byteLength\": 12", "[{\"byteLength\": 13"),
        "buffer 0 has 12 bytes instead of 13"
    );
    assert!(error("AAAA", "!!!!").contains("damaged"));
    let compressed = error("KHR_texture_transform\"]", "KHR_draco_mesh_compression\"]");
    assert!(compressed.contains("without compression"), "{compressed}");
    let error = error("{\"mesh\": 0}", "{\"mesh\": 7}");
    assert!(error.contains("nodes[0].mesh"), "{error}");
    let loops = EMBEDDED.replace("{\"mesh\": 0}", "{\"children\": [0]}");
    assert!(read_text("a.gltf", &loops).is_ok());
    let scene = "\"scenes\": [{\"nodes\": [0]}], \"nodes\": [{\"children\": [0]}";
    let loops = EMBEDDED.replace("\"nodes\": [{\"mesh\": 0}", scene);
    let error = read_text("a.gltf", &loops).unwrap_err().to_string();
    assert_eq!(error, "node 0 has several parents");
    assert!(read_text("a.glb", "glTF").is_err());
}

/// All objects of a scene as one mesh in scene coordinates.
fn joined(scene: &Scene) -> Mesh {
    let mut whole = Mesh::new();
    for (id, _) in scene.iter().filter(|(_, node)| node.mesh().is_some()) {
        let mut mesh = Mesh::clone(scene.mesh(id).unwrap());
        mesh.transform(&scene.world(id).unwrap());
        whole.join(&mesh).unwrap();
    }
    whole
}

fn assert_same_whole(a: &Scene, b: &Scene, tolerance: f64) {
    let (a, b) = (joined(a), joined(b));
    let (bounds, other) = (a.bounds().unwrap(), b.bounds().unwrap());
    assert!(
        bounds.min.distance(other.min) < tolerance,
        "{bounds:?} {other:?}"
    );
    assert!(
        bounds.max.distance(other.max) < tolerance,
        "{bounds:?} {other:?}"
    );
    assert!((a.volume() - b.volume()).abs() < 10.0 * tolerance);
    assert!(b.volume() > 0.0 && b.is_closed());
}

#[test]
fn stl_uses_millimetres_and_z_up() {
    let mut scene = Scene::new();
    let cuboid = primitives::cuboid(dvec3(1.0, 0.5, 0.25), [1, 1, 1]).unwrap();
    let id = scene.add("box", Some(Arc::new(cuboid))).unwrap();
    scene.move_by(id, dvec3(0.0, 0.25, 0.0)).unwrap();
    let files = write(&scene, "box.stl");
    let bytes = &files[0].bytes;
    assert_eq!(bytes.len(), 84 + 12 * 50);
    let number = |i: usize| f32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
    let heights = (0..12).flat_map(|t| (0..3).map(move |c| 84 + 50 * t + 12 + 12 * c + 8));
    let heights: Vec<f32> = heights.map(number).collect();
    assert_eq!(heights.iter().copied().fold(f32::MAX, f32::min), 0.0);
    assert_eq!(heights.iter().copied().fold(f32::MIN, f32::max), 500.0);

    let (copy, imported) = read(&files).unwrap();
    assert!(imported.warnings.is_empty());
    assert_eq!(names(&copy), ["file"]);
    let mesh = mesh(&copy, "file");
    assert_eq!([mesh.vert_count(), mesh.face_count()], [8, 12]);
    assert_same_whole(&scene, &copy, 1e-7);
}

#[test]
fn stl_text_is_read() {
    let triangle = "facet normal 0 0 1\nouter loop\nvertex 0 0 0\nVERTEX 1e1 0 0\n\
                    vertex 0 10 0\nendloop\nendfacet\n";
    let text = format!("solid left part\n{triangle}endsolid left part\nsolid\n{triangle}endsolid");
    let (scene, _) = read_text("a.stl", &text).unwrap();
    assert_eq!(names(&scene), ["left part", "file"]);
    let size = mesh(&scene, "file").bounds().unwrap().size();
    assert!(size.distance(dvec3(0.01, 0.0, 0.01)) < 1e-12, "{size}");

    for (text, expected) in [
        ("hello", "this is not an STL file"),
        ("solid\nvertex 1 2", "line 2: a point needs 3 numbers"),
        (
            "solid\nvertex 1 2 3\nendloop",
            "line 3: a face needs 3 points",
        ),
        ("solid\nendsolid", "the file has no faces"),
    ] {
        assert_eq!(read_text("a.stl", text).unwrap_err().to_string(), expected);
    }
    let mut short = write(&sample(), "a.stl");
    short[0].bytes.pop();
    let error = read(&short).unwrap_err().to_string();
    assert!(
        error.starts_with("the file is too short for its "),
        "{error}"
    );
}

#[test]
fn ply_keeps_polygons_colors_and_uvs() {
    let mut scene = sample();
    let (copy, imported) = read(&write(&scene, "a.ply")).unwrap();
    assert!(imported.warnings.is_empty(), "{:?}", imported.warnings);
    assert_same_whole(&scene, &copy, 1e-6);
    assert_eq!(joined(&copy).face_count(), joined(&scene).face_count());
    let layers = mesh(&copy, "file").attrs(Domain::Corner);
    assert!(layers.get::<DVec3>(attr::NORMAL).is_none());
    assert!(layers.get::<DVec4>(attr::COLOR).is_none());

    let id = scene.find("crate").unwrap();
    let color = DVec4::new(1.0, 0.214, 0.0, 1.0);
    let mut mesh_mut = scene.mesh_mut(id).unwrap();
    let layer = mesh_mut.attrs_mut(Domain::Corner).ensure(attr::COLOR);
    layer.unwrap().fill(color);
    drop(mesh_mut);
    let (copy, _) = read(&write(&scene, "a.ply")).unwrap();
    let copy = mesh(&copy, "file");
    let layers = copy.attrs(Domain::Corner);
    let halves = copy.faces().flat_map(|f| copy.face_halves(f));
    let colors = halves.map(|h| layers.get::<DVec4>(attr::COLOR).unwrap()[h.index()]);
    let colors: Vec<DVec4> = colors.collect();
    let has = |wanted: DVec4| colors.iter().filter(|c| c.distance(wanted) < 0.005).count();
    // All other objects are white
    assert!(has(color) > 0 && has(DVec4::ONE) > 0);
    assert_eq!(has(color) + has(DVec4::ONE), colors.len());
    let uvs = layers.get::<DVec2>(attr::UV0).unwrap();
    assert!(uvs.iter().any(|uv| uv.distance(dvec2(0.75, 0.9)) < 1e-6));
}

/// The same square in all three encodings.
#[test]
fn ply_variants_are_read() {
    let header = |format: &str| {
        format!(
            "ply\r\nformat {format} 1.0\r\ncomment x\r\nelement vertex 4\r\nproperty float x\r\n\
             property double y\r\nproperty short z\r\nproperty uchar red\r\nproperty uchar green\r\n\
             property uchar blue\r\nelement edge 1\r\nproperty int vertex1\r\nelement face 1\r\n\
             property list uchar float texcoord\r\nproperty list uchar int vertex_index\r\n\
             end_header\r\n"
        )
    };
    let corners = [[0, 0], [2, 0], [2, 1], [0, 1]];
    let mut text = header("ascii");
    for [x, y] in corners {
        text += &format!("{x} {y} 3 255 0 0\n");
    }
    text += "7\n8 0 0 1 0 1 1 0 1 4 0 1 2 3\n";
    let mut files = vec![text.into_bytes()];
    for is_big in [false, true] {
        let name = if is_big { "big" } else { "little" };
        let mut bytes = header(&format!("binary_{name}_endian")).into_bytes();
        let mut put = |value: &[u8]| {
            let mut value = value.to_vec();
            if is_big {
                value.reverse();
            }
            bytes.extend(value);
        };
        for [x, y] in corners {
            put(&(x as f32).to_le_bytes());
            put(&f64::from(y).to_le_bytes());
            put(&3i16.to_le_bytes());
            [255, 0, 0].iter().for_each(|&c: &u8| put(&[c]));
        }
        put(&7i32.to_le_bytes());
        put(&[8]);
        for n in [0.0f32, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0] {
            put(&n.to_le_bytes());
        }
        put(&[4]);
        (0..4).for_each(|i: i32| put(&i.to_le_bytes()));
        files.push(bytes);
    }
    for bytes in files {
        let name = "a.ply".to_owned();
        let (scene, _) = read(&[OutputFile { name, bytes }]).unwrap();
        let mesh = mesh(&scene, "file");
        assert_eq!([mesh.vert_count(), mesh.face_count()], [4, 1]);
        let bounds = mesh.bounds().unwrap();
        assert_eq!(bounds.min, dvec3(0.0, 3.0, -1.0));
        assert_eq!(bounds.max, dvec3(2.0, 3.0, 0.0));
        for h in mesh.face_halves(mesh.faces().next().unwrap()) {
            let layers = mesh.attrs(Domain::Corner);
            let color = layers.get::<DVec4>(attr::COLOR).unwrap()[h.index()];
            assert_eq!(color, DVec4::new(1.0, 0.0, 0.0, 1.0));
            let uv = layers.get::<DVec2>(attr::UV0).unwrap()[h.index()];
            let point = mesh.point(mesh.start(h));
            assert_eq!(uv, dvec2(point.x / 2.0, -point.z));
        }
    }
}

#[test]
fn broken_ply_files_are_refused() {
    let vertices = "element vertex 1\nproperty float x\n";
    let faces = "element face 1\nproperty list uchar int vertex_indices\n";
    for (text, expected) in [
        ("plx\n", "this is not a PLY file"),
        (
            "ply\nformat ascii 1.0\n",
            "the header of the file has no end",
        ),
        (
            "ply\nproperty float x\nend_header\n",
            "the header has an invalid line: property float x",
        ),
        ("ply\nend_header\n", "the file has an unknown encoding"),
        (
            &format!("ply\nformat ascii 1.0\n{vertices}end_header\n1\n"),
            "the file has no faces, only 1 points",
        ),
        (
            &format!("ply\nformat ascii 1.0\n{vertices}{faces}end_header\n1\n3 0 0 -1\n"),
            "face 0 refers to vertex -1 of 1",
        ),
        (
            &format!("ply\nformat ascii 1.0\n{vertices}{faces}end_header\n1\n3 0 0\n"),
            "the file ends before its 1 face entries",
        ),
    ] {
        assert_eq!(read_text("a.ply", text).unwrap_err().to_string(), expected);
    }
}

/// Replaces the model in a 3MF file.
fn threemf(model: &str) -> Vec<OutputFile> {
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    archive.start_file("3D/3dmodel.model", options).unwrap();
    archive.write_all(model.as_bytes()).unwrap();
    vec![OutputFile {
        name: "a.3mf".to_owned(),
        bytes: archive.finish().unwrap().into_inner(),
    }]
}

fn model_of(files: &[OutputFile]) -> String {
    let mut archive = ZipArchive::new(Cursor::new(&files[0].bytes)).unwrap();
    let mut text = String::new();
    let mut file = archive.by_name("3D/3dmodel.model").unwrap();
    file.read_to_string(&mut text).unwrap();
    text
}

#[test]
fn threemf_keeps_parts_materials_and_shared_meshes() {
    let mut scene = sample();
    let id = scene.find("post").unwrap();
    let mut post = scene.mesh_mut(id).unwrap();
    let top = Selection::of_faces(&post, post.faces().take(1).collect::<Vec<_>>());
    post.add_tag(&top, "mat.oak-co").unwrap();
    drop(post);
    let shared = scene.mesh(id).unwrap().clone();
    for (name, x) in [("a & b", 5.0), ("c", 6.0)] {
        let id = scene.add(name, Some(shared.clone())).unwrap();
        scene.move_by(id, dvec3(x, 0.0, 0.0)).unwrap();
    }
    let files = write(&scene, "a.3mf");
    let model = model_of(&files);
    assert_eq!(model.matches("<item ").count(), 3);
    assert_eq!(model.matches("<component ").count(), 3);
    // The scale of the crate is mirrored, so its parts need own meshes
    assert_eq!(model.matches("<mesh>").count(), 4);

    let (copy, imported) = read(&files).unwrap();
    assert!(imported.warnings.is_empty(), "{:?}", imported.warnings);
    assert_eq!(imported.roots.len(), 3);
    assert_eq!(
        names(&copy),
        ["file", "crate", "post", "post2", "a & b", "a & b_2"]
    );
    assert_same_whole(&scene, &copy, 1e-6);
    assert!(Arc::ptr_eq(mesh(&copy, "a & b"), mesh(&copy, "a & b_2")));
    let tags = mesh(&copy, "a & b").tag_counts(Element::Face);
    assert_eq!(tags, [("mat.oak-co", 2)]);
}

const TETRA: &str = r#"<mesh><vertices><vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/>
<vertex x="0" y="1" z="0"/><vertex x="0" y="0" z="1"/></vertices><triangles>
<triangle v1="0" v2="2" v3="1"/><triangle v1="0" v2="1" v3="3"/>
<triangle v1="0" v2="3" v3="2"/><triangle v1="1" v2="2" v3="3"/></triangles></mesh>"#;

#[test]
fn unusual_threemf_files_are_read() {
    let model = format!(
        r#"<m:model unit="inch" xmlns:m="x"><m:resources>
        <m:object id="1" name="tetra">{TETRA}</m:object>
        <object id="2" type="support">{TETRA}</object>
        <object id="3"><components><component objectid="1" transform="1 0 0 0.5 1 0 0 0 1 0 0 2"/>
        <component objectid="2"/></components></object>
        </m:resources><build><item objectid="3" transform="2 0 0 0 2 0 0 0 2 10 0 0"/></build></m:model>"#
    );
    let (scene, imported) = read(&threemf(&model)).unwrap();
    assert!(imported.warnings.is_empty(), "{:?}", imported.warnings);
    assert_eq!(names(&scene), ["file", "tetra"]);
    let id = scene.find("tetra").unwrap();
    let bounds = scene.bounds([id]).unwrap().unwrap();
    // Sheared, which a transform of a node cannot express
    let inch = 0.0254;
    assert!(
        bounds.min.distance(dvec3(10.0, 4.0, -2.0) * inch) < 1e-9,
        "{bounds:?}"
    );
    assert!(
        bounds.max.distance(dvec3(12.0, 6.0, 0.0) * inch) < 1e-9,
        "{bounds:?}"
    );

    let error = |model: &str| read(&threemf(model)).unwrap_err().to_string();
    let endless = r#"<model><resources><object id="1"><components><component objectid="1"/>
        </components></object></resources><build><item objectid="1"/></build></model>"#;
    assert_eq!(
        error(endless),
        "the objects of the file are nested too deeply"
    );
    let model = |object: &str| {
        format!(
            "<model><resources>{object}</resources><build><item objectid=\"1\"/></build></model>"
        )
    };
    assert_eq!(error(&model("")), "the file is damaged: a part is missing");
    let wrong = TETRA.replace("v3=\"3\"", "v3=\"9\"");
    let wrong = error(&model(&format!("<object id=\"1\">{wrong}</object>")));
    assert!(wrong.contains("refers to point 9"), "{wrong}");
    let wrong = error(&model(
        "<object id=\"1\"><mesh><vertex x=\"1\"/></mesh></object>",
    ));
    assert_eq!(wrong, "'vertex' has no valid 'y'");
    assert_eq!(error("<model/>"), "the file has no objects");
    assert_eq!(
        read_text("a.3mf", "x").unwrap_err().to_string(),
        "this is not a 3MF file"
    );
}

/// The sample with two materials and colours.
fn rich_sample() -> Scene {
    let mut scene = sample();
    let id = scene.find("post").unwrap();
    let mut post = scene.mesh_mut(id).unwrap();
    for (tag, count) in [("mat.oak", 18), ("mat.steel", 4)] {
        let faces: Vec<_> = post.faces().take(count).collect();
        let faces = Selection::of_faces(&post, faces);
        post.remove_tag(&faces, "mat.oak").unwrap();
        post.add_tag(&faces, tag).unwrap();
    }
    let colors = post.attrs_mut(Domain::Corner).ensure(attr::COLOR).unwrap();
    colors.fill(DVec4::new(0.5, 0.25, 0.0, 1.0));
    drop(post);
    scene
}

fn parent(scene: &Scene, name: &str) -> Option<String> {
    let node = scene.node(scene.find(name).unwrap()).unwrap();
    let parent = node.parent();
    parent.map(|id| scene.node(id).unwrap().name().to_owned())
}

/// What a format with a hierarchy and polygons has to keep.
fn assert_keeps_everything(scene: &Scene, files: &[OutputFile]) {
    let (copy, imported) = read(files).unwrap();
    assert!(imported.warnings.is_empty(), "{:?}", imported.warnings);
    assert_eq!(imported.roots.len(), 1);
    assert_same_shape(scene, &copy);
    for name in ["crate", "post", "post2"] {
        assert_eq!(parent(scene, name), parent(&copy, name));
        let [a, b] = [scene, &copy].map(|scene| mesh(scene, name));
        assert_eq!(a.vert_count(), b.vert_count());
        assert_eq!(a.face_count(), b.face_count());
        let [a, b] = [a, b].map(|mesh| {
            let tags = mesh.tag_counts(Element::Face).into_iter();
            let tags = tags.filter(|(tag, _)| tag.starts_with("mat."));
            tags.map(|(tag, count)| (tag.to_owned(), count))
                .collect::<Vec<_>>()
        });
        assert_eq!(a.len(), b.len(), "{a:?} {b:?}");
        assert!(a.iter().all(|tag| b.contains(tag)), "{a:?} {b:?}");
        // The calculated normals were not stored
        let layers = mesh(&copy, name).attrs(Domain::Corner);
        assert!(layers.get::<DVec3>(attr::NORMAL).is_none());
    }
    let color = |scene: &Scene| {
        let mesh = mesh(scene, "post");
        let h = mesh
            .face_halves(mesh.faces().next().unwrap())
            .next()
            .unwrap();
        mesh.attrs(Domain::Corner)
            .get::<DVec4>(attr::COLOR)
            .unwrap()[h.index()]
    };
    assert!(color(scene).distance(color(&copy)) < 1e-6);
    // The texture coordinate of each corner stays at its point
    let corners = |scene: &Scene| {
        let mesh = mesh(scene, "crate");
        let uvs = mesh.attrs(Domain::Corner).get::<DVec2>(attr::UV0).unwrap();
        let halves = mesh.faces().flat_map(|f| mesh.face_halves(f));
        let corners = halves.map(|h| (mesh.point(mesh.start(h)), uvs[h.index()]));
        corners.collect::<Vec<_>>()
    };
    let copies = corners(&copy);
    for (point, uv) in corners(scene) {
        let mut same = copies
            .iter()
            .filter(|(other, _)| point.distance(*other) < 1e-6);
        assert!(
            same.any(|(_, other)| uv.distance(*other) < 1e-6),
            "{point} {uv}"
        );
    }
}

#[test]
fn fbx_keeps_everything() {
    let scene = rich_sample();
    let files = write(&scene, "a.fbx");
    assert_keeps_everything(&scene, &files);
    let (copy, _) = read(&files).unwrap();
    // Also the parts of a transform with a mirrored scale
    for name in ["crate", "post", "post2"] {
        let [a, b] = [&scene, &copy].map(|scene| {
            let node = scene.node(scene.find(name).unwrap()).unwrap();
            node.transform()
        });
        assert!(a.translation.distance(b.translation) < 1e-9);
        assert!(a.scale.distance(b.scale) < 1e-9, "{} {}", a.scale, b.scale);
        assert!(a.rotation.angle_between(b.rotation) < 1e-6);
    }
    // The same file every time
    assert_eq!(files, write(&scene, "a.fbx"));
    let (copy, _) = read(&write(&sample(), "a.fbx")).unwrap();
    assert!(Arc::ptr_eq(mesh(&copy, "post"), mesh(&copy, "post2")));
}

#[test]
fn fbx_keeps_groups_and_custom_normals() {
    let mut scene = Scene::new();
    let group = scene.add("group", None).unwrap();
    let mut plane = primitives::grid(DVec2::ONE, [1, 1]).unwrap();
    let tilted = dvec3(0.0, 1.0, 1.0).normalize();
    let normals = plane.attrs_mut(Domain::Corner).ensure(attr::NORMAL);
    normals.unwrap().fill(tilted);
    let plane = scene.add("plane", Some(Arc::new(plane))).unwrap();
    scene.set_parent(plane, Some(group)).unwrap();
    let (copy, _) = read(&write(&scene, "a.fbx")).unwrap();
    assert_eq!(names(&copy), ["group", "plane"]);
    assert_eq!(parent(&copy, "plane").as_deref(), Some("group"));
    let plane = mesh(&copy, "plane");
    let normals = plane
        .attrs(Domain::Corner)
        .get::<DVec3>(attr::NORMAL)
        .unwrap();
    let h = plane
        .face_halves(plane.faces().next().unwrap())
        .next()
        .unwrap();
    assert!(normals[h.index()].distance(tilted) < 1e-9);
}

#[test]
fn broken_fbx_files_are_refused() {
    for text in ["", "hello", "Kaydara FBX Binary  ", "v 0 0 0\nf 1 1 1"] {
        let error = read_text("a.fbx", text).unwrap_err().to_string();
        assert!(!error.is_empty());
    }
}

#[test]
fn usd_keeps_everything() {
    let scene = rich_sample();
    for name in ["a.usda", "a.usdc", "a.usd", "a.usdz"] {
        let files = write(&scene, name);
        assert_keeps_everything(&scene, &files);
        let start = match name {
            "a.usda" => "#usda 1.0",
            "a.usdz" => "PK",
            _ => "PXR-USDC",
        };
        assert!(files[0].bytes.starts_with(start.as_bytes()), "{name}");
        // The same file every time
        assert_eq!(files, write(&scene, name));
    }
    let (copy, _) = read(&write(&sample(), "a.usdc")).unwrap();
    assert!(Arc::ptr_eq(mesh(&copy, "post"), mesh(&copy, "post2")));
}

#[test]
fn usd_keeps_names_and_groups() {
    let mut scene = Scene::new();
    let cube = || Some(Arc::new(primitives::cuboid(DVec3::ONE, [1, 1, 1]).unwrap()));
    let group = scene.add("Größe 1", None).unwrap();
    for name in ["leg.1", "leg_1", "1"] {
        let leg = scene.add(name, cube()).unwrap();
        scene.set_parent(leg, Some(group)).unwrap();
    }
    scene.add("lid", cube()).unwrap();
    let files = write(&scene, "my table.usda");
    let text = String::from_utf8(files[0].bytes.clone()).unwrap();
    assert!(text.contains("defaultPrim = \"my_table\""), "{text}");
    let (copy, imported) = read(&files).unwrap();
    // Several objects are put into a group
    assert_eq!(copy.node(imported.roots[0]).unwrap().name(), "my table");
    for name in ["Größe 1", "leg.1", "leg_1", "1", "lid"] {
        let expected = parent(&scene, name).unwrap_or("my table".to_owned());
        assert_eq!(parent(&copy, name), Some(expected));
    }
}

/// A quad with the front towards +Z.
const USD_QUAD: &str = r#"
    int[] faceVertexCounts = [4]
    int[] faceVertexIndices = [0, 1, 2, 3]
    point3f[] points = [(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0)]
"#;

#[test]
fn usd_transforms_units_and_materials_are_read() {
    let text = format!(
        r#"#usda 1.0
(
    metersPerUnit = 0.01
    upAxis = "Z"
)
def Xform "arm" (
    prepend apiSchemas = ["MaterialBindingAPI"]
) {{
    double3 xformOp:translate = (100, 0, 200)
    double3 xformOp:translate:pivot = (0, 0, 50)
    float xformOp:rotateZ = 90
    matrix4d xformOp:transform = ((2, 0, 0, 0), (0, 2, 0, 0), (0, 0, 2, 0), (0, 0, 0, 1))
    uniform token[] xformOpOrder = ["xformOp:translate", "xformOp:translate:pivot", "xformOp:rotateZ", "xformOp:transform", "!invert!xformOp:translate:pivot"]
    rel material:binding = </steel>
    def Mesh "plate" {{
        uniform token orientation = "leftHanded"
        uniform token subdivisionScheme = "none"
        normal3f[] normals = [(0, 1, 1)] (interpolation = "uniform")
        color3f[] primvars:displayColor = [(1, 0, 0)]
        {USD_QUAD}
    }}
    def Mesh "low" {{ uniform token purpose = "proxy" }}
    def Cube "block" {{}}
    def Camera "camera" {{}}
}}
def Material "steel" {{}}
"#
    );
    let (scene, imported) = read_text("a.usda", &text).unwrap();
    assert_eq!(names(&scene), ["arm", "plate"]);
    let left_out = "not imported: 1 basic shapes, 1 cameras, 1 helpers";
    assert_eq!(imported.warnings, [left_out]);
    let plate = mesh(&scene, "plate");
    assert_eq!(plate.tag_counts(Element::Face), [("mat.steel", 1)]);
    let layers = plate.attrs(Domain::Corner);
    assert!(layers.get::<DVec4>(attr::COLOR).is_none());
    let h = plate
        .face_halves(plate.faces().next().unwrap())
        .next()
        .unwrap();
    let normal = layers.get::<DVec3>(attr::NORMAL).unwrap()[h.index()];
    assert!(
        normal.distance(dvec3(0.0, 1.0, -1.0).normalize()) < 1e-6,
        "{normal}"
    );
    let normal = plate.face_normal(plate.faces().next().unwrap());
    assert!(normal.distance(DVec3::NEG_Y) < 1e-9, "{normal}");

    // In the file, the corner (1, 1, 0) is doubled and turned around the pivot
    let world = scene.world(scene.find("plate").unwrap()).unwrap();
    let corner = world.transform_point3(dvec3(0.01, 0.0, -0.01));
    let expected = dvec3(100.0 - 2.0, 2.0, 200.0 + 50.0 - 100.0);
    let expected = dvec3(expected.x, expected.z, -expected.y) * 0.01;
    assert!(corner.distance(expected) < 1e-9, "{corner} {expected}");
}

#[test]
fn usd_instances_share_a_mesh() {
    let text = format!(
        r#"#usda 1.0
class "tree" {{ def Mesh "crown" {{ {USD_QUAD} }} }}
def Xform "a" ( instanceable = true
    references = </tree> ) {{}}
def Xform "b" ( instanceable = true
    references = </tree> ) {{ double3 xformOp:translate = (3, 0, 0)
    uniform token[] xformOpOrder = ["xformOp:translate"] }}
"#
    );
    let (scene, _) = read_text("a.usda", &text).unwrap();
    assert_eq!(names(&scene), ["a", "crown", "b", "crown_2"]);
    assert!(Arc::ptr_eq(mesh(&scene, "crown"), mesh(&scene, "crown_2")));
}

#[test]
fn usd_files_can_refer_to_others() {
    let files = |parts: &str| {
        let wheel = format!("#usda 1.0\n(defaultPrim = \"w\")\ndef Mesh \"w\" {{ {USD_QUAD} }}");
        let axle = r#"#usda 1.0
(defaultPrim = "axle")
def Xform "axle" {
    def "left" ( references = @./wheel.usda@ ) {}
    def "right" ( references = @../parts/wheel.usda@ ) {}
}"#;
        let car = format!(
            "#usda 1.0\ndef Xform \"car\" {{ def \"axle\" (payload = @{parts}/axle.usda@) {{}} }}"
        );
        let files = [
            ("car.usda", &car[..]),
            ("parts/axle.usda", axle),
            ("parts/wheel.usda", &wheel),
        ];
        files.map(|(name, text)| OutputFile {
            name: name.to_owned(),
            bytes: text.as_bytes().to_vec(),
        })
    };
    let open = |files: &[OutputFile]| {
        let mut scene = Scene::new();
        let mut read = |name: &str| {
            let file = files.iter().find(|file| file.name == name);
            let missing = || IoError::new(format!("there is no file '{name}'"));
            file.map(|file| file.bytes.clone()).ok_or_else(missing)
        };
        let imported = import(
            &mut scene,
            Format::Usda,
            Layout::default(),
            "x",
            &files[0].bytes,
            &mut read,
        )
        .unwrap();
        (scene, imported.warnings)
    };
    let (scene, warnings) = open(&files("parts"));
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(names(&scene), ["car", "axle", "left", "right"]);
    assert!(Arc::ptr_eq(mesh(&scene, "left"), mesh(&scene, "right")));

    let (scene, warnings) = open(&files("../secret"));
    assert_eq!(names(&scene), ["car"]);
    assert_eq!(warnings, ["there is no file '../secret/axle.usda'"]);
}

#[test]
fn broken_usd_files_are_refused() {
    let mesh = |lines: &str| format!("#usda 1.0\ndef Mesh \"m\" {{\n{lines}\n}}");
    let points = "point3f[] points = [(0, 0, 0), (1, 0, 0), (1, 1, 0)]";
    let missing =
        format!("{points}\nint[] faceVertexCounts = [3]\nint[] faceVertexIndices = [0, 1, 7]");
    let count =
        format!("{points}\nint[] faceVertexCounts = [4]\nint[] faceVertexIndices = [0, 1, 2]");
    for text in [
        "hello",
        "#usda 1.0\ndef Mesh {",
        "PXR-USDC",
        "PK",
        &mesh(&missing),
        &mesh(&count),
    ] {
        let error = read_text("a.usda", text).unwrap_err().to_string();
        assert!(!error.is_empty());
    }
    let deep = |depth| "def Xform \"a\" {".repeat(depth) + &"}".repeat(depth);
    assert!(read_text("a.usda", &format!("#usda 1.0\n{}", deep(100))).is_ok());
    assert!(read_text("a.usda", &format!("#usda 1.0\n{}", deep(100_000))).is_err());
}

#[test]
fn dae_keeps_everything() {
    let scene = rich_sample();
    let files = write(&scene, "a.dae");
    assert_keeps_everything(&scene, &files);
    assert_eq!(files, write(&scene, "a.dae"));
    let (copy, _) = read(&write(&sample(), "a.dae")).unwrap();
    assert!(Arc::ptr_eq(mesh(&copy, "post"), mesh(&copy, "post2")));
}

/// A square in the plane of X and Y as two lists of faces, and a scene with these nodes.
fn dae(nodes: &str) -> String {
    format!(
        r##"<?xml version="1.0"?>
<COLLADA xmlns="http://www.collada.org/2005/11/COLLADASchema" version="1.4.1">
<asset><unit name="inch" meter="0.0254"/><up_axis>Z_UP</up_axis></asset>
<library_materials><material id="m1" name="red &amp; blue"/></library_materials>
<library_geometries><geometry id="g" name="square"><mesh>
  <source id="p"><float_array id="pa" count="12">0 0 0 1 0 0 1 1 0 0 1 0</float_array>
    <technique_common><accessor source="#pa" count="4" stride="3">
    <param name="X" type="float"/><param name="Y" type="float"/><param name="Z" type="float"/>
    </accessor></technique_common></source>
  <vertices id="v"><input semantic="POSITION" source="#p"/></vertices>
  <triangles count="1" material="paint"><input semantic="VERTEX" source="#v" offset="0"/>
    <p>0 1 2</p></triangles>
  <polygons count="1" material="other"><input semantic="VERTEX" source="#v" offset="0"/>
    <p>0 2 3</p></polygons>
</mesh></geometry></library_geometries>
<library_nodes><node id="wheel" name="wheel"><instance_geometry url="#g"/></node></library_nodes>
<library_visual_scenes><visual_scene id="s">{nodes}</visual_scene></library_visual_scenes>
<scene><instance_visual_scene url="#s"/></scene>
</COLLADA>"##
    )
}

#[test]
fn dae_nodes_materials_and_units_are_read() {
    let text = dae(r##"
<node name="arm"><matrix>1 0 0 10  0 1 0 0  0 0 1 5  0 0 0 1</matrix>
  <rotate>0 0 1 90</rotate>
  <instance_geometry url="#g"><bind_material><technique_common>
    <instance_material symbol="paint" target="#m1"/></technique_common></bind_material>
  </instance_geometry>
  <instance_node url="#wheel"/><instance_node url="#wheel"/>
  <node name="bone" type="JOINT"/>
  <node name="eye"><instance_camera url="#c"/></node>
</node>"##);
    let (scene, imported) = read_text("a.dae", &text).unwrap();
    assert_eq!(names(&scene), ["arm", "wheel", "wheel_2", "eye"]);
    assert_eq!(imported.warnings, ["not imported: 1 cameras, 1 skeletons"]);
    let arm = mesh(&scene, "arm");
    let tags = arm.tag_counts(Element::Face);
    assert_eq!(tags.len(), 2);
    assert!(
        tags.iter()
            .all(|(tag, count)| tag.starts_with("mat.") && *count == 1)
    );
    assert!(Arc::ptr_eq(mesh(&scene, "wheel"), mesh(&scene, "wheel_2")));
    // The corner (1, 0, 0) is turned to (0, 1, 0) and moved by (10, 0, 5) inches with Z up
    let world = scene.world(scene.find("arm").unwrap()).unwrap();
    let corner = world.transform_point3(dvec3(0.0254, 0.0, 0.0));
    let expected = dvec3(10.0, 5.0, -1.0) * 0.0254;
    assert!(corner.distance(expected) < 1e-9, "{corner} {expected}");
}

#[test]
fn broken_dae_files_are_refused() {
    let square = r##"<node><instance_geometry url="#g"/></node>"##;
    let good = dae(square);
    assert!(read_text("a.dae", &good).is_ok());
    let endless = good.replace(
        r#"name="wheel">"#,
        r##"name="wheel"><instance_node url="#wheel"/>"##,
    );
    for text in [
        "",
        "hello",
        "<html></html>",
        "<COLLADA></COLLADA>",
        "<COLLADA>",
        &good.replace("<p>0 1 2</p>", "<p>0 1 9</p>"),
        &good.replace("<p>0 1 2</p>", "<p>0 1 x</p>"),
        &good
            .replace("#pa", "#p")
            .replace("<float_array id", "<other id"),
        &endless.replace(square, r##"<node><instance_node url="#wheel"/></node>"##),
        &dae(&format!(
            "{}{}",
            "<node>".repeat(100_000),
            "</node>".repeat(100_000)
        )),
    ] {
        let error = read_text("a.dae", text).unwrap_err().to_string();
        assert!(!error.is_empty());
    }
}

#[test]
fn gltf_and_obj_keep_materials() {
    let scene = rich_sample();
    let counts = |scene: &Scene| {
        let tags = mesh(scene, "post").tag_counts(Element::Face).into_iter();
        let tags = tags.filter(|(tag, _)| tag.starts_with("mat."));
        tags.map(|(tag, _)| tag.to_owned()).collect::<Vec<_>>()
    };
    let gltf = write(&scene, "a.gltf");
    let json: serde_json::Value = serde_json::from_slice(&gltf[0].bytes).unwrap();
    assert_eq!(json["materials"].as_array().unwrap().len(), 2);
    let (copy, imported) = read(&gltf).unwrap();
    assert!(imported.warnings.is_empty(), "{:?}", imported.warnings);
    assert_eq!(counts(&copy).len(), 2);
    // The parts of a mesh are joined again
    assert!(mesh(&copy, "post").is_closed());

    let obj = write(&scene, "my post.obj");
    assert_eq!(obj[1].name, "my post.mtl");
    let text = String::from_utf8_lossy(&obj[0].bytes);
    assert!(text.contains("\nmtllib my post.mtl\n"), "{text}");
    // A material counts until the next one, and it is no group
    assert!(text.contains("\nusemtl default\n"), "{text}");
    assert!(!text.contains("mat."), "{text}");
    let library = String::from_utf8_lossy(&obj[1].bytes);
    assert_eq!(library.matches("newmtl ").count(), 3);
    let (copy, _) = read(&obj).unwrap();
    assert_eq!(counts(&copy).len(), 2);
}

/// What the objects have, in the words of the warnings.
fn contents(scene: &Scene) -> Vec<&'static str> {
    let meshes = || scene.iter().filter_map(|(_, node)| node.mesh());
    let has_layer = |name: &str| {
        let mut layers = meshes().flat_map(|mesh| mesh.attrs(Domain::Corner).iter());
        layers.any(|(layer, _)| layer == name)
    };
    let mut tags = meshes().flat_map(|mesh| mesh.tag_counts(Element::Face));
    let below = scene.iter().filter(|(_, node)| node.parent().is_some());
    let contents = [
        (meshes().count() == 3, "separate objects"),
        (below.count() > 0, "the hierarchy"),
        (tags.any(|(tag, _)| tag.starts_with("mat.")), "materials"),
        (has_layer(attr::UV0), "texture coordinates"),
        (has_layer(attr::NORMAL), "custom normals"),
        (has_layer(attr::COLOR), "colours"),
    ];
    let contents = contents.into_iter().filter(|(has, _)| *has);
    contents.map(|(_, what)| what).collect()
}

/// Writes a scene that has everything in each format and reads it again. What is missing then
/// is what the format must warn about.
#[test]
fn formats_tell_what_they_cannot_store() {
    let mut scene = rich_sample();
    let id = scene.find("crate").unwrap();
    let mut crate_ = scene.mesh_mut(id).unwrap();
    let normals = crate_.attrs_mut(Domain::Corner).ensure(attr::NORMAL);
    normals.unwrap().fill(dvec3(0.0, 0.6, 0.8));
    drop(crate_);
    let all = contents(&scene);
    assert_eq!(all.len(), 6);

    let names = [
        "a.glb", "a.gltf", "a.obj", "a.fbx", "a.usd", "a.usda", "a.usdc", "a.usdz", "a.dae",
        "a.stl", "a.ply", "a.3mf",
    ];
    for name in names {
        let format = Format::of(Path::new(name)).unwrap();
        let roots = scene.children(None);
        let exported = export(&scene, &roots, format, Layout::default(), name).unwrap();
        let (copy, imported) = read(&exported.files).unwrap();
        assert!(imported.warnings.is_empty(), "{name}: {imported:?}");
        assert_same_whole(&scene, &copy, 1e-4);

        let kept = contents(&copy);
        let mut lost = all.clone();
        lost.retain(|what| !kept.contains(what));
        // One object has no hierarchy anyway
        if lost.contains(&"separate objects") {
            lost.retain(|what| *what != "the hierarchy");
        }
        let expected = match lost.is_empty() {
            true => Vec::new(),
            false => vec![format!("the format cannot store {}", lost.join(", "))],
        };
        assert_eq!(exported.warnings, expected, "{name}");
    }
}

#[test]
fn only_what_is_there_can_be_lost() {
    let mut scene = Scene::new();
    let cube = primitives::cuboid(DVec3::ONE, [1; 3]).unwrap();
    let id = scene.add("cube", Some(Arc::new(cube))).unwrap();
    let warnings = |scene: &Scene| {
        let roots = scene.children(None);
        let exported = export(scene, &roots, Format::Stl, Layout::default(), "a.stl");
        exported.unwrap().warnings
    };
    assert!(warnings(&scene).is_empty());
    let mut cube = scene.mesh_mut(id).unwrap();
    let creases = cube.attrs_mut(Domain::Edge).ensure::<f64>(attr::CREASE);
    creases.unwrap().fill(1.0);
    drop(cube);
    assert_eq!(
        warnings(&scene),
        ["the format cannot store creases for a subdivision"]
    );
}

const APPS: [App; 5] = [App::Blender, App::Maya, App::Unity, App::Godot, App::Unreal];

fn for_app(app: App) -> Layout {
    Layout {
        app: Some(app),
        ..Layout::default()
    }
}

#[test]
fn files_for_a_program_can_be_read_again() {
    let scene = rich_sample();
    let names = [
        "a.obj", "a.fbx", "a.usda", "a.usdc", "a.dae", "a.stl", "a.ply", "a.glb", "a.3mf",
    ];
    for name in names {
        for app in APPS {
            let layout = for_app(app);
            let files = write_for(layout, &scene, name);
            let (copy, _) = read_from(layout, &files).unwrap();
            assert_same_whole(&scene, &copy, 1e-4);
        }
    }
}

#[test]
fn obj_has_one_group_per_object_for_programs() {
    let mut scene = sample();
    let post = scene.find("post").unwrap();
    scene.rename(post, "my post").unwrap();
    let files = write_for(for_app(App::Unreal), &scene, "a.obj");
    let text = String::from_utf8(files[0].bytes.clone()).unwrap();
    assert!(text.starts_with("# ClAI, centimetres, Z up\n"), "{text}");
    let groups: Vec<&str> = text.lines().filter(|line| line.starts_with("g ")).collect();
    assert_eq!(groups, ["g crate", "g my_post", "g post2"]);
    // They are not read as tags
    let (copy, _) = read_from(for_app(App::Unreal), &files).unwrap();
    assert!(mesh(&copy, "my post").tag_counts(Element::Face).is_empty());
}

#[test]
fn programs_get_their_axes_and_units() {
    // Half a metre to the right, two up and three to the front
    let mut scene = Scene::new();
    let mut point = primitives::cuboid(DVec3::splat(0.1), [1; 3]).unwrap();
    point.transform(&DAffine3::from_translation(dvec3(0.5, 2.0, 3.0)));
    scene.add("point", Some(Arc::new(point))).unwrap();
    // Read as if the file had the coordinates of ClAI
    let plain = Layout {
        up: Some(Up::Y),
        unit: Some(1.0),
        ..Layout::default()
    };
    for (app, name, expected) in [
        (App::Blender, "a.obj", dvec3(0.5, 2.0, 3.0)),
        (App::Blender, "a.stl", dvec3(0.5, -3.0, 2.0)),
        (App::Blender, "a.fbx", dvec3(0.5, -3.0, 2.0)),
        (App::Maya, "a.obj", dvec3(50.0, 200.0, 300.0)),
        (App::Maya, "a.usda", dvec3(50.0, 200.0, 300.0)),
        (App::Unity, "a.fbx", dvec3(0.5, 2.0, 3.0)),
        (App::Godot, "a.dae", dvec3(0.5, 2.0, 3.0)),
        (App::Unreal, "a.obj", dvec3(300.0, 50.0, 200.0)),
        (App::Unreal, "a.fbx", dvec3(300.0, 50.0, 200.0)),
        (App::Unreal, "a.usda", dvec3(300.0, 50.0, 200.0)),
    ] {
        let files = write_for(for_app(app), &scene, name);
        let (copy, _) = read_from(plain, &files).unwrap();
        let center = joined(&copy).bounds().unwrap();
        let center = (center.min + center.max) * 0.5;
        assert!(center.distance(expected) < 1e-4, "{app:?} {name}: {center}");
    }
}

#[test]
fn formats_are_known_by_extension() {
    assert_eq!(Format::of(Path::new("a/b.GLB")), Ok(Format::Glb));
    let error = Format::of(Path::new("a.blend")).unwrap_err().to_string();
    assert_eq!(
        error,
        "'a.blend' has no supported extension: .glb, .gltf, .obj, .fbx, .usd, .usda, .usdc, .usdz, .dae, .stl, .ply, .3mf"
    );
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 1000,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// Damaged files give an error or a valid scene, but never a crash.
    #[test]
    fn damaged_files_do_not_crash(
        name in prop::sample::select(vec!["a.glb", "a.gltf", "a.obj", "a.stl", "a.ply", "a.3mf", "a.fbx", "a.usda", "a.usdc", "a.dae"]),
        changes in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..6),
        digits in any::<bool>(),
        cut in prop::option::of(any::<prop::sample::Index>()),
    ) {
        let mut files = write(&sample(), name);
        // Changes to compressed data would only test the checksums of the archive
        let mut model = if name == "a.3mf" { model_of(&files).into_bytes() } else { Vec::new() };
        let bytes = if name == "a.3mf" { &mut model } else { &mut files[0].bytes };
        for (index, value) in changes {
            let places: Vec<usize> = (0..bytes.len())
                .filter(|&i| !digits || bytes[i].is_ascii_digit())
                .collect();
            let place = places[index.index(places.len())];
            // Other numbers reach deeper into the reader than broken syntax
            bytes[place] = if digits { b'0' + value % 10 } else { value };
        }
        if let Some(cut) = cut {
            bytes.truncate(cut.index(bytes.len()));
        }
        if name == "a.3mf" {
            files = threemf(&String::from_utf8_lossy(&model));
        }
        let mut scene = Scene::new();
        let format = Format::of(Path::new(name)).unwrap();
        let data = files.get(1).map(|file| file.bytes.clone());
        let mut others = |_: &str| Ok(data.clone().unwrap_or_default());
        if import(&mut scene, format, Layout::default(), "x", &files[0].bytes, &mut others).is_ok() {
            for (id, node) in scene.iter() {
                if node.mesh().is_some() {
                    prop_assert_eq!(scene.mesh(id).unwrap().validate(), Ok(()));
                }
            }
        }
    }
}
