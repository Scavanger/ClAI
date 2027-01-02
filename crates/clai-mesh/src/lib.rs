//! Half-edge mesh kernel: attributes, tags, selections, operations and analysis.

mod append;
pub mod attr;
mod build;
mod contacts;
mod curve;
mod edit;
mod filter;
mod geometry;
mod ground;
mod hulls;
mod id;
mod level;
mod lint;
mod mesh;
mod normals;
pub mod outline;
mod parts;
mod placed;
pub mod primitives;
mod select;
mod shells;
mod surface;
pub mod sweep;
mod tags;
mod tree;
mod triangulate;
mod uv;
mod validate;
mod walk;

pub use attr::Domain;
pub use build::{BuildError, Built, Polygons, Repairs};
pub use contacts::{Bodies, Floating, Overlap, Volumes};
pub use curve::{Curve, Follow};
pub use edit::{
    Bevel, Bevelled, Boolean, Deform, Direction, EditError, Keep, MAX_BEVEL_SEGMENTS,
    MAX_SUBDIVISIONS, Motion, Path, PlaneCut, Raised, Reduced, Reducer, Repaired, Shell,
};
pub use filter::{Filter, Hit};
pub use geometry::Bounds;
pub use ground::Ground;
pub use hulls::Hulls;
pub use id::{EdgeId, FaceId, HalfId, VertId};
pub use level::Site;
pub use lint::{Fault, Finding};
pub use mesh::{AddFaceError, Mesh};
pub use normals::{Look, SMOOTH_ANGLE};
pub use parts::{Parts, PartsError};
pub use select::{Element, Measurement, Selection, SelectionError};
pub use surface::{CurvedSurface, Surface, SurfaceKind};
pub use tags::{QueryError, TagError, TagQuery, matches_pattern, to_tag_name};
pub use uv::{Seam, Slope};

/// Vector types used in the public functions of this crate.
pub use glam;

use manifold3d::Manifold;

/// Runs a small boolean operation and a reduction. Used by `clai doctor`.
pub fn self_check() -> Result<String, String> {
    let block = Manifold::cube(2.0, 2.0, 2.0, true);
    let drill = Manifold::cube(1.0, 1.0, 4.0, true);
    let result = &block - &drill;
    result.status().map_err(|e| format!("Manifold: {e}"))?;
    let volume = result.volume();
    if (volume - 6.0).abs() > 1e-9 {
        return Err(format!("Manifold returned volume {volume} instead of 6"));
    }
    let ball = primitives::sphere(1.0, 32, 16).map_err(|e| e.to_string())?;
    let mut less = ball.clone();
    let reduced = less.reduce(ball.triangle_count() / 2, f64::INFINITY);
    let count = reduced.map_err(|e| e.to_string())?.triangles;
    if count > ball.triangle_count() / 2 || !less.is_closed() {
        return Err(format!("meshoptimizer left {count} triangles"));
    }
    Ok("Manifold, meshoptimizer".to_owned())
}

#[cfg(test)]
mod tests {
    #[test]
    fn self_check_passes() {
        super::self_check().unwrap();
    }
}
