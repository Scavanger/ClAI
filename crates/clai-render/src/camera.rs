//! Directions to look from, and finding the part of the scene that fills the image.

use clai_mesh::Bounds;
use clai_mesh::glam::{DMat3, DMat4, DVec2, DVec3, DVec4};
use std::fmt;
use std::str::FromStr;

/// Where the camera looks from.
///
/// The six sides are shown without perspective, so sizes can be compared. The other views
/// have perspective.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum View {
    Front,
    Back,
    Left,
    Right,
    Top,
    Bottom,
    /// Angles in degrees. A yaw of 0 looks at the front, 90 at the right side. A positive
    /// pitch looks from above.
    Angle {
        yaw: f64,
        pitch: f64,
    },
}

pub(crate) const NAMED: [(&str, View); 7] = [
    ("persp", View::PERSPECTIVE),
    ("front", View::Front),
    ("back", View::Back),
    ("left", View::Left),
    ("right", View::Right),
    ("top", View::Top),
    ("bottom", View::Bottom),
];

impl View {
    /// From the front, a little from the right and from above.
    pub const PERSPECTIVE: Self = View::Angle {
        yaw: 35.0,
        pitch: 25.0,
    };

    pub(crate) fn angles(self) -> (f64, f64) {
        match self {
            View::Front => (0.0, 0.0),
            View::Back => (180.0, 0.0),
            View::Left => (-90.0, 0.0),
            View::Right => (90.0, 0.0),
            View::Top => (0.0, 90.0),
            View::Bottom => (0.0, -90.0),
            View::Angle { yaw, pitch } => (yaw, pitch),
        }
    }

    pub(crate) fn has_perspective(self) -> bool {
        matches!(self, View::Angle { .. })
    }

    /// Whether the ground is seen from above or from the side.
    pub(crate) fn shows_ground(self) -> bool {
        self.angles().1 >= 0.0
    }

    /// The directions to the right, up and towards the camera.
    pub(crate) fn axes(self) -> DMat3 {
        let (yaw, pitch) = self.angles();
        // Exact for multiples of 90 degrees, so that faces seen from the side stay invisible
        let sin_cos = |degrees: f64| {
            let (sin, cos) = degrees.to_radians().sin_cos();
            let exact = |x: f64| if x.abs() < 1e-12 { 0.0 } else { x };
            (exact(sin), exact(cos))
        };
        let ((sy, cy), (sp, cp)) = (sin_cos(yaw), sin_cos(pitch));
        DMat3::from_cols(
            DVec3::new(cy, 0.0, -sy),
            DVec3::new(-sy * sp, cp, -cy * sp),
            DVec3::new(sy * cp, sp, cy * cp),
        )
    }
}

impl fmt::Display for View {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (NAMED.iter().find(|(_, view)| view == self), self) {
            (Some((name, _)), _) => f.write_str(name),
            (None, View::Angle { yaw, pitch }) => write!(f, "{yaw},{pitch}"),
            (None, _) => Ok(()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error(
    "unknown view '{0}', use persp, front, back, left, right, top, bottom or angles such as '-120,20'"
)]
pub struct UnknownView(String);

impl FromStr for View {
    type Err = UnknownView;

    fn from_str(text: &str) -> Result<Self, UnknownView> {
        let name = text.trim();
        let named = NAMED.iter().find(|(n, _)| name.eq_ignore_ascii_case(n));
        if let Some((_, view)) = named {
            return Ok(*view);
        }
        let angles = name.split_once(',').and_then(|(yaw, pitch)| {
            let yaw: f64 = yaw.trim().parse().ok()?;
            let pitch: f64 = pitch.trim().parse().ok()?;
            (yaw.is_finite() && pitch.abs() <= 90.0).then_some(View::Angle { yaw, pitch })
        });
        angles.ok_or_else(|| UnknownView(text.to_owned()))
    }
}

/// Tangent of half the vertical opening angle, about that of a portrait lens.
pub(crate) const TANGENT: f64 = 0.25;
/// Part of the image that stays free around the content.
const MARGIN: f64 = 0.1;

#[derive(Clone, Copy, Debug)]
enum Projection {
    /// Without perspective, with half the height of the visible area.
    Parallel(f64),
    /// With the tangent of half the opening angle.
    Perspective(f64),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Camera {
    axes: DMat3,
    position: DVec3,
    projection: Projection,
    near: f64,
    far: f64,
    aspect: f64,
}

impl Camera {
    /// Looks at a point from a distance. Without perspective, the visible area has the same
    /// size as it would have with perspective at this distance.
    pub fn around(view: View, target: DVec3, distance: f64, aspect: f64) -> Self {
        let axes = view.axes();
        Self {
            axes,
            position: target + axes.z_axis * distance,
            projection: if view.has_perspective() {
                Projection::Perspective(TANGENT)
            } else {
                Projection::Parallel(TANGENT * distance)
            },
            near: 0.0,
            far: 1.0,
            aspect,
        }
    }

    /// The opposite of [`Camera::around`]: the point in the middle of the image that is as
    /// far away as `center`, and its distance.
    pub fn target(&self, center: DVec3) -> (DVec3, f64) {
        let back = self.axes.z_axis;
        let depth = back.dot(self.position - center);
        let distance = match self.projection {
            Projection::Parallel(half_height) => half_height / TANGENT,
            Projection::Perspective(_) => depth,
        };
        (self.position - back * depth, distance)
    }

    /// Start and direction of the line of sight through a point of the image. The image
    /// reaches from -1 to 1 in both directions.
    pub fn ray(&self, at: DVec2) -> (DVec3, DVec3) {
        let (Projection::Parallel(half_height) | Projection::Perspective(half_height)) =
            self.projection;
        let offset = self.axes * DVec3::new(at.x * self.aspect, at.y, 0.0) * half_height;
        match self.projection {
            Projection::Parallel(_) => (self.position + offset, -self.axes.z_axis),
            Projection::Perspective(_) => (self.position, offset - self.axes.z_axis),
        }
    }

    /// Width and height that points cover in the direction of a view, without perspective.
    pub fn extent(view: View, points: &[DVec3]) -> DVec2 {
        let turn = view.axes().transpose();
        Bounds::of(points.iter().map(|&p| turn * p)).map_or(DVec2::ZERO, |b| b.size().truncate())
    }

    /// Shows all points as large as possible. The aspect is width divided by height.
    pub fn framing(view: View, points: &[DVec3], aspect: f64) -> Self {
        let axes = view.axes();
        let turn = axes.transpose();
        let bounds = Bounds::of(points.iter().map(|&p| turn * p));
        let bounds = bounds.unwrap_or(Bounds {
            min: DVec3::ZERO,
            max: DVec3::ZERO,
        });
        let visible = 1.0 - MARGIN;
        let (projection, seen) = if view.has_perspective() {
            // Each side of the visible pyramid touches the outermost point. The distance
            // follows from two opposite sides.
            let fit = |tangent: f64, axis: fn(DVec3) -> f64| {
                let farthest = |sign: f64| {
                    points
                        .iter()
                        .map(|&p| turn * p)
                        .map(|p| sign * axis(p) + tangent * p.z)
                        .fold(f64::NEG_INFINITY, f64::max)
                };
                let (positive, negative) = (farthest(1.0), farthest(-1.0));
                (
                    (positive - negative) / 2.0,
                    (positive + negative) / (2.0 * tangent),
                )
            };
            let (x, from_x) = fit(TANGENT * visible * aspect, |p| p.x);
            let (y, from_y) = fit(TANGENT * visible, |p| p.y);
            let z = from_x.max(from_y);
            let nearest = 1e-3 * bounds.size().length().max(1e-6);
            let position = DVec3::new(x, y, z.max(bounds.max.z + nearest));
            (Projection::Perspective(TANGENT), position)
        } else {
            let half = bounds.size() / 2.0;
            let half_height = half.y.max(half.x / aspect) / visible;
            let half_height = if half_height > 0.0 { half_height } else { 0.5 };
            (Projection::Parallel(half_height), bounds.center())
        };
        Self {
            axes,
            position: axes * seen,
            projection,
            near: 0.0,
            far: 1.0,
            aspect,
        }
    }

    pub fn has_perspective(&self) -> bool {
        matches!(self.projection, Projection::Perspective(_))
    }

    /// Half the height of the visible area, `None` with perspective.
    pub fn half_height(&self) -> Option<f64> {
        match self.projection {
            Projection::Parallel(half_height) => Some(half_height),
            Projection::Perspective(_) => None,
        }
    }

    /// Shows a larger area, without effect on perspective.
    pub fn with_half_height(mut self, half_height: f64) -> Self {
        if let Projection::Parallel(own) = &mut self.projection {
            *own = half_height;
        }
        self
    }

    /// Shows more around the middle of the image, from the same place.
    pub fn widened(mut self, factor: f64) -> Self {
        let (Projection::Parallel(half) | Projection::Perspective(half)) = &mut self.projection;
        *half *= factor;
        self
    }

    /// Moves the limits of the visible depth so that they enclose all points in front of
    /// the camera. Without perspective the camera moves in front of all points.
    pub fn with_depth_of(mut self, points: impl IntoIterator<Item = DVec3>) -> Self {
        let back = self.axes.z_axis;
        let (min, max) = points
            .into_iter()
            .map(|p| back.dot(p))
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(min, max), z| {
                (min.min(z), max.max(z))
            });
        let own = back.dot(self.position);
        let space = 0.01 * (max - min).max(1e-6);
        match self.projection {
            Projection::Parallel(half_height) => {
                // Lines are moved towards the camera a little
                let space = space.max(0.1 * half_height);
                self.position += back * (max + space - own);
                self.near = 0.0;
                self.far = max - min + 2.0 * space;
            }
            Projection::Perspective(_) => {
                self.far = (own - min + space).max(1e-6);
                self.near = (0.98 * (own - max)).max(2e-3 * self.far);
            }
        }
        self
    }

    /// Keeps things visible that are this close, even if the scene is large.
    pub fn with_near_below(mut self, limit: f64) -> Self {
        self.near = self.near.min(limit);
        self
    }

    pub fn near(&self) -> f64 {
        self.near
    }

    /// Width of a pixel in the scene. With perspective, at a distance of 1.
    pub fn pixel(&self, height: u32) -> f64 {
        let (Projection::Parallel(half_height) | Projection::Perspective(half_height)) =
            self.projection;
        2.0 * half_height / f64::from(height)
    }

    /// From the scene to the camera, which looks along its negative Z axis.
    pub fn view_matrix(&self) -> DMat4 {
        let turn = self.axes.transpose();
        DMat4::from_cols(
            turn.x_axis.extend(0.0),
            turn.y_axis.extend(0.0),
            turn.z_axis.extend(0.0),
            (turn * -self.position).extend(1.0),
        )
    }

    /// From the camera to the image, with a depth from 0 to 1.
    pub fn projection_matrix(&self) -> DMat4 {
        let (near, far) = (self.near, self.far);
        match self.projection {
            Projection::Parallel(half_height) => DMat4::from_cols(
                DVec4::X / (half_height * self.aspect),
                DVec4::Y / half_height,
                DVec4::Z / (near - far),
                DVec4::new(0.0, 0.0, near / (near - far), 1.0),
            ),
            Projection::Perspective(tangent) => DMat4::from_cols(
                DVec4::X / (tangent * self.aspect),
                DVec4::Y / tangent,
                DVec4::new(0.0, 0.0, far / (near - far), -1.0),
                DVec4::Z * (near * far / (near - far)),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEWS: [View; 8] = [
        View::Front,
        View::Back,
        View::Left,
        View::Right,
        View::Top,
        View::Bottom,
        View::PERSPECTIVE,
        View::Angle {
            yaw: -140.0,
            pitch: -70.0,
        },
    ];

    fn corners() -> Vec<DVec3> {
        let signs = [-1.0, 1.0];
        let corners = signs
            .iter()
            .flat_map(|&x| signs.map(|y| (x, y)))
            .flat_map(|(x, y)| signs.map(|z| DVec3::new(3.0 * x + 5.0, 0.2 * y, z)));
        corners.collect()
    }

    #[test]
    fn cameras_have_the_expected_orientation() {
        let axes = View::Front.axes();
        assert_eq!(axes, DMat3::IDENTITY);
        // From the right one sees the front on the left
        assert_eq!(View::Right.axes().x_axis, DVec3::NEG_Z);
        // From above, the front is at the lower edge
        assert_eq!(View::Top.axes().y_axis, DVec3::NEG_Z);
        for view in VIEWS {
            let axes = view.axes();
            let cross = axes.x_axis.cross(axes.y_axis);
            assert!(cross.abs_diff_eq(axes.z_axis, 1e-12), "{view}");
        }
    }

    #[test]
    fn framing_fills_the_image() {
        for view in VIEWS {
            for aspect in [0.5, 1.0, 2.0] {
                let points = corners();
                let camera = Camera::framing(view, &points, aspect);
                let camera = camera.with_depth_of(points.iter().copied());
                let matrix = camera.projection_matrix() * camera.view_matrix();
                let seen: Vec<DVec3> = points.iter().map(|&p| matrix.project_point3(p)).collect();
                let largest = seen
                    .iter()
                    .map(|p| p.x.abs().max(p.y.abs()))
                    .fold(0.0, f64::max);
                assert!((largest - 0.9).abs() < 1e-9, "{view} {aspect}: {largest}");
                assert!(seen.iter().all(|p| (0.0..=1.0).contains(&p.z)), "{view}");
            }
        }
    }

    #[test]
    fn a_single_point_can_be_framed() {
        for view in VIEWS {
            let camera = Camera::framing(view, &[DVec3::ONE], 1.0).with_depth_of([DVec3::ONE]);
            let matrix = camera.projection_matrix() * camera.view_matrix();
            let seen = matrix.project_point3(DVec3::ONE);
            assert!(
                seen.is_finite() && seen.truncate().length() < 1e-6,
                "{seen}"
            );
        }
    }

    #[test]
    fn views_are_read_from_text() {
        for (name, view) in NAMED {
            assert_eq!(name.parse(), Ok(view));
            assert_eq!(view.to_string(), name);
        }
        let angle = View::Angle {
            yaw: -120.0,
            pitch: 12.5,
        };
        assert_eq!(" -120, 12.5".parse(), Ok(angle));
        assert_eq!(angle.to_string(), "-120,12.5");
        for wrong in ["", "side", "10", "0,100", "nan,0", "1,2,3"] {
            assert!(wrong.parse::<View>().is_err(), "{wrong}");
        }
    }
}
