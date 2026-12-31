//! Turns the objects of a scene into triangles and lines for the graphics adapter.

use crate::{Mode, RenderError, Shot, Target};
use clai_mesh::glam::{DAffine3, DVec3};
use clai_mesh::{Bounds, EdgeId, HalfId, Mesh, SMOOTH_ANGLE};
use clai_scene::{NodeId, Scene};
use std::collections::HashMap;
use std::sync::Arc;

/// Position, normal and colour.
pub const VERTEX_SIZE: usize = 4 * (3 + 3 + 1);
/// Both ends, colour, width and distance from the surface.
pub const LINE_SIZE: usize = 4 * (3 + 3 + 1 + 2);

/// Everything that is drawn, relative to `origin` so that single precision is enough.
pub struct Model {
    origin: DVec3,
    /// Three vertices for each triangle.
    pub triangles: Vec<u8>,
    pub lines: Vec<u8>,
    /// All corners of the drawn faces.
    pub points: Vec<DVec3>,
    /// The points that should fill the image.
    pub focus: Vec<DVec3>,
}

/// Look of a line: colour with opacity, width in pixels.
type LineStyle = ([u8; 4], f32);

const CLAY: [u8; 3] = [214, 178, 146];
const PAPER: [u8; 3] = [226, 229, 233];

impl Mode {
    fn surface(self) -> [u8; 3] {
        match self {
            Mode::Clay => CLAY,
            Mode::Wire => PAPER,
        }
    }

    fn sharp_edges(self) -> LineStyle {
        match self {
            Mode::Clay => ([58, 38, 28, 170], 1.2),
            Mode::Wire => ([20, 38, 74, 255], 1.8),
        }
    }

    fn other_edges(self) -> Option<LineStyle> {
        match self {
            Mode::Clay => None,
            Mode::Wire => Some(([44, 78, 140, 215], 1.0)),
        }
    }
}

/// What is the same for all objects that share a mesh.
struct Shape {
    normals: Vec<DVec3>,
    triangles: Vec<[HalfId; 3]>,
    edges: Vec<(EdgeId, LineStyle)>,
}

impl Shape {
    fn new(mesh: &Mesh, mode: Mode) -> Self {
        let style = |e: EdgeId| {
            if mesh.is_sharp(e, SMOOTH_ANGLE) {
                Some(mode.sharp_edges())
            } else {
                mode.other_edges()
            }
        };
        Self {
            normals: mesh.corner_normals(),
            triangles: mesh.faces().flat_map(|f| mesh.triangulate(f)).collect(),
            edges: mesh.edges().filter_map(|e| Some((e, style(e)?))).collect(),
        }
    }
}

impl Model {
    pub fn new(scene: &Scene, shot: &Shot) -> Result<Self, RenderError> {
        let objects: Vec<NodeId> = match &shot.objects {
            Some(objects) => objects.clone(),
            None => scene.iter().map(|(id, _)| id).collect(),
        };
        let mut meshes: Vec<(NodeId, &Arc<Mesh>, DAffine3)> = Vec::new();
        for id in objects {
            if let Some(mesh) = scene.node(id)?.mesh()
                && mesh.face_count() > 0
            {
                meshes.push((id, mesh, scene.world(id)?));
            }
        }
        let bounds = scene.bounds(meshes.iter().map(|m| m.0))?;
        let origin = bounds.ok_or(RenderError::Empty)?.center();

        let mut model = Self {
            origin,
            triangles: Vec::new(),
            lines: Vec::new(),
            points: Vec::new(),
            focus: Vec::new(),
        };
        let mut shapes: HashMap<*const Mesh, Shape> = HashMap::new();
        for (_, mesh, world) in meshes {
            let shape = shapes
                .entry(Arc::as_ptr(mesh))
                .or_insert_with(|| Shape::new(mesh, shot.mode));
            model.add(mesh, shape, &world, shot.mode);
        }
        for target in &shot.focus {
            model.add_focus(scene, target)?;
        }
        if shot.focus.is_empty() {
            model.focus.clone_from(&model.points);
        } else if model.focus.is_empty() {
            return Err(RenderError::Empty);
        }
        Ok(model)
    }

    fn add(&mut self, mesh: &Mesh, shape: &Shape, world: &DAffine3, mode: Mode) {
        let point = |h: HalfId| world.transform_point3(mesh.point(mesh.start(h))) - self.origin;
        let normal_matrix = world.matrix3.inverse().transpose();
        // Mirroring turns the corner order around
        let is_mirrored = world.matrix3.determinant() < 0.0;
        for triangle in &shape.triangles {
            let mut corners = *triangle;
            if is_mirrored {
                corners.swap(1, 2);
            }
            for corner in corners {
                put(&mut self.triangles, point(corner));
                let normal = normal_matrix * shape.normals[corner.index()];
                put(&mut self.triangles, normal.normalize_or_zero());
                let [r, g, b] = mode.surface();
                self.triangles.extend([r, g, b, 255]);
            }
        }
        for (e, style) in &shape.edges {
            let [a, b] = e.halves().map(point);
            put_line(&mut self.lines, a, b, *style, SURFACE_LIFT);
        }
        let points = mesh.verts().map(|v| world.transform_point3(mesh.point(v)));
        self.points.extend(points.map(|p| p - self.origin));
    }

    fn add_focus(&mut self, scene: &Scene, target: &Target) -> Result<(), RenderError> {
        for id in scene.subtree(target.object)? {
            let is_target = id == target.object;
            let Some(mesh) = scene.node(id)?.mesh() else {
                continue;
            };
            let verts = match &target.selection {
                Some(selection) if is_target => mesh.verts_of(selection)?,
                Some(_) => continue,
                None => mesh.verts().collect(),
            };
            let world = scene.world(id)?;
            let points = verts.iter().map(|&v| world.transform_point3(mesh.point(v)));
            self.focus.extend(points.map(|p| p - self.origin));
        }
        Ok(())
    }

    /// Lines on the ground.
    pub fn grid(&self) -> Option<Grid> {
        let bounds = Bounds::of(self.focus.iter().copied())?;
        let size = bounds.size();
        let extent = size.x.max(size.z).max(size.y / 2.0);
        let ground = -self.origin.y;
        // Far away from the ground the lines would only confuse
        let is_near = bounds.min.y - ground < 0.5 * extent && ground - bounds.max.y < 0.5 * extent;
        if extent <= 0.0 || !is_near {
            return None;
        }
        let spacing = round_number(extent / 6.0);
        let range = |min: f64, max: f64, origin: f64| {
            let middle = (min + max) / 2.0 + origin;
            let first = ((middle - 0.8 * extent) / spacing).floor() as i64;
            let last = ((middle + 0.8 * extent) / spacing).ceil() as i64;
            (first, last)
        };
        let (x0, x1) = range(bounds.min.x, bounds.max.x, self.origin.x);
        let (z0, z1) = range(bounds.min.z, bounds.max.z, self.origin.z);
        let at =
            |x: i64, z: i64| DVec3::new(x as f64 * spacing, 0.0, z as f64 * spacing) - self.origin;
        let mut lines = Vec::new();
        let mut line = |a: DVec3, b: DVec3, is_axis: bool, axis_color: [u8; 4]| {
            let style = if is_axis {
                (axis_color, 1.6)
            } else {
                (GRID_COLOR, 1.0)
            };
            put_line(&mut lines, a, b, style, 0.0);
        };
        for x in x0..=x1 {
            line(at(x, z0), at(x, z1), x == 0, Z_COLOR);
        }
        for z in z0..=z1 {
            line(at(x0, z), at(x1, z), z == 0, X_COLOR);
        }
        Some(Grid {
            corners: [at(x0, z0), at(x0, z1), at(x1, z0), at(x1, z1)],
            lines,
        })
    }
}

pub struct Grid {
    pub corners: [DVec3; 4],
    pub lines: Vec<u8>,
}

/// Pixels between an edge and its line, enough for the width of the line.
const SURFACE_LIFT: f32 = 1.5;

const GRID_COLOR: [u8; 4] = [120, 128, 138, 110];
const X_COLOR: [u8; 4] = [204, 52, 52, 200];
const Z_COLOR: [u8; 4] = [44, 92, 214, 200];

/// The largest of 1, 2, 5, 10, 20 and so on that is not above the value.
fn round_number(value: f64) -> f64 {
    let magnitude = 10f64.powf(value.log10().floor());
    let steps = [5.0, 2.0, 1.0].map(|step| step * magnitude);
    // Rounding errors must not turn 0.2 into 0.1
    let fitting = steps.into_iter().find(|step| *step <= value * (1.0 + 1e-9));
    fitting.unwrap_or(magnitude)
}

fn put(buffer: &mut Vec<u8>, v: DVec3) {
    for value in v.to_array() {
        buffer.extend((value as f32).to_le_bytes());
    }
}

fn put_line(buffer: &mut Vec<u8>, a: DVec3, b: DVec3, (color, width): LineStyle, lift: f32) {
    put(buffer, a);
    put(buffer, b);
    buffer.extend(color);
    buffer.extend(width.to_le_bytes());
    buffer.extend(lift.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_distances_are_round() {
        for (value, expected) in [
            (0.17, 0.1),
            (0.2, 0.2),
            (0.6, 0.5),
            (1.0, 1.0),
            (47.0, 20.0),
        ] {
            let rounded = round_number(value);
            assert!((rounded - expected).abs() < 1e-9, "{value}: {rounded}");
        }
    }
}
