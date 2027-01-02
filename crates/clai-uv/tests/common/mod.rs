//! Checks for texture coordinates.

use clai_mesh::Mesh;
use clai_mesh::glam::{DVec2, dvec2};
use clai_uv::Stats;

/// Nothing may be missing, outside of the image, upside down or above something else.
#[allow(dead_code)]
#[track_caller]
pub fn check(mesh: &Mesh) -> Stats {
    check_all(std::slice::from_ref(mesh)).remove(0)
}

/// The same for meshes that share an image.
#[track_caller]
pub fn check_all(meshes: &[Mesh]) -> Vec<Stats> {
    const SIZE: usize = 512;
    let mut is_used = vec![false; SIZE * SIZE];
    let (mut total, mut twice, mut flipped) = (0, 0, 0.0);
    for (mesh, f) in meshes
        .iter()
        .flat_map(|mesh| mesh.faces().map(move |f| (mesh, f)))
    {
        let uvs = mesh.uvs().unwrap();
        for corners in mesh.triangulate(f) {
            let [a, b, c] = corners.map(|h| uvs[h.index()]);
            for uv in [a, b, c] {
                assert!(
                    uv.min_element() >= 0.0 && uv.max_element() <= 1.0,
                    "{uv} is outside"
                );
            }
            let area = (b - a).perp_dot(c - a);
            if area <= 0.0 {
                flipped -= area;
                continue;
            }
            let [low, high] = [a.min(b).min(c), a.max(b).max(c)].map(|p| p * SIZE as f64);
            for y in low.y as usize..=(high.y as usize).min(SIZE - 1) {
                for x in low.x as usize..=(high.x as usize).min(SIZE - 1) {
                    let p = dvec2(x as f64 + 0.5, y as f64 + 0.5) / SIZE as f64;
                    let sides = [[a, b], [b, c], [c, a]];
                    let is_inside = |[from, to]: [DVec2; 2]| {
                        (to - from).perp_dot(p - from) > 1e-3 / SIZE as f64 * (to - from).length()
                    };
                    if sides.into_iter().all(is_inside) {
                        total += 1;
                        let is_used = &mut is_used[y * SIZE + x];
                        twice += usize::from(std::mem::replace(is_used, true));
                    }
                }
            }
        }
    }
    assert!(
        1000 * twice <= total,
        "{twice} of {total} pixels are used twice"
    );
    let stats: Vec<Stats> = meshes.iter().map(|mesh| Stats::of(mesh).unwrap()).collect();
    let coverage: f64 = stats.iter().map(|stats| stats.coverage).sum();
    assert!(stats.iter().all(|stats| stats.unmapped == 0));
    assert!(flipped < 1e-3 * coverage, "{flipped} is upside down");
    stats
}
