//! Compares the outline of a model with an image of the real thing.
//!
//! Everything here is calculated without a graphics adapter, so scripts can try many sizes and
//! keep the best one.

use crate::RenderError;
use crate::camera::{Camera, View};
use crate::image::Image;
use crate::model::triangles_of;
use clai_mesh::glam::{DVec2, DVec3, dvec2};
use clai_scene::{NodeId, Scene};
use image::{DynamicImage, ImageDecoder, ImageReader, Limits};
use std::collections::VecDeque;
use std::fmt;
use std::io::Cursor;

/// Larger images are reduced to this width or height.
const MAX_SIZE: u32 = 1024;
/// Larger files are not read at all.
const MAX_FILE_SIZE: u32 = 16_384;
const MAX_MEMORY: u64 = 1 << 30;

/// Largest difference of a colour value within a plain background.
const SAME_COLOR: u8 = 24;
/// Largest step between two pixels of a background that changes slowly, and how far it may get
/// away from the usual colour in this way. Soft shadows belong to it.
const SMALL_STEP: u8 = 4;
const MAX_DRIFT: u8 = 64;
/// Part of the outer pixels that may belong to the object.
const MAX_CROPPED: f64 = 0.4;
/// Holes in the object are larger than this part of the image, everything else is a highlight.
const MIN_HOLE: f64 = 5e-4;
/// Half the width of lines that may be a horizon or the edge of a table, relative to the image.
const LINE: f64 = 2e-3;
/// Smaller pieces are dirt, relative to the largest one.
const MIN_PIECE: f64 = 0.01;

/// Longer side of the outline of a model in pixels.
pub(crate) const OUTLINE_SIZE: f64 = 512.0;

#[derive(Debug, thiserror::Error)]
pub enum ReferenceError {
    #[error("this is not a PNG, JPEG or WebP image: {0}")]
    Format(#[from] image::ImageError),
    #[error("cannot read the image: {0}")]
    Read(#[from] std::io::Error),
    #[error(
        "the object cannot be told from the background, use an image with a plain or transparent \
         background around the whole object"
    )]
    Background,
}

/// An image of the real thing, and which of its pixels show it.
#[derive(Clone, Debug)]
pub struct Reference {
    pub(crate) image: Image,
    mask: Mask,
}

/// Which pixels show something.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Mask {
    width: usize,
    height: usize,
    cells: Vec<bool>,
}

/// How well an outline fits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Match {
    /// Common area divided by the area that both cover together, from 0 to 1.
    pub score: f64,
    /// Width divided by height of the model and of the reference.
    pub proportions: [f64; 2],
    /// Area that only the reference has, relative to its whole area, and where most of it is.
    pub missing: (f64, &'static str),
    /// The same for the area that only the model has.
    pub extra: (f64, &'static str),
}

/// Smaller differences are not worth mentioning.
const NOTABLE: f64 = 0.005;

impl fmt::Display for Match {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let percent = |part: f64| (100.0 * part).round();
        write!(f, "match {} %", (1000.0 * self.score).round() / 10.0)?;
        let [model, wanted] = self.proportions;
        if (model / wanted - 1.0).abs() > NOTABLE {
            write!(f, ", width/height {model:.2} instead of {wanted:.2}")?;
        }
        for (name, (area, place)) in [("missing", self.missing), ("too much", self.extra)] {
            if area > NOTABLE {
                write!(f, ", {name} {} % (mostly {place})", percent(area).max(1.0))?;
            }
        }
        Ok(())
    }
}

/// Places the pixels of a model on a reference.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Placement {
    /// Pixels of the reference for each pixel of the model.
    scale: f64,
    /// The pixel of the reference at the corner of the model.
    origin: DVec2,
}

impl Placement {
    pub fn scale(self) -> f64 {
        self.scale
    }

    pub fn to_reference(self, pixel: DVec2) -> DVec2 {
        self.origin + pixel * self.scale
    }

    fn to_model(self, pixel: DVec2) -> DVec2 {
        (pixel - self.origin) / self.scale
    }

    /// The same place after the camera of the model shows more around this pixel.
    pub fn widened(self, factor: f64, middle: DVec2) -> Self {
        Self {
            scale: self.scale * factor,
            origin: self.origin + middle * (1.0 - factor) * self.scale,
        }
    }

    /// The same place if the image of the model has less pixels.
    pub fn reduced(self, factor: f64) -> Self {
        Self {
            scale: self.scale * factor,
            ..self
        }
    }
}

impl Reference {
    /// Reads a PNG, JPEG or WebP file and searches the object in it.
    pub fn read(bytes: &[u8]) -> Result<Self, ReferenceError> {
        let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
        let mut limits = Limits::default();
        limits.max_image_width = Some(MAX_FILE_SIZE);
        limits.max_image_height = Some(MAX_FILE_SIZE);
        limits.max_alloc = Some(MAX_MEMORY);
        reader.limits(limits);
        let mut decoder = reader.into_decoder()?;
        // Photos are often stored lying on the side
        let orientation = decoder.orientation()?;
        let mut image = DynamicImage::from_decoder(decoder)?;
        image.apply_orientation(orientation);
        if image.width().max(image.height()) > MAX_SIZE {
            image = image.thumbnail(MAX_SIZE, MAX_SIZE);
        }
        let image = image.to_rgba8();
        let image = Image {
            width: image.width(),
            height: image.height(),
            pixels: image.into_raw(),
        };
        Self::new(image)
    }

    fn new(mut image: Image) -> Result<Self, ReferenceError> {
        let mask = Mask::of_object(&image).ok_or(ReferenceError::Background)?;
        // Transparent parts look white from now on
        for pixel in image.pixels.as_chunks_mut::<4>().0 {
            let alpha = f32::from(pixel[3]) / 255.0;
            for value in &mut pixel[..3] {
                *value = (255.0 + (f32::from(*value) - 255.0) * alpha).round() as u8;
            }
            pixel[3] = 255;
        }
        Ok(Self { image, mask })
    }

    /// The mean colour of a square around a place. White outside of the image.
    pub(crate) fn color(&self, middle: DVec2, size: f64) -> [u8; 3] {
        const STEPS: [f64; 3] = [-1.0 / 3.0, 0.0, 1.0 / 3.0];
        let mut sum = [0u32; 3];
        for (x, y) in STEPS.iter().flat_map(|&x| STEPS.map(|y| (x, y))) {
            let color = match self.mask.index(middle + dvec2(x, y) * size) {
                Some(i) => {
                    let (x, y) = (i % self.mask.width, i / self.mask.width);
                    self.image.pixel(x as u32, y as u32)
                }
                None => [255; 3],
            };
            for (sum, value) in sum.iter_mut().zip(color) {
                *sum += u32::from(value);
            }
        }
        sum.map(|sum| (sum / 9) as u8)
    }

    /// Whether the object is at this place.
    pub(crate) fn has(&self, pixel: DVec2) -> bool {
        self.mask.has(pixel)
    }

    /// Width and height of the object in pixels.
    pub(crate) fn extent(&self) -> DVec2 {
        self.mask
            .bounds()
            .map_or(DVec2::ONE, |[min, max]| max - min)
    }

    /// Places the outline of a model on this image and compares them.
    pub(crate) fn fit(&self, model: &Mask) -> Option<(Placement, Match)> {
        let placement = model.fit(&self.mask)?;
        Some((placement, model.compare(&self.mask, placement)?))
    }

    /// The corners of the object in pixels of the model.
    pub(crate) fn bounds_on(&self, placement: Placement) -> Option<[DVec2; 2]> {
        Some(self.mask.bounds()?.map(|corner| placement.to_model(corner)))
    }
}

impl Mask {
    fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            cells: vec![false; width * height],
        }
    }

    /// Triangles as a camera sees them.
    pub fn of_triangles(
        triangles: &[[DVec3; 3]],
        camera: &Camera,
        [width, height]: [u32; 2],
    ) -> Self {
        let mut mask = Self::new(width as usize, height as usize);
        let matrix = camera.projection_matrix() * camera.view_matrix();
        let size = dvec2(f64::from(width), f64::from(height));
        let place = |p: DVec3| {
            let p = matrix.project_point3(p);
            dvec2(p.x + 1.0, 1.0 - p.y) / 2.0 * size
        };
        for triangle in triangles {
            mask.fill(triangle.map(place));
        }
        mask
    }

    /// Fills the pixels whose middle is in a triangle.
    fn fill(&mut self, [a, b, c]: [DVec2; 3]) {
        let area = (b - a).perp_dot(c - a);
        if area == 0.0 || !area.is_finite() {
            return;
        }
        let side = area.signum();
        let (min, max) = (a.min(b).min(c), a.max(b).max(c));
        let range = |min: f64, max: f64, end: usize| {
            let first = (min - 0.5).ceil().max(0.0) as usize;
            let last = (max - 0.5).floor();
            first..(last + 1.0).clamp(0.0, end as f64) as usize
        };
        for y in range(min.y, max.y, self.height) {
            for x in range(min.x, max.x, self.width) {
                let p = dvec2(x as f64 + 0.5, y as f64 + 0.5);
                let inside = |a: DVec2, b: DVec2| (b - a).perp_dot(p - a) * side >= 0.0;
                if inside(a, b) && inside(b, c) && inside(c, a) {
                    self.cells[y * self.width + x] = true;
                }
            }
        }
    }

    /// Searches the object in an image. `None` if the background is not plain.
    fn of_object(image: &Image) -> Option<Self> {
        let (width, height) = (image.width as usize, image.height as usize);
        let pixels = image.pixels.as_chunks::<4>().0;
        let clear = pixels.iter().filter(|p| p[3] < 128).count();
        let mut mask = Self::new(width, height);
        if clear as f64 > 0.01 * pixels.len() as f64 {
            for (cell, pixel) in mask.cells.iter_mut().zip(pixels) {
                *cell = pixel[3] >= 128;
            }
        } else {
            let background = find_background(pixels, width, height)?;
            for (cell, is_background) in mask.cells.iter_mut().zip(background) {
                *cell = !is_background;
            }
            mask.remove_lines();
        }
        // Dirt and noise
        let pieces = mask.pieces(true);
        let largest = pieces.iter().map(Vec::len).max()?;
        let least = MIN_PIECE * largest as f64;
        for piece in pieces.iter().filter(|piece| (piece.len() as f64) < least) {
            piece.iter().for_each(|&i| mask.cells[i] = false);
        }
        Some(mask)
    }

    /// Removes thin lines that lead out of the image. The object itself is completely in it.
    fn remove_lines(&mut self) {
        let radius = (LINE * self.width.max(self.height) as f64).round().max(1.0) as usize;
        let thick = self.grown(false, radius).grown(true, radius);
        if !thick.cells.contains(&true) {
            return;
        }
        let mut thin = self.clone();
        for (cell, is_thick) in thin.cells.iter_mut().zip(thick.cells) {
            *cell &= !is_thick;
        }
        let (width, height) = (self.width, self.height);
        for piece in thin.pieces(true) {
            if piece.iter().any(|&i| is_outermost(i, width, height)) {
                piece.into_iter().for_each(|i| self.cells[i] = false);
            }
        }
    }

    /// Lets the areas with this value grow to all sides.
    fn grown(&self, value: bool, radius: usize) -> Self {
        let mut result = self.clone();
        for is_row in [true, false] {
            let before = result.cells.clone();
            for (i, cell) in result.cells.iter_mut().enumerate() {
                let (at, count, step) = match is_row {
                    true => (i % self.width, self.width, 1),
                    false => (i / self.width, self.height, self.width),
                };
                let (back, ahead) = (radius.min(at), radius.min(count - 1 - at));
                let mut near = (i - back * step..=i + ahead * step).step_by(step);
                if near.any(|i| before[i] == value) {
                    *cell = value;
                }
            }
        }
        result
    }

    /// The connected areas of cells with this value.
    fn pieces(&self, value: bool) -> Vec<Vec<usize>> {
        let mut is_known = vec![false; self.cells.len()];
        let mut pieces = Vec::new();
        for first in 0..self.cells.len() {
            if is_known[first] || self.cells[first] != value {
                continue;
            }
            is_known[first] = true;
            let mut piece = vec![first];
            let mut next = 0;
            while next < piece.len() {
                for i in neighbours(piece[next], self.width, self.height) {
                    if !is_known[i] && self.cells[i] == value {
                        is_known[i] = true;
                        piece.push(i);
                    }
                }
                next += 1;
            }
            pieces.push(piece);
        }
        pieces
    }

    fn index(&self, pixel: DVec2) -> Option<usize> {
        let size = dvec2(self.width as f64, self.height as f64);
        let is_inside = pixel.cmpge(DVec2::ZERO).all() && pixel.cmplt(size).all();
        is_inside.then(|| pixel.y as usize * self.width + pixel.x as usize)
    }

    pub fn has(&self, pixel: DVec2) -> bool {
        self.index(pixel).is_some_and(|i| self.cells[i])
    }

    /// The filled pixels next to empty ones.
    pub fn border(&self) -> impl Iterator<Item = [usize; 2]> + '_ {
        let filled = (0..self.cells.len()).filter(|&i| self.cells[i]);
        let border = filled.filter(|&i| {
            let mut around = neighbours(i, self.width, self.height);
            around.any(|next| !self.cells[next])
        });
        border.map(|i| [i % self.width, i / self.width])
    }

    /// The middle of every filled pixel in rows and columns with this distance.
    fn filled(&self, step: usize) -> impl Iterator<Item = DVec2> + '_ {
        let rows = (step / 2..self.height).step_by(step);
        rows.flat_map(move |y| {
            let columns = (step / 2..self.width).step_by(step);
            let filled = columns.filter(move |x| self.cells[y * self.width + x]);
            filled.map(move |x| dvec2(x as f64 + 0.5, y as f64 + 0.5))
        })
    }

    /// The corners of the box around everything.
    fn bounds(&self) -> Option<[DVec2; 2]> {
        let half = DVec2::splat(0.5);
        self.filled(1)
            .map(|p| [p - half, p + half])
            .reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])])
    }

    /// Places this outline of a model on the one of a reference so that they fit as well as
    /// possible. Without a common scale, only their form can be compared.
    pub fn fit(&self, reference: &Self) -> Option<Placement> {
        let (own, other) = (self.bounds()?, reference.bounds()?);
        let size = own[1] - own[0];
        let ratio = (other[1] - other[0]) / size;
        let middles = [own, other].map(|[min, max]| (min + max) / 2.0);
        // A scale and the offset of the middle from the one of the reference
        let placement = |[scale, x, y]: [f64; 3]| Placement {
            scale,
            origin: middles[1] + dvec2(x, y) * scale * size - middles[0] * scale,
        };
        let coarse = Samples::new(self, reference, (self.width.max(self.height) / 128).max(1));
        let fine = Samples::new(self, reference, 2);
        let score = |values: [f64; 3], samples: &Samples| samples.score(placement(values));
        let starts = [ratio.x, ratio.y, (ratio.x * ratio.y).sqrt()].map(|s| [s, 0.0, 0.0]);
        let mut best = starts[0];
        for start in starts {
            if score(start, &coarse) > score(best, &coarse) {
                best = start;
            }
        }
        for (samples, mut width, least) in [(&coarse, 0.08, 0.01), (&fine, 0.005, 0.001)] {
            let mut reached = score(best, samples);
            while width >= least {
                let mut is_better = false;
                for (i, side) in [
                    (0, 1.0),
                    (0, -1.0),
                    (1, 1.0),
                    (1, -1.0),
                    (2, 1.0),
                    (2, -1.0),
                ] {
                    let mut next = best;
                    match i {
                        0 => next[0] *= 1.0 + side * width,
                        _ => next[i] += side * width,
                    }
                    let found = score(next, samples);
                    if found > reached {
                        (best, reached, is_better) = (next, found, true);
                    }
                }
                if !is_better {
                    width /= 2.0;
                }
            }
        }
        Some(placement(best))
    }

    pub fn compare(&self, reference: &Self, placement: Placement) -> Option<Match> {
        let boxes = [self.bounds()?, reference.bounds()?];
        let proportions = boxes.map(|[min, max]| (max.x - min.x) / (max.y - min.y));
        let [min, max] = boxes[1];
        // Counts for three rows and columns of the box around the reference
        let place = |pixel: DVec2| {
            let cell = (pixel - min) / (max - min) * 3.0;
            let [x, y] = cell.to_array().map(|v| v.clamp(0.0, 2.0) as usize);
            3 * y + x
        };
        let (mut missing, mut extra) = ([0.0; 9], [0.0; 9]);
        let mut all = 0.0;
        for pixel in reference.filled(1) {
            all += 1.0;
            if !self.has(placement.to_model(pixel)) {
                missing[place(pixel)] += 1.0;
            }
        }
        for pixel in self.filled(1) {
            let pixel = placement.to_reference(pixel);
            if !reference.has(pixel) {
                extra[place(pixel)] += placement.scale * placement.scale;
            }
        }
        let describe = |cells: [f64; 9]| {
            let most = (0..9).max_by(|&a, &b| cells[a].total_cmp(&cells[b]));
            (cells.iter().sum::<f64>() / all, PLACES[most.unwrap_or(4)])
        };
        let (missing, extra) = (describe(missing), describe(extra));
        Some(Match {
            score: (1.0 - missing.0) / (1.0 + extra.0),
            proportions,
            missing,
            extra,
        })
    }
}

/// Every few pixels of the outline of a model, to compare it quickly.
struct Samples<'a> {
    pixels: Vec<DVec2>,
    reference: &'a Mask,
    /// Filled area of the reference for each of the pixels.
    area: f64,
}

impl<'a> Samples<'a> {
    fn new(model: &Mask, reference: &'a Mask, step: usize) -> Self {
        let filled = reference.cells.iter().filter(|cell| **cell).count();
        Self {
            pixels: model.filled(step).collect(),
            reference,
            area: filled as f64 / (step * step) as f64,
        }
    }

    /// Common area divided by the whole area of both.
    fn score(&self, placement: Placement) -> f64 {
        let is_common = |pixel: &&DVec2| self.reference.has(placement.to_reference(**pixel));
        let common = self.pixels.iter().filter(is_common).count() as f64;
        let other = self.area / (placement.scale * placement.scale);
        // Counting pixels is not exact
        common / (self.pixels.len() as f64 + (other - common).max(0.0))
    }
}

const PLACES: [&str; 9] = [
    "top left",
    "top",
    "top right",
    "left",
    "middle",
    "right",
    "bottom left",
    "bottom",
    "bottom right",
];

fn neighbours(i: usize, width: usize, height: usize) -> impl Iterator<Item = usize> {
    let (x, y) = (i % width, i / width);
    let sides = [
        (x > 0).then(|| i - 1),
        (x + 1 < width).then(|| i + 1),
        (y > 0).then(|| i - width),
        (y + 1 < height).then(|| i + width),
    ];
    sides.into_iter().flatten()
}

/// Whether a pixel is at the edge of the image.
fn is_outermost(i: usize, width: usize, height: usize) -> bool {
    let (x, y) = (i % width, i / width);
    x == 0 || y == 0 || x + 1 == width || y + 1 == height
}

fn difference(a: [u8; 4], b: [u8; 4]) -> u8 {
    let differences = a[..3].iter().zip(&b[..3]).map(|(a, b)| a.abs_diff(*b));
    differences.max().unwrap_or(0)
}

/// Which pixels belong to the background. It surrounds the object and has one colour that may
/// change slowly.
fn find_background(pixels: &[[u8; 4]], width: usize, height: usize) -> Option<Vec<bool>> {
    let outside = (0..pixels.len()).filter(|&i| is_outermost(i, width, height));
    let outside: Vec<usize> = outside.collect();
    let usual = [0, 1, 2, 3].map(|channel| {
        let mut values: Vec<u8> = outside.iter().map(|&i| pixels[i][channel]).collect();
        values.sort_unstable();
        values[values.len() / 2]
    });
    let mut is_background = vec![false; pixels.len()];
    let mut open: VecDeque<usize> = VecDeque::new();
    for &i in &outside {
        if difference(pixels[i], usual) <= SAME_COLOR {
            is_background[i] = true;
            open.push_back(i);
        }
    }
    if (outside.len() - open.len()) as f64 > MAX_CROPPED * outside.len() as f64 {
        return None;
    }
    while let Some(i) = open.pop_front() {
        for next in neighbours(i, width, height) {
            let drift = difference(pixels[next], usual);
            let is_similar = drift <= SAME_COLOR
                || drift <= MAX_DRIFT && difference(pixels[next], pixels[i]) <= SMALL_STEP;
            if !is_background[next] && is_similar {
                is_background[next] = true;
                open.push_back(next);
            }
        }
    }
    // Through the handle of a cup one sees the same background
    let mut holes = Mask::new(width, height);
    for (i, cell) in holes.cells.iter_mut().enumerate() {
        *cell = !is_background[i] && difference(pixels[i], usual) <= SAME_COLOR / 2;
    }
    let least = MIN_HOLE * pixels.len() as f64;
    for hole in holes.pieces(true) {
        if hole.len() as f64 > least {
            hole.into_iter().for_each(|i| is_background[i] = true);
        }
    }
    let object = is_background.iter().filter(|b| !**b).count();
    (object > 0 && object < pixels.len()).then_some(is_background)
}

/// Compares the outline of objects, or of the whole scene, with a reference.
pub fn compare(
    scene: &Scene,
    objects: Option<&[NodeId]>,
    view: View,
    reference: &Reference,
) -> Result<Match, RenderError> {
    let triangles = triangles_of(scene, objects, DVec3::ZERO)?;
    let points: Vec<DVec3> = triangles.iter().flatten().copied().collect();
    if points.is_empty() {
        return Err(RenderError::Empty);
    }
    let extent = Camera::extent(view, &points);
    let size = (extent / extent.max_element() * OUTLINE_SIZE).max(DVec2::splat(16.0));
    let size = size.round();
    let camera = Camera::framing(view, &points, size.x / size.y).with_depth_of(points);
    let size = size.to_array().map(|side| side as u32);
    let mask = Mask::of_triangles(&triangles, &camera, size);
    let (_, found) = reference.fit(&mask).ok_or(RenderError::Empty)?;
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clai_mesh::glam::dvec3;
    use clai_mesh::primitives;
    use image::{ImageFormat, Rgba, RgbaImage};
    use std::sync::Arc;

    const SIZE: u32 = 200;

    /// A ring with a foot. Transparent where nothing is.
    fn cup() -> RgbaImage {
        RgbaImage::from_fn(SIZE, SIZE, |x, y| {
            let distance = (f64::from(x) - 100.0).hypot(f64::from(y) - 80.0);
            let is_foot = (60..140).contains(&x) && (130..160).contains(&y);
            match (30.0..60.0).contains(&distance) || is_foot {
                true => Rgba([150 + (x / 8) as u8, 60, 40, 255]),
                false => Rgba([0; 4]),
            }
        })
    }

    /// The same in front of something.
    fn in_front_of(color: impl Fn(u32, u32) -> [u8; 3]) -> RgbaImage {
        let mut image = cup();
        for (x, y, pixel) in image.enumerate_pixels_mut() {
            if pixel[3] == 0 {
                let [r, g, b] = color(x, y);
                *pixel = Rgba([r, g, b, 255]);
            }
        }
        image
    }

    fn encode(image: &RgbaImage, format: ImageFormat) -> Vec<u8> {
        let mut file = Cursor::new(Vec::new());
        let image = DynamicImage::ImageRgba8(image.clone());
        match format {
            ImageFormat::Jpeg => image.to_rgb8().write_to(&mut file, format),
            _ => image.write_to(&mut file, format),
        }
        .unwrap();
        file.into_inner()
    }

    fn share_of_same(a: &Mask, b: &Mask) -> f64 {
        let same = a.cells.iter().zip(&b.cells).filter(|(a, b)| a == b);
        same.count() as f64 / a.cells.len() as f64
    }

    #[test]
    fn the_object_is_found_on_plain_backgrounds() {
        let expected = Reference::read(&encode(&cup(), ImageFormat::Png))
            .unwrap()
            .mask;
        let inside = expected.filled(1).count() as f64 / f64::from(SIZE * SIZE);
        assert!((0.2..0.3).contains(&inside), "{inside}");
        let noise = |x: u32, y: u32| ((x * 7919 + y * 104_729) % 11) as u8;
        let shadow = |x: u32, y: u32| {
            let distance = (f64::from(x) - 100.0).hypot(4.0 * (f64::from(y) - 165.0));
            (50.0 * (1.0 - distance / 90.0).max(0.0)) as u8
        };
        for (name, image) in [
            ("white", in_front_of(|_, _| [255; 3])),
            ("noise", in_front_of(|x, y| [230 + noise(x, y); 3])),
            (
                "gradient",
                in_front_of(|_, y| [200, 210, 180 + (y / 4) as u8]),
            ),
            ("shadow", in_front_of(|x, y| [240 - shadow(x, y); 3])),
            (
                "horizon",
                in_front_of(|_, y| [if (150..152).contains(&y) { 160 } else { 240 }; 3]),
            ),
        ] {
            for format in [ImageFormat::Png, ImageFormat::Jpeg] {
                let found = Reference::read(&encode(&image, format)).unwrap();
                let same = share_of_same(&found.mask, &expected);
                assert!(same > 0.98, "{name} {format:?}: {same}");
                let [found, expected] = [&found.mask, &expected].map(|mask| mask.bounds().unwrap());
                let corners = found.iter().zip(expected);
                let apart = corners.map(|(a, b)| (*a - b).abs().max_element());
                assert!(
                    apart.fold(0.0, f64::max) < 3.0,
                    "{name} {format:?}: {found:?}"
                );
            }
        }
        let busy = in_front_of(|x, y| [((x * y) % 256) as u8, (x % 256) as u8, (y % 200) as u8]);
        for image in [busy, RgbaImage::from_pixel(20, 20, Rgba([9, 9, 9, 255]))] {
            let result = Reference::read(&encode(&image, ImageFormat::Png));
            assert!(
                matches!(result, Err(ReferenceError::Background)),
                "{result:?}"
            );
        }
        let result = Reference::read(b"no image");
        assert!(matches!(result, Err(ReferenceError::Format(_))));
    }

    #[test]
    fn position_and_size_do_not_matter() {
        let block = |at: DVec3, size: DVec3| {
            let mut scene = Scene::new();
            let mesh = primitives::cuboid(size, [1; 3]).unwrap();
            let id = scene.add("block", Some(Arc::new(mesh))).unwrap();
            let mut transform = scene.node(id).unwrap().transform();
            transform.translation = at;
            scene.set_transform(id, transform).unwrap();
            scene
        };
        // 40 pixels wide and 80 high, far from the middle
        let image = RgbaImage::from_fn(300, 200, |x, y| {
            let is_inside = (220..260).contains(&x) && (20..100).contains(&y);
            let value = if is_inside { 20 } else { 250 };
            Rgba([value, value, value, 255])
        });
        let reference = Reference::read(&encode(&image, ImageFormat::Png)).unwrap();
        let compare = |size: DVec3, view: View| {
            let scene = block(dvec3(5.0, -3.0, 2.0), size);
            compare(&scene, None, view, &reference).unwrap()
        };
        let same = compare(dvec3(1.0, 2.0, 7.0), View::Front);
        assert!(same.score > 0.98, "{same}");
        assert!(same.score <= 1.0, "{same}");
        let side = compare(dvec3(7.0, 0.3, 0.15), View::Right);
        assert!(side.score > 0.98, "{side}");
        let wide = compare(dvec3(2.0, 2.0, 1.0), View::Front);
        // At the same area, half of the block is beside the reference
        assert!((0.45..0.6).contains(&wide.score), "{wide}");
        let text = wide.to_string();
        assert!(text.contains("width/height 1.00 instead of 0.50"), "{text}");
        assert!(
            compare(
                dvec3(1.0, 1.0, 1.0),
                View::Angle {
                    yaw: 30.0,
                    pitch: 20.0
                }
            )
            .score
                < 0.8
        );
    }
}
