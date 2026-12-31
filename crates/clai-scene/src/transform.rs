//! Position, rotation and scale of a node.

use clai_mesh::glam::{DAffine3, DQuat, DVec3};

/// Applied in the order scale, rotation, translation. The parts stay separate so that they
/// can be animated and exported without loss.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub translation: DVec3,
    pub rotation: DQuat,
    pub scale: DVec3,
}

impl Default for Transform {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Transform {
    pub const IDENTITY: Self = Self {
        translation: DVec3::ZERO,
        rotation: DQuat::IDENTITY,
        scale: DVec3::ONE,
    };

    pub fn to_affine(self) -> DAffine3 {
        DAffine3::from_scale_rotation_translation(self.scale, self.rotation, self.translation)
    }

    /// Splits a matrix into its parts. `None` if it is sheared or flattens the space, which
    /// the three parts cannot express.
    pub fn from_affine(affine: &DAffine3) -> Option<Self> {
        let determinant = affine.matrix3.determinant();
        if !affine.is_finite() || determinant == 0.0 {
            return None;
        }
        let (scale, rotation, translation) = affine.to_scale_rotation_translation();
        let result = Self {
            translation,
            rotation: rotation.normalize(),
            scale,
        };
        let error = result.to_affine().matrix3 - affine.matrix3;
        let largest = |m: clai_mesh::glam::DMat3| {
            let columns = [m.x_axis, m.y_axis, m.z_axis];
            columns
                .map(|c| c.abs().max_element())
                .into_iter()
                .fold(0.0, f64::max)
        };
        (largest(error) <= 1e-6 * largest(affine.matrix3)).then_some(result)
    }

    /// Whether all numbers are finite and no scale is zero.
    pub fn is_valid(&self) -> bool {
        self.translation.is_finite()
            && self.rotation.is_finite()
            && self.scale.is_finite()
            && self.scale.cmpne(DVec3::ZERO).all()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clai_mesh::glam::dvec3;

    #[test]
    fn matrices_are_split_unless_they_shear() {
        let transform = Transform {
            translation: dvec3(1.0, 2.0, 3.0),
            rotation: DQuat::from_rotation_y(0.7),
            scale: dvec3(-1.0, 2.0, 0.001),
        };
        let affine = transform.to_affine();
        let split = Transform::from_affine(&affine).unwrap();
        assert!(split.to_affine().abs_diff_eq(affine, 1e-12));

        let tilted = Transform {
            rotation: DQuat::from_rotation_z(0.5),
            ..Transform::IDENTITY
        };
        assert_eq!(Transform::from_affine(&(affine * tilted.to_affine())), None);
        let flat = DAffine3::from_scale(dvec3(1.0, 0.0, 1.0));
        assert_eq!(Transform::from_affine(&flat), None);
    }
}
