//! Tests of the project format through the public interface.

use clai_io::project::{open, save};
use clai_mesh::attr::{COLOR, UV0};
use clai_mesh::glam::{DQuat, DVec2, DVec4, dvec2, dvec3};
use clai_mesh::{Domain, Element, primitives};
use clai_scene::{Scene, Transform};
use proptest::prelude::*;
use std::io::{Cursor, Read, Write};
use std::sync::Arc;
use zip::write::SimpleFileOptions;

/// Two objects that share a mesh below a turned group, created before its parent.
fn sample() -> Scene {
    let mut scene = Scene::new();
    let mut mesh = primitives::cylinder(0.1, 1.0 / 3.0, 12, 1, true).unwrap();
    let top = mesh.select(Element::Face, &"top".parse().unwrap());
    mesh.add_tag(&top, "lid").unwrap();
    let uvs = mesh.attrs_mut(Domain::Corner).ensure::<DVec2>(UV0);
    uvs.unwrap()[3] = dvec2(0.1, 0.7);
    let colors = mesh.attrs_mut(Domain::Corner).ensure::<DVec4>(COLOR);
    colors.unwrap()[5] = DVec4::splat(0.3);
    mesh.attrs_mut(Domain::Vert).ensure::<bool>("pin").unwrap()[2] = true;
    mesh.attrs_mut(Domain::Vert)
        .ensure::<[i32; 4]>("joints")
        .unwrap()[1] = [1, -2, 3, 4];
    let post = scene.add("post", Some(Arc::new(mesh))).unwrap();
    let copy = scene.duplicate(post, "Säule 2").unwrap();
    let group = scene.add("group", None).unwrap();
    let transform = Transform {
        translation: dvec3(0.1, 1e-7, 12345.678901234567),
        rotation: DQuat::from_rotation_y(0.3),
        scale: dvec3(1.0, -2.0, 1.0 / 3.0),
    };
    scene.set_transform(group, transform).unwrap();
    for child in [post, copy] {
        scene.attach(child, Some(group), transform).unwrap();
    }
    // An instance of the second one only
    scene.copy(&[copy], "instance", true).unwrap();
    scene
}

#[test]
fn a_project_keeps_everything() {
    let scene = sample();
    let bytes = save(&scene).unwrap();
    let copy = open(&bytes).unwrap();
    assert_eq!(copy.len(), scene.len());
    let parent = |scene: &Scene, node: &clai_scene::Node| {
        let parent = node
            .parent()
            .map(|p| scene.node(p).unwrap().name().to_owned());
        parent.unwrap_or_default()
    };
    for ((_, a), (_, b)) in scene.iter().zip(copy.iter()) {
        assert_eq!(a.name(), b.name());
        assert_eq!(a.transform(), b.transform());
        assert_eq!(parent(&scene, a), parent(&copy, b));
        let parts = |node: &clai_scene::Node| node.mesh().map(|mesh| mesh.to_parts());
        assert_eq!(parts(a), parts(b));
        assert!(parts(a).is_none_or(|parts| parts.surfaces.len() == 1));
    }
    let meshes: Vec<_> = copy.iter().filter_map(|(_, node)| node.mesh()).collect();
    assert!(Arc::ptr_eq(meshes[0], meshes[1]));
    let links: Vec<_> = copy.iter().map(|(_, node)| node.link().is_some()).collect();
    assert_eq!(links, [false, true, false, true]);
    // The same scene always gives the same file
    assert_eq!(save(&copy).unwrap(), bytes);
    assert!(open(&save(&Scene::new()).unwrap()).unwrap().is_empty());
}

/// Replaces the scene description of a project.
fn with_json(bytes: &[u8], edit: impl Fn(&str) -> String) -> Vec<u8> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut result = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).unwrap();
        let name = file.name().unwrap().into_owned();
        let mut content = Vec::new();
        file.read_to_end(&mut content).unwrap();
        if name == "scene.json" {
            content = edit(std::str::from_utf8(&content).unwrap()).into_bytes();
        }
        result
            .start_file(name, SimpleFileOptions::default())
            .unwrap();
        result.write_all(&content).unwrap();
    }
    result.finish().unwrap().into_inner()
}

#[test]
fn wrong_files_are_explained() {
    let error = |bytes: &[u8]| open(bytes).unwrap_err().to_string();
    assert_eq!(error(b"solid cube"), "this is not a ClAI project");
    let bytes = save(&sample()).unwrap();
    let replaced = |old: &str, new: &str| {
        with_json(&bytes, |json| {
            assert!(json.contains(old), "{old}: {json}");
            json.replacen(old, new, 1)
        })
    };
    let newer = replaced("\"version\":1", "\"version\":2");
    assert!(error(&newer).contains("newer version"));
    for (old, new) in [
        ("\"parent\":2", "\"parent\":9"),
        ("\"parent\":2", "\"parent\":0"),
        ("\"mesh\":0", "\"mesh\":7"),
        ("\"points\":24", "\"points\":25"),
        ("\"points\":24", "\"points\":99999999999999999"),
        ("\"name\":\"group\"", "\"name\":\"post\""),
        ("\"type\":\"vec2\"", "\"type\":\"vec9\""),
        ("\"faces\":[[0,12]]", "\"faces\":[[0,99]]"),
        ("\"faces\":[[0,12]]", "\"faces\":[[3,2],[0,2]]"),
        ("\"frame\":[0.1,", "\"frame\":[0.0,"),
        ("\"mesh\":0,\"link\":0", "\"link\":0"),
        ("\"nodes\"", "\"other\""),
    ] {
        assert!(open(&replaced(old, new)).is_err(), "{old} {new}");
    }
}

proptest! {
    #[test]
    fn damaged_files_do_not_crash(
        changes in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..8),
        length in any::<prop::sample::Index>(),
    ) {
        let bytes = save(&sample()).unwrap();
        let mut damaged = bytes.clone();
        for (index, value) in changes {
            let i = index.index(damaged.len());
            damaged[i] = value;
        }
        let _ = open(&damaged);
        let _ = open(&bytes[..length.index(bytes.len())]);
        // The checksums of the archive catch most of the changes above
        let changed = with_json(&bytes, |json| {
            let mut json = json.as_bytes().to_vec();
            let i = length.index(json.len());
            json[i] = b'0' + (damaged[0] ^ json[i]) % 10;
            String::from_utf8_lossy(&json).into_owned()
        });
        if let Ok(scene) = open(&changed) {
            for (_, node) in scene.iter() {
                if let Some(mesh) = node.mesh() {
                    mesh.validate().map_err(TestCaseError::fail)?;
                }
            }
        }
    }
}
