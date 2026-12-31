//! Tests of the file formats through the public interface.

use clai_io::{Format, Imported, IoError, OutputFile, export, import};
use clai_mesh::glam::{DQuat, DVec2, DVec3, DVec4, dvec2, dvec3};
use clai_mesh::{Domain, Element, Mesh, attr, primitives};
use clai_scene::{NodeId, Scene, Transform};
use proptest::prelude::*;
use std::path::Path;
use std::sync::Arc;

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
    let format = Format::of(Path::new(name)).unwrap();
    export(scene, &scene.children(None), format, name).unwrap()
}

fn read(files: &[OutputFile]) -> Result<(Scene, Imported), IoError> {
    let mut scene = Scene::new();
    let format = Format::of(Path::new(&files[0].name)).unwrap();
    let mut others = |name: &str| {
        let file = files.iter().find(|file| file.name == name);
        Ok(file.expect("unknown file").bytes.clone())
    };
    let imported = import(&mut scene, format, "file", &files[0].bytes, &mut others)?;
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
    let files = export(&scene, &[post, post], Format::Glb, "post.glb").unwrap();
    let (copy, _) = read(&files).unwrap();
    assert_eq!(names(&copy), ["post"]);
    let center = |scene: &Scene| {
        let id = scene.find("post").unwrap();
        scene.bounds([id]).unwrap().unwrap().center()
    };
    assert!(center(&scene).distance(center(&copy)) < 1e-6);

    let empty = Scene::new();
    assert!(export(&empty, &[], Format::Glb, "a.glb").is_err());
    assert!(export(&empty, &[], Format::Obj, "a.obj").is_err());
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

/// One triangle with quantized points, embedded data and a required extension that only
/// concerns the looks.
const EMBEDDED: &str = r#"{
  "asset": {"version": "2.0"},
  "extensionsUsed": ["KHR_mesh_quantization", "KHR_texture_transform"],
  "extensionsRequired": ["KHR_mesh_quantization", "KHR_texture_transform"],
  "nodes": [{"mesh": 0}, {"mesh": 0, "scale": [0, 1, 1]}],
  "materials": [{"name": "red paint"}],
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
            "file_2: skewed or flat transform ignored",
            "not imported: 1 materials",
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

#[test]
fn formats_are_known_by_extension() {
    assert_eq!(Format::of(Path::new("a/b.GLB")), Ok(Format::Glb));
    let error = Format::of(Path::new("a.blend")).unwrap_err().to_string();
    assert_eq!(
        error,
        "'a.blend' has no supported extension: .glb, .gltf, .obj"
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
        name in prop::sample::select(vec!["a.glb", "a.gltf", "a.obj"]),
        changes in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..6),
        digits in any::<bool>(),
        cut in prop::option::of(any::<prop::sample::Index>()),
    ) {
        let mut files = write(&sample(), name);
        let bytes = &mut files[0].bytes;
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
        let mut scene = Scene::new();
        let format = Format::of(Path::new(name)).unwrap();
        let data = files.get(1).map(|file| file.bytes.clone());
        let mut others = |_: &str| Ok(data.clone().unwrap_or_default());
        if import(&mut scene, format, "x", &files[0].bytes, &mut others).is_ok() {
            for (id, node) in scene.iter() {
                if node.mesh().is_some() {
                    prop_assert_eq!(scene.mesh(id).unwrap().validate(), Ok(()));
                }
            }
        }
    }
}
