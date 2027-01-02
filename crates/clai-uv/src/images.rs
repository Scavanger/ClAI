//! Islands of several objects that share images.

use crate::place::{Frame, Layout, Piece, arrange, arrange_at};
use crate::stack::twins;
use crate::{Packing, Stack, density, fits, refuse, set_uvs};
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
    /// How many of them lie on others.
    pub stacked: usize,
}

/// The size of an image if nothing else is wanted.
const USUAL: u32 = 1024;
/// Smallest and largest size of an image.
const SIZES: [u32; 2] = [16, 16384];

/// A number of pixels for messages, rounded down so that it is allowed.
fn pixels(n: f64) -> String {
    let factor = if n < 100.0 { 100.0 } else { 1.0 };
    format!("{}", (n * factor + 1e-6).floor() / factor)
}

impl Packing {
    pub(crate) fn check(&self) -> Result<(), EditError> {
        let size = self.image.unwrap_or(USUAL);
        if !(SIZES[0]..=SIZES[1]).contains(&size) {
            return refuse("the image must have 16 to 16384 pixels");
        }
        if !(0.0..=0.1 * f64::from(size)).contains(&self.padding) {
            return refuse("the padding must be from 0 to a tenth of the image");
        }
        if self.density.is_some_and(|density| density <= 0.0) {
            return refuse("the density must be larger than zero");
        }
        Ok(())
    }

    fn frame(&self, size: u32) -> Frame {
        Frame {
            size: size.into(),
            padding: self.padding,
            rotate: self.rotate,
        }
    }

    /// Finds places for islands. Without a density they become as large as possible. With one, the
    /// image does, unless its size is given.
    fn arrange(&self, pieces: &[Piece]) -> Result<(u32, Layout), EditError> {
        let Some(density) = self.density else {
            let size = self.image.unwrap_or(USUAL);
            return Ok((size, arrange(pieces, self.frame(size))));
        };
        let sizes = std::iter::successors(Some(SIZES[0]), |size| Some(2 * size));
        let sizes = sizes.take_while(|size| *size <= SIZES[1]);
        let mut sizes = sizes.filter(|size| self.padding <= 0.1 * f64::from(*size));
        let mut smallest =
            || sizes.find_map(|size| Some((size, arrange_at(pieces, self.frame(size), density)?)));
        let Some(size) = self.image else {
            return smallest().map_or_else(|| self.refuse_density(pieces, density, SIZES[1]), Ok);
        };
        match arrange_at(pieces, self.frame(size), density) {
            Some(layout) => Ok((size, layout)),
            None => self.refuse_density(pieces, density, size),
        }
    }

    /// Says which density is possible.
    fn refuse_density<T>(&self, pieces: &[Piece], density: f64, size: u32) -> Result<T, EditError> {
        let possible = arrange(pieces, self.frame(size)).scale;
        refuse(format!(
            "the islands do not fit into {size} pixels with {} for each metre, at most with {}{}",
            pixels(density),
            pixels(possible),
            match size < SIZES[1] {
                true => ". Without 'image', the size follows from the density",
                false => "",
            }
        ))
    }

    /// Moves islands to their places in one image.
    pub(crate) fn apply(&self, pieces: &mut [Piece]) -> Result<Image, EditError> {
        let twins = match self.stack {
            Stack::None => vec![None; pieces.len()],
            stack => twins(pieces, stack == Stack::Mirrored),
        };
        // Only the first one of equal islands needs a place
        let (mut firsts, mut number_of) = (Vec::new(), vec![0; pieces.len()]);
        for (i, piece) in pieces.iter_mut().enumerate() {
            if twins[i].is_none() {
                number_of[i] = firsts.len();
                firsts.push(piece.take());
            }
        }
        let (size, layout) = self.arrange(&firsts)?;
        let frame = self.frame(size);
        let area: f64 = firsts.iter().map(Piece::area).sum();
        let movers: Vec<_> = (0..firsts.len())
            .map(|i| layout.mover(i, &firsts[i], frame))
            .collect();
        let used = area * (layout.scale / frame.size).powi(2);
        let image = Image {
            size,
            density: layout.scale,
            used,
            islands: pieces.len(),
            stacked: pieces.len() - firsts.len(),
        };
        let mut firsts = firsts.into_iter();
        for (i, (piece, twin)) in pieces.iter_mut().zip(twins).enumerate() {
            let (first, way) = match twin {
                Some((first, way)) => (first, Some(way)),
                None => {
                    if let Some(first) = firsts.next() {
                        *piece = first;
                    }
                    (i, None)
                }
            };
            let mover = &movers[number_of[first]];
            for (_, place) in &mut piece.places {
                *place = mover(way.map_or(*place, |way| way.apply(*place)));
            }
        }
        Ok(image)
    }
}

/// Puts the islands of all meshes next to each other, so that the meshes can share an image.
/// `image_of` has the number of the image for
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
        let whole = density(&fits);
        let fit_of: BTreeMap<FaceId, _> = fits.iter().map(|fit| (fit.face, fit)).collect();
        for island in mesh.uv_islands() {
            let mut parts: BTreeMap<usize, Vec<FaceId>> = BTreeMap::new();
            for f in island {
                parts.entry(image_of(i, f)).or_default().push(f);
            }
            for (image, faces) in parts {
                let density = match packing.even {
                    true => density(faces.iter().map(|f| fit_of[f])),
                    false => whole,
                };
                let halves = faces.iter().flat_map(|&f| mesh.face_halves(f));
                let places = halves.map(|h| (h, uvs[h.index()] / density)).collect();
                let mut piece = Piece::new(mesh, &faces, places);
                // It may have been on top of another one
                piece.unmirror();
                pieces.entry(image).or_default().push((i, piece));
            }
        }
    }
    let mut images = BTreeMap::new();
    for (number, pieces) in pieces {
        let (owners, mut pieces): (Vec<usize>, Vec<Piece>) = pieces.into_iter().unzip();
        images.insert(number, packing.apply(&mut pieces)?);
        for (owner, piece) in owners.into_iter().zip(pieces) {
            set_uvs(&mut meshes[owner], piece.places)?;
        }
    }
    Ok(images)
}
