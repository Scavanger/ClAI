//! UV unwrapping, packing and UV analysis.
//!
//! Unwrapping has four steps. The surface is divided into charts (`seams`), each chart is laid flat
//! in its real size (`flatten`, `islands`), turned upright, and all are placed in the unit square (`pack`).
//! Everything happens in the coordinates of the mesh it gets. If these are the ones of the scene, a
//! texture has the same scale on all sides of a stretched object.

mod atlas;
mod flatten;
mod grid;
mod islands;
mod pack;
mod project;
mod relax;
mod seams;
mod stats;
mod surface;

use clai_mesh::glam::{DVec2, DVec3};
use clai_mesh::{Domain, EditError, HalfId, Mesh, Selection, attr};
use flatten::Places;
use surface::Surface;

pub use project::{Projection, Shape, project};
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
    /// Space between two islands as a part of the texture.
    pub margin: f64,
    /// Length of one repetition of the texture. Then islands are not packed into one image.
    pub size: Option<f64>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            angle: None,
            only_seams: false,
            straighten: true,
            margin: 1.0 / 256.0,
            size: None,
        }
    }
}

fn refuse<T>(reason: impl Into<String>) -> Result<T, EditError> {
    Err(EditError::Refused(reason.into()))
}

/// Gives faces new texture coordinates, without much distortion and without overlaps. Returns the
/// number of new islands.
pub fn unwrap(mesh: &mut Mesh, faces: &Selection, options: &Options) -> Result<usize, EditError> {
    if !(0.0..0.25).contains(&options.margin) {
        return refuse("the margin must be from 0 to 0.25");
    }
    if options.size.is_some_and(|size| size <= 0.0) {
        return refuse("the size must be larger than zero");
    }
    let mut surface = Surface::new(mesh, faces, options.angle)?;
    let parts = match options.only_seams {
        true => seams::divide_at_seams(&mut surface),
        false => seams::divide(&mut surface),
    };
    let mut islands = islands::lay_flat(&mut surface, &parts, options)?;
    let count = islands.len();
    for (faces, island) in &mut islands {
        pack::upright(&surface, faces, island, options.size.is_none());
        if let Some(size) = options.size {
            let normals = faces.iter().map(|&f| mesh.face_area_vector(f));
            let normal = normals.sum::<DVec3>().normalize_or(DVec3::Z);
            pack::tile(mesh, island, normal, size);
        }
    }
    let mut islands: Vec<Places> = islands.into_iter().map(|(_, island)| island).collect();
    if options.size.is_none() {
        islands.extend(others(mesh, faces)?);
        pack::pack(&mut islands, options.margin);
    }
    set_uvs(mesh, islands.into_iter().flatten())?;
    Ok(count)
}

/// The islands of all other faces, in their real size on average.
fn others(mesh: &Mesh, faces: &Selection) -> Result<Vec<Places>, EditError> {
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
    if density == 0.0 {
        return Ok(Vec::new());
    }
    let mut islands = Vec::new();
    for island in mesh.uv_islands() {
        let faces = island.iter().filter(|f| !is_chosen[f.index()]);
        let corners = faces.flat_map(|&f| mesh.face_halves(f));
        let island: Places = corners.map(|h| (h, uvs[h.index()] / density)).collect();
        if !island.is_empty() {
            islands.push(island);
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
