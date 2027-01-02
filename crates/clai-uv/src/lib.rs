//! UV unwrapping, packing and UV analysis.
//!
//! Unwrapping has four steps. The surface is divided into charts (`seams`), each chart is laid flat
//! in its real size (`flatten`, `islands`), turned upright (`pack`), and all are placed in an image
//! (`place`). Several objects can share an image (`images`).
//! Everything happens in the coordinates of the mesh it gets. If these are the ones of the scene, a
//! texture has the same scale on all sides of a stretched object.

mod atlas;
mod flatten;
mod grid;
mod images;
mod islands;
mod pack;
mod place;
mod project;
mod relax;
mod seams;
mod stack;
mod stats;
mod surface;

use clai_mesh::glam::{DVec2, DVec3};
use clai_mesh::{Domain, EditError, HalfId, Mesh, Selection, attr};
use flatten::Places;
use islands::Island;
use place::Piece;
use surface::Surface;

pub use images::{Image, pack};
pub use project::{Adjust, Projection, Shape, adjust, project};
pub use stats::{Fit, Stats, density, fits};

/// How a mesh is unwrapped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// Edges that bend more than this are cut, in degrees. Without it the ones that look hard.
    pub angle: Option<f64>,
    /// Cut only at the seams that are marked.
    pub only_seams: bool,
    /// Turn grids of quads into rectangles.
    pub straighten: bool,
    /// Length of one repetition of the texture. Then islands are not packed into one image.
    pub size: Option<f64>,
    pub packing: Packing,
}

/// How islands are put into an image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Packing {
    /// Width and height of the image in pixels. Without it 1024, or what the density needs.
    pub image: Option<u32>,
    /// Space between two islands in pixels.
    pub padding: f64,
    /// Whether islands may be turned by 90 degrees.
    pub rotate: bool,
    /// Pixels for each metre. Without it as many as possible.
    pub density: Option<f64>,
    /// Gives all islands the same density. Otherwise, those of a mesh keep their relative sizes.
    pub even: bool,
    pub stack: Stack,
}

/// Which islands may lie on each other, so that they have the same texture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stack {
    #[default]
    None,
    /// Those with the same form.
    Equal,
    /// Also those whose form is mirrored.
    Mirrored,
}

impl Default for Packing {
    fn default() -> Self {
        Self {
            image: None,
            padding: 4.0,
            rotate: false,
            density: None,
            even: true,
            stack: Stack::None,
        }
    }
}

impl Default for Options {
    fn default() -> Self {
        Self {
            angle: None,
            only_seams: false,
            straighten: true,
            size: None,
            packing: Packing::default(),
        }
    }
}

fn refuse<T>(reason: impl Into<String>) -> Result<T, EditError> {
    Err(EditError::Refused(reason.into()))
}

/// Gives faces new texture coordinates, without much distortion and without overlaps. Returns the
/// number of new islands.
pub fn unwrap(mesh: &mut Mesh, faces: &Selection, options: &Options) -> Result<usize, EditError> {
    options.packing.check()?;
    if options.size.is_some_and(|size| size <= 0.0) {
        return refuse("the size must be larger than zero");
    }
    let mut surface = Surface::new(mesh, faces, options.angle)?;
    let parts = match options.only_seams {
        true => seams::divide_at_seams(&mut surface),
        false => seams::divide(&mut surface),
    };
    let mut islands = islands::lay_flat(&mut surface, &parts, options)?;
    for (faces, island) in &mut islands {
        pack::upright(&surface, faces, island, options.size.is_none());
        if let Some(size) = options.size {
            let normals = faces.iter().map(|&f| mesh.face_area_vector(f));
            let normal = normals.sum::<DVec3>().normalize_or(DVec3::Z);
            pack::tile(mesh, island, normal, size);
        }
    }
    if options.size.is_none() && !options.only_seams {
        islands::shorten(&mut surface, &mut islands);
    }
    let count = islands.len();
    if options.size.is_none() {
        islands.extend(others(mesh, faces)?);
        let pieces = islands.into_iter();
        let pieces = pieces.map(|(faces, places)| Piece::new(mesh, &faces, places));
        let mut pieces: Vec<Piece> = pieces.collect();
        options.packing.apply(&mut pieces)?;
        set_uvs(mesh, pieces.into_iter().flat_map(|piece| piece.places))?;
    } else {
        set_uvs(mesh, islands.into_iter().flat_map(|(_, places)| places))?;
    }
    Ok(count)
}

/// The islands of all other faces, in their real size on average.
fn others(mesh: &Mesh, faces: &Selection) -> Result<Vec<Island>, EditError> {
    let Some(uvs) = mesh.uvs() else {
        return Ok(Vec::new());
    };
    let mut is_chosen = vec![false; mesh.faces().last().map_or(0, |f| f.index() + 1)];
    for f in mesh.faces_of(faces)? {
        is_chosen[f.index()] = true;
    }
    let mut fits = fits(mesh);
    fits.retain(|fit| !is_chosen[fit.face.index()]);
    let density = density(&fits);
    if density <= 0.0 {
        return Ok(Vec::new());
    }
    let mut islands = Vec::new();
    for island in mesh.uv_islands() {
        let mut faces = island;
        faces.retain(|f| !is_chosen[f.index()]);
        let corners = faces.iter().flat_map(|&f| mesh.face_halves(f));
        let places: Places = corners.map(|h| (h, uvs[h.index()] / density)).collect();
        if !faces.is_empty() {
            islands.push((faces, places));
        }
    }
    Ok(islands)
}

/// Stores texture coordinates of corners.
pub(crate) fn set_uvs(
    mesh: &mut Mesh,
    places: impl IntoIterator<Item = (HalfId, DVec2)>,
) -> Result<(), EditError> {
    match mesh.attrs_mut(Domain::Corner).ensure::<DVec2>(attr::UV0) {
        Ok(layer) => {
            places.into_iter().for_each(|(h, uv)| layer[h.index()] = uv);
            Ok(())
        }
        Err(error) => refuse(error.to_string()),
    }
}

/// Runs the bundled atlas library on a small mesh. Used by `clai doctor`.
pub fn self_check() -> Result<String, String> {
    let positions = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let result =
        clai_xatlas::unwrap_triangles(&positions, &[0, 1, 2]).map_err(|e| e.to_string())?;
    match result.chart_count {
        1 => Ok("xatlas".to_owned()),
        n => Err(format!("xatlas made {n} charts from one triangle")),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn self_check_passes() {
        super::self_check().unwrap();
    }
}
