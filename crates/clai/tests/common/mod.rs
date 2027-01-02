//! Helpers for the tests of the finished program.

use std::path::{Path, PathBuf};

/// An empty directory that is removed at the end of the test.
pub struct Directory(PathBuf);

impl Directory {
    pub fn new(name: &str) -> Self {
        let name = format!("clai-{name}-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A dark block, 40 pixels wide and 80 high, in front of a white wall.
pub fn write_photo(path: &Path) {
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(file, 100, 100);
    encoder.set_color(png::ColorType::Grayscale);
    let is_block = |x: usize, y: usize| (30..70).contains(&x) && (10..90).contains(&y);
    let pixels =
        (0..100).flat_map(|y| (0..100).map(move |x| if is_block(x, y) { 40 } else { 255 }));
    let mut writer = encoder.write_header().unwrap();
    writer
        .write_image_data(&pixels.collect::<Vec<u8>>())
        .unwrap();
}
