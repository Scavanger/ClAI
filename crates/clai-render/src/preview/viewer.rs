//! What the preview window shows and how it reacts to the user.
//!
//! This part knows neither windows nor graphics adapters, so tests can use it without them.

use super::objects::{Counts, Details, Row, grouped, rows};
use super::orbit::Orbit;
use crate::camera::{NAMED, View};
use crate::model::{Grid, Model, outline, points_of};
use crate::overlay::meters;
use crate::painter::Eye;
use crate::sheets::{self, Sheet};
use crate::theme::DARK;
use crate::{Mode, Shot, Target};
use clai_mesh::Bounds;
use clai_mesh::glam::{DAffine3, DVec2, DVec3};
use clai_scene::{NodeId, Scene};
use egui::{
    Align2, Color32, FontId, Key, Panel, PointerButton, Pos2, Rect, Response, RichText, ScrollArea,
    Sense, Ui, Vec2, pos2, vec2,
};
use std::collections::HashSet;

/// Degrees by which the camera turns when the pointer moves by one point.
const TURN: f64 = 0.4;
/// Distance of scrolling that brings the camera closer by the factor e.
const SCROLL: f64 = 300.0;

/// These keys choose the mode.
const MODE_KEYS: [Key; 7] = [
    Key::Num1,
    Key::Num2,
    Key::Num3,
    Key::Num4,
    Key::Num5,
    Key::Num6,
    Key::Num7,
];

/// Where the user looks.
struct Look {
    orbit: Orbit,
    /// Whether the camera shows everything again when it changes. Ends when the user moves the
    /// camera to something else.
    follows: bool,
    /// Width divided by height of the area for which the camera was placed.
    framed: Option<f64>,
}

impl Look {
    fn from(view: View) -> Self {
        let orbit = Orbit {
            view,
            ..Orbit::default()
        };
        Self {
            orbit,
            follows: true,
            framed: None,
        }
    }
}

pub struct Viewer {
    pub ctx: egui::Context,
    scene: Scene,
    mode: Mode,
    /// At the model and at the textures.
    looks: [Look; 2],
    /// The part of the window that shows the model, in points.
    pub area: Rect,
    shown: Option<Shown>,
    is_outdated: bool,

    rows: Vec<Row>,
    /// Names of objects that the user has hidden.
    hidden: HashSet<String>,
    pub selected: Option<String>,
    details: Option<Details>,
    /// Shown instead of the numbers.
    pub problem: Option<String>,
    /// The box around the selected object has to be drawn again.
    has_new_marks: bool,
    /// The list has to show the selected object.
    scrolls: bool,
}

/// What stays of a model after it was moved to the graphics device.
struct Shown {
    /// The other coordinates are relative to this point.
    origin: DVec3,
    points: Vec<DVec3>,
    /// The textures, if they are shown instead of the model.
    sheets: Vec<Sheet>,
    /// They enclose everything that is drawn.
    corners: Vec<DVec3>,
    counts: Counts,
    /// Distance between the lines on the ground.
    spacing: Option<f64>,
    legend: Vec<(String, [u8; 3])>,
}

/// The controls in the colours of the window.
fn context() -> egui::Context {
    let ctx = egui::Context::default();
    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |style| {
        // Darker than the background of the model, so that this stands out
        style.visuals.panel_fill = Color32::from_rgb(28, 30, 34);
        style.visuals.error_fg_color = Color32::from_rgb(255, 104, 96);
        style.visuals.widgets.noninteractive.fg_stroke.color = Color32::from_gray(205);
    });
    ctx
}

impl Viewer {
    pub fn new(scene: Scene) -> Self {
        Self {
            ctx: context(),
            scene,
            mode: Mode::default(),
            looks: [View::PERSPECTIVE, View::Front].map(Look::from),
            area: Rect::ZERO,
            shown: None,
            is_outdated: true,
            rows: Vec::new(),
            hidden: HashSet::new(),
            selected: None,
            details: None,
            problem: None,
            has_new_marks: false,
            scrolls: false,
        }
    }

    /// Has to be called before drawing on another graphics device, because nothing of the model
    /// and the controls is there. What the user has chosen stays.
    pub fn renew(&mut self) {
        self.ctx = context();
        self.is_outdated = true;
    }

    /// Replaces the scene. The camera stays where it is if the user has moved it.
    pub fn show(&mut self, scene: Scene) {
        if !scene.changes_since(&self.scene).is_empty() {
            self.is_outdated = true;
            self.looks.iter_mut().for_each(|look| look.framed = None);
        }
        self.scene = scene;
        self.problem = None;
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn set_mode(&mut self, mode: Mode) {
        self.is_outdated |= self.mode != mode;
        self.mode = mode;
    }

    fn shows_sheets(&self) -> bool {
        self.mode == Mode::Uv
    }

    /// The place of the current one in `looks`.
    fn current(&self) -> usize {
        usize::from(self.shows_sheets())
    }

    fn look(&mut self) -> &mut Look {
        let current = self.current();
        &mut self.looks[current]
    }

    #[cfg(test)]
    pub fn view(&self) -> View {
        self.looks[0].orbit.view
    }

    #[cfg(test)]
    pub fn is_any_hidden(&self) -> bool {
        !self.hidden.is_empty()
    }

    /// Hides or shows an object with everything below it.
    pub fn set_hidden(&mut self, name: &str, is_hidden: bool) {
        if is_hidden {
            self.hidden.insert(name.to_owned());
        } else {
            self.hidden.remove(name);
        }
        self.is_outdated = true;
    }

    fn select(&mut self, object: Option<NodeId>) {
        let node = object.and_then(|id| Some((id, self.scene.node(id).ok()?)));
        self.selected = node.map(|(_, node)| node.name().to_owned());
        self.details = node.and_then(|(id, _)| Details::of(&self.scene, id).ok());
        self.has_new_marks = true;
    }

    fn selected_object(&self) -> Option<NodeId> {
        self.scene.find(self.selected.as_deref()?)
    }

    /// Builds the model again if something has changed. The inner value is empty if there
    /// is nothing to draw.
    pub fn rebuild(&mut self) -> Option<Option<(Model, Option<Grid>)>> {
        if !std::mem::take(&mut self.is_outdated) {
            return None;
        }
        self.rows = rows(&self.scene, &self.hidden);
        self.select(self.selected_object());
        let visible = self.rows.iter().filter(|row| row.is_shown);
        let visible: Vec<NodeId> = visible.map(|row| row.id).collect();
        let counts = Counts::of(&self.scene, &visible);
        let mut sheets = Vec::new();
        let model = if self.shows_sheets() {
            sheets = sheets::sheets(&self.scene, &visible);
            (!sheets.is_empty()).then(|| sheets::model(&self.scene, &sheets, &DARK))
        } else {
            let shot = Shot {
                mode: self.mode,
                objects: Some(visible),
                ..Shot::default()
            };
            // The only possible error is that there are no faces
            Model::new(&self.scene, &shot, &DARK).ok()
        };
        let Some(mut model) = model else {
            self.shown = None;
            return Some(None);
        };
        let grid = model.grid().filter(|_| !self.shows_sheets());
        let points = std::mem::take(&mut model.points);
        let mut corners = grid.as_ref().map_or(Vec::new(), |g| g.corners.to_vec());
        if let Some(Bounds { min, max }) = Bounds::of(points.iter().copied()) {
            for x in [min.x, max.x] {
                for y in [min.y, max.y] {
                    corners.extend([min.z, max.z].map(|z| DVec3::new(x, y, z)));
                }
            }
        }
        self.shown = Some(Shown {
            origin: model.origin,
            points,
            sheets,
            corners,
            counts,
            spacing: grid.as_ref().map(|grid| grid.spacing),
            legend: std::mem::take(&mut model.legend),
        });
        Some(Some((model, grid)))
    }

    /// Lines around the selected object, if they have changed.
    pub fn marks(&mut self) -> Option<Vec<u8>> {
        if !std::mem::take(&mut self.has_new_marks) {
            return None;
        }
        let (Some(object), Some(shown)) = (self.selected_object(), &self.shown) else {
            return Some(Vec::new());
        };
        Some(match self.shows_sheets() {
            true => sheets::marks(self.sheets_of(object)),
            false => outline(&self.scene, object, shown.origin).unwrap_or_default(),
        })
    }

    /// The textures of an object and everything below it.
    fn sheets_of(&self, object: NodeId) -> impl Iterator<Item = &Sheet> {
        let below = self.scene.subtree(object).unwrap_or_default();
        let sheets = self.shown.iter().flat_map(|shown| &shown.sheets);
        sheets.filter(move |sheet| sheet.objects.iter().any(|id| below.contains(id)))
    }

    fn aspect(&self) -> f64 {
        f64::from(self.area.width().max(1.0)) / f64::from(self.area.height().max(1.0))
    }

    /// The camera for the current model, for a window with `size` pixels.
    pub fn eye(&mut self, size: [u32; 2], pixels_per_point: f32) -> Option<Eye> {
        let (aspect, current) = (self.aspect(), self.current());
        let shown = self.shown.as_ref()?;
        let look = &mut self.looks[current];
        if look.follows && look.framed != Some(aspect) {
            look.orbit.frame(&shown.points, shown.origin, aspect);
            look.framed = Some(aspect);
        }
        let pixels = |value: f32, limit| ((value * pixels_per_point).round() as u32).min(limit);
        let [left, right] = [self.area.left(), self.area.right()].map(|x| pixels(x, size[0]));
        let [top, bottom] = [self.area.top(), self.area.bottom()].map(|y| pixels(y, size[1]));
        let area = [
            left,
            top,
            right.saturating_sub(left),
            bottom.saturating_sub(top),
        ];
        (area[2] > 0 && area[3] > 0).then(|| Eye {
            camera: look.orbit.camera(shown.origin, &shown.corners, aspect),
            area,
            shows_ground: look.orbit.view.shows_ground(),
            line_scale: pixels_per_point,
        })
    }

    /// Lays out the window and handles the input.
    pub fn ui(&mut self, ui: &mut Ui) {
        self.handle_keys(ui);
        Panel::top("tools").show(ui, |ui| self.tools(ui));
        Panel::bottom("numbers").show(ui, |ui| self.numbers(ui));
        Panel::left("objects")
            .default_size(210.0)
            .size_range(120.0..=600.0)
            .show(ui, |ui| self.objects(ui));
        egui::CentralPanel::no_frame().show(ui, |ui| {
            self.area = ui.available_rect_before_wrap();
            let response = ui.allocate_rect(self.area, Sense::click_and_drag());
            self.handle_pointer(ui, &response);
            self.labels(ui);
        });
    }

    fn handle_keys(&mut self, ui: &Ui) {
        for (key, (_, mode)) in MODE_KEYS.into_iter().zip(Mode::ALL) {
            if ui.input(|input| input.key_pressed(key)) {
                self.set_mode(mode);
            }
        }
        if ui.input(|input| input.key_pressed(Key::F)) {
            self.focus(self.selected_object());
        }
        if ui.input(|input| input.key_pressed(Key::Escape)) {
            self.select(None);
        }
    }

    /// Modes and directions to look from.
    fn tools(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            for ((name, mode), key) in Mode::ALL.into_iter().zip(1..) {
                let button = ui.selectable_label(self.mode == mode, name);
                if button.on_hover_text(format!("Key {key}")).clicked() {
                    self.set_mode(mode);
                }
            }
            ui.separator();
            // Textures are flat
            ui.add_enabled_ui(!self.shows_sheets(), |ui| {
                for (name, view) in NAMED {
                    let title = name[..1].to_uppercase() + &name[1..];
                    let is_current = self.looks[0].orbit.view == view;
                    if ui.selectable_label(is_current, title).clicked() {
                        self.looks[0].orbit.view = view;
                        self.looks[0].framed = None;
                    }
                }
            });
            ui.separator();
            let button = ui.button("Fit");
            let hint = "Show the selected object or everything (key F)";
            if button.on_hover_text(hint).clicked() {
                self.focus(self.selected_object());
            }
        });
    }

    /// The bar at the bottom.
    fn numbers(&self, ui: &mut Ui) {
        if let Some(problem) = &self.problem {
            ui.colored_label(ui.visuals().error_fg_color, problem);
            return;
        }
        let hidden = self.rows.iter().filter(|row| !row.is_shown).count();
        let text = match &self.shown {
            Some(Shown { counts, .. }) => format!(
                "{} objects, {}, {}",
                grouped(counts.objects),
                counts.summary(),
                counts.size()
            ),
            None => "Nothing to show".to_owned(),
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(text);
            if hidden > 0 {
                ui.weak(format!("({} hidden)", grouped(hidden)));
            }
        });
    }

    /// The list of all objects, and what is known about the selected one.
    fn objects(&mut self, ui: &mut Ui) {
        if let (Some(name), Some(details)) = (&self.selected, &self.details) {
            Panel::bottom("details").resizable(false).show(ui, |ui| {
                ui.label(RichText::new(name).strong());
                for line in &details.lines {
                    ui.label(line);
                }
            });
        }
        ui.heading("Objects");
        let height = ui.spacing().interact_size.y;
        let mut list = ScrollArea::both().auto_shrink(false);
        if std::mem::take(&mut self.scrolls)
            && let Some(name) = &self.selected
            && let Some(i) = self.rows.iter().position(|row| row.name == *name)
        {
            let row = height + ui.spacing().item_spacing.y;
            let above = ui.available_height() / 2.0;
            list = list.vertical_scroll_offset((i as f32 * row - above).max(0.0));
        }
        let rows = std::mem::take(&mut self.rows);
        list.show_rows(ui, height, rows.len(), |ui, range| {
            for row in &rows[range] {
                self.object(ui, row);
            }
        });
        self.rows = rows;
    }

    fn object(&mut self, ui: &mut Ui, row: &Row) {
        ui.horizontal(|ui| {
            ui.add_space(14.0 * row.depth as f32);
            let mut is_checked = !row.is_hidden;
            let checkbox = ui.checkbox(&mut is_checked, "");
            if checkbox.on_hover_text("Show or hide").changed() {
                self.set_hidden(&row.name, !is_checked);
            }
            let mut name = RichText::new(&row.name);
            if !row.is_shown {
                name = name.weak();
            }
            let is_selected = self.selected.as_ref() == Some(&row.name);
            let label = ui.selectable_label(is_selected, name);
            if label.clicked() {
                self.select(Some(row.id));
            }
            if label.double_clicked() {
                self.focus(Some(row.id));
            }
        });
    }

    /// Moves the camera and selects objects.
    fn handle_pointer(&mut self, ui: &Ui, response: &Response) {
        let height = f64::from(self.area.height().max(1.0));
        let drag = response.drag_delta();
        let [right, down] = [f64::from(drag.x), f64::from(drag.y)];
        if right != 0.0 || down != 0.0 {
            let pans = self.shows_sheets() || ui.input(|input| input.modifiers.shift);
            let look = self.look();
            if response.dragged_by(PointerButton::Primary) && !pans {
                look.orbit.turn(-right * TURN, down * TURN);
            } else {
                look.orbit.pan(DVec2::new(-right, down) / height);
                look.follows = false;
            }
        }
        if let Some(pointer) = response.hover_pos() {
            let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta()));
            let factor = (-f64::from(scroll) / SCROLL).exp() / f64::from(zoom);
            if factor != 1.0 {
                let from_center = pointer - self.area.center();
                let at = DVec2::new(from_center.x.into(), (-from_center.y).into()) / height;
                let look = self.look();
                look.orbit.zoom(factor, at);
                look.follows = false;
            }
        }
        if response.clicked() {
            let object = response.interact_pointer_pos().and_then(|at| self.pick(at));
            self.select(object);
            self.scrolls = true;
        }
        if response.double_clicked() {
            self.focus(self.selected_object());
        }
    }

    /// Fills the window with an object, or with everything.
    fn focus(&mut self, object: Option<NodeId>) {
        let (aspect, shown) = (self.aspect(), self.shown.as_ref());
        let origin = shown.map_or(DVec3::ZERO, |shown| shown.origin);
        let points = match object {
            Some(object) if self.shows_sheets() => {
                self.sheets_of(object).flat_map(Sheet::corners).collect()
            }
            Some(object) => {
                let target = Target {
                    object,
                    selection: None,
                };
                points_of(&self.scene, &target, origin).unwrap_or_default()
            }
            None => Vec::new(),
        };
        let look = self.look();
        look.follows = points.is_empty();
        if look.follows {
            look.framed = None;
        } else {
            look.orbit.frame(&points, origin, aspect);
        }
    }

    /// The object at a position in the window.
    fn pick(&self, at: Pos2) -> Option<NodeId> {
        let shown = self.shown.as_ref()?;
        let from_center = 2.0 * (at - self.area.center()) / self.area.size();
        let at = DVec2::new(from_center.x.into(), (-from_center.y).into());
        let orbit = &self.looks[self.current()].orbit;
        let camera = orbit.camera(shown.origin, &shown.corners, self.aspect());
        let (start, direction) = camera.ray(at);
        if self.shows_sheets() {
            let mut sheets = shown.sheets.iter();
            let sheet = sheets.find(|sheet| sheet.contains(start.truncate()))?;
            return sheet.objects.first().copied();
        }
        let to_origin = DAffine3::from_translation(-shown.origin);
        let visible = self.rows.iter().filter(|row| row.is_shown);
        let hits = visible.filter_map(|row| {
            let world = to_origin * self.scene.world(row.id).ok()?;
            let mesh = self.scene.node(row.id).ok()?.mesh()?;
            let hit = mesh.raycast(start, direction, &world)?;
            Some((hit.distance, row.id))
        });
        let nearest = hits.min_by(|a, b| a.0.total_cmp(&b.0));
        nearest.map(|(_, id)| id)
    }

    /// The names of the textures above them, as far as there is space.
    fn names(&self, painter: &egui::Painter, shown: &Shown, font: &FontId, color: Color32) {
        let camera = self.looks[1]
            .orbit
            .camera(shown.origin, &shown.corners, self.aspect());
        let to_image = camera.projection_matrix() * camera.view_matrix();
        let place = |point: DVec3| {
            let seen = to_image.project_point3(point);
            let offset = vec2(seen.x as f32, -seen.y as f32) * self.area.size() / 2.0;
            self.area.center() + offset
        };
        for sheet in &shown.sheets {
            let [from, to] = sheet.corners().map(place);
            let space = to.x - from.x;
            let texts = [
                format!("{}: {}", sheet.name, sheet.numbers),
                sheet.name.clone(),
            ];
            let mut texts = texts
                .into_iter()
                .map(|text| painter.layout_no_wrap(text, font.clone(), color));
            if let Some(text) = texts.find(|text| text.size().x <= space) {
                painter.galley(pos2(from.x, to.y - text.size().y - 4.0), text, color);
            }
        }
    }

    /// Axes, distance of the lines on the ground and colours of the tags.
    fn labels(&self, ui: &Ui) {
        let painter = ui.painter_at(self.area);
        let color = ui.visuals().text_color();
        let font = FontId::proportional(13.0);
        let Some(shown) = &self.shown else {
            let text = match (self.scene.is_empty(), self.shows_sheets()) {
                (true, _) => "The scene is empty",
                (false, true) => "No visible object has a texture layout",
                (false, false) => "Nothing is visible",
            };
            let color = ui.visuals().weak_text_color();
            let font = FontId::proportional(18.0);
            painter.text(self.area.center(), Align2::CENTER_CENTER, text, font, color);
            return;
        };

        if self.shows_sheets() {
            self.names(&painter, shown, &font, color);
            return;
        }

        const LENGTH: f32 = 28.0;
        let center = self.area.left_bottom() + vec2(LENGTH + 16.0, -LENGTH - 16.0);
        let view = self.looks[0].orbit.view;
        let turn = view.axes().transpose();
        let mut axes: Vec<_> = [DVec3::X, DVec3::Y, DVec3::Z]
            .into_iter()
            .map(|axis| turn * axis)
            .zip(DARK.axes)
            .collect();
        // The nearest one last
        axes.sort_by(|a, b| a.0.z.total_cmp(&b.0.z));
        for (direction, (name, [r, g, b])) in axes {
            // Seen from the front it would only be a dot
            if direction.truncate().length() < 0.2 {
                continue;
            }
            let color = Color32::from_rgb(r, g, b);
            let along = Vec2::new(direction.x as f32, -direction.y as f32);
            painter.line_segment([center, center + along * LENGTH], (2.0, color));
            let end = center + along * (LENGTH + 8.0);
            painter.text(end, Align2::CENTER_CENTER, name, font.clone(), color);
        }

        if let Some(spacing) = shown.spacing
            && view.shows_ground()
        {
            let corner = self.area.right_bottom() - vec2(10.0, 8.0);
            let text = format!("grid {}", meters(spacing));
            painter.text(corner, Align2::RIGHT_BOTTOM, text, font.clone(), color);
        }

        const ROW: f32 = 20.0;
        let fitting = ((self.area.height() - 40.0) / ROW).max(1.0) as usize;
        let mut rows: Vec<(String, Option<[u8; 3]>)> = shown
            .legend
            .iter()
            .take(fitting)
            .map(|(name, color)| (name.clone(), Some(*color)))
            .collect();
        if shown.legend.len() > fitting {
            rows.push((format!("+{} more", shown.legend.len() - fitting), None));
        }
        if rows.is_empty() {
            return;
        }
        let texts: Vec<_> = rows
            .iter()
            .map(|(text, _)| painter.layout_no_wrap(text.clone(), font.clone(), color))
            .collect();
        let width = texts.iter().map(|text| text.size().x).fold(0.0, f32::max);
        let corner = self.area.left_top() + vec2(14.0, 14.0);
        // The model can lie below the names and has all kinds of colours
        let size = vec2(20.0 + width, rows.len() as f32 * ROW - 6.0);
        let plate = Rect::from_min_size(corner, size).expand(7.0);
        painter.rect_filled(plate, 5.0, ui.visuals().panel_fill.gamma_multiply(0.85));
        for (i, ((_, swatch_color), text)) in rows.iter().zip(texts).enumerate() {
            let top = corner.y + i as f32 * ROW;
            let swatch = Rect::from_min_size(pos2(corner.x, top), vec2(14.0, 14.0));
            if let Some([r, g, b]) = *swatch_color {
                painter.rect_filled(swatch, 2.0, Color32::from_rgb(r, g, b));
            }
            let at = swatch.right_center() + vec2(6.0, -text.size().y / 2.0);
            painter.galley(at, text, color);
        }
    }
}
