//! The coordinates of a file: where its axes point and how long one unit is.

use crate::IoError;
use clai_mesh::Mesh;
use clai_mesh::glam::{DAffine3, DMat3, DQuat, DVec3};
use clai_scene::{NodeId, Scene, Transform};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Space {
    /// Turns directions of ClAI to those of the file, by right angles only.
    axes: DMat3,
    /// Length of one unit in metres.
    unit: f64,
}

impl Space {
    /// Y up, +Z in front and metres, as in ClAI itself.
    pub const CLAI: Self = Self {
        axes: DMat3::IDENTITY,
        unit: 1.0,
    };

    /// Y up and +Z in front, as in ClAI, but with another unit.
    pub const fn y_up(unit: f64) -> Self {
        Self {
            axes: DMat3::IDENTITY,
            unit,
        }
    }

    /// Where right, up and front are in the file.
    pub const fn from_axes(right: DVec3, up: DVec3, front: DVec3, unit: f64) -> Self {
        Self {
            axes: DMat3::from_cols(right, up, front),
            unit,
        }
    }

    /// The directions of right, up and front in the file.
    pub fn axes(&self) -> [DVec3; 3] {
        [self.axes.x_axis, self.axes.y_axis, self.axes.z_axis]
    }

    pub fn unit(&self) -> f64 {
        self.unit
    }

    pub fn with_unit(self, unit: f64) -> Self {
        Self { unit, ..self }
    }

    /// For comments in files that cannot tell it otherwise.
    pub fn describe(&self) -> String {
        let up = if self.is_z_up() { 'Z' } else { 'Y' };
        match self.unit {
            1.0 => format!("metres, {up} up"),
            0.01 => format!("centimetres, {up} up"),
            0.001 => format!("millimetres, {up} up"),
            unit => format!("units of {unit} m, {up} up"),
        }
    }

    pub fn is_z_up(&self) -> bool {
        self.axes.y_axis == DVec3::Z
    }

    /// The same with the front where programs usually expect it. They turn models from files
    /// that name another direction.
    pub fn with_usual_front(self) -> Self {
        match self.is_z_up() {
            true => Self::z_up(self.unit),
            false => Self::y_up(self.unit),
        }
    }

    /// Z up and the front towards -Y, as in Blender and in programs for 3D printing.
    pub const fn z_up(unit: f64) -> Self {
        Self {
            axes: DMat3::from_cols(DVec3::X, DVec3::Z, DVec3::NEG_Y),
            unit,
        }
    }

    /// A copy of the scene in the coordinates of the file. Only the meshes of the given nodes
    /// are changed.
    pub fn enter(&self, scene: &Scene, nodes: &[NodeId]) -> Result<Scene, IoError> {
        let mut scene = scene.clone();
        if *self != Self::CLAI {
            // The place of a node depends on all nodes above it
            let all: Vec<NodeId> = scene.iter().map(|(id, _)| id).collect();
            turn(&mut scene, &all, nodes, self.axes, 1.0 / self.unit)?;
        }
        Ok(scene)
    }

    /// Changes nodes that come from the file, with everything below them, to the coordinates of
    /// ClAI.
    pub fn leave(&self, scene: &mut Scene, roots: &[NodeId]) -> Result<(), IoError> {
        if *self == Self::CLAI {
            return Ok(());
        }
        let nodes = crate::with_children(scene, roots)?;
        turn(scene, &nodes, &nodes, self.axes.transpose(), self.unit)
    }
}

/// Moves a factor from the scale of objects into their meshes and everything below them. Nothing
/// moves in the scene.
pub fn absorb_scale(scene: &mut Scene, roots: &[NodeId], factor: f64) -> Result<(), IoError> {
    let nodes = crate::with_children(scene, roots)?;
    turn(scene, &nodes, &nodes, DMat3::IDENTITY, factor)?;
    for &id in roots {
        let mut transform = scene.node(id)?.transform();
        transform.translation /= factor;
        transform.scale /= factor;
        scene.set_transform(id, transform)?;
    }
    Ok(())
}

/// Turns and scales the coordinates around the origin, without a node that would do so.
fn turn(
    scene: &mut Scene,
    nodes: &[NodeId],
    with_mesh: &[NodeId],
    axes: DMat3,
    factor: f64,
) -> Result<(), IoError> {
    let (sign, sizes) = (axes.determinant(), axes.abs());
    for &id in nodes {
        let old = scene.node(id).map_err(IoError::new)?.transform();
        // Exact, because the axes only change places and signs
        let axis = axes * old.rotation.xyz() * sign;
        let new = Transform {
            translation: axes * old.translation * factor,
            rotation: DQuat::from_vec4(axis.extend(old.rotation.w)),
            scale: sizes * old.scale,
        };
        scene.set_transform(id, new).map_err(IoError::new)?;
    }
    let whole = DAffine3::from_mat3(axes * factor);
    // Nodes that share a mesh keep sharing it. The old meshes stay alive, so that their
    // addresses stay unique.
    let mut turned: HashMap<*const Mesh, (Arc<Mesh>, Arc<Mesh>)> = HashMap::new();
    let mut done: Vec<*const Mesh> = Vec::new();
    for &id in with_mesh {
        let Some(mesh) = scene.node(id).map_err(IoError::new)?.mesh().cloned() else {
            continue;
        };
        // Instances get the new mesh together with the first one
        if done.contains(&Arc::as_ptr(&mesh)) {
            continue;
        }
        let (_, new) = turned.entry(Arc::as_ptr(&mesh)).or_insert_with(|| {
            let mut copy = Mesh::clone(&mesh);
            copy.transform(&whole);
            let copy = Arc::new(copy);
            done.push(Arc::as_ptr(&copy));
            (mesh, copy)
        });
        let new = new.clone();
        scene.set_mesh(id, Some(new)).map_err(IoError::new)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clai_mesh::glam::dvec3;
    use clai_mesh::primitives;

    #[test]
    fn a_scale_is_moved_into_the_meshes() {
        let mut scene = Scene::new();
        let mesh = Arc::new(primitives::cuboid(dvec3(0.01, 0.02, 0.03), [1, 1, 1]).unwrap());
        let a = scene.add("a", Some(mesh.clone())).unwrap();
        let b = scene.add("b", Some(mesh)).unwrap();
        let transform = Transform {
            translation: dvec3(1.0, 2.0, 3.0),
            rotation: DQuat::from_rotation_x(1.0),
            scale: dvec3(100.0, 200.0, 100.0),
        };
        scene.attach(a, None, transform).unwrap();
        let below = Transform {
            translation: dvec3(0.05, 0.0, 0.0),
            ..Transform::IDENTITY
        };
        scene.attach(b, Some(a), below).unwrap();
        let before = scene.clone();
        absorb_scale(&mut scene, &[a], 100.0).unwrap();
        let after = scene.node(a).unwrap().transform();
        assert_eq!(after.scale, dvec3(1.0, 2.0, 1.0));
        assert!(after.translation.distance(transform.translation) < 1e-12);
        let below = scene.node(b).unwrap().transform();
        assert!(below.translation.distance(dvec3(5.0, 0.0, 0.0)) < 1e-12);
        for id in [a, b] {
            let [old, new] = [&before, &scene].map(|s| s.bounds([id]).unwrap().unwrap());
            assert!(old.min.distance(new.min) < 1e-12 && old.max.distance(new.max) < 1e-12);
        }
    }

    #[test]
    fn nothing_moves_against_each_other() {
        let mut scene = Scene::new();
        let mesh = Arc::new(primitives::cuboid(dvec3(1.0, 2.0, 3.0), [1, 1, 1]).unwrap());
        let a = scene.add("a", Some(mesh.clone())).unwrap();
        let b = scene.add("b", Some(mesh)).unwrap();
        let c = scene.copy(&[b], "c", true).unwrap();
        let transform = |x, turn, scale| Transform {
            translation: dvec3(x, 2.0, 3.0),
            rotation: DQuat::from_rotation_x(turn) * DQuat::from_rotation_y(0.7),
            scale,
        };
        scene
            .attach(a, None, transform(1.0, 0.3, dvec3(1.0, 1.0, 1.0)))
            .unwrap();
        for (id, x) in [(b, 4.0), (c, 5.0)] {
            let transform = transform(x, 1.1, dvec3(1.0, -2.0, 3.0));
            scene.attach(id, Some(a), transform).unwrap();
        }
        let corner = dvec3(0.5, 1.0, 1.5);

        let space = Space::z_up(0.001);
        let mut file = space.enter(&scene, &[a, b, c]).unwrap();
        for id in [a, b, c] {
            let old = scene.world(id).unwrap().transform_point3(corner);
            // Up is up, and the right side stays on the right
            let expected = dvec3(old.x, -old.z, old.y) * 1000.0;
            let corner = dvec3(corner.x, -corner.z, corner.y) * 1000.0;
            let new = file.world(id).unwrap().transform_point3(corner);
            assert!(new.distance(expected) < 1e-9, "{new} {expected}");
            let size = file.mesh(id).unwrap().bounds().unwrap().size();
            assert!(size.distance(dvec3(1000.0, 3000.0, 2000.0)) < 1e-9);
            assert!(file.mesh(id).unwrap().volume() > 0.0);
        }
        assert!(Arc::ptr_eq(file.mesh(a).unwrap(), file.mesh(c).unwrap()));

        space.leave(&mut file, &[a]).unwrap();
        for id in [a, b, c] {
            let (old, new) = (scene.world(id).unwrap(), file.world(id).unwrap());
            assert!(new.abs_diff_eq(old, 1e-12));
            let size = file.mesh(id).unwrap().bounds().unwrap().size();
            assert!(size.distance(dvec3(1.0, 2.0, 3.0)) < 1e-12);
        }
    }
}
