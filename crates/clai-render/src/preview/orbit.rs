//! The camera of the preview window. The user moves it around a point of the scene.

use crate::camera::{Camera, TANGENT, View};
use clai_mesh::Bounds;
use clai_mesh::glam::{DVec2, DVec3};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Orbit {
    pub view: View,
    /// In the middle of the image, in scene coordinates.
    pub target: DVec3,
    pub distance: f64,
}

impl Default for Orbit {
    fn default() -> Self {
        Self {
            view: View::PERSPECTIVE,
            target: DVec3::ZERO,
            distance: 4.0,
        }
    }
}

impl Orbit {
    /// Shows points as large as possible without turning the camera. They are relative to
    /// `origin`.
    pub fn frame(&mut self, points: &[DVec3], origin: DVec3, aspect: f64) {
        let Some(bounds) = Bounds::of(points.iter().copied()) else {
            return;
        };
        let camera = Camera::framing(self.view, points, aspect);
        let (target, distance) = camera.target(bounds.center());
        self.target = target + origin;
        self.distance = distance;
    }

    /// Turns the camera around its target, by degrees to the right and up. The result has
    /// perspective, even if it was one of the six sides before.
    pub fn turn(&mut self, right: f64, up: f64) {
        let (yaw, pitch) = self.view.angles();
        self.view = View::Angle {
            yaw: (yaw + right + 180.0).rem_euclid(360.0) - 180.0,
            pitch: (pitch + up).clamp(-90.0, 90.0),
        };
    }

    /// Moves the camera to the right and up, by parts of the height of the image.
    pub fn pan(&mut self, offset: DVec2) {
        let axes = self.view.axes();
        let height = 2.0 * TANGENT * self.distance;
        self.target += (axes.x_axis * offset.x + axes.y_axis * offset.y) * height;
    }

    /// Multiplies the distance. What is at `at` stays there, which is measured from the
    /// middle of the image in parts of its height.
    pub fn zoom(&mut self, factor: f64, at: DVec2) {
        let before = self.distance;
        // Far beyond any useful model, but still exact enough to calculate with
        self.distance = (before * factor).clamp(1e-5, 1e7);
        self.pan(at * (before / self.distance - 1.0));
    }

    /// The camera for a scene whose coordinates are relative to `origin`. `corners` enclose
    /// everything that is drawn.
    pub fn camera(&self, origin: DVec3, corners: &[DVec3], aspect: f64) -> Camera {
        Camera::around(self.view, self.target - origin, self.distance, aspect)
            .with_depth_of(corners.iter().copied())
            .with_near_below(0.05 * self.distance)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGIN: DVec3 = DVec3::new(100.0, 0.5, -3.0);

    fn cube() -> Vec<DVec3> {
        let signs = [-1.0, 1.0];
        let corners = signs
            .iter()
            .flat_map(|&x| signs.map(|y| (x, y)))
            .flat_map(|(x, y)| signs.map(|z| DVec3::new(2.0 * x, y, z)));
        corners.collect()
    }

    /// Where a point of the scene is in the image, from -1 to 1.
    fn seen(orbit: &Orbit, point: DVec3) -> DVec3 {
        let camera = orbit.camera(ORIGIN, &cube(), 1.5);
        let matrix = camera.projection_matrix() * camera.view_matrix();
        matrix.project_point3(point - ORIGIN)
    }

    #[test]
    fn framing_fills_the_window() {
        for view in [View::PERSPECTIVE, View::Front, View::Top] {
            let mut orbit = Orbit {
                view,
                ..Orbit::default()
            };
            orbit.frame(&cube(), ORIGIN, 1.5);
            let points = cube().into_iter().map(|p| seen(&orbit, p + ORIGIN));
            let largest = points.map(|p| p.x.abs().max(p.y.abs())).fold(0.0, f64::max);
            assert!((largest - 0.9).abs() < 1e-9, "{view}: {largest}");
        }
    }

    #[test]
    fn turning_keeps_the_target_in_the_middle() {
        let mut orbit = Orbit::default();
        orbit.frame(&cube(), ORIGIN, 1.5);
        for (right, up) in [(30.0, 0.0), (500.0, 20.0), (-10.0, 300.0), (5.0, -700.0)] {
            orbit.turn(right, up);
            assert!(seen(&orbit, orbit.target).truncate().length() < 1e-9);
        }
        assert_eq!(orbit.view.angles().1, -90.0);

        // The camera moves to the right, so the right side comes into view
        orbit.view = View::Front;
        orbit.turn(10.0, 0.0);
        let View::Angle { yaw, .. } = orbit.view else {
            panic!("{}", orbit.view)
        };
        assert!((yaw - 10.0).abs() < 1e-9);
    }

    #[test]
    fn zooming_keeps_the_point_under_the_pointer() {
        for view in [View::PERSPECTIVE, View::Right] {
            let mut orbit = Orbit {
                view,
                ..Orbit::default()
            };
            orbit.frame(&cube(), ORIGIN, 1.5);
            let axes = view.axes();
            let point = orbit.target + axes.x_axis * 0.3 + axes.y_axis * 0.2;
            let before = seen(&orbit, point);
            // The image is two high, so half of it is the part of the height
            orbit.zoom(0.4, DVec2::new(before.x * 1.5, before.y) / 2.0);
            let after = seen(&orbit, point);
            let moved = (after - before).truncate().length();
            assert!(moved < 1e-9, "{view}: {before} {after}");
        }
    }

    #[test]
    fn rays_meet_what_is_seen() {
        for view in [View::PERSPECTIVE, View::Back] {
            let mut orbit = Orbit {
                view,
                ..Orbit::default()
            };
            orbit.frame(&cube(), ORIGIN, 1.5);
            let camera = orbit.camera(ORIGIN, &cube(), 1.5);
            for corner in cube() {
                let at = seen(&orbit, corner + ORIGIN).truncate();
                let (start, direction) = camera.ray(at);
                let along = direction.normalize();
                let nearest = start + along * along.dot(corner - start);
                assert!((nearest - corner).length() < 1e-9, "{view}");
                assert!(along.dot(corner - start) > 0.0, "{view}");
            }
        }
    }
}
