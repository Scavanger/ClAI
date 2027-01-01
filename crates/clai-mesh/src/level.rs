//! Makes uneven ground level, as below houses and roads.

use crate::geometry::Bounds;
use crate::id::{FaceId, VertId};
use crate::mesh::Mesh;
use crate::placed::Placed;
use crate::select::Selection;
use glam::{DAffine3, DVec2, DVec3, dvec2};
use std::collections::HashMap;

/// A part of the ground as seen from above, with the height it shall have. X and Z are used as
/// the two axes.
#[derive(Clone, Debug, PartialEq)]
pub enum Site {
    /// Everything inside a closed line, all at one height. Without a height, it is the average of
    /// what was there.
    Area {
        corners: Vec<DVec2>,
        height: Option<f64>,
    },
    /// A strip along a line whose points have heights.
    Strip { points: Vec<DVec3>, width: f64 },
}

/// Distance from a place to a line between two points, and how far along the line that is, from 0
/// to 1.
fn to_segment(place: DVec2, a: DVec2, b: DVec2) -> (f64, f64) {
    let along = b - a;
    let length = along.length_squared();
    let t = match length > 0.0 {
        true => ((place - a).dot(along) / length).clamp(0.0, 1.0),
        false => 0.0,
    };
    (place.distance(a + along * t), t)
}

fn flat(p: DVec3) -> DVec2 {
    dvec2(p.x, p.z)
}

impl Site {
    /// Distance to the site, 0 inside, and the height that is wanted at the closest place.
    fn near(&self, place: DVec2, average: f64) -> (f64, f64) {
        match self {
            Site::Area { corners, height } => {
                let mut is_inside = false;
                let mut distance = f64::INFINITY;
                for (i, &a) in corners.iter().enumerate() {
                    let b = corners[(i + 1) % corners.len()];
                    distance = distance.min(to_segment(place, a, b).0);
                    let crosses = (a.y > place.y) != (b.y > place.y);
                    if crosses && place.x < a.x + (place.y - a.y) / (b.y - a.y) * (b.x - a.x) {
                        is_inside = !is_inside;
                    }
                }
                let distance = if is_inside { 0.0 } else { distance };
                (distance, height.unwrap_or(average))
            }
            Site::Strip { points, width } => {
                let mut closest = (f64::INFINITY, average);
                for pair in points.windows(2) {
                    let (distance, t) = to_segment(place, flat(pair[0]), flat(pair[1]));
                    if distance < closest.0 {
                        closest = (distance, pair[0].y + t * (pair[1].y - pair[0].y));
                    }
                }
                ((closest.0 - width / 2.0).max(0.0), closest.1)
            }
        }
    }
}

impl Mesh {
    /// Moves the points of all faces that look up, so that the ground at the site is level after
    /// applying a transform to the mesh. Around it, the ground goes over into its old shape within
    /// the given distance. Returns the faces at the site.
    pub fn level(&mut self, site: &Site, blend: f64, transform: &DAffine3) -> Selection {
        let placed = Placed::new(self, transform);
        let mut ground: Vec<(FaceId, DVec2)> = Vec::new();
        let mut points: HashMap<VertId, DVec3> = HashMap::new();
        // Every face that touches the site has to be level, so its farthest points count too
        let mut reach: f64 = 0.0;
        for face in self.faces() {
            if placed.face_normal(face).y <= 1e-3 {
                continue;
            }
            let corners: Vec<VertId> = self.face_verts(face).collect();
            let bounds = Bounds::of(corners.iter().map(|&v| placed.point(v)));
            let Some(bounds) = bounds else { continue };
            let center = flat(bounds.center());
            if site.near(center, 0.0).0 <= flat(bounds.size()).length() {
                reach = reach.max(flat(bounds.size()).length());
            }
            ground.push((face, center));
            points.extend(corners.into_iter().map(|v| (v, placed.point(v))));
        }

        let inside = points
            .values()
            .filter(|p| site.near(flat(**p), 0.0).0 == 0.0);
        let mut heights: Vec<f64> = inside.map(|p| p.y).collect();
        if heights.is_empty() {
            let near = points
                .values()
                .filter(|p| site.near(flat(**p), 0.0).0 <= reach);
            heights = near.map(|p| p.y).collect();
        }
        // The order in the map is not always the same, and sums depend on it
        heights.sort_by(f64::total_cmp);
        let average = heights.iter().sum::<f64>() / heights.len().max(1) as f64;

        let back = transform.inverse();
        for (v, point) in points {
            let (distance, height) = site.near(flat(point), average);
            let away = match blend > 0.0 {
                true => ((distance - reach) / blend).clamp(0.0, 1.0),
                false => f64::from(distance > reach),
            };
            if away < 1.0 {
                let share = 1.0 - away * away * (3.0 - 2.0 * away);
                let y = point.y + (height - point.y) * share;
                self.set_point(v, back.transform_point3(DVec3::new(point.x, y, point.z)));
            }
        }
        let faces = ground
            .iter()
            .filter(|(_, center)| site.near(*center, average).0 == 0.0);
        Selection::of_faces(self, faces.map(|(face, _)| *face))
    }
}
