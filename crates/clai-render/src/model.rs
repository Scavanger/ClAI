//! Turns the objects of a scene into triangles and lines for the graphics adapter.

use crate::section::{Plane, Remains};
use crate::theme::Theme;
use crate::{Mode, RenderError, Shot, Target};
use clai_mesh::glam::{DAffine3, DVec3};
use clai_mesh::{Bounds, EdgeId, Element, FaceId, HalfId, Mesh};
use clai_scene::{NodeId, Scene};
use std::collections::HashMap;
use std::sync::Arc;

/// Position, normal and colour.
pub const VERTEX_SIZE: usize = 4 * (3 + 3 + 1);
/// Both ends, colour, width and distance from the surface.
pub const LINE_SIZE: usize = 4 * (3 + 3 + 1 + 2);

/// Everything that is drawn, relative to `origin` so that single precision is enough.
pub struct Model {
    pub origin: DVec3,
    /// Three vertices for each triangle.
    pub triangles: Vec<u8>,
    pub lines: Vec<u8>,
    /// All corners of the drawn faces.
    pub points: Vec<DVec3>,
    /// The points that should fill the image.
    pub focus: Vec<DVec3>,
    /// Names and colours of the tags that are shown.
    pub legend: Vec<(String, [u8; 3])>,
    /// Where the model is cut open.
    pub section: Option<Plane>,
    theme: &'static Theme,
}

/// Look of a line: colour with opacity, width in pixels.
type LineStyle = ([u8; 4], f32);

const CLAY: [u8; 3] = [214, 178, 146];
/// Faces that close a section.
const CUT: [u8; 3] = [92, 142, 205];
/// Faces without a tag.
const UNTAGGED: [u8; 3] = [168, 172, 178];

impl Mode {
    fn sharp_edges(self, theme: &Theme) -> LineStyle {
        match self {
            Mode::Clay => ([58, 38, 28, 170], 1.2),
            Mode::Wire => (theme.sharp_wire, 1.8),
            Mode::Tags | Mode::Normals => ([24, 26, 30, 190], 1.2),
        }
    }

    fn other_edges(self, theme: &Theme) -> Option<LineStyle> {
        match self {
            Mode::Wire => Some((theme.wire, 1.0)),
            Mode::Clay | Mode::Tags | Mode::Normals => None,
        }
    }
}

/// Gives each tag name a colour, in the order in which the names appear.
struct Palette {
    entries: Vec<(String, [u8; 3])>,
}

impl Palette {
    /// Colours that are easy to tell apart, also when they are shaded.
    const COLORS: [[u8; 3]; 12] = [
        [66, 133, 244],
        [251, 176, 36],
        [52, 168, 83],
        [171, 71, 188],
        [0, 188, 212],
        [255, 112, 67],
        [156, 204, 60],
        [236, 100, 165],
        [121, 85, 72],
        [92, 107, 192],
        [255, 236, 100],
        [0, 121, 107],
    ];

    fn color(&mut self, name: &str) -> [u8; 3] {
        if let Some((_, color)) = self.entries.iter().find(|(n, _)| n == name) {
            return *color;
        }
        let i = self.entries.len();
        let color = Self::COLORS.get(i).copied().unwrap_or_else(|| {
            // Steps of the golden ratio keep neighbours in the list different
            let hue = (i as f64 * 0.618_034).fract();
            let channel = |offset: f64| {
                let wave = (((hue + offset).fract() * 6.0 - 3.0).abs() - 1.0).clamp(0.0, 1.0);
                (90.0 + 150.0 * wave) as u8
            };
            [channel(0.0), channel(2.0 / 3.0), channel(1.0 / 3.0)]
        });
        self.entries.push((name.to_owned(), color));
        color
    }
}

/// The tag that says most about an element: the one that the fewest elements have, and among
/// those the newest.
fn main_tag<'a>(tags: impl Iterator<Item = &'a str>, counts: &[(&str, usize)]) -> Option<&'a str> {
    let count = |tag: &str| counts.iter().find(|(name, _)| *name == tag).map(|c| c.1);
    // Of equal elements this returns the last one
    tags.max_by_key(|tag| std::cmp::Reverse(count(tag)))
}

/// What is the same for all objects that share a mesh.
struct Shape {
    normals: Vec<DVec3>,
    triangles: Vec<([HalfId; 3], [u8; 3])>,
    edges: Vec<(EdgeId, LineStyle)>,
}

impl Shape {
    /// The caps are faces that do not belong to the model but close a section.
    fn new(mesh: &Mesh, caps: &[FaceId], mode: Mode, theme: &Theme, palette: &mut Palette) -> Self {
        let mut is_cap = vec![false; mesh.faces().map(|f| f.index() + 1).max().unwrap_or(0)];
        for f in caps {
            is_cap[f.index()] = true;
        }
        let face_counts = mesh.tag_counts(Element::Face);
        let mut color = |f: FaceId| match mode {
            Mode::Tags if is_cap[f.index()] => palette.color("(cut)"),
            _ if is_cap[f.index()] => CUT,
            Mode::Clay | Mode::Normals => CLAY,
            Mode::Wire => theme.paper,
            Mode::Tags => {
                main_tag(mesh.face_tags(f), &face_counts).map_or(UNTAGGED, |tag| palette.color(tag))
            }
        };
        let mut triangles = Vec::new();
        for f in mesh.faces() {
            let color = color(f);
            triangles.extend(mesh.triangulate(f).into_iter().map(|t| (t, color)));
        }

        let edge_counts = mesh.tag_counts(Element::Edge);
        let mut style = |e: EdgeId| {
            if mode == Mode::Tags
                && let Some(tag) = main_tag(mesh.edge_tags(e), &edge_counts)
            {
                let [r, g, b] = palette.color(tag);
                Some(([r, g, b, 255], 3.5))
            } else if mesh.looks_hard(e) {
                Some(mode.sharp_edges(theme))
            } else {
                mode.other_edges(theme)
            }
        };
        let is_inside_cap = |e: &EdgeId| {
            let faces = mesh.edge_faces(*e);
            faces.iter().all(|f| f.is_some_and(|f| is_cap[f.index()]))
        };
        let edges = mesh.edges().filter(|e| !is_inside_cap(e));
        let edges = edges.filter_map(|e| Some((e, style(e)?)));
        Self {
            normals: mesh.corner_normals(),
            edges: edges.collect(),
            triangles,
        }
    }
}

impl Model {
    pub fn new(scene: &Scene, shot: &Shot, theme: &'static Theme) -> Result<Self, RenderError> {
        Self::with_colors(scene, shot, theme, Vec::new())
    }

    /// Some names of tags have a colour already.
    pub fn with_colors(
        scene: &Scene,
        shot: &Shot,
        theme: &'static Theme,
        colors: Vec<(String, [u8; 3])>,
    ) -> Result<Self, RenderError> {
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
        let bounds = bounds.ok_or(RenderError::Empty)?;
        let origin = bounds.center();
        let mut focus = Vec::new();
        for target in &shot.focus {
            focus.extend(points_of(scene, target, origin)?);
        }
        if !shot.focus.is_empty() && focus.is_empty() {
            return Err(RenderError::Empty);
        }
        let section = match shot.section {
            Some(section) => {
                let shown = Bounds::of(focus.iter().map(|&p| p + origin)).unwrap_or(bounds);
                Some(Plane::new(section, &shot.views, bounds, shown)?)
            }
            None => None,
        };

        let mut model = Self {
            origin,
            triangles: Vec::new(),
            lines: Vec::new(),
            points: Vec::new(),
            focus,
            legend: Vec::new(),
            section,
            theme,
        };
        let mut palette = Palette { entries: colors };
        let mut shapes: HashMap<*const Mesh, Shape> = HashMap::new();
        for (_, mesh, world) in meshes {
            let remains = match &model.section {
                Some(plane) => plane.cut(mesh, &world)?,
                None => Remains::Everything,
            };
            match remains {
                Remains::Nothing => {}
                Remains::Everything => {
                    let shape = shapes
                        .entry(Arc::as_ptr(mesh))
                        .or_insert_with(|| Shape::new(mesh, &[], shot.mode, theme, &mut palette));
                    model.add(mesh, shape, &world);
                }
                Remains::Part(mesh, caps) => {
                    let shape = Shape::new(&mesh, &caps, shot.mode, theme, &mut palette);
                    model.add(&mesh, &shape, &world);
                }
            }
        }
        model.legend = palette.entries;
        if shot.focus.is_empty() {
            model.focus.clone_from(&model.points);
        }
        Ok(model)
    }

    fn add(&mut self, mesh: &Mesh, shape: &Shape, world: &DAffine3) {
        let point = |h: HalfId| world.transform_point3(mesh.point(mesh.start(h))) - self.origin;
        let normal_matrix = world.matrix3.inverse().transpose();
        // Mirroring turns the corner order around
        let is_mirrored = world.matrix3.determinant() < 0.0;
        for (corners, [r, g, b]) in &shape.triangles {
            let mut corners = *corners;
            if is_mirrored {
                corners.swap(1, 2);
            }
            for corner in corners {
                put(&mut self.triangles, point(corner));
                let normal = normal_matrix * shape.normals[corner.index()];
                put(&mut self.triangles, normal.normalize_or_zero());
                self.triangles.extend([*r, *g, *b, 255]);
            }
        }
        for (e, style) in &shape.edges {
            let [a, b] = e.halves().map(point);
            put_line(&mut self.lines, a, b, *style, SURFACE_LIFT);
        }
        let points = mesh.verts().map(|v| world.transform_point3(mesh.point(v)));
        self.points.extend(points.map(|p| p - self.origin));
    }

    /// Lines on the ground and the distance between them.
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
        let [(_, x_color), _, (_, z_color)] = self.theme.axes;
        let mut lines = Vec::new();
        let mut line = |a: DVec3, b: DVec3, is_axis: bool, [red, green, blue]: [u8; 3]| {
            let style = if is_axis {
                ([red, green, blue, 200], 1.6)
            } else {
                (self.theme.grid, 1.0)
            };
            put_line(&mut lines, a, b, style, 0.0);
        };
        for x in x0..=x1 {
            line(at(x, z0), at(x, z1), x == 0, z_color);
        }
        for z in z0..=z1 {
            line(at(x0, z), at(x1, z), z == 0, x_color);
        }
        Some(Grid {
            spacing,
            corners: [at(x0, z0), at(x0, z1), at(x1, z0), at(x1, z1)],
            lines,
        })
    }
}

/// The points of an object with everything below it, or of a part of its mesh.
pub fn points_of(scene: &Scene, target: &Target, origin: DVec3) -> Result<Vec<DVec3>, RenderError> {
    let mut points = Vec::new();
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
        let placed = verts.iter().map(|&v| world.transform_point3(mesh.point(v)));
        points.extend(placed.map(|p| p - origin));
    }
    Ok(points)
}

/// The triangles of these objects, or of all.
pub fn triangles_of(
    scene: &Scene,
    objects: Option<&[NodeId]>,
    origin: DVec3,
) -> Result<Vec<[DVec3; 3]>, RenderError> {
    let objects = match objects {
        Some(objects) => objects.to_vec(),
        None => scene.iter().map(|(id, _)| id).collect(),
    };
    let mut triangles = Vec::new();
    for id in objects {
        let Some(mesh) = scene.node(id)?.mesh() else {
            continue;
        };
        let world = scene.world(id)?;
        let place = |h: HalfId| world.transform_point3(mesh.point(mesh.start(h))) - origin;
        let faces = mesh.faces().flat_map(|f| mesh.triangulate(f));
        triangles.extend(faces.map(|corners| corners.map(place)));
    }
    Ok(triangles)
}

/// The edges of a box around an object and everything below it. The box is turned like the
/// object.
pub fn outline(scene: &Scene, object: NodeId, origin: DVec3) -> Result<Vec<u8>, RenderError> {
    const STYLE: LineStyle = ([240, 112, 16, 255], 2.0);
    let target = Target {
        object,
        selection: None,
    };
    let points = points_of(scene, &target, origin)?;
    let world = DAffine3::from_translation(-origin) * scene.world(object)?;
    let to_object = world.inverse();
    let mut lines = Vec::new();
    if let Some(bounds) = Bounds::of(points.iter().map(|&p| to_object.transform_point3(p))) {
        let ends = [bounds.min, bounds.max];
        for axis in 0..3 {
            let (next, last) = ((axis + 1) % 3, (axis + 2) % 3);
            for (i, j) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                let line = [0, 1].map(|end: usize| {
                    let mut corner = DVec3::ZERO;
                    corner[axis] = ends[end][axis];
                    corner[next] = ends[i][next];
                    corner[last] = ends[j][last];
                    world.transform_point3(corner)
                });
                put_line(&mut lines, line[0], line[1], STYLE, 2.0 * SURFACE_LIFT);
            }
        }
    }
    Ok(lines)
}

pub struct Grid {
    pub spacing: f64,
    pub corners: [DVec3; 4],
    pub lines: Vec<u8>,
}

/// Pixels between an edge and its line, enough for the width of the line.
const SURFACE_LIFT: f32 = 1.5;

/// The largest of 1, 2, 5, 10, 20 and so on that is not above the value.
pub fn round_number(value: f64) -> f64 {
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
