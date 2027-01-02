//! Operations that change the structure of a mesh.
//!
//! They follow the same rules:
//! - An operation that fails leaves the mesh as it was.
//! - Elements that still exist keep their index, so selections stay valid.
//! - Parts of a face keep its tags. New surfaces only get a tag that says what they are, such
//!   as `wall`, because they do not belong to the front or top of a shape any more.

mod bevel;
mod boolean;
mod cut;
mod deform;
pub(crate) mod draft;
mod extrude;
mod join;
mod patch;
mod reduce;
mod repair;
mod repeat;
mod solidify;
mod subdivide;
mod support;
mod wrap;

use crate::mesh::Mesh;
use crate::primitives::ShapeError;
use crate::select::SelectionError;
use glam::DAffine3;

pub use bevel::{Bevel, Bevelled, MAX_BEVEL_SEGMENTS};
pub use boolean::Boolean;
pub use cut::{Keep, PlaneCut};
pub use deform::{Deform, Motion};
pub use extrude::{Direction, Path, Raised};
pub(crate) use join::{Cells, root};
pub use reduce::{Reduced, Reducer};
pub use repair::Repaired;
pub use solidify::Shell;
pub use subdivide::MAX_SUBDIVISIONS;

/// Why an operation is not possible.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EditError {
    #[error(transparent)]
    Selection(#[from] SelectionError),
    #[error("{0}")]
    Refused(String),
}

impl From<ShapeError> for EditError {
    fn from(error: ShapeError) -> Self {
        Self::Refused(error.0)
    }
}

pub(crate) fn refuse<T>(reason: impl Into<String>) -> Result<T, EditError> {
    Err(EditError::Refused(reason.into()))
}

/// A length for messages, without a long tail of digits.
pub(crate) fn short(length: f64) -> String {
    if length <= 0.0 {
        return "0".to_owned();
    }
    // Rounded down, so that the shown value is allowed
    let digits = 3.0 - length.log10().floor();
    let digits = digits.clamp(0.0, 9.0) as i32;
    let factor = 10f64.powi(digits);
    let rounded = (length * factor * (1.0 + 1e-9)).floor() / factor;
    let text = format!("{rounded:.*}", digits as usize);
    match text.contains('.') {
        true => text.trim_end_matches('0').trim_end_matches('.').to_owned(),
        false => text,
    }
}

impl Mesh {
    /// Runs an operation. It also gets the mesh as it was before. If it fails, the mesh stays
    /// unchanged.
    pub(crate) fn atomic<R>(
        &mut self,
        operation: impl FnOnce(&mut Self, &Self) -> Result<R, EditError>,
    ) -> Result<R, EditError> {
        let before = self.clone();
        let result = operation(self, &before);
        match result.is_ok() {
            true => {
                self.continue_uvs();
                self.check_surfaces(&before);
            }
            false => *self = before,
        }
        debug_assert_eq!(self.validate(), Ok(()));
        result
    }

    /// Runs an operation in the coordinates after a transform, usually those of the scene.
    /// Points that it does not move keep their exact values.
    pub fn edit_in<R>(
        &mut self,
        transform: &DAffine3,
        operation: impl FnOnce(&mut Self) -> Result<R, EditError>,
    ) -> Result<R, EditError> {
        if *transform == DAffine3::IDENTITY {
            return operation(self);
        }
        let inverse = transform.inverse();
        if !inverse.is_finite() {
            return refuse("an object with a scale of zero cannot be edited");
        }
        let original = self.points.clone();
        let surfaces = self.surfaces.clone();
        self.transform(transform);
        let placed = self.points.clone();
        let result = operation(self);
        let is_same: Vec<bool> = self
            .points
            .iter()
            .zip(&placed)
            .map(|(a, b)| a == b)
            .collect();
        self.transform(&inverse);
        for ((point, original), is_same) in self.points.iter_mut().zip(original).zip(is_same) {
            if is_same {
                *point = original;
            }
        }
        // Operations only add surfaces
        for (surface, original) in self.surfaces.iter_mut().zip(surfaces) {
            *surface = original;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::short;

    #[test]
    fn lengths_are_rounded_down() {
        for (length, expected) in [
            (0.5, "0.5"),
            (0.123456, "0.1234"),
            (0.99999, "0.9999"),
            (12.0, "12"),
            (12345.678, "12345"),
            (0.0000123456, "0.00001234"),
            (0.57, "0.57"),
            (0.0, "0"),
        ] {
            assert_eq!(short(length), expected);
        }
    }
}
