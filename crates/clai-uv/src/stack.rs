//! Islands with the same form, which can share their part of an image.

use crate::place::Piece;
use clai_mesh::glam::{DVec2, dvec2};
use std::collections::{HashMap, HashSet};

/// How much two forms may differ, relative to their size. It is about one pixel.
const CLOSE: f64 = 1e-3;

/// How an island has to be moved so that it lies on another one.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Move {
    from: DVec2,
    to: DVec2,
    /// Direction of the X axis afterwards.
    turn: DVec2,
    mirror: bool,
}

impl Move {
    pub fn apply(&self, p: DVec2) -> DVec2 {
        self.turn.rotate(mirrored(p - self.from, self.mirror)) + self.to
    }
}

fn mirrored(p: DVec2, mirror: bool) -> DVec2 {
    if mirror { dvec2(-p.x, p.y) } else { p }
}

/// The form of an island: its points from the centre of its area.
struct Form {
    area: f64,
    center: DVec2,
    points: Vec<DVec2>,
    /// The point that is farthest away from the centre.
    far: DVec2,
    /// The points by the cell of a grid they are in.
    cells: HashMap<[i64; 2], Vec<DVec2>>,
    /// Largest distance between two points that count as the same.
    close: f64,
}

impl Form {
    fn new(piece: &Piece) -> Self {
        let center = piece.center();
        let mut seen = HashSet::new();
        let mut points: Vec<DVec2> = piece.places.iter().map(|(_, p)| *p - center).collect();
        points.retain(|p| seen.insert(p.to_array().map(f64::to_bits)));
        let farther = |a: DVec2, b: &DVec2| match b.length() > a.length() {
            true => *b,
            false => a,
        };
        let far = points.iter().fold(DVec2::ZERO, farther);
        let close = (CLOSE * far.length()).max(f64::MIN_POSITIVE);
        let mut cells: HashMap<[i64; 2], Vec<DVec2>> = HashMap::new();
        for p in &points {
            cells.entry(cell(*p, close)).or_default().push(*p);
        }
        Self {
            area: piece.area(),
            center,
            points,
            far,
            cells,
            close,
        }
    }

    fn has(&self, p: DVec2) -> bool {
        let [x, y] = cell(p, self.close);
        let around = (-1..=1).flat_map(|i| (-1..=1).map(move |k| [x + i, y + k]));
        let mut near = around.filter_map(|cell| self.cells.get(&cell)).flatten();
        near.any(|other| other.distance(p) <= self.close)
    }

    /// The way to move another form onto this one.
    fn fit(&self, other: &Self, mirror: bool) -> Option<Move> {
        let radius = self.far.length();
        let is_similar = self.points.len() == other.points.len()
            && (self.area - other.area).abs() <= 4.0 * CLOSE * self.area
            && (radius - other.far.length()).abs() <= self.close;
        if !is_similar || radius <= 0.0 {
            return None;
        }
        let is_far = |p: &&DVec2| (p.length() - radius).abs() <= self.close;
        other.points.iter().filter(is_far).find_map(|p| {
            // The turn that brings this point to the farthest one
            let from = mirrored(*p, mirror).normalize();
            let to = self.far / radius;
            let turn = dvec2(from.dot(to), from.perp_dot(to));
            let moved = |p: &DVec2| turn.rotate(mirrored(*p, mirror));
            let fits = other.points.iter().all(|p| self.has(moved(p)));
            fits.then_some(Move {
                from: other.center,
                to: self.center,
                turn,
                mirror,
            })
        })
    }
}

fn cell(p: DVec2, size: f64) -> [i64; 2] {
    (p / size).floor().to_array().map(|n| n as i64)
}

/// For each island the earlier one that it can lie on, if there is one.
pub(crate) fn twins(pieces: &[Piece], mirror: bool) -> Vec<Option<(usize, Move)>> {
    let mut firsts: HashMap<usize, Vec<(usize, Form)>> = HashMap::new();
    let mut twins = Vec::with_capacity(pieces.len());
    for (i, piece) in pieces.iter().enumerate() {
        let form = Form::new(piece);
        let firsts = firsts.entry(form.points.len()).or_default();
        let ways: &[bool] = if mirror { &[false, true] } else { &[false] };
        let twin = ways.iter().find_map(|&mirror| {
            let mut fits = firsts.iter();
            fits.find_map(|(first, other)| Some((*first, other.fit(&form, mirror)?)))
        });
        if twin.is_none() {
            firsts.push((i, form));
        }
        twins.push(twin);
    }
    twins
}
