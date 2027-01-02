//! The script functions, grouped by topic.

pub mod boolean;
pub mod building;
pub mod check;
pub mod cleanup;
pub mod curves;
pub mod deform;
pub mod edit;
pub mod files;
pub mod game;
pub mod landscape;
pub mod modify;
pub mod object;
pub mod parts;
pub mod place;
pub mod scene;
pub mod selection;
pub mod shapes;
pub mod smooth;
pub mod uv;

use crate::call::Ret;
use clai_mesh::Bounds;

pub fn bounds_fields(bounds: Bounds) -> Ret {
    let fields = [
        ("min", bounds.min),
        ("max", bounds.max),
        ("size", bounds.size()),
        ("center", bounds.center()),
    ];
    Ret::Fields(
        fields
            .map(|(name, v)| (name.to_owned(), Ret::Vec3(v)))
            .into(),
    )
}
