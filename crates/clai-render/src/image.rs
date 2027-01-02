//! Images in main memory, and drawing simple shapes into them.

use embedded_graphics::image::GetPixel;
use embedded_graphics::mono_font::{MonoFont, iso_8859_1::FONT_9X15};
use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::{OriginDimensions, Point};

const FONT: MonoFont = FONT_9X15;
/// Width and height of a character.
pub(crate) const FONT_SIZE: [i32; 2] = [9, 15];

/// Width of a text in pixels.
pub(crate) fn text_width(text: &str) -> i32 {
    text.chars().count() as i32 * FONT_SIZE[0]
}

/// An image with four bytes per pixel: red, green, blue and an unused one.
#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Image({}x{})", self.width, self.height)
    }
}

impl Image {
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 3] {
        let i = 4 * (y as usize * self.width as usize + x as usize);
        [self.pixels[i], self.pixels[i + 1], self.pixels[i + 2]]
    }

    /// Adds rows of one colour at the bottom.
    pub(crate) fn grow(&mut self, rows: u32, [r, g, b]: [u8; 3]) {
        let count = rows as usize * self.width as usize;
        self.pixels.extend([r, g, b, 255].repeat(count));
        self.height += rows;
    }

    /// An image of one colour.
    pub(crate) fn plain(width: u32, height: u32, [r, g, b]: [u8; 3]) -> Self {
        Self {
            width,
            height,
            pixels: [r, g, b, 255].repeat(width as usize * height as usize),
        }
    }

    /// Puts an image with the same height to the right.
    pub(crate) fn beside(&self, right: &Self) -> Self {
        let rows = |image: &Self| 4 * image.width as usize;
        let left_rows = self.pixels.chunks_exact(rows(self));
        let pairs = left_rows.zip(right.pixels.chunks_exact(rows(right)));
        Self {
            width: self.width + right.width,
            height: self.height,
            pixels: pairs
                .flat_map(|(a, b)| a.iter().chain(b))
                .copied()
                .collect(),
        }
    }

    /// Mixes a colour into one pixel. Positions outside of the image are ignored.
    fn blend(&mut self, x: i32, y: i32, color: [u8; 3], opacity: f32) {
        let is_inside = (0..self.width as i32).contains(&x) && (0..self.height as i32).contains(&y);
        if !is_inside {
            return;
        }
        let i = 4 * (y as usize * self.width as usize + x as usize);
        for (old, new) in self.pixels[i..i + 3].iter_mut().zip(color) {
            let mixed = f32::from(*old) + (f32::from(new) - f32::from(*old)) * opacity;
            *old = mixed.round() as u8;
        }
    }

    pub(crate) fn fill(
        &mut self,
        [x, y]: [i32; 2],
        [width, height]: [i32; 2],
        color: [u8; 3],
        opacity: f32,
    ) {
        for y in y..y + height {
            for x in x..x + width {
                self.blend(x, y, color, opacity);
            }
        }
    }

    /// Draws a smooth line between two points.
    pub(crate) fn line(&mut self, a: [f32; 2], b: [f32; 2], width: f32, color: [u8; 3]) {
        let along = [b[0] - a[0], b[1] - a[1]];
        let square = along[0] * along[0] + along[1] * along[1];
        let range = |i: usize| {
            let (min, max) = (a[i].min(b[i]) - width, a[i].max(b[i]) + width);
            min.floor() as i32..=max.ceil() as i32
        };
        for y in range(1) {
            for x in range(0) {
                let from_a = [x as f32 + 0.5 - a[0], y as f32 + 0.5 - a[1]];
                let t = (from_a[0] * along[0] + from_a[1] * along[1]) / square.max(1e-6);
                let t = t.clamp(0.0, 1.0);
                let distance = (from_a[0] - t * along[0]).hypot(from_a[1] - t * along[1]);
                let opacity = (width / 2.0 + 0.5 - distance).clamp(0.0, 1.0);
                self.blend(x, y, color, opacity);
            }
        }
    }

    /// Writes text with its upper left corner at a position. Characters that the font does
    /// not contain become question marks.
    pub(crate) fn text(&mut self, [x, y]: [i32; 2], text: &str, color: [u8; 3]) {
        let [width, height] = FONT_SIZE;
        // The font is an image with all characters
        let per_row = FONT.image.size().width as i32 / width;
        for (i, c) in text.chars().enumerate() {
            let glyph = FONT.glyph_mapping.index(c) as i32;
            let corner = Point::new(glyph % per_row * width, glyph / per_row * height);
            for (row, column) in (0..height).flat_map(|r| (0..width).map(move |c| (r, c))) {
                let point = corner + Point::new(column, row);
                if FONT.image.pixel(point) == Some(BinaryColor::On) {
                    self.blend(x + i as i32 * width + column, y + row, color, 1.0);
                }
            }
        }
    }

    /// The image as a PNG file.
    pub fn to_png(&self) -> Result<Vec<u8>, png::EncodingError> {
        let mut file = Vec::new();
        let mut encoder = png::Encoder::new(&mut file, self.width, self.height);
        encoder.set_color(png::ColorType::Rgb);
        let mut writer = encoder.write_header()?;
        let rgb: Vec<u8> = self
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|&[r, g, b, _]| [r, g, b])
            .collect();
        writer.write_image_data(&rgb)?;
        writer.finish()?;
        Ok(file)
    }
}
