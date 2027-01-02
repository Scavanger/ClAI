//! Nodes and their hierarchy.

use crate::transform::Transform;
use clai_mesh::glam::{DAffine3, DVec3};
use clai_mesh::{Bounds, Mesh, matches_pattern};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

/// Refers to a node. It is never reused, so it cannot refer to another node by accident
/// after its own one was removed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(u32);

/// An object or a group.
#[derive(Clone, Debug)]
pub struct Node {
    name: Arc<str>,
    parent: Option<NodeId>,
    transform: Transform,
    mesh: Option<Arc<Mesh>>,
    /// The same number for all instances of an object. There are always at least two of them.
    link: Option<u32>,
}

impl Node {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn parent(&self) -> Option<NodeId> {
        self.parent
    }

    /// Relative to the parent.
    pub fn transform(&self) -> Transform {
        self.transform
    }

    /// `None` for a group. Copies of a node share the mesh until one of them is edited.
    pub fn mesh(&self) -> Option<&Arc<Mesh>> {
        self.mesh.as_ref()
    }

    /// The number that this node has in common with the other instances of it. An edit of one of
    /// them changes the meshes of all.
    pub fn link(&self) -> Option<u32> {
        self.link
    }
}

/// The mesh of a node while it is edited. At the end, all instances of the node get it.
pub struct MeshMut<'a> {
    nodes: Vec<&'a mut Node>,
    mesh: Arc<Mesh>,
}

impl Deref for MeshMut<'_> {
    type Target = Mesh;

    fn deref(&self) -> &Mesh {
        &self.mesh
    }
}

impl DerefMut for MeshMut<'_> {
    /// Copies the mesh first if other nodes or snapshots share it.
    fn deref_mut(&mut self) -> &mut Mesh {
        Arc::make_mut(&mut self.mesh)
    }
}

impl Drop for MeshMut<'_> {
    fn drop(&mut self) {
        for node in &mut self.nodes {
            node.mesh = Some(self.mesh.clone());
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SceneError {
    #[error("the object was deleted")]
    Deleted,
    #[error("there is already an object named '{0}'")]
    NameTaken(String),
    #[error("'{0}' is not a valid name: it must not be empty or contain '*'")]
    InvalidName(String),
    #[error("'{0}' is a group without a mesh")]
    NoMesh(String),
    #[error("'{child}' cannot be placed below '{parent}', which is the object itself or below it")]
    Cycle { child: String, parent: String },
    #[error(
        "'{0}' would be skewed because an object above it is rotated and scaled unevenly, \
         apply the scale of that object first"
    )]
    Skewed(String),
    #[error("a scale must not be zero and all numbers must be finite")]
    InvalidTransform,
}

/// How a node differs between two scenes.
#[derive(Clone, Copy, Debug)]
pub enum Change<'a> {
    Added(&'a Node),
    Removed(&'a Node),
    Edited { before: &'a Node, after: &'a Node },
}

/// All objects of a model.
///
/// Meshes are shared between clones until they are edited, so a clone is a cheap snapshot
/// for undo and for scripts that fail halfway.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    /// Ascending ids are the order of creation.
    nodes: BTreeMap<NodeId, Node>,
    names: HashMap<Arc<str>, NodeId>,
    next: u32,
    next_link: u32,
}

impl Scene {
    pub fn new() -> Self {
        Self::default()
    }

    /// Never uses ids for new nodes that the other scene has used.
    pub(crate) fn skip_ids_of(&mut self, other: &Scene) {
        self.next = self.next.max(other.next);
    }

    /// Number of nodes.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// All nodes in the order of creation.
    pub fn iter(&self) -> impl Iterator<Item = (NodeId, &Node)> {
        self.nodes.iter().map(|(&id, node)| (id, node))
    }

    pub fn node(&self, id: NodeId) -> Result<&Node, SceneError> {
        self.nodes.get(&id).ok_or(SceneError::Deleted)
    }

    fn node_mut(&mut self, id: NodeId) -> Result<&mut Node, SceneError> {
        self.nodes.get_mut(&id).ok_or(SceneError::Deleted)
    }

    pub fn find(&self, name: &str) -> Option<NodeId> {
        self.names.get(name).copied()
    }

    /// Nodes whose name matches a pattern in which `*` stands for any characters.
    pub fn matching(&self, pattern: &str) -> Vec<NodeId> {
        let matches = |node: &Node| matches_pattern(pattern, &node.name);
        let nodes = self.iter().filter(|(_, node)| matches(node));
        nodes.map(|(id, _)| id).collect()
    }

    /// Adds an object, or a group if there is no mesh.
    pub fn add(&mut self, name: &str, mesh: Option<Arc<Mesh>>) -> Result<NodeId, SceneError> {
        self.insert(Node {
            name: name.into(),
            parent: None,
            transform: Transform::IDENTITY,
            mesh,
            link: None,
        })
    }

    fn insert(&mut self, node: Node) -> Result<NodeId, SceneError> {
        self.check_name(&node.name)?;
        let id = NodeId(self.next);
        self.next += 1;
        self.names.insert(node.name.clone(), id);
        self.nodes.insert(id, node);
        Ok(id)
    }

    fn check_name(&self, name: &str) -> Result<(), SceneError> {
        if name.trim().is_empty() || name.contains(|c: char| c == '*' || c.is_control()) {
            Err(SceneError::InvalidName(name.to_owned()))
        } else if self.names.contains_key(name) {
            Err(SceneError::NameTaken(name.to_owned()))
        } else {
            Ok(())
        }
    }

    /// The closest valid name that is still free. For names that come from files.
    pub fn free_name(&self, wanted: &str) -> String {
        let mut name: String = wanted
            .trim()
            .chars()
            .map(|c| if c == '*' || c.is_control() { '_' } else { c })
            .collect();
        if name.is_empty() {
            name.push_str("object");
        }
        if !self.names.contains_key(name.as_str()) {
            return name;
        }
        let numbered = (2..).map(|i| format!("{name}_{i}"));
        let mut free = numbered.filter(|n| !self.names.contains_key(n.as_str()));
        free.next().unwrap_or(name)
    }

    pub fn rename(&mut self, id: NodeId, name: &str) -> Result<(), SceneError> {
        let old = self.node(id)?.name.clone();
        if &*old == name {
            return Ok(());
        }
        self.check_name(name)?;
        let name: Arc<str> = name.into();
        self.names.remove(&old);
        self.names.insert(name.clone(), id);
        self.node_mut(id)?.name = name;
        Ok(())
    }

    /// Sets the transform relative to the parent.
    pub fn set_transform(&mut self, id: NodeId, transform: Transform) -> Result<(), SceneError> {
        if !transform.is_valid() {
            return Err(SceneError::InvalidTransform);
        }
        self.node_mut(id)?.transform = transform;
        Ok(())
    }

    /// From the coordinates of a node to those of the scene.
    pub fn world(&self, id: NodeId) -> Result<DAffine3, SceneError> {
        let mut node = self.node(id)?;
        let mut world = node.transform.to_affine();
        while let Some(parent) = node.parent {
            node = self.node(parent)?;
            world = node.transform.to_affine() * world;
        }
        Ok(world)
    }

    /// Gives a node a new place in the scene, whatever its parent is.
    pub fn set_world(&mut self, id: NodeId, world: &DAffine3) -> Result<(), SceneError> {
        let node = self.node(id)?;
        let above = match node.parent {
            Some(parent) => self.world(parent)?,
            None => DAffine3::IDENTITY,
        };
        let transform = Transform::from_affine(&(above.inverse() * *world))
            .ok_or_else(|| SceneError::Skewed(node.name.to_string()))?;
        self.set_transform(id, transform)
    }

    /// Moves a node by a distance in the scene, whatever its parent is.
    pub fn move_by(&mut self, id: NodeId, distance: DVec3) -> Result<(), SceneError> {
        let node = self.node(id)?;
        let mut transform = node.transform;
        let above = match node.parent {
            Some(parent) => self.world(parent)?,
            None => DAffine3::IDENTITY,
        };
        transform.translation += above.inverse().transform_vector3(distance);
        self.set_transform(id, transform)
    }

    /// Nodes directly below another one, or without a parent.
    pub fn children(&self, parent: Option<NodeId>) -> Vec<NodeId> {
        let nodes = self.iter().filter(|(_, node)| node.parent == parent);
        nodes.map(|(id, _)| id).collect()
    }

    /// A node and everything below it. Parents come before their children.
    pub fn subtree(&self, id: NodeId) -> Result<Vec<NodeId>, SceneError> {
        self.node(id)?;
        let mut children: HashMap<NodeId, Vec<NodeId>> = HashMap::new();
        for (child, node) in self.iter() {
            if let Some(parent) = node.parent {
                children.entry(parent).or_default().push(child);
            }
        }
        let mut found = vec![id];
        let mut next = 0;
        while next < found.len() {
            found.extend(children.remove(&found[next]).unwrap_or_default());
            next += 1;
        }
        Ok(found)
    }

    /// Changes the parent of a node without moving it in the scene.
    pub fn set_parent(&mut self, id: NodeId, parent: Option<NodeId>) -> Result<(), SceneError> {
        let node = self.node(id)?;
        self.check_parent(id, parent)?;
        if node.parent == parent {
            return Ok(());
        }
        let parent_world = match parent {
            Some(parent) => self.world(parent)?,
            None => DAffine3::IDENTITY,
        };
        let transform = Transform::from_affine(&(parent_world.inverse() * self.world(id)?))
            .ok_or_else(|| SceneError::Skewed(node.name.to_string()))?;
        self.attach(id, parent, transform)
    }

    /// Sets parent and transform relative to it at once. Unlike [`Scene::set_parent`] this
    /// also works below parents that skew the node.
    pub fn attach(
        &mut self,
        id: NodeId,
        parent: Option<NodeId>,
        transform: Transform,
    ) -> Result<(), SceneError> {
        self.check_parent(id, parent)?;
        self.set_transform(id, transform)?;
        self.node_mut(id)?.parent = parent;
        Ok(())
    }

    /// A node must not end up below itself.
    fn check_parent(&self, id: NodeId, parent: Option<NodeId>) -> Result<(), SceneError> {
        let mut above = parent;
        while let Some(ancestor) = above {
            let node = self.node(ancestor)?;
            if ancestor == id {
                return Err(SceneError::Cycle {
                    child: node.name.to_string(),
                    parent: self.node(parent.unwrap_or(id))?.name.to_string(),
                });
            }
            above = node.parent;
        }
        Ok(())
    }

    /// Copies a node with everything below it. The copy has the same parent and position.
    pub fn duplicate(&mut self, id: NodeId, name: &str) -> Result<NodeId, SceneError> {
        self.copy(&self.subtree(id)?, name, false)
    }

    /// Copies the nodes of a [`Scene::subtree`], which has to be found only once for many copies.
    /// Linked copies are instances of the originals. Other ones are independent of them, but what
    /// is linked within the subtree is also linked within the copy.
    pub fn copy(
        &mut self,
        subtree: &[NodeId],
        name: &str,
        is_linked: bool,
    ) -> Result<NodeId, SceneError> {
        self.check_name(name)?;
        let id = *subtree.first().ok_or(SceneError::Deleted)?;
        let old_name = self.node(id)?.name.clone();
        let mut links: HashMap<u32, Vec<NodeId>> = HashMap::new();
        let mut copies: HashMap<NodeId, NodeId> = HashMap::new();
        for &original in subtree {
            if is_linked && self.node(original)?.mesh.is_some() {
                self.ensure_link(original)?;
            }
            let mut node = self.node(original)?.clone();
            node.name = if original == id {
                name.into()
            } else {
                // car_wheel becomes car2_wheel, wheel becomes car2.wheel
                let wanted = match node.name.strip_prefix(&*old_name) {
                    Some(rest) => format!("{name}{rest}"),
                    None => format!("{name}.{}", node.name),
                };
                self.free_name(&wanted).into()
            };
            if let Some(copy) = node.parent.and_then(|parent| copies.get(&parent)) {
                node.parent = Some(*copy);
            }
            let link = if is_linked { None } else { node.link.take() };
            let copy = self.insert(node)?;
            if let Some(link) = link {
                links.entry(link).or_default().push(copy);
            }
            copies.insert(original, copy);
        }
        for nodes in links.values().filter(|nodes| nodes.len() > 1) {
            self.link(nodes)?;
        }
        Ok(copies[&id])
    }

    fn ensure_link(&mut self, id: NodeId) -> Result<u32, SceneError> {
        if let Some(link) = self.node(id)?.link {
            return Ok(link);
        }
        let link = self.next_link;
        self.next_link += 1;
        self.node_mut(id)?.link = Some(link);
        Ok(link)
    }

    /// Makes nodes instances of the first one, whose mesh all of them get.
    pub fn link(&mut self, nodes: &[NodeId]) -> Result<(), SceneError> {
        let [first, others @ ..] = nodes else {
            return Ok(());
        };
        let mesh = self.mesh(*first)?.clone();
        for &other in others {
            self.mesh(other)?;
            self.unlink(other)?;
            let link = self.ensure_link(*first)?;
            let node = self.node_mut(other)?;
            (node.link, node.mesh) = (Some(link), Some(mesh.clone()));
        }
        Ok(())
    }

    /// Makes a node independent of its other instances.
    pub fn unlink(&mut self, id: NodeId) -> Result<(), SceneError> {
        if let Some(link) = self.node_mut(id)?.link.take() {
            self.end_link(link);
        }
        Ok(())
    }

    /// The last instance that is left is an ordinary node again.
    fn end_link(&mut self, link: u32) {
        let mut nodes = self.nodes.values_mut().filter(|n| n.link == Some(link));
        if let (Some(last), None) = (nodes.next(), nodes.next()) {
            last.link = None;
        }
    }

    /// The other instances of a node, in the order of creation.
    pub fn instances(&self, id: NodeId) -> Result<Vec<NodeId>, SceneError> {
        let Some(link) = self.node(id)?.link else {
            return Ok(Vec::new());
        };
        let nodes = self.iter().filter(|(other, _)| *other != id);
        let nodes = nodes.filter(|(_, node)| node.link == Some(link));
        Ok(nodes.map(|(id, _)| id).collect())
    }

    /// Removes a node and everything below it. Returns the number of removed nodes.
    pub fn remove(&mut self, id: NodeId) -> Result<usize, SceneError> {
        let removed = self.subtree(id)?;
        let mut links = BTreeSet::new();
        for id in &removed {
            if let Some(node) = self.nodes.remove(id) {
                self.names.remove(&node.name);
                links.extend(node.link);
            }
        }
        for link in links {
            self.end_link(link);
        }
        Ok(removed.len())
    }

    pub fn mesh(&self, id: NodeId) -> Result<&Arc<Mesh>, SceneError> {
        let node = self.node(id)?;
        let mesh = node.mesh.as_ref();
        mesh.ok_or_else(|| SceneError::NoMesh(node.name.to_string()))
    }

    /// Gives a node and its other instances another mesh, or makes them groups.
    pub fn set_mesh(&mut self, id: NodeId, mesh: Option<Arc<Mesh>>) -> Result<(), SceneError> {
        let node = self.node_mut(id)?;
        node.mesh = mesh.clone();
        if let Some(link) = node.link {
            let nodes = self.nodes.values_mut();
            for node in nodes.filter(|node| node.link == Some(link)) {
                node.mesh = mesh.clone();
                if mesh.is_none() {
                    node.link = None;
                }
            }
        }
        Ok(())
    }

    /// The mesh for editing, which also changes the other instances of the node. Other nodes and
    /// snapshots that share the mesh keep it as it is.
    pub fn mesh_mut(&mut self, id: NodeId) -> Result<MeshMut<'_>, SceneError> {
        let mesh = self.mesh(id)?.clone();
        let mut nodes: Vec<&mut Node> = match self.node(id)?.link {
            None => self.nodes.get_mut(&id).into_iter().collect(),
            link => {
                let nodes = self.nodes.values_mut();
                nodes.filter(|node| node.link == link).collect()
            }
        };
        // They must not count as others that share the mesh
        nodes.iter_mut().for_each(|node| node.mesh = None);
        Ok(MeshMut { nodes, mesh })
    }

    /// Moves rotation and scale of a node into its mesh and the nodes below it. Nothing
    /// moves in the scene. An instance becomes independent of the others.
    pub fn apply_transform(&mut self, id: NodeId) -> Result<(), SceneError> {
        let transform = self.node(id)?.transform;
        let applied = Transform {
            translation: DVec3::ZERO,
            ..transform
        };
        if applied == Transform::IDENTITY {
            return Ok(());
        }
        let affine = applied.to_affine();
        let mut moved = Vec::new();
        for child in self.children(Some(id)) {
            let node = self.node(child)?;
            let transform = Transform::from_affine(&(affine * node.transform.to_affine()))
                .ok_or_else(|| SceneError::Skewed(node.name.to_string()))?;
            moved.push((child, transform));
        }
        if self.node(id)?.mesh.is_some() {
            self.unlink(id)?;
            self.mesh_mut(id)?.transform(&affine);
        }
        moved.push((
            id,
            Transform {
                translation: transform.translation,
                ..Transform::IDENTITY
            },
        ));
        for (id, transform) in moved {
            self.node_mut(id)?.transform = transform;
        }
        Ok(())
    }

    /// Moves the origin of a node to a point in the scene, while its mesh and the nodes below it stay
    /// where they are. An instance becomes independent of the others.
    pub fn move_origin(&mut self, id: NodeId, to: DVec3) -> Result<(), SceneError> {
        let offset = self.world(id)?.inverse().transform_point3(to);
        let mut transform = self.node(id)?.transform;
        transform.translation = transform.to_affine().transform_point3(offset);
        if offset == DVec3::ZERO {
            return Ok(());
        }
        self.set_transform(id, transform)?;
        for child in self.children(Some(id)) {
            self.node_mut(child)?.transform.translation -= offset;
        }
        if self.node(id)?.mesh.is_some() {
            self.unlink(id)?;
            let back = DAffine3::from_translation(-offset);
            self.mesh_mut(id)?.transform(&back);
        }
        Ok(())
    }

    /// Box around the meshes of some nodes in scene coordinates. `None` if they have none.
    pub fn bounds(
        &self,
        ids: impl IntoIterator<Item = NodeId>,
    ) -> Result<Option<Bounds>, SceneError> {
        let mut result: Option<Bounds> = None;
        for id in ids {
            let Some(mesh) = self.node(id)?.mesh.as_ref() else {
                continue;
            };
            let world = self.world(id)?;
            let points = mesh.verts().map(|v| world.transform_point3(mesh.point(v)));
            if let Some(bounds) = Bounds::of(points) {
                result = Some(result.map_or(bounds, |r| r.union(bounds)));
            }
        }
        Ok(result)
    }

    /// Compacts all meshes that have gaps. Nodes that share a mesh keep sharing it.
    pub fn compact(&mut self) {
        let mut compacted: HashMap<*const Mesh, Arc<Mesh>> = HashMap::new();
        // Keeps the old meshes alive, so that their addresses stay unique
        let mut old = Vec::new();
        for node in self.nodes.values_mut() {
            let Some(mesh) = node.mesh.as_mut().filter(|mesh| mesh.has_gaps()) else {
                continue;
            };
            let new = compacted.entry(Arc::as_ptr(mesh)).or_insert_with(|| {
                let mut copy = Mesh::clone(mesh);
                copy.compact();
                Arc::new(copy)
            });
            old.push(std::mem::replace(mesh, new.clone()));
        }
    }

    /// What is different from an earlier state, in the order of creation.
    pub fn changes_since<'a>(&'a self, before: &'a Scene) -> Vec<Change<'a>> {
        let removed = before
            .iter()
            .filter(|(id, _)| !self.nodes.contains_key(id))
            .map(|(_, node)| Change::Removed(node));
        let others = self.iter().filter_map(|(id, after)| {
            let Some(before) = before.nodes.get(&id) else {
                return Some(Change::Added(after));
            };
            let same_mesh = match (&before.mesh, &after.mesh) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (a, b) => a.is_none() && b.is_none(),
            };
            let same = same_mesh
                && before.name == after.name
                && before.parent == after.parent
                && before.transform == after.transform;
            (!same).then_some(Change::Edited { before, after })
        });
        removed.chain(others).collect()
    }
}
