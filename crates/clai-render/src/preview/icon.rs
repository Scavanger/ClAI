//! The icon of the window.

use winit::window::{Icon, Window};

/// Drawn from `icon.svg`, with four bytes per pixel.
const PNG: &[u8] = include_bytes!("icon.png");

/// Gives the window its icon. Some systems have no icons for windows and ignore it.
pub fn set(window: &Window) {
    let Some((pixels, size)) = decode() else {
        return;
    };
    let icon = |size_wanted| {
        let size = size.min(size_wanted);
        Icon::from_rgba(shrink(&pixels, size), size, size).ok()
    };
    // Windows shrinks icons without smoothing, so it gets them in the sizes that it shows
    #[cfg(windows)]
    {
        use winit::platform::windows::WindowExtWindows;
        let scaled = |size: f64| (size * window.scale_factor()).round() as u32;
        window.set_window_icon(icon(scaled(16.0)));
        window.set_taskbar_icon(icon(scaled(32.0)));
    }
    #[cfg(not(windows))]
    window.set_window_icon(icon(size));
}

/// The pixels of the image, and its width, which is also its height.
fn decode() -> Option<(Vec<[u8; 4]>, u32)> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(PNG))
        .read_info()
        .ok()?;
    let mut bytes = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut bytes).ok()?;
    let is_usable = info.color_type == png::ColorType::Rgba && info.width == info.height;
    is_usable.then(|| (bytes.as_chunks().0.to_vec(), info.width))
}

/// Makes a square image smaller. Each new pixel is the average of the area that it covers.
fn shrink(pixels: &[[u8; 4]], size: u32) -> Vec<u8> {
    let old = pixels.len().isqrt();
    let size = size.max(1) as usize;
    let scale = old as f64 / size as f64;
    // The old rows or columns below a new one, with the part that belongs to it
    let covered = |i: usize| {
        let (from, to) = (i as f64 * scale, (i + 1) as f64 * scale);
        let last = (to.ceil() as usize).min(old);
        (from as usize..last).map(move |j| (j, to.min(j as f64 + 1.0) - from.max(j as f64)))
    };
    let mut result = Vec::with_capacity(4 * size * size);
    for (row, column) in (0..size).flat_map(|row| (0..size).map(move |column| (row, column))) {
        let mut color = [0.0; 3];
        let mut opacity = 0.0;
        for (y, height) in covered(row) {
            for (x, width) in covered(column) {
                let [r, g, b, a] = pixels[y * old + x].map(f64::from);
                // Transparent pixels have no colour that could be mixed in
                let weight = height * width * a;
                opacity += weight;
                for (sum, value) in color.iter_mut().zip([r, g, b]) {
                    *sum += value * weight;
                }
            }
        }
        result.extend(color.map(|sum| (sum / opacity.max(1e-9)).round() as u8));
        result.push((opacity / (scale * scale)).round() as u8);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_can_be_shown_in_all_sizes() {
        let (pixels, width) = decode().unwrap();
        assert_eq!(pixels.len(), (width * width) as usize);
        // Its own size changes nothing that can be seen
        let same = shrink(&pixels, width);
        let (same, _) = same.as_chunks::<4>();
        assert!(same.iter().zip(&pixels).all(|(a, b)| a == b || b[3] == 0));
        for size in [16, 20, 24, 32, 48, 64] {
            let small = shrink(&pixels, size);
            assert!(Icon::from_rgba(small.clone(), size, size).is_ok());
            let (small, _) = small.as_chunks::<4>();
            // Transparent in the corners and bright orange in the middle
            assert_eq!(small[0][3], 0);
            let [r, g, b, a] = small[(size * size / 2 + size / 2) as usize];
            assert!(a == 255 && r > 200 && g > b, "{size}: {r} {g} {b} {a}");
        }
    }

    #[test]
    fn shrinking_mixes_only_visible_colors() {
        let red = [200, 0, 0, 255];
        let hidden = [0, 255, 0, 0];
        assert_eq!(shrink(&[red, hidden, red, hidden], 1), [200, 0, 0, 128]);
        assert_eq!(shrink(&[red; 9], 2), red.repeat(4));
    }
}
