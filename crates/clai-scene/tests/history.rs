//! Tests of undo, redo and checkpoints.

use clai_mesh::glam::DVec3;
use clai_mesh::primitives;
use clai_scene::{Change, History, Scene};
use std::sync::Arc;

fn names(history: &History) -> Vec<&str> {
    history
        .scene()
        .iter()
        .map(|(_, node)| node.name())
        .collect()
}

fn add(history: &mut History, name: &str) {
    let mut scene = history.scene().clone();
    let cube = primitives::cuboid(DVec3::ONE, [1; 3]).unwrap();
    scene.add(name, Some(Arc::new(cube))).unwrap();
    history.commit(scene);
}

#[test]
fn steps_can_be_undone_and_repeated() {
    let mut history = History::default();
    for name in ["a", "b", "c"] {
        add(&mut history, name);
    }
    assert_eq!(history.undo(2), 2);
    assert_eq!(names(&history), ["a"]);
    assert_eq!(history.steps(), (1, 2));
    assert_eq!(history.redo(1), 1);
    assert_eq!(names(&history), ["a", "b"]);
    // A new step makes the undone ones unreachable
    add(&mut history, "d");
    assert_eq!(history.steps(), (3, 0));
    assert_eq!(history.redo(5), 0);
    assert_eq!(history.undo(10), 3);
    assert!(history.scene().is_empty());
}

#[test]
fn checkpoints_survive_undo() {
    let mut history = History::default();
    add(&mut history, "a");
    history.set_checkpoint("start");
    add(&mut history, "b");
    history.undo(2);
    assert!(history.restore("start"));
    assert_eq!(names(&history), ["a"]);
    assert!(!history.restore("other"));
    assert_eq!(history.checkpoints().collect::<Vec<_>>(), ["start"]);
    // Restoring is a step of its own
    history.undo(1);
    assert!(history.scene().is_empty());
}

#[test]
fn ids_of_undone_objects_are_not_used_again() {
    let mut history = History::default();
    add(&mut history, "a");
    let before = history.scene().clone();
    history.undo(1);
    add(&mut history, "b");
    let changes = history.scene().changes_since(&before);
    assert!(matches!(
        changes[..],
        [Change::Removed(_), Change::Added(_)]
    ));
}

#[test]
fn old_steps_are_forgotten() {
    let mut history = History::default();
    for _ in 0..150 {
        history.commit(Scene::new());
    }
    assert_eq!(history.steps(), (100, 0));
}
