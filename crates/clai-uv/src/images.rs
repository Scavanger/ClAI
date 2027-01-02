//! Islands of several objects that share images.

use crate::place::{Frame, Piece, arrange};
use crate::{Packing, density, fits, refuse, set_uvs};
use clai_mesh::{EditError, FaceId, Mesh};
use std::collections::BTreeMap;

/// What one image contains after packing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Image {
    /// Width and height in pixels.
    pub size: u32,
    /// Pixels for each metre.
    pub density: f64,
    /// Area of all islands. The whole image is 1.
    pub used: f64,
    pub islands: usize,
}

impl Packing {
    pub(crate) fn check(&self) -> Result<(), EditError> {
        if !(16..=16384).contains(&self.image) {
            return refuse("the image must have 16 to 16384 pixels");
        }
        if !(0.0..=0.1 * f64::from(self.image)).contains(&self.padding) {
            return refuse("the padding must be from 0 to a tenth of the image");
        }
        Ok(())
    }

    pub(crate) fn frame(&self) -> Frame {
        Frame {
            size: self.image.into(),
            padding: self.padding,
            rotate: self.rotate,
        }
    }
}

/// Puts the islands of all meshes next to each other, so that the meshes can share an image. All
/// islands get the same number of pixels for each metre. `image_of` has the number of the image for
/// each face, and islands are divided where it changes. The result has the images by number.
pub fn pack(
    meshes: &mut [Mesh],
    image_of: impl Fn(usize, FaceId) -> usize,
    packing: &Packing,
) -> Result<BTreeMap<usize, Image>, EditError> {
    packing.check()?;
    // Each island with the number of its mesh
    let mut pieces: BTreeMap<usize, Vec<(usize, Piece)>> = BTreeMap::new();
    for (i, mesh) in meshes.iter().enumerate() {
        let Some(uvs) = mesh.uvs() else {
            continue;
        };
        let fits = fits(mesh);
        let fit_of: BTreeMap<FaceId, _> = fits.iter().map(|fit| (fit.face, fit)).collect();
        for island in mesh.uv_islands() {
            let mut parts: BTreeMap<usize, Vec<FaceId>> = BTreeMap::new();
            for f in island {
                parts.entry(image_of(i, f)).or_default().push(f);
            }
            for (image, faces) in parts {
                let density = density(faces.iter().map(|f| fit_of[f]));
                let halves = faces.iter().flat_map(|&f| mesh.face_halves(f));
                let places = halves.map(|h| (h, uvs[h.index()] / density)).collect();
                let piece = Piece::new(mesh, &faces, places);
                pieces.entry(image).or_default().push((i, piece));
            }
        }
    }
    let mut images = BTreeMap::new();
    for (number, pieces) in pieces {
        let (owners, mut pieces): (Vec<usize>, Vec<Piece>) = pieces.into_iter().unzip();
        let frame = packing.frame();
        let layout = arrange(&pieces, frame);
        let area: f64 = pieces.iter().map(Piece::area).sum();
        let image = Image {
            size: packing.image,
            density: layout.scale,
            used: area * (layout.scale / frame.size).powi(2),
            islands: pieces.len(),
        };
        images.insert(number, image);
        for (i, (owner, piece)) in owners.into_iter().zip(&mut pieces).enumerate() {
            layout.put(i, piece, frame);
            set_uvs(&mut meshes[owner], std::mem::take(&mut piece.places))?;
        }
    }
    Ok(images)
}
