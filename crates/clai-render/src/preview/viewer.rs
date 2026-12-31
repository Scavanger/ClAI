//! What the preview window shows and how it reacts to the user.
//!
//! This part knows neither windows nor graphics adapters, so tests can use it without them.

use super::orbit::Orbit;
use crate::model::{Grid, Model, points_of};
use crate::painter::Eye;
use crate::{Mode, Shot, Target};
use clai_mesh::Bounds;
use clai_mesh::glam::{DAffine3, DVec2, DVec3};
use clai_scene::{NodeId, Scene};
use egui::{Align2, FontId, Key, PointerButton, Pos2, Rect, Response, Sense, Ui};

/// Degrees by which the camera turns when the pointer moves by one point.
const TURN: f64 = 0.4;
/// Distance of scrolling that brings the camera closer by the factor e.
const SCROLL: f64 = 300.0;

pub struct Viewer {
    pub ctx: egui::Context,
    scene: Scene,
    mode: Mode,
    orbit: Orbit,
    /// Whether the camera shows the whole model again when it changes. Ends when the user
    /// moves the camera to something else.
    follows: bool,
    /// The part of the window that shows the model, in points.
    area: Rect,
    /// Width divided by height of the area for which the camera was placed.
    framed: Option<f64>,
    shown: Option<Shown>,
    is_outdated: bool,
}

/// What stays of a model after it was moved to the graphics device.
struct Shown {
    /// The other coordinates are relative to this point.
    origin: DVec3,
    points: Vec<DVec3>,
    /// They enclose everything that is drawn.
    corners: Vec<DVec3>,
}

impl Viewer {
    pub fn new(scene: Scene) -> Self {
        let ctx = egui::Context::default();
        // The background of the model is light in every mode
        ctx.set_theme(egui::Theme::Light);
        Self {
            ctx,
            scene,
            mode: Mode::default(),
            orbit: Orbit::default(),
            follows: true,
            area: Rect::ZERO,
            framed: None,
            shown: None,
            is_outdated: true,
        }
    }

    /// Replaces the scene. The camera stays where it is if the user has moved it.
    pub fn show(&mut self, scene: Scene) {
        if !scene.changes_since(&self.scene).is_empty() {
            self.is_outdated = true;
        }
        self.scene = scene;
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Builds the model again if something has changed. The inner value is empty if there
    /// is nothing to draw.
    pub fn rebuild(&mut self) -> Option<Option<(Model, Option<Grid>)>> {
        if !std::mem::take(&mut self.is_outdated) {
            return None;
        }
        let shot = Shot {
            mode: self.mode,
            ..Shot::default()
        };
        // The only possible error is that there are no faces
        let Ok(mut model) = Model::new(&self.scene, &shot) else {
            self.shown = None;
            return Some(None);
        };
        let grid = model.grid();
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
            corners,
        });
        self.framed = None;
        Some(Some((model, grid)))
    }

    fn aspect(&self) -> f64 {
        f64::from(self.area.width().max(1.0)) / f64::from(self.area.height().max(1.0))
    }

    /// The camera for the current model, for a window with `size` pixels.
    pub fn eye(&mut self, size: [u32; 2], pixels_per_point: f32) -> Option<Eye> {
        let aspect = self.aspect();
        let shown = self.shown.as_ref()?;
        if self.follows && self.framed != Some(aspect) {
            self.orbit.frame(&shown.points, shown.origin, aspect);
            self.framed = Some(aspect);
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
            camera: self.orbit.camera(shown.origin, &shown.corners, aspect),
            area,
            shows_ground: self.orbit.view.shows_ground(),
            line_scale: pixels_per_point,
        })
    }

    /// Lays out the window and handles the input.
    pub fn ui(&mut self, ui: &mut Ui) {
        egui::CentralPanel::no_frame().show(ui, |ui| {
            self.area = ui.available_rect_before_wrap();
            let response = ui.allocate_rect(self.area, Sense::click_and_drag());
            self.handle(ui, &response);
            if self.shown.is_none() {
                let color = ui.visuals().weak_text_color();
                let font = FontId::proportional(18.0);
                let text = "The scene is empty";
                let painter = ui.painter();
                painter.text(self.area.center(), Align2::CENTER_CENTER, text, font, color);
            }
        });
    }

    /// Moves the camera.
    fn handle(&mut self, ui: &Ui, response: &Response) {
        let height = f64::from(self.area.height().max(1.0));
        let drag = response.drag_delta();
        let [right, down] = [f64::from(drag.x), f64::from(drag.y)];
        if right != 0.0 || down != 0.0 {
            let shift = ui.input(|input| input.modifiers.shift);
            if response.dragged_by(PointerButton::Primary) && !shift {
                self.orbit.turn(-right * TURN, down * TURN);
            } else {
                self.orbit.pan(DVec2::new(-right, down) / height);
                self.follows = false;
            }
        }
        if let Some(pointer) = response.hover_pos() {
            let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta()));
            let factor = (-f64::from(scroll) / SCROLL).exp() / f64::from(zoom);
            if factor != 1.0 {
                let from_center = pointer - self.area.center();
                let at = DVec2::new(from_center.x.into(), (-from_center.y).into()) / height;
                self.orbit.zoom(factor, at);
                self.follows = false;
            }
        }
        if response.double_clicked() {
            let object = response.interact_pointer_pos().and_then(|at| self.pick(at));
            self.focus(object);
        }
        if ui.input(|input| input.key_pressed(Key::F)) {
            self.focus(None);
        }
    }

    /// Fills the window with an object, or with everything.
    fn focus(&mut self, object: Option<NodeId>) {
        let target = object.map(|object| Target {
            object,
            selection: None,
        });
        let aspect = self.aspect();
        if let Some(target) = target
            && let Some(shown) = &self.shown
            && let Ok(points) = points_of(&self.scene, &target, shown.origin)
        {
            self.orbit.frame(&points, shown.origin, aspect);
            self.follows = false;
        } else {
            self.follows = true;
            self.framed = None;
        }
    }

    /// The object at a position in the window.
    fn pick(&self, at: Pos2) -> Option<NodeId> {
        let shown = self.shown.as_ref()?;
        let from_center = 2.0 * (at - self.area.center()) / self.area.size();
        let at = DVec2::new(from_center.x.into(), (-from_center.y).into());
        let camera = self
            .orbit
            .camera(shown.origin, &shown.corners, self.aspect());
        let (start, direction) = camera.ray(at);
        let to_origin = DAffine3::from_translation(-shown.origin);
        let hits = self.scene.iter().filter_map(|(id, node)| {
            let world = to_origin * self.scene.world(id).ok()?;
            let hit = node.mesh()?.raycast(start, direction, &world)?;
            Some((hit.distance, id))
        });
        let nearest = hits.min_by(|a, b| a.0.total_cmp(&b.0));
        nearest.map(|(_, id)| id)
    }
}
