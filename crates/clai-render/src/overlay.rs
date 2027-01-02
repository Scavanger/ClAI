//! Labels on the finished image: names of the views, axes, scale and colours of tags.

use crate::image::{FONT_SIZE, Image, text_width};
use crate::model::round_number;
use crate::theme::LIGHT;
use clai_mesh::glam::{DMat3, DVec3};

const TEXT: [u8; 3] = [32, 36, 42];
const PLATE: [u8; 3] = [255, 255, 255];
const BORDER: [u8; 3] = [150, 156, 165];

/// Views smaller than this get no labels.
const MIN_SIZE: i32 = 120;
const SPACE: i32 = 6;

/// The part of the image that belongs to one view.
#[derive(Clone, Copy)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Area {
    pub fn has_labels(self) -> bool {
        self.width.min(self.height) >= MIN_SIZE
    }
}

fn plate(image: &mut Image, [x, y]: [i32; 2], text: &str) {
    let size = [text_width(text) + 6, FONT_SIZE[1] + 2];
    image.fill([x - 3, y - 1], size, PLATE, 0.75);
    image.text([x, y], text, TEXT);
}

/// Writes the name of the view into the upper left corner.
pub fn name(image: &mut Image, area: Area, text: &str) {
    plate(image, [area.x + SPACE, area.y + SPACE], text);
}

/// Draws the axes of the scene into the lower left corner.
pub fn axes(image: &mut Image, area: Area, camera: DMat3) {
    const LENGTH: f64 = 24.0;
    let center = [
        f64::from(area.x + SPACE) + LENGTH + 6.0,
        f64::from(area.y + area.height - SPACE) - LENGTH - 8.0,
    ];
    let turn = camera.transpose();
    let mut axes = [DVec3::X, DVec3::Y, DVec3::Z]
        .map(|axis| turn * axis)
        .into_iter()
        .zip(LIGHT.axes)
        .collect::<Vec<_>>();
    axes.sort_by(|a, b| a.0.z.total_cmp(&b.0.z));
    for (direction, (name, color)) in axes {
        // Seen from the front it would only be a dot
        if direction.truncate().length() < 0.2 {
            continue;
        }
        let at = |length: f64| {
            [
                (center[0] + length * direction.x) as f32,
                (center[1] - length * direction.y) as f32,
            ]
        };
        image.line(at(0.0), at(LENGTH), 2.0, color);
        let [x, y] = at(LENGTH + 7.0);
        let corner = [
            x.round() as i32 - FONT_SIZE[0] / 2,
            y.round() as i32 - FONT_SIZE[1] / 2,
        ];
        image.text(corner, name, color);
    }
}

/// Draws a line with a round length into the lower right corner. `pixel` is the width of a
/// pixel in the scene.
pub fn scale(image: &mut Image, area: Area, pixel: f64) {
    let length = round_number(pixel * f64::from(area.width) / 4.0);
    let width = (length / pixel).round() as i32;
    let right = area.x + area.width - SPACE - 2;
    let bottom = area.y + area.height - SPACE - 2;
    let text = meters(length);
    let left = right - width.max(text_width(&text));
    plate(image, [left, bottom - 8 - FONT_SIZE[1]], &text);
    let y = bottom as f32 - 3.0;
    let ends = [right - width, right].map(|x| x as f32);
    image.line([ends[0], y], [ends[1], y], 2.0, TEXT);
    for x in ends {
        image.line([x, y - 4.0], [x, y + 4.0], 2.0, TEXT);
    }
}

/// Writes the distance between the lines on the ground into the lower right corner.
pub fn grid(image: &mut Image, area: Area, spacing: f64) {
    let text = format!("grid {}", meters(spacing));
    let x = area.x + area.width - SPACE - text_width(&text);
    let y = area.y + area.height - SPACE - FONT_SIZE[1];
    plate(image, [x, y], &text);
}

pub fn meters(value: f64) -> String {
    let decimals = -(value * 1.001).log10().floor();
    format!("{value:.*} m", decimals.max(0.0) as usize)
}

/// Draws a line around each view if there are several.
pub fn borders(image: &mut Image, areas: impl Iterator<Item = Area>) {
    for area in areas {
        if area.x > 0 {
            image.fill([area.x - 1, area.y], [2, area.height], BORDER, 1.0);
        }
        if area.y > 0 {
            image.fill([area.x, area.y - 1], [area.width, 2], BORDER, 1.0);
        }
    }
}

const MAX_ENTRIES: usize = 24;

/// Writes a sentence below the image.
pub fn note(image: &mut Image, text: &str, background: [u8; 3]) {
    let top = image.height as i32;
    image.grow((FONT_SIZE[1] + 2 * SPACE) as u32, background);
    image.text([SPACE, top + SPACE], text, TEXT);
}

/// Lists colours and their names below the image.
pub fn legend(image: &mut Image, entries: &[(String, [u8; 3])], background: [u8; 3]) {
    const ROW: i32 = 22;
    const SWATCH: i32 = 14;
    let mut shown: Vec<(String, Option<[u8; 3]>)> = entries
        .iter()
        .take(MAX_ENTRIES)
        .map(|(name, color)| (name.clone(), Some(*color)))
        .collect();
    if entries.len() > MAX_ENTRIES {
        shown.push((format!("+{} more", entries.len() - MAX_ENTRIES), None));
    }
    let width = image.width as i32;
    let mut placed = Vec::new();
    let (mut x, mut row) = (SPACE, 0);
    for (name, color) in shown {
        let needed = SWATCH + 6 + text_width(&name) + 14;
        if x > SPACE && x + needed > width {
            (x, row) = (SPACE, row + 1);
        }
        placed.push((x, row, name, color));
        x += needed;
    }
    if placed.is_empty() {
        return;
    }
    let top = image.height as i32;
    image.grow(((row + 1) * ROW + 4) as u32, background);
    image.fill([0, top], [width, 1], BORDER, 1.0);
    for (x, row, name, color) in placed {
        let y = top + 4 + row * ROW;
        if let Some(color) = color {
            image.fill([x, y + 1], [SWATCH, SWATCH], TEXT, 1.0);
            image.fill([x + 1, y + 2], [SWATCH - 2, SWATCH - 2], color, 1.0);
        }
        image.text([x + SWATCH + 6, y], &name, TEXT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_are_written_without_rounding_errors() {
        for (value, text) in [
            (0.1, "0.1 m"),
            (0.002, "0.002 m"),
            (0.5, "0.5 m"),
            (20.0, "20 m"),
        ] {
            assert_eq!(meters(round_number(value)), text);
        }
    }

    #[test]
    fn drawing_outside_of_the_image_is_ignored() {
        let mut image = Image {
            width: 10,
            height: 10,
            pixels: vec![255; 400],
        };
        image.text([-20, 5], "Größe \u{1F600}", TEXT);
        image.line([-5.0, -5.0], [30.0, 20.0], 3.0, TEXT);
        legend(&mut image, &[("long name".to_owned(), TEXT)], PLATE);
        assert_eq!(image.pixels.len(), 40 * image.height as usize);
    }
}
