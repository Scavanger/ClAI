//! Textures as the image editor of a modelling program shows them: a sheet for each object.

use crate::model::{Corner, LineStyle, MARK, Model, Palette, SEAM, SURFACE_LIFT};
use crate::model::{put_line, put_vertex};
use crate::theme::Theme;
use clai_mesh::Mesh;
use clai_mesh::glam::{DVec2, DVec3, dvec2};
use clai_scene::{NodeId, Scene};
use clai_uv::Stats;
use std::sync::Arc;

/// Distance between the corners of two sheets. Their sides have a length of 1.
const DISTANCE: f64 = 1.25;
/// Distance of the paper behind the islands.
const BEHIND: f64 = 0.01;

/// The texture of an object, and its place in a plane.
pub struct Sheet {
    /// The object and everything that has the same mesh.
    pub objects: Vec<NodeId>,
    pub name: String,
    /// Islands and used area.
    pub numbers: String,
    /// At the lower left.
    pub corner: DVec2,
}

impl Sheet {
    /// Two corners that enclose the sheet.
    pub fn corners(&self) -> [DVec3; 2] {
        [
            self.corner.extend(-BEHIND),
            (self.corner + DVec2::ONE).extend(0.0),
        ]
    }

    pub fn contains(&self, point: DVec2) -> bool {
        let at = point - self.corner;
        at.min_element() >= 0.0 && at.max_element() <= 1.0
    }
}

/// How much of an image a texture uses.
pub fn numbers(stats: &Stats) -> String {
    let islands = match stats.islands {
        1 => "1 island".to_owned(),
        n => format!("{n} islands"),
    };
    match stats.repeats {
        true => format!("{islands}, repeats"),
        false => format!("{islands}, {:.0} % used", 100.0 * stats.coverage),
    }
}

/// One sheet for each of the objects that have a texture, in rows from the top.
pub fn sheets(scene: &Scene, objects: &[NodeId]) -> Vec<Sheet> {
    let mut sheets: Vec<(&Arc<Mesh>, Sheet)> = Vec::new();
    for &id in objects {
        let Some((node, mesh)) = scene.node(id).ok().and_then(|n| Some((n, n.mesh()?))) else {
            continue;
        };
        let known = sheets
            .iter_mut()
            .find(|(other, _)| Arc::ptr_eq(other, mesh));
        if let Some((_, sheet)) = known {
            sheet.objects.push(id);
        } else if let Some(stats) = Stats::of(mesh) {
            let sheet = Sheet {
                objects: vec![id],
                name: node.name().to_owned(),
                numbers: numbers(&stats),
                corner: DVec2::ZERO,
            };
            sheets.push((mesh, sheet));
        }
    }
    let mut sheets: Vec<Sheet> = sheets.into_iter().map(|(_, sheet)| sheet).collect();
    // Wider than high, like a window
    let columns = (1.5 * sheets.len() as f64).sqrt().ceil().max(1.0) as usize;
    for (i, sheet) in sheets.iter_mut().enumerate() {
        sheet.corner = dvec2((i % columns) as f64, -((i / columns) as f64)) * DISTANCE;
    }
    sheets
}

/// Everything on the sheets. The points are the corners of each sheet.
pub fn model(scene: &Scene, sheets: &[Sheet], theme: &'static Theme) -> Model {
    let mut model = Model::empty(theme);
    for sheet in sheets {
        let mesh = sheet.objects.first().and_then(|&id| scene.mesh(id).ok());
        if let Some(mesh) = mesh {
            draw(&mut model, mesh, sheet.corner, theme);
        }
        model.points.extend(sheet.corners());
    }
    model
}

/// Lines around sheets that are selected.
pub fn marks<'a>(sheets: impl IntoIterator<Item = &'a Sheet>) -> Vec<u8> {
    let mut lines = Vec::new();
    for sheet in sheets {
        for [a, b] in square(sheet.corner) {
            put_line(&mut lines, a, b, MARK, 2.0 * SURFACE_LIFT);
        }
    }
    lines
}

/// The sides of a sheet, counterclockwise.
fn square(corner: DVec2) -> [[DVec3; 2]; 4] {
    let corners = [DVec2::ZERO, DVec2::X, DVec2::ONE, DVec2::Y];
    let corners = corners.map(|offset| (corner + offset).extend(0.0));
    [0, 1, 2, 3].map(|i| [corners[i], corners[(i + 1) % 4]])
}

fn draw(model: &mut Model, mesh: &Mesh, corner: DVec2, theme: &Theme) {
    let Some(uvs) = mesh.uvs() else {
        return;
    };
    let [[a, b], _, [c, d], _] = square(corner);
    for point in [a, b, c, a, c, d] {
        let point = point - DVec3::Z * BEHIND;
        let color = Corner::plain(theme.paper);
        put_vertex(&mut model.triangles, point, DVec3::Z, &color);
    }

    // All of it is visible, also if the texture repeats
    let (mut min, mut max) = (DVec2::ZERO, DVec2::ONE);
    for h in mesh.faces().flat_map(|f| mesh.face_halves(f)) {
        (min, max) = (min.min(uvs[h.index()]), max.max(uvs[h.index()]));
    }
    let size = (max - min).max_element();
    let place = |uv: DVec2| (corner + (uv - min) / size).extend(0.0);
    for (i, island) in mesh.uv_islands().into_iter().enumerate() {
        let color = Corner::plain(Palette::nth(i));
        for f in island {
            for h in mesh.triangulate(f).into_iter().flatten() {
                let point = place(uvs[h.index()]);
                put_vertex(&mut model.triangles, point, DVec3::Z, &color);
            }
            for h in mesh.face_halves(f) {
                let style = match mesh.is_uv_seam(h.edge()) || mesh.is_border(h.edge()) {
                    true => SEAM,
                    false => ([24, 26, 30, 90], 0.8),
                };
                let [a, b] = [h, mesh.next(h)].map(|h| place(uvs[h.index()]));
                put_line(&mut model.lines, a, b, style, SURFACE_LIFT);
            }
        }
    }

    // The borders of the image and of its repetitions
    const MAX_LINES: f64 = 64.0;
    let style: LineStyle = (theme.sharp_wire, 1.6);
    for axis in 0..2 {
        let step = ((max[axis] - min[axis]) / MAX_LINES).max(1.0).ceil();
        let mut at = (min[axis] / step).ceil() * step;
        while at <= max[axis] {
            let (mut a, mut b) = (min, max);
            (a[axis], b[axis]) = (at, at);
            put_line(&mut model.lines, place(a), place(b), style, 0.0);
            at += step;
        }
    }
}
