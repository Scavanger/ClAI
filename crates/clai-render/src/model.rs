//! Turns the objects of a scene into triangles and lines for the graphics adapter.

use crate::section::{Plane, Remains};
use crate::theme::Theme;
use crate::{Mode, RenderError, Shot, Target};
use clai_mesh::glam::{DAffine3, DVec2, DVec3};
use clai_mesh::{Bounds, EdgeId, Element, FaceId, HalfId, Mesh};
use clai_scene::{NodeId, Scene};
use std::collections::HashMap;
use std::sync::Arc;

/// Position, normal, colour and place in the texture.
pub const VERTEX_SIZE: usize = 4 * (3 + 3 + 1 + 2);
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
pub type LineStyle = ([u8; 4], f32);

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
            _ => ([24, 26, 30, 190], 1.2),
        }
    }

    fn other_edges(self, theme: &Theme) -> Option<LineStyle> {
        match self {
            Mode::Wire => Some((theme.wire, 1.0)),
            _ => None,
        }
    }

    fn shows_uvs(self) -> bool {
        matches!(self, Mode::Checker | Mode::Distortion | Mode::Uv)
    }
}

/// Gives each tag name a colour, in the order in which the names appear.
pub struct Palette {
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

    /// A colour with a fixed meaning.
    fn named(&mut self, (name, color): (&str, [u8; 3])) -> [u8; 3] {
        if self.entries.iter().all(|(known, _)| known != name) {
            self.entries.push((name.to_owned(), color));
        }
        color
    }

    fn color(&mut self, name: &str) -> [u8; 3] {
        if let Some((_, color)) = self.entries.iter().find(|(n, _)| n == name) {
            return *color;
        }
        let color = Self::nth(self.entries.len());
        self.entries.push((name.to_owned(), color));
        color
    }

    /// One of any number of different colours.
    pub fn nth(i: usize) -> [u8; 3] {
        Self::COLORS.get(i).copied().unwrap_or_else(|| {
            // Steps of the golden ratio keep neighbours in the list different
            let hue = (i as f64 * 0.618_034).fract();
            let channel = |offset: f64| {
                let wave = (((hue + offset).fract() * 6.0 - 3.0).abs() - 1.0).clamp(0.0, 1.0);
                (90.0 + 150.0 * wave) as u8
            };
            [channel(0.0), channel(2.0 / 3.0), channel(1.0 / 3.0)]
        })
    }
}

/// The tag that says most about an element: the one that the fewest elements have, and among
/// those the newest.
fn main_tag<'a>(tags: impl Iterator<Item = &'a str>, counts: &[(&str, usize)]) -> Option<&'a str> {
    let count = |tag: &str| counts.iter().find(|(name, _)| *name == tag).map(|c| c.1);
    // Of equal elements this returns the last one
    tags.max_by_key(|tag| std::cmp::Reverse(count(tag)))
}

/// What the corner of a triangle looks like.
#[derive(Clone, Copy)]
pub struct Corner {
    /// Without opacity it is the second colour of a checker pattern.
    color: [u8; 4],
    /// Place in the checker pattern, in squares.
    uv: DVec2,
}

impl Corner {
    pub fn plain([r, g, b]: [u8; 3]) -> Self {
        Self {
            color: [r, g, b, 255],
            uv: DVec2::ZERO,
        }
    }
}

/// How everything is drawn.
struct Style<'a> {
    mode: Mode,
    theme: &'static Theme,
    palette: &'a mut Palette,
    /// About the size that squares of a checker pattern have in the scene.
    square: f64,
}

/// What is the same for all objects that share a mesh.
struct Shape {
    normals: Vec<DVec3>,
    triangles: Vec<[(HalfId, Corner); 3]>,
    edges: Vec<(EdgeId, LineStyle)>,
}

impl Shape {
    /// The caps are faces that do not belong to the model but close a section.
    fn new(mesh: &Mesh, caps: &[FaceId], world: &DAffine3, style: &mut Style) -> Self {
        let mut is_cap = vec![false; mesh.faces().map(|f| f.index() + 1).max().unwrap_or(0)];
        for f in caps {
            is_cap[f.index()] = true;
        }
        let mode = style.mode;
        let coat = mode.shows_uvs().then(|| Coat::new(mesh, world));
        let squares = coat.as_ref().map_or(0.0, |coat| coat.squares(style.square));
        let face_counts = mesh.tag_counts(Element::Face);
        let palette = &mut *style.palette;
        let mut color = |f: FaceId| match (mode, &coat) {
            (Mode::Tags, _) if is_cap[f.index()] => palette.color("(cut)"),
            _ if is_cap[f.index()] => CUT,
            (Mode::Wire, _) => style.theme.paper,
            (Mode::Tags, _) => {
                main_tag(mesh.face_tags(f), &face_counts).map_or(UNTAGGED, |tag| palette.color(tag))
            }
            (_, Some(coat)) => match coat.fits.get(&f) {
                None => palette.named(NO_UV),
                Some([most, least]) if mode == Mode::Distortion => {
                    distortion(palette, most / coat.density, least / coat.density)
                }
                Some(_) => Palette::nth(coat.island_of[&f]),
            },
            _ => CLAY,
        };
        let mut triangles = Vec::new();
        for f in mesh.faces() {
            let [r, g, b] = color(f);
            let is_mapped = coat.as_ref().is_some_and(|coat| coat.fits.contains_key(&f));
            let has_squares = mode == Mode::Checker && is_mapped && !is_cap[f.index()];
            let color = [r, g, b, if has_squares { 0 } else { 255 }];
            let uvs = mesh.uvs().filter(|_| has_squares);
            let corner = |h: HalfId| {
                let uv = uvs.map_or(DVec2::ZERO, |uvs| uvs[h.index()] * squares);
                (h, Corner { color, uv })
            };
            triangles.extend(mesh.triangulate(f).into_iter().map(|t| t.map(corner)));
        }

        let edge_counts = mesh.tag_counts(Element::Edge);
        let mut line = |e: EdgeId| {
            if mode == Mode::Tags
                && let Some(tag) = main_tag(mesh.edge_tags(e), &edge_counts)
            {
                let [r, g, b] = palette.color(tag);
                Some(([r, g, b, 255], 3.5))
            } else if coat.is_some() && mesh.uvs().is_some() && mesh.is_uv_seam(e) {
                Some(SEAM)
            } else if mesh.looks_hard(e) {
                Some(mode.sharp_edges(style.theme))
            } else {
                mode.other_edges(style.theme)
            }
        };
        let is_inside_cap = |e: &EdgeId| {
            let faces = mesh.edge_faces(*e);
            faces.iter().all(|f| f.is_some_and(|f| is_cap[f.index()]))
        };
        let edges = mesh.edges().filter(|e| !is_inside_cap(e));
        let edges = edges.filter_map(|e| Some((e, line(e)?)));
        Self {
            normals: mesh.corner_normals(),
            edges: edges.collect(),
            triangles,
        }
    }
}

/// How a texture lies on a mesh.
struct Coat {
    /// Largest and smallest length in the texture for each metre, of all faces that have one.
    fits: HashMap<FaceId, [f64; 2]>,
    /// The average of these lengths.
    density: f64,
    island_of: HashMap<FaceId, usize>,
}

impl Coat {
    /// Measures in the scene, because an object can be stretched there.
    fn new(mesh: &Mesh, world: &DAffine3) -> Self {
        let mut placed = mesh.clone();
        placed.transform(world);
        let fits = clai_uv::fits(&placed);
        let islands = mesh.uv_islands();
        let islands = islands.iter().enumerate();
        Self {
            density: clai_uv::density(&fits),
            fits: fits
                .iter()
                .filter_map(|fit| Some((fit.face, fit.scales?)))
                .collect(),
            island_of: islands
                .flat_map(|(i, faces)| faces.iter().map(move |&f| (f, i)))
                .collect(),
        }
    }

    /// Squares of a checker pattern along the whole texture. Halving them is the only change
    /// between two objects, so that their patterns can be compared.
    fn squares(&self, size: f64) -> f64 {
        match self.density > 0.0 {
            true => (1.0 / (self.density * size)).log2().round().exp2(),
            false => 0.0,
        }
    }
}

/// Edges where a texture is cut.
pub const SEAM: LineStyle = ([190, 16, 66, 255], 2.6);
/// Around what is selected in the window.
pub const MARK: LineStyle = ([240, 112, 16, 255], 2.0);

const NO_UV: (&str, [u8; 3]) = ("no uv", [255, 64, 220]);
const EVEN: (&str, [u8; 3]) = ("even", [222, 226, 230]);
const STRETCHED: (&str, [u8; 3]) = ("stretched x2", [235, 96, 16]);
const SQUEEZED: (&str, [u8; 3]) = ("squeezed x2", [28, 96, 224]);

/// The colour for a texture that is changed by these factors in the worst directions.
fn distortion(palette: &mut Palette, most: f64, least: f64) -> [u8; 3] {
    let even = palette.named(EVEN);
    let (squeezed, stretched) = (palette.named(SQUEEZED), palette.named(STRETCHED));
    let (color, factor) = match most * least > 1.0 {
        true => (squeezed, most),
        false => (stretched, 1.0 / least),
    };
    let part = factor.log2().clamp(0.0, 1.0);
    [0, 1, 2].map(|i| (f64::from(even[i]) * (1.0 - part) + f64::from(color[i]) * part) as u8)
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
        let shown = match model.focus.is_empty() {
            true => bounds.size(),
            false => Bounds::of(model.focus.iter().copied()).map_or(DVec3::ONE, Bounds::size),
        };
        let mut style = Style {
            mode: shot.mode,
            theme,
            palette: &mut palette,
            square: shown.length() / 48.0,
        };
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
                        .or_insert_with(|| Shape::new(mesh, &[], &world, &mut style));
                    model.add(mesh, shape, &world);
                }
                Remains::Part(mesh, caps) => {
                    let shape = Shape::new(&mesh, &caps, &world, &mut style);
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
        for corners in &shape.triangles {
            let mut corners = *corners;
            if is_mirrored {
                corners.swap(1, 2);
            }
            for (h, corner) in corners {
                let normal = normal_matrix * shape.normals[h.index()];
                let normal = normal.normalize_or_zero();
                put_vertex(&mut self.triangles, point(h), normal, &corner);
            }
        }
        for (e, style) in &shape.edges {
            let [a, b] = e.halves().map(point);
            put_line(&mut self.lines, a, b, *style, SURFACE_LIFT);
        }
        let points = mesh.verts().map(|v| world.transform_point3(mesh.point(v)));
        self.points.extend(points.map(|p| p - self.origin));
    }

    /// Nothing but the theme, for a model that is put together elsewhere.
    pub fn empty(theme: &'static Theme) -> Self {
        Self {
            origin: DVec3::ZERO,
            triangles: Vec::new(),
            lines: Vec::new(),
            points: Vec::new(),
            focus: Vec::new(),
            legend: Vec::new(),
            section: None,
            theme,
        }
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
                put_line(&mut lines, line[0], line[1], MARK, 2.0 * SURFACE_LIFT);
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
pub const SURFACE_LIFT: f32 = 1.5;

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

pub fn put_vertex(buffer: &mut Vec<u8>, point: DVec3, normal: DVec3, corner: &Corner) {
    put(buffer, point);
    put(buffer, normal);
    buffer.extend(corner.color);
    for value in corner.uv.to_array() {
        buffer.extend((value as f32).to_le_bytes());
    }
}

pub fn put_line(buffer: &mut Vec<u8>, a: DVec3, b: DVec3, (color, width): LineStyle, lift: f32) {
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
