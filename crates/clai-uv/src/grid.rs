//! Regular grids of quads, as on tubes and other swept surfaces.

use crate::surface::{Normals, Surface};
use clai_mesh::glam::{DVec2, DVec3, dvec2};
use clai_mesh::{FaceId, HalfId};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

/// Quads with a column and a row each. Columns count to the right, rows upwards.
pub(crate) struct Grid {
    /// The lower edge of the quad in each place.
    pub cells: BTreeMap<[i32; 2], HalfId>,
    /// After how many columns and rows the same quads follow again, 0 if they never do.
    pub period: [i32; 2],
}

/// The way to the neighbour at the lower, right, upper and left side.
const WAYS: [[i32; 2]; 4] = [[0, -1], [1, 0], [0, 1], [-1, 0]];

fn gcd(a: i32, b: i32) -> i32 {
    if b == 0 { a.abs() } else { gcd(b, a % b) }
}

impl Grid {
    /// The quads that are connected with a face. `next` tells where it goes on over an edge. Also
    /// returns these quads if they do not form a grid.
    pub fn around(
        surface: &Surface,
        first: FaceId,
        next: impl Fn(HalfId) -> Option<FaceId>,
    ) -> (Option<Self>, Vec<FaceId>) {
        let mesh = surface.mesh;
        let is_quad = |f: FaceId| mesh.face_halves(f).take(5).count() == 4;
        let mut places: HashMap<FaceId, ([i32; 2], HalfId)> = HashMap::new();
        let mut order = Vec::new();
        let Some(bottom) = mesh.face_halves(first).next().filter(|_| is_quad(first)) else {
            return (None, vec![first]);
        };
        places.insert(first, ([0, 0], bottom));
        let mut open = VecDeque::from([first]);
        let mut period = [0, 0];
        let mut is_regular = true;
        while let Some(f) = open.pop_front() {
            order.push(f);
            let (place, mut side) = places[&f];
            for (i, way) in WAYS.iter().enumerate() {
                let h = side;
                side = mesh.next(side);
                let Some(other) = next(h).filter(|&other| is_quad(other)) else {
                    continue;
                };
                // The edge is the opposite side of the neighbour
                let mut bottom = h.twin();
                for _ in 0..(6 - i) % 4 {
                    bottom = mesh.next(bottom);
                }
                let there = [place[0] + way[0], place[1] + way[1]];
                match places.get(&other) {
                    Some(&(known, known_bottom)) => {
                        let shift = [there[0] - known[0], there[1] - known[1]];
                        is_regular &= bottom == known_bottom && shift.contains(&0);
                        for axis in 0..2 {
                            period[axis] = gcd(period[axis], shift[axis]);
                        }
                    }
                    None => {
                        places.insert(other, (there, bottom));
                        open.push_back(other);
                    }
                }
            }
        }
        let mut cells = BTreeMap::new();
        for (place, bottom) in places.values() {
            let wrapped = [0, 1].map(|axis| match period[axis] {
                0 => place[axis],
                period => place[axis].rem_euclid(period),
            });
            is_regular &= cells.insert(wrapped, *bottom).is_none();
        }
        (is_regular.then_some(Self { cells, period }), order)
    }

    /// The same grid after a quarter turn, so that its rows become columns.
    pub fn turned(self, surface: &Surface) -> Self {
        let [columns, rows] = self.period;
        let wrap = |row: i32| match columns {
            0 => row,
            count => row.rem_euclid(count),
        };
        let cells = self.cells.into_iter();
        let turn =
            |([x, y], bottom): ([i32; 2], HalfId)| ([y, wrap(-x)], surface.mesh.next(bottom));
        Self {
            cells: cells.map(turn).collect(),
            period: [rows, columns],
        }
    }

    /// The mean length of a row and of a column.
    pub fn lengths(&self, surface: &Surface) -> [f64; 2] {
        let cells = self.cells.values();
        let sizes = cells.map(|&bottom| {
            let side = surface.mesh.next(bottom);
            dvec2(surface.way(bottom).length(), surface.way(side).length())
        });
        let sum: DVec2 = sizes.sum();
        let count = |axis: usize| {
            let lines: BTreeSet<i32> = self.cells.keys().map(|place| place[axis]).collect();
            lines.len().max(1) as f64
        };
        [sum.x / count(1), sum.y / count(0)]
    }

    /// Lower and upper edge of a quad, both from left to right.
    fn edges(surface: &Surface, bottom: HalfId) -> [DVec3; 2] {
        let top = surface.mesh.next(surface.mesh.next(bottom));
        [surface.way(bottom), -surface.way(top)]
    }

    /// Places for all corners if the grid becomes a rectangle with straight rows and columns.
    pub fn straight(&self, surface: &Surface) -> Vec<(HalfId, DVec2)> {
        // The size of each column and row is an average
        let mut widths: BTreeMap<i32, [f64; 2]> = BTreeMap::new();
        for ([x, _], &bottom) in &self.cells {
            let [low, high] = Self::edges(surface, bottom).map(DVec3::length);
            let sum = widths.entry(*x).or_default();
            sum[0] += (low + high) / 2.0;
            sum[1] += 1.0;
        }
        let mut heights: BTreeMap<i32, [f64; 2]> = BTreeMap::new();
        for ([x, y], &bottom) in &self.cells {
            let Some(f) = surface.mesh.face(bottom) else {
                continue;
            };
            let sum = heights.entry(*y).or_default();
            sum[0] += surface.mesh.face_area(f);
            sum[1] += widths[x][0] / widths[x][1];
        }
        let lines = |sizes: &BTreeMap<i32, [f64; 2]>| {
            let mut at = 0.0;
            let mut lines = HashMap::new();
            for (&i, [sum, count]) in sizes {
                lines.entry(i).or_insert(at);
                at += if *count > 0.0 { sum / count } else { 0.0 };
                lines.insert(i + 1, at);
            }
            lines
        };
        let (columns, rows) = (lines(&widths), lines(&heights));
        let mut places = Vec::with_capacity(4 * self.cells.len());
        for (&[x, y], &bottom) in &self.cells {
            let mut h = bottom;
            for [right, up] in [[0, 0], [1, 0], [1, 1], [0, 1]] {
                places.push((h, dvec2(columns[&(x + right)], rows[&(y + up)])));
                h = surface.mesh.next(h);
            }
        }
        places
    }

    /// Whether all edges keep about their length if the grid becomes a rectangle.
    pub fn is_even(&self, surface: &Surface) -> bool {
        let places: HashMap<HalfId, DVec2> = self.straight(surface).into_iter().collect();
        let mut changes = places.iter().filter_map(|(&h, place)| {
            let end = places.get(&surface.mesh.next(h))?;
            Some(place.distance(*end) / surface.way(h).length())
        });
        changes.all(|change| (1.0 / 1.4..1.4).contains(&change))
    }

    /// Divides a tube into parts that can lie flat with little distortion. Its columns have to
    /// run around it.
    pub fn bands(&self, surface: &Surface) -> Vec<Band> {
        let mut rows: BTreeMap<i32, Row> = BTreeMap::new();
        for (&[_, y], &bottom) in &self.cells {
            if let Some(f) = surface.mesh.face(bottom) {
                rows.entry(y).or_default().add(surface, f, bottom);
            }
        }
        let (places, rows): (Vec<i32>, Vec<Row>) = rows.into_iter().unzip();
        let n = rows.len();
        let area: f64 = rows.iter().map(|row| row.normals.area).sum();
        // The best division of all rows before each one: number of parts, distortion and where
        // the last part starts
        let mut best = vec![(usize::MAX, f64::INFINITY, 0); n + 1];
        best[0] = (0, 0.0, 0);
        for start in 0..n {
            let mut band = Shape::default();
            let (count, sum, _) = best[start];
            for end in start + 1..=n {
                band.add(&rows[end - 1]);
                let Some(cost) = band.cost(&rows[start..end]) else {
                    if band.is_hopeless(&rows[start..end]) {
                        break;
                    }
                    continue;
                };
                let total = (count + 1, sum + cost * band.normals.area / area);
                if (total.0, total.1) < (best[end].0, best[end].1) {
                    best[end] = (total.0, total.1, start);
                }
            }
        }
        let mut bands = Vec::new();
        let mut end = n;
        while end > 0 {
            let start = best[end].2;
            let rows = &rows[start..end];
            let normals = rows
                .iter()
                .map(|row| row.normals)
                .fold(Normals::default(), Normals::and);
            bands.push(Band {
                faces: rows
                    .iter()
                    .flat_map(|row| row.faces.iter().copied())
                    .collect(),
                rows: [places[start], places[end - 1]],
                is_open: is_dome(&normals, rows),
            });
            end = start;
        }
        bands.reverse();
        bands
    }

    /// The edges along the column where a cut costs least, if it is complete in these rows.
    pub fn cheapest_cut(&self, surface: &Surface, rows: [i32; 2]) -> Vec<HalfId> {
        let count = (rows[1] - rows[0] + 1) as usize;
        let mut columns: BTreeMap<i32, (usize, f64, Vec<HalfId>)> = BTreeMap::new();
        for (&[x, y], &bottom) in &self.cells {
            if (rows[0]..=rows[1]).contains(&y) {
                let left = surface.mesh.prev(bottom);
                let column = columns.entry(x).or_default();
                column.0 += 1;
                column.1 += surface.cut_cost(left);
                column.2.push(left);
            }
        }
        let complete = columns.into_values().filter(|column| column.0 == count);
        let cheapest = complete.min_by(|a, b| a.1.total_cmp(&b.1));
        cheapest.map_or(Vec::new(), |column| column.2)
    }
}

/// Rows of a tube that stay together.
pub(crate) struct Band {
    pub faces: Vec<FaceId>,
    /// The first and the last row.
    pub rows: [i32; 2],
    /// It can lie flat like a dome, without a cut from one end to the other.
    pub is_open: bool,
}

/// The quads around a tube.
#[derive(Default)]
struct Row {
    faces: Vec<FaceId>,
    directions: Vec<DVec3>,
    normals: Normals,
    /// The length of both edges.
    around: [f64; 2],
}

impl Row {
    fn add(&mut self, surface: &Surface, f: FaceId, bottom: HalfId) {
        let normal = surface.normal(f);
        self.faces.push(f);
        self.directions.push(normal);
        let own = Normals::of(normal, surface.mesh.face_area(f));
        self.normals = self.normals.and(own);
        for (sum, edge) in self.around.iter_mut().zip(Grid::edges(surface, bottom)) {
            *sum += edge.length();
        }
    }
}

/// Largest angle between the middle of a dome and its faces, as cosine.
pub(crate) const DOME: f64 = 0.64;
/// Largest distance of normals from a cone that still can be unrolled.
pub(crate) const CONE: f64 = 0.06;
/// How much longer one end of a tube may be.
const LONGER: f64 = 1.7;

fn is_dome(normals: &Normals, rows: &[Row]) -> bool {
    let Some(up) = normals.sum.try_normalize() else {
        return false;
    };
    let mut directions = rows.iter().flat_map(|row| &row.directions);
    directions.all(|direction| direction.dot(up) >= DOME)
}

/// Some rows of a tube.
#[derive(Default)]
struct Shape {
    normals: Normals,
    /// Smallest and largest length around it.
    around: Option<[f64; 2]>,
}

impl Shape {
    fn add(&mut self, row: &Row) {
        self.normals = self.normals.and(row.normals);
        let [low, high] = row.around;
        let [least, most] = self.around.unwrap_or([f64::INFINITY, 0.0]);
        self.around = Some([least.min(low).min(high), most.max(low).max(high)]);
    }

    fn longer(&self) -> f64 {
        let [least, most] = self.around.unwrap_or([1.0, 1.0]);
        most / least.max(1e-9 * most)
    }

    /// How much these rows are distorted, `None` if it is too much.
    fn cost(&self, rows: &[Row]) -> Option<f64> {
        let (_, _, spread) = self.normals.axis();
        let longer = self.longer();
        if spread <= CONE {
            return Some(spread);
        }
        if is_dome(&self.normals, rows) {
            return Some(0.1);
        }
        (longer <= LONGER).then(|| 0.5 * longer.ln())
    }

    /// Whether more rows cannot make it better.
    fn is_hopeless(&self, rows: &[Row]) -> bool {
        self.longer() > LONGER && rows.len() > 8 && !is_dome(&self.normals, rows)
    }
}
