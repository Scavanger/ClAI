//! Surfaces seen from above, for things that stand on them.

use crate::filter::{Hit, closest_on_triangle};
use crate::geometry::Bounds;
use crate::id::FaceId;
use crate::mesh::Mesh;
use crate::placed::Placed;
use crate::select::{Selection, SelectionError};
use glam::{DAffine3, DVec2, DVec3, dvec2};

/// The triangles of any number of meshes, sorted into the cells of a flat grid.
#[derive(Clone, Debug, Default)]
pub struct Ground {
    triangles: Vec<[DVec3; 3]>,
    bounds: Option<Bounds>,
    cells: Cells,
}

/// Which triangles lie above or below each cell of a grid in the XZ plane.
#[derive(Clone, Debug, Default)]
struct Cells {
    start: DVec2,
    size: DVec2,
    count: [usize; 2],
    lists: Vec<Vec<u32>>,
}

/// More cells would need too much memory.
const MAX_CELLS: f64 = 512.0;

/// Triangles are made smaller by this part before they are compared, so that things next to each
/// other do not count as above each other.
const SHRINK: f64 = 1e-6;

fn flat(p: DVec3) -> DVec2 {
    dvec2(p.x, p.z)
}

impl Cells {
    fn new(triangles: &[[DVec3; 3]], bounds: Bounds) -> Self {
        let extent = flat(bounds.size()).max(DVec2::splat(1e-9));
        // About one triangle for each cell
        let side = (extent.x * extent.y / triangles.len() as f64).sqrt();
        let count = (extent / side.max(1e-9)).ceil();
        let count = count.clamp(DVec2::ONE, DVec2::splat(MAX_CELLS));
        let mut cells = Self {
            start: flat(bounds.min),
            size: extent / count,
            count: [count.x as usize, count.y as usize],
            lists: vec![Vec::new(); count.x as usize * count.y as usize],
        };
        for (i, triangle) in triangles.iter().enumerate() {
            let corners = triangle.map(flat);
            let [low, high] = extent_of(&corners);
            for cell in cells.between(low, high) {
                cells.lists[cell].push(i as u32);
            }
        }
        cells
    }

    /// The cells that a rectangle touches.
    fn between(&self, low: DVec2, high: DVec2) -> impl Iterator<Item = usize> + use<> {
        let [columns, rows] = self.count;
        let cell = |p: DVec2| (p - self.start) / self.size;
        let (from, to) = (cell(low) - 1e-9, cell(high) + 1e-9);
        let is_outside = self.lists.is_empty()
            || to.min_element() < 0.0
            || from.x > columns as f64
            || from.y > rows as f64;
        let range = |from: f64, to: f64, count: usize| match is_outside {
            true => 0..0,
            false => {
                let last = count.saturating_sub(1);
                (from.max(0.0) as usize).min(last)..(to as usize).min(last) + 1
            }
        };
        let (xs, zs) = (range(from.x, to.x, columns), range(from.y, to.y, rows));
        zs.flat_map(move |z| xs.clone().map(move |x| z * columns + x))
    }
}

fn extent_of(corners: &[DVec2; 3]) -> [DVec2; 2] {
    let [a, b, c] = *corners;
    [a.min(b).min(c), a.max(b).max(c)]
}

/// The height of a triangle at a place, if it is above or below the place. Upright triangles have
/// none.
fn height_at(triangle: &[DVec3; 3], place: DVec2, slack: f64) -> Option<f64> {
    let [a, b, c] = triangle.map(flat);
    let area = (b - a).perp_dot(c - a);
    if area.abs() <= 1e-12 * (b - a).length() * (c - a).length() {
        return None;
    }
    let u = (place - a).perp_dot(c - a) / area;
    let v = (b - a).perp_dot(place - a) / area;
    let is_inside = u >= -slack && v >= -slack && u + v <= 1.0 + slack;
    let [a, b, c] = triangle.map(|p| p.y);
    is_inside.then_some(a + u * (b - a) + v * (c - a))
}

/// The heights of two lines where they cross as seen from above.
fn crossing(a: [DVec3; 2], b: [DVec3; 2]) -> Option<[f64; 2]> {
    let (p, q) = (flat(a[0]), flat(b[0]));
    let (along_a, along_b) = (flat(a[1]) - p, flat(b[1]) - q);
    let cross = along_a.perp_dot(along_b);
    if cross.abs() <= 1e-12 * along_a.length() * along_b.length() {
        return None;
    }
    let (s, t) = (
        (q - p).perp_dot(along_b) / cross,
        (q - p).perp_dot(along_a) / cross,
    );
    let is_on_both = (0.0..=1.0).contains(&s) && (0.0..=1.0).contains(&t);
    is_on_both.then(|| {
        [
            a[0].y + s * (a[1].y - a[0].y),
            b[0].y + t * (b[1].y - b[0].y),
        ]
    })
}

/// How far the upper triangle has to go up, or down if it is negative, until it touches the lower
/// one.
fn lift(upper: &[DVec3; 3], lower: &[DVec3; 3]) -> Option<f64> {
    let mut most: Option<f64> = None;
    let mut add = |lift: f64| most = Some(most.map_or(lift, |most| most.max(lift)));
    for p in upper {
        if let Some(height) = height_at(lower, flat(*p), 0.0) {
            add(height - p.y);
        }
    }
    for p in lower {
        if let Some(height) = height_at(upper, flat(*p), 0.0) {
            add(p.y - height);
        }
    }
    let side = |t: &[DVec3; 3], i: usize| [t[i], t[(i + 1) % 3]];
    for i in 0..3 {
        for k in 0..3 {
            if let Some([above, below]) = crossing(side(upper, i), side(lower, k)) {
                add(below - above);
            }
        }
    }
    most
}

fn shrunk(triangle: &[DVec3; 3]) -> [DVec3; 3] {
    let center = triangle.iter().sum::<DVec3>() / 3.0;
    triangle.map(|p| p + (center - p) * SHRINK)
}

impl Ground {
    pub fn new(triangles: Vec<[DVec3; 3]>) -> Self {
        let bounds = Bounds::of(triangles.iter().flatten().copied());
        let cells = bounds.map(|bounds| Cells::new(&triangles, bounds));
        Self {
            cells: cells.unwrap_or_default(),
            triangles,
            bounds,
        }
    }

    /// Box around everything, `None` if there is nothing.
    pub fn bounds(&self) -> Option<Bounds> {
        self.bounds
    }

    /// The highest point at a place.
    pub fn height(&self, x: f64, z: f64) -> Option<f64> {
        let place = dvec2(x, z);
        let cells = self.cells.between(place, place);
        let triangles = cells.flat_map(|cell| &self.cells.lists[cell]);
        // Nothing must fall through between two triangles
        let heights =
            triangles.filter_map(|&i| height_at(&self.triangles[i as usize], place, 1e-9));
        heights.max_by(f64::total_cmp)
    }

    /// How far something has to go up, or down if it is negative, to lie on this. `None` if no
    /// part of it is above or below.
    pub fn lift(&self, thing: &Ground) -> Option<f64> {
        let mut most: Option<f64> = None;
        for triangle in &thing.triangles {
            let [low, high] = extent_of(&triangle.map(flat));
            let triangle = shrunk(triangle);
            for cell in self.cells.between(low, high) {
                for &i in &self.cells.lists[cell] {
                    if let Some(lift) = lift(&triangle, &shrunk(&self.triangles[i as usize])) {
                        most = Some(most.map_or(lift, |most| most.max(lift)));
                    }
                }
            }
        }
        most
    }

    /// Like [`Ground::lift`], but so far down that no point of the underside hangs in the air.
    pub fn lift_sunk(&self, thing: &Ground) -> Option<f64> {
        let bounds = thing.bounds?;
        let lowest = bounds.min.y + 1e-6 * bounds.size().max_element();
        let points = thing.triangles.iter().flatten();
        let feet = points.filter(|p| p.y <= lowest);
        let lifts = feet.filter_map(|p| Some(self.height(p.x, p.z)? - p.y));
        lifts.min_by(f64::total_cmp)
    }
}

impl Mesh {
    /// The triangles of some faces, or of all, after applying a transform.
    pub fn triangles_in(
        &self,
        faces: Option<&Selection>,
        transform: &DAffine3,
    ) -> Result<Vec<[DVec3; 3]>, SelectionError> {
        let faces: Vec<FaceId> = match faces {
            Some(selection) => self.faces_of(selection)?,
            None => self.faces().collect(),
        };
        let placed = Placed::new(self, transform);
        let triangles = faces.iter().flat_map(|&f| placed.triangles(f));
        Ok(triangles.collect())
    }

    /// The place on the selected faces that is closest to a point, after applying a transform to
    /// the mesh. `None` if the selection is empty.
    pub fn closest(
        &self,
        faces: &Selection,
        point: DVec3,
        transform: &DAffine3,
    ) -> Result<Option<Hit>, SelectionError> {
        let placed = Placed::new(self, transform);
        let mut closest: Option<(f64, DVec3, FaceId)> = None;
        for face in self.faces_of(faces)? {
            for triangle in placed.triangles(face) {
                let place = closest_on_triangle(point, triangle);
                let distance = place.distance(point);
                if closest.is_none_or(|(least, ..)| distance < least) {
                    closest = Some((distance, place, face));
                }
            }
        }
        Ok(closest.map(|(distance, point, face)| Hit {
            face,
            point,
            normal: placed.face_normal(face),
            distance,
        }))
    }
}
