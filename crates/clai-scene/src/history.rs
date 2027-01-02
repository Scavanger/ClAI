//! Undo, redo and named checkpoints.

use crate::scene::Scene;
use clai_mesh::Mesh;
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::sync::Arc;

/// Older steps are forgotten.
const MAX_STEPS: usize = 100;
/// Memory for meshes that only earlier states use, in bytes.
const MAX_MEMORY: usize = 1 << 30;

/// The current scene and earlier states of it.
///
/// States share the meshes that did not change between them, so a step costs only as much
/// memory as the meshes it edited.
#[derive(Clone, Debug, Default)]
pub struct History {
    current: Scene,
    /// Oldest first.
    undo: VecDeque<Scene>,
    /// The next one last.
    redo: Vec<Scene>,
    checkpoints: BTreeMap<String, Scene>,
}

impl History {
    pub fn scene(&self) -> &Scene {
        &self.current
    }

    /// Replaces the current scene. This is one step that can be undone.
    pub fn commit(&mut self, scene: Scene) {
        self.redo.clear();
        let before = self.replace(scene);
        self.undo.push_back(before);
        self.forget_old_steps();
    }

    /// Goes back by up to this number of steps and returns how many there were.
    pub fn undo(&mut self, steps: usize) -> usize {
        for done in 0..steps {
            let Some(scene) = self.undo.pop_back() else {
                return done;
            };
            let undone = self.replace(scene);
            self.redo.push(undone);
        }
        steps
    }

    /// Repeats up to this number of undone steps and returns how many there were.
    pub fn redo(&mut self, steps: usize) -> usize {
        for done in 0..steps {
            let Some(scene) = self.redo.pop() else {
                return done;
            };
            let before = self.replace(scene);
            self.undo.push_back(before);
        }
        steps
    }

    /// How many steps can be undone and repeated.
    pub fn steps(&self) -> (usize, usize) {
        (self.undo.len(), self.redo.len())
    }

    /// Remembers the current scene. An earlier checkpoint with this name is replaced.
    pub fn set_checkpoint(&mut self, name: &str) {
        let scene = self.current.clone();
        self.checkpoints.insert(name.to_owned(), scene);
    }

    /// Returns to a checkpoint, which is a step that can be undone. Returns whether it
    /// exists.
    pub fn restore(&mut self, name: &str) -> bool {
        let checkpoint = self.checkpoints.get(name).cloned();
        checkpoint.map(|scene| self.commit(scene)).is_some()
    }

    /// The scene as it was this number of steps ago.
    pub fn earlier(&self, steps: usize) -> Option<&Scene> {
        match steps {
            0 => Some(&self.current),
            _ => self.undo.get(self.undo.len().checked_sub(steps)?),
        }
    }

    /// The scene at a checkpoint.
    pub fn checkpoint(&self, name: &str) -> Option<&Scene> {
        self.checkpoints.get(name)
    }

    /// Names of all checkpoints in alphabetical order.
    pub fn checkpoints(&self) -> impl Iterator<Item = &str> {
        self.checkpoints.keys().map(String::as_str)
    }

    fn replace(&mut self, mut scene: Scene) -> Scene {
        // Otherwise a new object could get the id of one that was undone
        scene.skip_ids_of(&self.current);
        std::mem::replace(&mut self.current, scene)
    }

    fn forget_old_steps(&mut self) {
        let mut known: HashSet<*const Mesh> = HashSet::new();
        for scene in self.checkpoints.values().chain([&self.current]) {
            known.extend(scene.iter().filter_map(|(_, n)| n.mesh().map(Arc::as_ptr)));
        }
        let mut memory = 0;
        let newest_first = self.undo.iter().rev().take(MAX_STEPS);
        let kept = newest_first
            .take_while(|scene| {
                let meshes = scene.iter().filter_map(|(_, node)| node.mesh());
                let new = meshes.filter(|mesh| known.insert(Arc::as_ptr(mesh)));
                memory += new.map(|mesh| mesh.byte_size()).sum::<usize>();
                memory <= MAX_MEMORY
            })
            .count();
        // The last step can always be undone
        self.undo.drain(..self.undo.len() - kept.max(1));
    }
}
