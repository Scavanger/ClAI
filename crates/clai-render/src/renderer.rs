//! Draws a model from one or more directions into one image.

use crate::camera::{Camera, View};
use crate::gpu::{Gpu, GpuError};
use crate::image::Image;
use crate::model::{Grid, Model, triangles_of};
use crate::overlay::{self, Area};
use crate::painter::{Drawing, Eye, Painter};
use crate::reference::{Mask, Match, OUTLINE_SIZE, Reference};
use crate::theme::LIGHT;
use crate::{Mode, RenderError, Shot, sheets};
use clai_mesh::glam::{DVec2, DVec3, dvec2};
use clai_scene::{NodeId, Scene};

const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

/// Draws images without a window. Opening it takes a moment, so it should be kept.
pub struct Renderer {
    gpu: Gpu,
    painter: Painter,
}

/// A rectangle of the image with its own camera.
#[derive(Clone, Copy)]
struct Tile {
    view: View,
    camera: Camera,
    x: u32,
    y: u32,
}

/// Position and size of the views in the image.
struct Layout {
    columns: u32,
    rows: u32,
    width: u32,
    height: u32,
}

impl Layout {
    /// Spreads views over an image with about `size` x `size` pixels. Their shape follows
    /// the shape of the content.
    fn new(count: usize, size: u32, content: DVec2) -> Self {
        let columns = match count as u32 {
            count @ 1..=3 => count,
            4 => 2,
            _ => 3,
        };
        let rows = (count as u32).div_ceil(columns);
        let aspect = (content.x / content.y).clamp(0.6, 1.7);
        let aspect = if aspect.is_finite() { aspect } else { 1.0 };
        // Two and three views stay as large as they would be in a square image
        let side = f64::from(size) / f64::from(columns);
        Self {
            columns,
            rows,
            width: (side * aspect.sqrt()).round() as u32,
            height: (side / aspect.sqrt()).round() as u32,
        }
    }

    /// The view with this corner.
    fn area(&self, [x, y]: [u32; 2]) -> Area {
        Area {
            x: x as i32,
            y: y as i32,
            width: self.width as i32,
            height: self.height as i32,
        }
    }

    fn has_labels(&self) -> bool {
        self.area([0, 0]).has_labels()
    }
}

fn check(shot: &Shot, max_views: usize) -> Result<(), RenderError> {
    if !Shot::SIZES.contains(&shot.size) {
        return Err(RenderError::Size);
    }
    // Textures have no directions
    if shot.mode != Mode::Uv && !(1..=max_views).contains(&shot.views.len()) {
        return Err(RenderError::Views(max_views));
    }
    Ok(())
}

/// Largest width and height of the points in all views.
fn content(shot: &Shot, points: &[DVec3]) -> DVec2 {
    let extents = shot.views.iter().map(|&view| Camera::extent(view, points));
    extents.reduce(DVec2::max).unwrap_or(DVec2::ONE)
}

/// `None` if there is nothing to draw, which is no error if there is something to compare with.
fn existing(model: Result<Model, RenderError>) -> Result<Option<Model>, RenderError> {
    match model {
        Ok(model) => Ok(Some(model)),
        Err(RenderError::Empty) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Colours of a comparison with a reference.
const OUTLINE: [u8; 3] = [225, 0, 130];
const MISSING: [u8; 3] = [40, 110, 230];
const EXTRA: [u8; 3] = [240, 120, 20];
/// Part of the image that a reference may fill.
const VISIBLE: f64 = 0.9;

impl Renderer {
    /// Opens a graphics adapter, or a software renderer if there is none.
    pub fn new() -> Result<Self, GpuError> {
        let gpu = Gpu::headless()?;
        let painter = gpu.checked(|| Painter::new(&gpu.device, COLOR_FORMAT, &LIGHT))?;
        Ok(Self { gpu, painter })
    }

    /// Adapter name and graphics API.
    pub fn description(&self) -> String {
        self.gpu.description()
    }

    pub fn render(&self, scene: &Scene, shot: &Shot) -> Result<Image, RenderError> {
        check(shot, Shot::MAX_VIEWS)?;
        if shot.mode == Mode::Uv {
            return self.render_sheets(scene, shot);
        }
        let model = Model::new(scene, shot, &LIGHT)?;
        let layout = Layout::new(shot.views.len(), shot.size, content(shot, &model.focus));
        let mut image = self.sheet(&model, shot, &layout, "")?;
        if layout.has_labels() {
            overlay::legend(&mut image, &model.legend, LIGHT.background);
        }
        Ok(image)
    }

    /// Draws the textures of objects side by side, with their names and numbers.
    fn render_sheets(&self, scene: &Scene, shot: &Shot) -> Result<Image, RenderError> {
        let objects: Vec<NodeId> = match (&shot.objects, shot.focus.is_empty()) {
            (_, false) => {
                let below = shot.focus.iter().map(|target| scene.subtree(target.object));
                below.collect::<Result<Vec<_>, _>>()?.concat()
            }
            (Some(objects), true) => objects.clone(),
            (None, true) => scene.iter().map(|(id, _)| id).collect(),
        };
        let mut sheets = sheets::sheets(scene, &objects);
        if sheets.is_empty() {
            return Err(RenderError::NoUvs);
        }
        let hidden = sheets.len().saturating_sub(Shot::MAX_VIEWS);
        sheets.truncate(Shot::MAX_VIEWS);
        let model = sheets::model(scene, &sheets, &LIGHT);
        let layout = Layout::new(sheets.len(), shot.size, DVec2::ONE);
        let tiles: Vec<Tile> = (0..sheets.len() as u32)
            .zip(&sheets)
            .map(|(i, sheet)| Tile {
                view: View::Front,
                camera: Camera::framing(View::Front, &sheet.corners(), 1.0)
                    .with_depth_of(model.points.iter().copied()),
                x: i % layout.columns * layout.width,
                y: i / layout.columns * layout.height,
            })
            .collect();
        let pixels = self.draw(&model, None, &tiles, &layout, shot.mode)?;
        let mut image = Image {
            width: layout.columns * layout.width,
            height: layout.rows * layout.height,
            pixels,
        };
        let areas = tiles.iter().map(|tile| layout.area([tile.x, tile.y]));
        overlay::borders(&mut image, areas.clone());
        for (area, sheet) in areas.zip(&sheets).filter(|(area, _)| area.has_labels()) {
            overlay::name(
                &mut image,
                area,
                &format!("{}: {}", sheet.name, sheet.numbers),
            );
        }
        if hidden > 0 && layout.has_labels() {
            let text = format!("+{hidden} more objects, choose some with focus");
            overlay::note(&mut image, &text, LIGHT.background);
        }
        Ok(image)
    }

    /// Draws two states of a scene side by side, each view at the same scale. The shots may
    /// name other objects, because some exist only in one of the states.
    pub fn render_change(
        &self,
        before: (&Scene, &Shot),
        after: (&Scene, &Shot),
    ) -> Result<Image, RenderError> {
        check(after.1, Shot::MAX_PAIRS)?;
        if after.1.mode == Mode::Uv {
            return Err(RenderError::Layout);
        }
        // The newer one decides about colours and the position of a section
        let mut new = existing(Model::new(after.0, after.1, &LIGHT))?;
        let (colors, section) = match &new {
            Some(new) => (new.legend.clone(), new.section.map(|plane| plane.section())),
            None => (Vec::new(), after.1.section),
        };
        let shot = Shot {
            section,
            ..before.1.clone()
        };
        let mut old = existing(Model::with_colors(before.0, &shot, &LIGHT, colors.clone()))?;

        let is_focused = [before.1, after.1].map(|shot| !shot.focus.is_empty());
        let has_focus = is_focused.contains(&true);
        let mut focus: Vec<DVec3> = Vec::new();
        for (model, is_focused) in [&old, &new].into_iter().zip(is_focused) {
            if let Some(model) = model.as_ref().filter(|_| is_focused == has_focus) {
                focus.extend(model.focus.iter().map(|&p| p + model.origin));
            }
        }
        if focus.is_empty() {
            return Err(RenderError::Empty);
        }
        for model in [&mut old, &mut new].into_iter().flatten() {
            model.focus = focus.iter().map(|&p| p - model.origin).collect();
        }

        let layout = Layout {
            columns: 1,
            rows: after.1.views.len() as u32,
            ..Layout::new(2, after.1.size, content(after.1, &focus))
        };
        let side = |model: &Option<Model>, name: &str| match model {
            Some(model) => self.sheet(model, after.1, &layout, name),
            None => {
                let (width, height) = (layout.width, layout.rows * layout.height);
                let mut image = Image::plain(width, height, LIGHT.background);
                if layout.has_labels() {
                    overlay::name(&mut image, layout.area([0, 0]), &format!("{name}nothing"));
                }
                Ok(image)
            }
        };
        let mut image = side(&old, "before: ")?.beside(&side(&new, "after: ")?);
        let halves = [0, layout.width].map(|x| Area {
            height: image.height as i32,
            ..layout.area([x, 0])
        });
        overlay::borders(&mut image, halves.into_iter());
        if layout.has_labels() {
            let legend = old.map_or(colors, |old| old.legend);
            overlay::legend(&mut image, &legend, LIGHT.background);
        }
        Ok(image)
    }

    /// Draws a reference with the outline of the model, and next to it the model with
    /// everything that is missing or too much. Ignores the focus.
    pub fn render_comparison(
        &self,
        scene: &Scene,
        shot: &Shot,
        reference: &Reference,
    ) -> Result<(Image, Match), RenderError> {
        check(shot, Shot::MAX_VIEWS)?;
        if shot.mode == Mode::Uv {
            return Err(RenderError::Layout);
        }
        let (&[view], None) = (&shot.views[..], shot.section) else {
            return Err(RenderError::Comparison);
        };
        let model = Model::new(scene, shot, &LIGHT)?;
        let triangles = triangles_of(scene, shot.objects.as_deref(), model.origin)?;
        let own = Camera::extent(view, &model.points);
        let other = reference.extent();
        let content = own.max(other * (own.y / other.y));
        let layout = Layout {
            columns: 1,
            rows: 1,
            ..Layout::new(2, shot.size, content)
        };
        let size = dvec2(f64::from(layout.width), f64::from(layout.height));
        let camera = Camera::framing(view, &model.points, size.x / size.y);
        let camera = camera.with_depth_of(model.points.iter().copied());

        // The score must not depend on the size of the image
        let detail = OUTLINE_SIZE / size.max_element();
        let fine = (size * detail).round();
        let mask = Mask::of_triangles(&triangles, &camera, fine.to_array().map(|s| s as u32));
        let (placement, found) = reference.fit(&mask).ok_or(RenderError::Empty)?;
        let [min, max] = reference.bounds_on(placement).ok_or(RenderError::Empty)?;
        let middle = fine / 2.0;
        let reach = (min - middle).abs().max((max - middle).abs()) / middle;
        let factor = (reach.max_element() / VISIBLE).max(1.0);
        let camera = camera.widened(factor);
        let placement = placement.widened(factor, middle).reduced(detail);

        let tile = Tile {
            view,
            camera,
            x: 0,
            y: 0,
        };
        let pixels = self.draw(&model, None, &[tile], &layout, shot.mode)?;
        let mut right = Image {
            width: layout.width,
            height: layout.height,
            pixels,
        };
        let mut left = Image::plain(layout.width, layout.height, [255; 3]);
        let mask = Mask::of_triangles(&triangles, &camera, [layout.width, layout.height]);
        for (x, y) in (0..layout.height).flat_map(|y| (0..layout.width).map(move |x| (x, y))) {
            let pixel = dvec2(f64::from(x) + 0.5, f64::from(y) + 0.5);
            let there = placement.to_reference(pixel);
            let at = [x as i32, y as i32];
            left.fill(at, [1, 1], reference.color(there, placement.scale()), 1.0);
            match (mask.has(pixel), reference.has(there)) {
                (false, true) => right.fill(at, [1, 1], MISSING, 0.6),
                (true, false) => right.fill(at, [1, 1], EXTRA, 0.6),
                _ => {}
            }
        }
        for at in mask.border() {
            left.fill(at.map(|v| v as i32), [2, 2], OUTLINE, 1.0);
        }
        let area = layout.area([0, 0]);
        if area.has_labels() {
            overlay::name(&mut left, area, "reference");
        }
        annotate(&mut right, &[tile], &layout, None, |view| view.to_string());
        let mut image = left.beside(&right);
        let halves = [0, layout.width].map(|x| layout.area([x, 0]));
        overlay::borders(&mut image, halves.into_iter());
        if area.has_labels() {
            let entries = [
                ("model", OUTLINE),
                ("missing", MISSING),
                ("too much", EXTRA),
            ];
            let entries = entries.map(|(name, color)| (name.to_owned(), color));
            overlay::legend(&mut image, &entries, LIGHT.background);
        }
        Ok((image, found))
    }

    /// Draws all views of a shot, with labels that start with a text.
    fn sheet(
        &self,
        model: &Model,
        shot: &Shot,
        layout: &Layout,
        prefix: &str,
    ) -> Result<Image, RenderError> {
        let grid = model.grid();
        let tiles = arrange(&shot.views, model, grid.as_ref(), layout);
        let pixels = self.draw(model, grid.as_ref(), &tiles, layout, shot.mode)?;
        let mut image = Image {
            width: layout.columns * layout.width,
            height: layout.rows * layout.height,
            pixels,
        };
        annotate(
            &mut image,
            &tiles,
            layout,
            grid.as_ref(),
            |view| match model.section {
                Some(plane) => format!("{prefix}{view} cut at {plane}"),
                None => format!("{prefix}{view}"),
            },
        );
        Ok(image)
    }

    fn draw(
        &self,
        model: &Model,
        grid: Option<&Grid>,
        tiles: &[Tile],
        layout: &Layout,
        mode: Mode,
    ) -> Result<Vec<u8>, GpuError> {
        let device = &self.gpu.device;
        let (width, height) = (layout.columns * layout.width, layout.rows * layout.height);
        let eyes: Vec<Eye> = tiles
            .iter()
            .map(|tile| Eye {
                camera: tile.camera,
                area: [tile.x, tile.y, layout.width, layout.height],
                shows_ground: tile.view.shows_ground(),
                line_scale: 1.0,
            })
            .collect();
        let (encoder, image) = self.gpu.checked(|| {
            let image = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("image"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: COLOR_FORMAT,
                usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let mut encoder = device.create_command_encoder(&Default::default());
            self.painter.draw(
                device,
                &mut encoder,
                &self.painter.canvas(device, [width, height]),
                &image.create_view(&Default::default()),
                &Drawing::new(device, model, grid),
                &eyes,
                mode,
            );
            (encoder, image)
        })?;
        self.gpu.read_back(encoder, &image)
    }
}

/// Labels the views.
fn annotate(
    image: &mut Image,
    tiles: &[Tile],
    layout: &Layout,
    grid: Option<&Grid>,
    name: impl Fn(View) -> String,
) {
    overlay::borders(
        image,
        tiles.iter().map(|tile| layout.area([tile.x, tile.y])),
    );
    for tile in tiles {
        let area = layout.area([tile.x, tile.y]);
        if !area.has_labels() {
            continue;
        }
        overlay::name(image, area, &name(tile.view));
        overlay::axes(image, area, tile.view.axes());
        if !tile.view.has_perspective() {
            overlay::scale(image, area, tile.camera.pixel(layout.height));
        } else if let Some(grid) = grid.filter(|_| tile.view.shows_ground()) {
            overlay::grid(image, area, grid.spacing);
        }
    }
}

/// Places the cameras. Views without perspective share one scale.
fn arrange(views: &[View], model: &Model, grid: Option<&Grid>, layout: &Layout) -> Vec<Tile> {
    let aspect = f64::from(layout.width) / f64::from(layout.height);
    let cameras: Vec<Camera> = views
        .iter()
        .map(|&view| Camera::framing(view, &model.focus, aspect))
        .collect();
    let half_heights = cameras.iter().filter_map(Camera::half_height);
    let half_height = half_heights.fold(0.0, f64::max);
    let place = |(i, (&view, camera)): (usize, (&View, Camera))| {
        let corners = grid.map_or(&[][..], |g| &g.corners);
        let points = model.points.iter().chain(corners);
        Tile {
            view,
            camera: camera
                .with_half_height(half_height)
                .with_depth_of(points.copied()),
            x: i as u32 % layout.columns * layout.width,
            y: i as u32 / layout.columns * layout.height,
        }
    };
    views.iter().zip(cameras).enumerate().map(place).collect()
}
