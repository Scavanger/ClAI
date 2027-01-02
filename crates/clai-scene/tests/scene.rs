//! Tests of the scene through the public interface.

use clai_mesh::glam::{DAffine3, DQuat, DVec3, dvec3};
use clai_mesh::{Mesh, primitives};
use clai_scene::{Change, NodeId, Scene, SceneError, Transform};
use std::f64::consts::FRAC_PI_2;
use std::sync::Arc;

fn cube() -> Option<Arc<Mesh>> {
    Some(Arc::new(primitives::cuboid(DVec3::ONE, [1, 1, 1]).unwrap()))
}

fn at(x: f64, y: f64, z: f64) -> Transform {
    Transform {
        translation: dvec3(x, y, z),
        ..Transform::IDENTITY
    }
}

fn center(scene: &Scene, id: NodeId) -> DVec3 {
    scene.bounds([id]).unwrap().unwrap().center()
}

fn remove_face(scene: &mut Scene, id: NodeId) {
    let mut mesh = scene.mesh_mut(id).unwrap();
    let face = mesh.faces().next().unwrap();
    mesh.remove_faces([face]);
}

/// A car with two wheels, the second one below the first.
fn car() -> (Scene, [NodeId; 3]) {
    let mut scene = Scene::new();
    let car = scene.add("car", cube()).unwrap();
    let front = scene.add("car_front", cube()).unwrap();
    let hub = scene.add("hub", cube()).unwrap();
    scene.set_transform(front, at(2.0, 0.0, 0.0)).unwrap();
    scene.set_transform(hub, at(3.0, 0.0, 0.0)).unwrap();
    scene.set_parent(front, Some(car)).unwrap();
    scene.set_parent(hub, Some(front)).unwrap();
    (scene, [car, front, hub])
}

#[test]
fn names_are_unique() {
    let mut scene = Scene::new();
    let first = scene.add("crate", cube()).unwrap();
    let taken = SceneError::NameTaken("crate".to_owned());
    assert_eq!(scene.add("crate", None), Err(taken.clone()));
    assert!(matches!(
        scene.add(" ", None),
        Err(SceneError::InvalidName(_))
    ));
    assert!(matches!(
        scene.add("a*", None),
        Err(SceneError::InvalidName(_))
    ));

    let other = scene.add("lid", None).unwrap();
    assert_eq!(scene.rename(other, "crate"), Err(taken));
    scene.rename(first, "box").unwrap();
    assert_eq!(
        (scene.find("box"), scene.find("crate")),
        (Some(first), None)
    );
    assert_eq!(scene.free_name("lid"), "lid_2");
    assert_eq!(scene.free_name(" a*b\n"), "a_b");
    assert_eq!(scene.matching("*i*"), [other]);
}

#[test]
fn parenting_keeps_the_position_in_the_scene() {
    let (mut scene, [car, front, hub]) = car();
    assert_eq!(scene.node(hub).unwrap().transform(), at(1.0, 0.0, 0.0));
    let turned = Transform {
        translation: dvec3(0.0, 1.0, 0.0),
        rotation: DQuat::from_rotation_y(FRAC_PI_2),
        scale: DVec3::splat(2.0),
    };
    scene.set_transform(car, turned).unwrap();
    let expected = dvec3(0.0, 1.0, -6.0);
    assert!(center(&scene, hub).distance(expected) < 1e-12);

    scene.set_parent(hub, None).unwrap();
    assert!(center(&scene, hub).distance(expected) < 1e-12);
    assert_eq!(scene.children(None), [car, hub]);

    let error = scene.set_parent(car, Some(front)).unwrap_err();
    assert!(matches!(error, SceneError::Cycle { .. }), "{error}");
    assert!(scene.set_parent(car, Some(car)).is_err());
}

#[test]
fn nodes_can_be_moved_in_the_scene() {
    let (mut scene, [car, front, hub]) = car();
    let turned = Transform {
        translation: dvec3(0.0, 1.0, 0.0),
        rotation: DQuat::from_rotation_y(FRAC_PI_2),
        scale: DVec3::splat(2.0),
    };
    scene.set_transform(car, turned).unwrap();
    let before = center(&scene, hub);
    scene.move_by(front, dvec3(1.0, 2.0, 3.0)).unwrap();
    assert!(center(&scene, hub).distance(before + dvec3(1.0, 2.0, 3.0)) < 1e-12);

    let place = DAffine3::from_rotation_translation(DQuat::IDENTITY, dvec3(7.0, 8.0, 9.0));
    scene.set_world(hub, &place).unwrap();
    assert!(scene.world(hub).unwrap().abs_diff_eq(place, 1e-12));
    assert_eq!(scene.node(hub).unwrap().parent(), Some(front));
}

#[test]
fn skewed_transforms_are_refused() {
    let mut scene = Scene::new();
    let parent = scene.add("parent", cube()).unwrap();
    let child = scene.add("child", cube()).unwrap();
    let stretched = Transform {
        scale: dvec3(3.0, 1.0, 1.0),
        ..Transform::IDENTITY
    };
    let tilted = Transform {
        rotation: DQuat::from_rotation_z(0.5),
        ..Transform::IDENTITY
    };
    scene.set_transform(parent, stretched).unwrap();
    scene.set_transform(child, tilted).unwrap();
    let error = SceneError::Skewed("child".to_owned());
    assert_eq!(scene.set_parent(child, Some(parent)), Err(error));

    // With a given transform there is nothing to calculate
    let new = scene.add("new", cube()).unwrap();
    scene.attach(new, Some(parent), tilted).unwrap();
    assert_eq!(scene.node(new).unwrap().transform(), tilted);
    assert!(scene.attach(parent, Some(new), tilted).is_err());
    scene.remove(new).unwrap();

    // As the message suggests
    scene.apply_transform(parent).unwrap();
    scene.set_parent(child, Some(parent)).unwrap();
    let rotation = scene.node(child).unwrap().transform().rotation;
    assert!(rotation.abs_diff_eq(tilted.rotation, 1e-12));

    let flat = Transform {
        scale: dvec3(1.0, 0.0, 1.0),
        ..Transform::IDENTITY
    };
    assert_eq!(
        scene.set_transform(child, flat),
        Err(SceneError::InvalidTransform)
    );
}

#[test]
fn applying_a_transform_moves_nothing() {
    let (mut scene, [car, front, hub]) = car();
    let mirrored = Transform {
        translation: dvec3(0.0, 1.0, 0.0),
        rotation: DQuat::from_rotation_z(FRAC_PI_2),
        scale: dvec3(-2.0, 2.0, 2.0),
    };
    scene.set_transform(car, mirrored).unwrap();
    let before = [car, front, hub].map(|id| center(&scene, id));
    scene.apply_transform(car).unwrap();
    assert_eq!(scene.node(car).unwrap().transform(), at(0.0, 1.0, 0.0));
    for (id, before) in [car, front, hub].into_iter().zip(before) {
        assert!(center(&scene, id).distance(before) < 1e-12);
    }
    let mesh = scene.mesh(car).unwrap();
    mesh.validate().unwrap();
    assert!((mesh.volume() - 8.0).abs() < 1e-12);
}

#[test]
fn origins_can_be_moved() {
    let (mut scene, nodes) = car();
    let turned = Transform {
        translation: dvec3(0.0, 1.0, 0.0),
        rotation: DQuat::from_rotation_z(FRAC_PI_2),
        scale: dvec3(-2.0, 1.0, 3.0),
    };
    scene.set_transform(nodes[0], turned).unwrap();
    let centers = |scene: &Scene| nodes.map(|id| center(scene, id));
    let before = centers(&scene);
    for id in [nodes[0], nodes[1]] {
        let hinge = dvec3(0.5, -3.0, 0.25);
        scene.move_origin(id, hinge).unwrap();
        let origin = scene.world(id).unwrap().translation;
        assert!(origin.distance(hinge) < 1e-12);
        for (now, before) in centers(&scene).into_iter().zip(before) {
            assert!(now.distance(before) < 1e-12);
        }
    }
}

#[test]
fn copies_share_their_mesh_until_one_is_edited() {
    let (mut scene, [car, front, _]) = car();
    let copy = scene.duplicate(car, "van").unwrap();
    let names: Vec<&str> = scene.iter().map(|(_, node)| node.name()).collect();
    assert_eq!(
        names,
        ["car", "car_front", "hub", "van", "van_front", "van.hub"]
    );
    let copied_front = scene.find("van_front").unwrap();
    assert_eq!(scene.node(copied_front).unwrap().parent(), Some(copy));
    assert_eq!(center(&scene, copied_front), center(&scene, front));

    let shared = |scene: &Scene| Arc::ptr_eq(scene.mesh(car).unwrap(), scene.mesh(copy).unwrap());
    assert!(shared(&scene));
    let double = DAffine3::from_scale(DVec3::splat(2.0));
    scene.mesh_mut(copy).unwrap().transform(&double);
    assert!(!shared(&scene));
    assert!((scene.mesh(car).unwrap().volume() - 1.0).abs() < 1e-12);
}

#[test]
fn instances_are_edited_together() {
    let (mut scene, [car, front, hub]) = car();
    let nodes = scene.subtree(car).unwrap();
    let van = scene.copy(&nodes, "van", true).unwrap();
    let van_hub = scene.find("van.hub").unwrap();
    let faces = |scene: &Scene, ids: &[NodeId]| -> Vec<usize> {
        let count = |id: &NodeId| scene.mesh(*id).unwrap().face_count();
        ids.iter().map(count).collect()
    };
    assert_eq!(scene.instances(car).unwrap(), [van]);
    assert_eq!(scene.instances(hub).unwrap(), [van_hub]);

    // A snapshot keeps the old mesh, all instances share the new one
    let before = scene.clone();
    remove_face(&mut scene, van_hub);
    assert_eq!(faces(&scene, &[car, hub, van, van_hub]), [6, 5, 6, 5]);
    assert_eq!(faces(&before, &[hub, van_hub]), [6, 6]);
    assert!(Arc::ptr_eq(
        scene.mesh(hub).unwrap(),
        scene.mesh(van_hub).unwrap()
    ));
    // Without others that share it, a mesh is edited in its place
    drop(before);
    let address = Arc::as_ptr(scene.mesh(hub).unwrap());
    remove_face(&mut scene, hub);
    assert_eq!(Arc::as_ptr(scene.mesh(van_hub).unwrap()), address);

    // An ordinary copy is independent, but what was linked within it stays so
    let fleet = scene.add("fleet", None).unwrap();
    for id in [car, van] {
        scene.set_parent(id, Some(fleet)).unwrap();
    }
    scene.duplicate(fleet, "fleet2").unwrap();
    let copies = ["fleet2.car", "fleet2.van"].map(|name| scene.find(name).unwrap());
    assert_eq!(scene.instances(copies[0]).unwrap(), [copies[1]]);
    let single = scene.duplicate(car, "single").unwrap();
    assert_eq!(scene.instances(single).unwrap(), []);
    remove_face(&mut scene, copies[1]);
    assert_eq!(
        faces(&scene, &[car, van, copies[0], copies[1], single]),
        [6, 6, 5, 5, 6]
    );

    // Independent again, each in its own way
    let double = Transform {
        scale: DVec3::splat(2.0),
        ..Transform::IDENTITY
    };
    scene.set_transform(copies[0], double).unwrap();
    scene.apply_transform(copies[0]).unwrap();
    let volumes = copies.map(|id| scene.mesh(id).unwrap().bounds().unwrap().size().x);
    assert_eq!(volumes, [2.0, 1.0]);
    scene.remove(van).unwrap();
    for id in [car, front, hub, copies[0], copies[1]] {
        assert_eq!(scene.node(id).unwrap().link(), None);
    }
}

#[test]
fn all_instances_get_a_new_mesh() {
    let mut scene = Scene::new();
    let first = scene.add("lamp", cube()).unwrap();
    let copy = scene.duplicate(first, "copy").unwrap();
    let second = scene.copy(&[first], "lamp2", true).unwrap();
    let mesh = cube();
    scene.set_mesh(second, mesh.clone()).unwrap();
    for (id, is_new) in [(first, true), (second, true), (copy, false)] {
        let is_same = Arc::ptr_eq(scene.mesh(id).unwrap(), mesh.as_ref().unwrap());
        assert_eq!(is_same, is_new);
    }
    scene.set_mesh(first, None).unwrap();
    assert!(scene.mesh(second).is_err());
    assert_eq!(scene.node(second).unwrap().link(), None);
}

#[test]
fn removing_a_node_removes_everything_below() {
    let (mut scene, [car, front, hub]) = car();
    assert_eq!(scene.remove(front), Ok(2));
    assert_eq!(scene.node(hub).unwrap_err(), SceneError::Deleted);
    assert_eq!((scene.len(), scene.find("hub")), (1, None));
    // Ids are not reused
    let new = scene.add("hub", None).unwrap();
    assert_ne!(new, hub);
    assert_eq!(
        scene.mesh(new).unwrap_err(),
        SceneError::NoMesh("hub".to_owned())
    );
    assert_eq!(scene.children(None), [car, new]);
}

#[test]
fn snapshots_are_independent_and_comparable() {
    let (mut scene, [car, front, hub]) = car();
    let before = scene.clone();
    assert!(scene.changes_since(&before).is_empty());

    scene.set_transform(front, at(0.0, 5.0, 0.0)).unwrap();
    remove_face(&mut scene, car);
    scene.remove(hub).unwrap();
    scene.add("lamp", cube()).unwrap();

    let describe = |changes: Vec<Change>| -> Vec<String> {
        let line = |change: &Change| match change {
            Change::Added(node) => format!("+{}", node.name()),
            Change::Removed(node) => format!("-{}", node.name()),
            Change::Edited { before, after } => {
                let faces = [before, after].map(|n| n.mesh().unwrap().face_count());
                format!("{} {faces:?}", after.name())
            }
        };
        changes.iter().map(line).collect()
    };
    assert_eq!(
        describe(scene.changes_since(&before)),
        ["-hub", "car [6, 5]", "car_front [6, 6]", "+lamp"]
    );
    assert_eq!(before.mesh(car).unwrap().face_count(), 6);
    assert_eq!(center(&before, hub), dvec3(3.0, 0.0, 0.0));
}

#[test]
fn compacting_keeps_meshes_shared() {
    let (mut scene, [car, ..]) = car();
    remove_face(&mut scene, car);
    let copy = scene.duplicate(car, "van").unwrap();
    scene.compact();
    let [a, b] = [car, copy].map(|id| scene.mesh(id).unwrap());
    assert!(Arc::ptr_eq(a, b));
    assert!(!a.has_gaps());
}
