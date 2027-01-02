//! How well a texture fits on a mesh.

use clai_mesh::{FaceId, HalfId, Mesh};

/// Numbers about the texture coordinates of a mesh.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    /// Parts of the surface that are connected in the texture.
    pub islands: usize,
    /// Faces without an area in the texture.
    pub unmapped: usize,
    /// How much a texture is stretched or compressed compared with the average, as factor. Only a
    /// twentieth of the area has more.
    pub stretch: f64,
    /// Length in the texture for each metre, on average.
    pub density: f64,
    /// Area of all faces in the texture. The whole image is 1.
    pub coverage: f64,
    /// Whether faces lie outside of the image, so that it has to repeat.
    pub repeats: bool,
}

/// A texture on a face.
pub struct Fit {
    pub face: FaceId,
    /// Area in the scene.
    pub area: f64,
    /// Largest and smallest length in the texture for each metre. `None` if the face has no area
    /// there.
    pub scales: Option<[f64; 2]>,
}

/// How the texture lies on each face.
pub fn fits(mesh: &Mesh) -> Vec<Fit> {
    let fit = |face: FaceId| {
        let slope = mesh.uvs().and_then(|uvs| mesh.slope(face, uvs));
        let slope = slope.filter(clai_mesh::Slope::is_usable);
        Fit {
            face,
            area: mesh.face_area(face),
            scales: slope.map(|slope| slope.stretch()),
        }
    };
    mesh.faces().map(fit).collect()
}

/// Length in the texture for each metre, as average of all faces.
pub fn density<'a>(fits: impl IntoIterator<Item = &'a Fit>) -> f64 {
    let (mut space, mut plane) = (0.0, 0.0);
    for fit in fits {
        if let Some([most, least]) = fit.scales {
            space += fit.area;
            plane += fit.area * most * least;
        }
    }
    if space > 0.0 {
        (plane / space).sqrt()
    } else {
        0.0
    }
}

impl Stats {
    /// `None` if the mesh has no texture coordinates.
    pub fn of(mesh: &Mesh) -> Option<Self> {
        let uvs = mesh.uvs()?;
        let fits = fits(mesh);
        let density = density(&fits);
        let mapped = fits.iter().filter_map(|fit| Some((fit.area, fit.scales?)));
        let mut changes: Vec<(f64, f64)> = mapped
            .clone()
            .map(|(area, [most, least])| ((most / density).max(density / least), area))
            .collect();
        changes.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut rest = 0.05 * changes.iter().map(|(_, area)| area).sum::<f64>();
        let most = changes.iter().find(|(_, area)| {
            rest -= area;
            rest <= 0.0
        });
        // Faces without an area in the scene need none in the texture
        let tiny = 1e-12 * mesh.area();
        let is_unmapped = |fit: &&Fit| fit.scales.is_none() && fit.area > tiny;
        let is_outside = |h: HalfId| {
            let uv = uvs[h.index()];
            uv.min_element() < -1e-6 || uv.max_element() > 1.0 + 1e-6
        };
        let mut corners = mesh.faces().flat_map(|f| mesh.face_halves(f));
        Some(Self {
            repeats: corners.any(is_outside),
            islands: mesh.uv_islands().len(),
            unmapped: fits.iter().filter(is_unmapped).count(),
            stretch: most.map_or(1.0, |(change, _)| *change),
            density,
            coverage: mapped
                .map(|(area, [most, least])| area * most * least)
                .sum(),
        })
    }
}
