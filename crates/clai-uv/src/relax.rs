//! Laying triangles flat with little distortion.
//!
//! First all angles are kept as well as possible (least squares conformal maps). Then the
//! triangles get back their size (as rigid as possible), because a texture with the same scale
//! everywhere matters more than exact angles.

use clai_mesh::glam::{DVec2, DVec3, dvec2};

/// Triangles in space whose corners get places in a plane.
pub(crate) struct Triangles<'a> {
    pub points: &'a [DVec3],
    pub corners: &'a [[u32; 3]],
}

/// A triangle on its own in a plane.
struct Flat {
    corners: [usize; 3],
    /// Each side from its start to its end.
    sides: [DVec2; 3],
    /// Half the cotangent of the angle opposite to each side.
    weights: [f64; 3],
}

/// Links without a direction between corners of triangles that have no area.
const LOOSE: f64 = 1e-3;

impl Triangles<'_> {
    fn flat(&self) -> Vec<Flat> {
        let flat = |corners: &[u32; 3]| {
            let corners = corners.map(|i| i as usize);
            let [a, b, c] = corners.map(|i| self.points[i]);
            let along = (b - a).normalize_or_zero();
            let normal = (b - a).cross(c - a);
            let across = normal.cross(along).normalize_or_zero();
            let c = dvec2((c - a).dot(along), (c - a).dot(across));
            let places = [DVec2::ZERO, dvec2(a.distance(b), 0.0), c];
            let sides = [0, 1, 2].map(|i| places[(i + 1) % 3] - places[i]);
            let longest = sides.iter().map(|s| s.length_squared()).fold(0.0, f64::max);
            let area = normal.length();
            let weights = [0, 1, 2].map(|i| {
                // The angle between the two other sides
                let (from, to) = (-sides[(i + 1) % 3], sides[(i + 2) % 3]);
                match area > 1e-9 * longest {
                    true => 0.5 * from.dot(to) / area,
                    false => LOOSE,
                }
            });
            Flat {
                corners,
                sides,
                weights,
            }
        };
        self.corners.iter().map(flat).collect()
    }

    /// Improves places so that lengths and angles are as close to those in space as possible.
    pub fn relax(&self, places: &mut [DVec2]) {
        let flat = self.flat();
        let matrix = Matrix::new(self.points.len(), &flat);
        matrix.conformal(&flat, places);
        self.resize(places);
        let rounds = if places.len() > 20_000 { 5 } else { 12 };
        for _ in 0..rounds {
            matrix.rigid(&flat, places);
        }
    }

    /// Scales places so that the triangles have the same area as in space.
    pub fn resize(&self, places: &mut [DVec2]) {
        let (mut space, mut plane) = (0.0, 0.0);
        for corners in self.corners {
            let [a, b, c] = corners.map(|i| self.points[i as usize]);
            space += (b - a).cross(c - a).length();
            let [a, b, c] = corners.map(|i| places[i as usize]);
            plane += (b - a).perp_dot(c - a);
        }
        if plane > 0.0 {
            let scale = (space / plane).sqrt();
            places.iter_mut().for_each(|place| *place *= scale);
        }
    }
}

/// How strongly the places of corners depend on each other: a row for each corner.
struct Matrix {
    /// Where the entries of each row start.
    starts: Vec<usize>,
    columns: Vec<u32>,
    values: Vec<f64>,
    diagonal: Vec<f64>,
}

impl Matrix {
    fn new(count: usize, triangles: &[Flat]) -> Self {
        let mut entries: Vec<(u32, u32, f64)> = Vec::with_capacity(6 * triangles.len());
        let mut diagonal = vec![0.0; count];
        for triangle in triangles {
            for i in 0..3 {
                let (a, b) = (triangle.corners[i], triangle.corners[(i + 1) % 3]);
                let weight = triangle.weights[i];
                entries.push((a as u32, b as u32, weight));
                entries.push((b as u32, a as u32, weight));
                diagonal[a] += weight;
                diagonal[b] += weight;
            }
        }
        entries.sort_unstable_by_key(|&(row, column, _)| (row, column));
        let mut matrix = Self {
            starts: Vec::with_capacity(count + 1),
            columns: Vec::new(),
            values: Vec::new(),
            diagonal,
        };
        let mut last = None;
        for (row, column, weight) in entries {
            while matrix.starts.len() <= row as usize {
                matrix.starts.push(matrix.columns.len());
            }
            if last == Some((row, column)) {
                if let Some(value) = matrix.values.last_mut() {
                    *value += weight;
                }
            } else {
                matrix.columns.push(column);
                matrix.values.push(weight);
            }
            last = Some((row, column));
        }
        matrix.starts.resize(count + 1, matrix.columns.len());
        matrix
    }

    fn times(&self, x: &[DVec2], result: &mut [DVec2]) {
        for (row, result) in result.iter_mut().enumerate() {
            let range = self.starts[row]..self.starts[row + 1];
            let mut sum = x[row] * self.diagonal[row];
            for (&column, &value) in self.columns[range.clone()].iter().zip(&self.values[range]) {
                sum -= x[column as usize] * value;
            }
            *result = sum;
        }
    }

    /// Finds the places with the least change of angles. The two that are farthest apart stay.
    fn conformal(&self, triangles: &[Flat], places: &mut [DVec2]) {
        let Some(pins) = farthest(places) else {
            return;
        };
        // The energy is the one of a soap film minus the area in the plane
        let times = |x: &[DVec2], result: &mut [DVec2]| {
            self.times(x, result);
            for triangle in triangles.iter().filter(|t| t.weights != [LOOSE; 3]) {
                for i in 0..3 {
                    let [a, b, c] = [i, i + 1, i + 2].map(|i| triangle.corners[i % 3]);
                    let opposite = x[c] - x[b];
                    result[a] += dvec2(opposite.y, -opposite.x) * 0.5;
                }
            }
        };
        let steps = (8 * (places.len() as f64).sqrt() as usize).clamp(200, 3000);
        self.solve(times, None, places, &pins, 1e-7, steps);
    }

    /// One step towards places in which each triangle has its real shape.
    fn rigid(&self, triangles: &[Flat], places: &mut [DVec2]) {
        let mut wanted = vec![DVec2::ZERO; places.len()];
        for triangle in triangles {
            let sides = [0, 1, 2]
                .map(|i| places[triangle.corners[(i + 1) % 3]] - places[triangle.corners[i]]);
            // The turn that fits best, as a complex number
            let turn: DVec2 = (0..3)
                .map(|i| {
                    let (own, now) = (triangle.sides[i], sides[i]);
                    dvec2(own.dot(now), own.perp_dot(now)) * triangle.weights[i]
                })
                .sum();
            let turn = turn.normalize_or(DVec2::X);
            for i in 0..3 {
                let side = turn.rotate(triangle.sides[i]) * triangle.weights[i];
                wanted[triangle.corners[(i + 1) % 3]] += side;
                wanted[triangle.corners[i]] -= side;
            }
        }
        self.solve(
            |x, result| self.times(x, result),
            Some(&wanted),
            places,
            &[0],
            1e-5,
            400,
        );
    }

    /// Conjugate gradients, starting at `x`. The places in `fixed` stay as they are.
    fn solve(
        &self,
        times: impl Fn(&[DVec2], &mut [DVec2]),
        wanted: Option<&[DVec2]>,
        x: &mut [DVec2],
        fixed: &[usize],
        precision: f64,
        steps: usize,
    ) {
        let dot =
            |a: &[DVec2], b: &[DVec2]| -> f64 { a.iter().zip(b).map(|(a, b)| a.dot(*b)).sum() };
        let free = |values: &mut [DVec2]| fixed.iter().for_each(|&i| values[i] = DVec2::ZERO);
        let scaled = |rest: &[DVec2]| -> Vec<DVec2> {
            let scale = |(rest, diagonal): (&DVec2, &f64)| *rest / diagonal.max(1e-12);
            rest.iter().zip(&self.diagonal).map(scale).collect()
        };
        let mut product = vec![DVec2::ZERO; x.len()];
        times(x, &mut product);
        let mut rest: Vec<DVec2> = match wanted {
            Some(wanted) => wanted.iter().zip(&product).map(|(w, p)| *w - *p).collect(),
            None => product.iter().map(|p| -*p).collect(),
        };
        free(&mut rest);
        let mut step = scaled(&rest);
        let mut size = dot(&rest, &step);
        // Below this there are only rounding errors
        let middle = x.iter().sum::<DVec2>() / x.len() as f64;
        let forces = x.iter().zip(&self.diagonal);
        let forces = forces.map(|(x, diagonal)| (*x - middle).length_squared() * diagonal.abs());
        let limit = size * precision * precision + forces.sum::<f64>() * 1e-24;
        for _ in 0..steps {
            if size <= limit {
                break;
            }
            times(&step, &mut product);
            free(&mut product);
            let curvature = dot(&step, &product);
            if curvature <= 0.0 {
                break;
            }
            let length = size / curvature;
            for i in 0..x.len() {
                x[i] += step[i] * length;
                rest[i] -= product[i] * length;
            }
            let next = scaled(&rest);
            let next_size = dot(&rest, &next);
            let keep = next_size / size;
            size = next_size;
            for (step, next) in step.iter_mut().zip(next) {
                *step = next + *step * keep;
            }
        }
    }
}

/// Two places that are far apart.
fn farthest(places: &[DVec2]) -> Option<[usize; 2]> {
    let from = |start: DVec2| {
        let distance = |i: &usize| places[*i].distance_squared(start);
        (0..places.len()).max_by(|a, b| distance(a).total_cmp(&distance(b)))
    };
    let first = from(*places.first()?)?;
    let second = from(places[first])?;
    (first != second).then_some([first, second])
}
