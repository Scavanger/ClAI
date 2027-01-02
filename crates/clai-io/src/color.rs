//! Colours in files. ClAI itself stores the amount of light.

use clai_mesh::glam::DVec4;

/// To the numbers of images and 8-bit colours. The last one is the opacity and stays the same.
pub fn to_srgb(color: DVec4) -> DVec4 {
    let convert = |linear: f64| match linear <= 0.003_130_8 {
        true => linear * 12.92,
        false => 1.055 * linear.powf(1.0 / 2.4) - 0.055,
    };
    let [r, g, b, a] = color.to_array();
    DVec4::new(convert(r), convert(g), convert(b), a)
}

pub fn from_srgb(color: DVec4) -> DVec4 {
    let convert = |value: f64| match value <= 0.040_45 {
        true => value / 12.92,
        false => ((value + 0.055) / 1.055).powf(2.4),
    };
    let [r, g, b, a] = color.to_array();
    DVec4::new(convert(r), convert(g), convert(b), a)
}
