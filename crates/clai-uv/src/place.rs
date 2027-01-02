//! Finding places for islands in an image.
//!
//! First the boxes around the islands are stacked, which is exact. Islands that leave much of their
//! boxes empty are then tried with their real shape on a grid of cells, so that small ones get into
//! the holes of large ones. All lengths here are in pixels.

use crate::flatten::Places;
use clai_mesh::glam::{DVec2, dvec2};
use clai_mesh::{FaceId, HalfId, Mesh};
use std::cmp::Reverse;
use std::collections::HashMap;

/// An island in its real size, with its triangles as numbers of corners.
pub(crate) struct Piece {
    pub places: Places,
    triangles: Vec<[u32; 3]>,
}

impl Piece {
    pub fn new(mesh: &Mesh, faces: &[FaceId], places: Places) -> Self {
        let numbers = places.iter().zip(0..).map(|((h, _), i)| (*h, i));
        let number_of: HashMap<HalfId, u32> = numbers.collect();
        let triangles = faces.iter().flat_map(|&f| mesh.triangulate(f));
        Self {
            triangles: triangles.map(|t| t.map(|h| number_of[&h])).collect(),
            places,
        }
    }

    pub fn area(&self) -> f64 {
        let at = |i: u32| self.places[i as usize].1;
        let areas = self.triangles.iter().map(|&[a, b, c]| {
            let (a, b, c) = (at(a), at(b), at(c));
            (b - a).perp_dot(c - a).abs() / 2.0
        });
        areas.sum()
    }

    /// Takes everything and leaves an empty piece behind.
    pub fn take(&mut self) -> Self {
        Self {
            places: std::mem::take(&mut self.places),
            triangles: std::mem::take(&mut self.triangles),
        }
    }

    /// Turns an island around if the texture on it would be mirrored.
    pub fn unmirror(&mut self) {
        let at = |i: u32| self.places[i as usize].1;
        let areas = self.triangles.iter();
        let areas = areas.map(|&[a, b, c]| (at(b) - at(a)).perp_dot(at(c) - at(a)));
        if areas.sum::<f64>() < 0.0 {
            for (_, place) in &mut self.places {
                place.x = -place.x;
            }
        }
    }

    /// The centre of its area.
    pub fn center(&self) -> DVec2 {
        let at = |i: u32| self.places[i as usize].1;
        let (mut sum, mut total) = (DVec2::ZERO, 0.0);
        for &[a, b, c] in &self.triangles {
            let (a, b, c) = (at(a), at(b), at(c));
            let area = (b - a).perp_dot(c - a).abs();
            sum += (a + b + c) / 3.0 * area;
            total += area;
        }
        sum / total.max(f64::MIN_POSITIVE)
    }
}

/// The image that islands are put into.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Frame {
    /// Width and height.
    pub size: f64,
    /// Space between two islands. The border keeps half of it, because textures can repeat.
    pub padding: f64,
    /// Whether islands may be turned by 90 degrees.
    pub rotate: bool,
}

/// Where an island lies: the lower left corner of its box after some quarter turns.
#[derive(Clone, Copy, Debug, Default)]
struct Spot {
    turns: usize,
    corner: DVec2,
}

/// Places for all islands.
pub(crate) struct Layout {
    /// Pixels for each unit of length.
    pub scale: f64,
    spots: Vec<Spot>,
}

impl Layout {
    /// How points of an island get to their place in an image with a size of 1.
    pub fn mover(&self, i: usize, piece: &Piece, frame: Frame) -> impl Fn(DVec2) -> DVec2 + use<> {
        let Spot { turns, corner } = self.spots[i];
        let scale = self.scale;
        let [min, max] = crate::pack::bounds(piece.places.iter().map(|(_, place)| *place));
        move |p| (turned(p - min, max - min, turns) * scale + corner) / frame.size
    }
}

/// An island from the lower left corner of its box.
struct Shape<'a> {
    points: Vec<DVec2>,
    size: DVec2,
    triangles: &'a [[u32; 3]],
    area: f64,
}

/// A point of a box after quarter turns to the left. The box starts at zero again.
fn turned(p: DVec2, size: DVec2, turns: usize) -> DVec2 {
    match turns {
        0 => p,
        1 => dvec2(size.y - p.y, p.x),
        2 => size - p,
        _ => dvec2(p.y, size.x - p.x),
    }
}

impl<'a> Shape<'a> {
    fn new(piece: &'a Piece) -> Self {
        let places = piece.places.iter().map(|(_, place)| *place);
        let [min, max] = crate::pack::bounds(places.clone());
        Self {
            points: places.map(|place| place - min).collect(),
            size: (max - min).max(DVec2::ZERO),
            triangles: &piece.triangles,
            area: piece.area(),
        }
    }

    /// Size of the box after quarter turns.
    fn size(&self, turns: usize) -> DVec2 {
        match turns % 2 {
            0 => self.size,
            _ => dvec2(self.size.y, self.size.x),
        }
    }
}

/// With more islands their real shapes would take too long and bring little.
const MANY: usize = 3000;

/// Up to this number, several ways are tried.
const SOME: usize = 600;

/// Part of the boxes that islands have to fill before only the boxes count.
const FULL: f64 = 0.93;

/// Places all islands as large as possible, all with the same scale.
pub(crate) fn arrange(pieces: &[Piece], frame: Frame) -> Layout {
    let shapes: Vec<Shape> = pieces.iter().map(Shape::new).collect();
    let frame = frame.limited(pieces.len());
    let (orders, longest, boxes) = orders(&shapes);
    if longest <= 0.0 {
        return Layout {
            scale: 1.0,
            spots: vec![Spot::default(); shapes.len()],
        };
    }
    // Nothing can be larger than this
    let limit = (frame.size - frame.padding) / longest;
    let stacked = |scale: f64| {
        let mut tries = orders.iter();
        let found = tries.find_map(|order| on_boxes(&shapes, order, frame, scale));
        found.or_else(|| match frame.rotate {
            true => on_boxes(
                &shapes,
                &orders[1],
                Frame {
                    rotate: false,
                    ..frame
                },
                scale,
            ),
            false => None,
        })
    };
    let mut high = limit.min(frame.size / boxes.sqrt());
    let mut scale = high;
    let mut best = loop {
        if let Some(spots) = stacked(scale) {
            break Layout { scale, spots };
        }
        high = scale;
        scale *= 0.95;
    };
    improve(&mut best, high, 8, stacked);

    let area: f64 = shapes.iter().map(|shape| shape.area).sum();
    if area > FULL * boxes || shapes.len() > MANY {
        return best;
    }
    let shaped = |scale: f64| shaped(&shapes, &orders, frame, scale);
    let high = limit.min(frame.size / area.sqrt());
    let mut scale = 1.02 * best.scale;
    while scale < high {
        match shaped(scale) {
            Some(spots) => best = Layout { scale, spots },
            None => break,
        }
        scale *= 1.1;
    }
    // Without any success, smaller steps would bring next to nothing
    if scale > 1.03 * best.scale {
        improve(&mut best, high.min(scale), 4, shaped);
    }
    best
}

/// Places all islands with a given scale, if there is enough space.
pub(crate) fn arrange_at(pieces: &[Piece], frame: Frame, scale: f64) -> Option<Layout> {
    let shapes: Vec<Shape> = pieces.iter().map(Shape::new).collect();
    let (orders, longest, _) = orders(&shapes);
    let area: f64 = shapes.iter().map(|shape| shape.area).sum();
    if longest * scale > frame.size - frame.padding || area * scale * scale > frame.size.powi(2) {
        return None;
    }
    let mut tries = orders.iter();
    let spots = tries.find_map(|order| on_boxes(&shapes, order, frame, scale));
    let spots = match spots {
        None if shapes.len() <= MANY => shaped(&shapes, &orders, frame, scale)?,
        spots => spots?,
    };
    Some(Layout { scale, spots })
}

/// Tries several ways to place islands by their real shape. Which one is best depends on luck.
fn shaped(shapes: &[Shape], orders: &[Vec<usize>], frame: Frame, scale: f64) -> Option<Vec<Spot>> {
    let upright = Frame {
        rotate: false,
        ..frame
    };
    let mut ways = Vec::new();
    for order in [&orders[0], &orders[2]] {
        ways.push((order, frame));
        // Without turns, islands of the same kind often lie closer together
        if frame.rotate {
            ways.push((order, upright));
        }
    }
    let count = if shapes.len() > SOME { 1 } else { ways.len() };
    let mut ways = ways.into_iter().take(count);
    ways.find_map(|(order, frame)| on_grid(shapes, order, frame, scale))
}

impl Frame {
    /// With very many islands, the space between them would leave none for themselves.
    fn limited(self, count: usize) -> Self {
        let most = 0.25 * self.size / (count.max(1) as f64).sqrt();
        Self {
            padding: self.padding.min(most),
            ..self
        }
    }
}

/// Halves the range between what fits and what does not.
fn improve(
    best: &mut Layout,
    mut high: f64,
    steps: usize,
    fits: impl Fn(f64) -> Option<Vec<Spot>>,
) {
    for _ in 0..steps {
        let scale = (best.scale * high).sqrt();
        match fits(scale) {
            Some(spots) => *best = Layout { scale, spots },
            None => high = scale,
        }
    }
}

/// Orders in which islands are placed, the longest side and the area of all boxes.
fn orders(shapes: &[Shape]) -> ([Vec<usize>; 3], f64, f64) {
    let by = |key: fn(&Shape) -> f64| {
        let mut order: Vec<usize> = (0..shapes.len()).collect();
        let key = |i: &usize| key(&shapes[*i]);
        order.sort_by(|a, b| key(b).total_cmp(&key(a)).then(a.cmp(b)));
        order
    };
    let orders = [
        by(|shape| shape.size.max_element()),
        by(|shape| shape.size.y),
        by(|shape| shape.size.element_product()),
    ];
    let longest = shapes.iter().map(|shape| shape.size.max_element());
    let boxes = shapes.iter().map(|shape| shape.size.element_product());
    (orders, longest.fold(0.0, f64::max), boxes.sum())
}

/// Puts boxes one after the other where their upper side is lowest. `None` if the image is too
/// small.
fn on_boxes(shapes: &[Shape], order: &[usize], frame: Frame, scale: f64) -> Option<Vec<Spot>> {
    let width = frame.size * (1.0 + 1e-9);
    let mut spots = vec![Spot::default(); shapes.len()];
    // The upper border of everything placed so far: where each step starts, and its height
    let mut steps = vec![DVec2::ZERO];
    for &i in order {
        // The height of the upper side, the empty space below the box, and the place
        let mut best: Option<([f64; 2], usize, usize, DVec2)> = None;
        for turns in 0..if frame.rotate { 2 } else { 1 } {
            let size = shapes[i].size(turns) * scale + frame.padding;
            for (first, step) in steps.iter().enumerate() {
                let end = step.x + size.x;
                if end > width {
                    break;
                }
                let under = steps[first..]
                    .iter()
                    .take_while(|other| other.x < step.x + size.x * (1.0 - 1e-9));
                let y = under.clone().fold(0.0, |y: f64, other| y.max(other.y));
                let ends = steps[first + 1..].iter().map(|other| other.x);
                let ends = ends.chain([f64::INFINITY]).map(|x| x.min(end));
                let empty = under.zip(ends).map(|(s, end)| (end - s.x) * (y - s.y));
                let rate = [y + size.y, empty.sum()];
                let is_better = |best: &([f64; 2], usize, usize, DVec2)| {
                    let higher = rate[0] - best.0[0];
                    higher < -1e-9 * width || (higher < 1e-9 * width && rate[1] < best.0[1])
                };
                if y + size.y <= width && best.as_ref().is_none_or(is_better) {
                    best = Some((rate, first, turns, dvec2(step.x, y)));
                }
            }
        }
        let (_, first, turns, at) = best?;
        let size = shapes[i].size(turns) * scale + frame.padding;
        spots[i] = Spot {
            turns,
            corner: at + frame.padding / 2.0,
        };
        // The box covers these steps, the last one maybe only in part
        let end = at.x + size.x;
        let covered = steps[first..]
            .iter()
            .take_while(|step| step.x < end - size.x * 1e-9)
            .count();
        let last = steps[first + covered - 1];
        let mut new = vec![dvec2(at.x, at.y + size.y)];
        let next = steps.get(first + covered).map_or(width, |step| step.x);
        if next > end + 1e-9 * width {
            new.push(dvec2(end, last.y));
        }
        steps.splice(first..first + covered, new);
    }
    Some(spots)
}

/// Cells on each side of the grid.
const CELLS: usize = 512;
const WORDS: usize = CELLS / 64;

/// A bit for each cell of a row, the left one first.
type Row = [u64; WORDS];

/// Rounding errors must not fill another cell.
const TINY: f64 = 1e-6;

/// Puts islands one after the other at the lowest place where their shape fits. `None` if the
/// image is too small.
fn on_grid(shapes: &[Shape], order: &[usize], frame: Frame, scale: f64) -> Option<Vec<Spot>> {
    let count = CELLS.min(frame.size as usize).max(1);
    let cell = frame.size / count as f64;
    let border = (frame.padding / 2.0 / cell).ceil() as usize;
    let mut board = vec![[0; WORDS]; count];
    let mut spots = vec![Spot::default(); shapes.len()];
    // Equal islands follow each other, and there is no space for them below the last one
    let mut last: Vec<(Mask, usize)> = Vec::new();
    for &i in order {
        let shape = &shapes[i];
        let points = |turns: usize| -> Vec<DVec2> {
            let points = shape.points.iter();
            let points = points.map(|p| turned(*p, shape.size, turns) * (scale / cell));
            points.collect()
        };
        let mut best: Option<(usize, usize, [usize; 2])> = None;
        let mut masks: Vec<(Mask, usize)> = Vec::new();
        for turns in 0..if frame.rotate { 4 } else { 1 } {
            let size = shape.size(turns) * (scale / cell);
            let Some(mask) = Mask::new(&points(turns), shape.triangles, size, count) else {
                continue;
            };
            // Symmetric islands look the same after a turn
            if masks.iter().any(|(other, _)| other.rows == mask.rows) {
                continue;
            }
            let known = last.iter().find(|(other, _)| other.rows == mask.rows);
            let from = known.map_or(border, |(_, y)| *y);
            let found = mask.find(&board, from, border);
            if let Some([x, y]) = found {
                let top = y + mask.rows.len();
                if best.is_none_or(|(other, _, _)| top < other) {
                    best = Some((top, turns, [x, y]));
                }
            }
            masks.push((mask, found.map_or(count, |[_, y]| y)));
        }
        last = masks;
        let (_, turns, at) = best?;
        let corner = dvec2(at[0] as f64, at[1] as f64);
        let mut points = points(turns);
        points.iter_mut().for_each(|p| *p += corner);
        draw(&mut board, &points, shape.triangles, frame.padding / cell);
        spots[i] = Spot {
            turns,
            corner: corner * cell,
        };
    }
    Some(spots)
}

/// Fills all cells that triangles touch if they grow by a distance to all sides.
fn draw(rows: &mut [Row], points: &[DVec2], triangles: &[[u32; 3]], grow: f64) {
    let grow = grow - TINY;
    for corners in triangles {
        let corners = corners.map(|i| points[i as usize]);
        let [low, high] = [
            corners[0].min(corners[1]).min(corners[2]) - grow,
            corners[0].max(corners[1]).max(corners[2]) + grow,
        ];
        let first = low.y.max(0.0) as usize;
        for (y, row) in rows.iter_mut().enumerate().skip(first) {
            let y = y as f64;
            if y > high.y.max(low.y) {
                break;
            }
            if let Some([left, right]) = width_within(corners, [y - grow, y + 1.0 + grow])
                && right + grow >= 0.0
            {
                let start = (left - grow).max(0.0) as usize;
                let end = (right + grow).max(left - grow) as usize + 1;
                let filled = cells(start, end);
                row.iter_mut().zip(filled).for_each(|(a, b)| *a |= b);
            }
        }
    }
}

/// The left and the right end of the part of a triangle that is between two heights.
fn width_within(corners: [DVec2; 3], [low, high]: [f64; 2]) -> Option<[f64; 2]> {
    let mut ends = [f64::INFINITY, f64::NEG_INFINITY];
    for i in 0..3 {
        let (a, b) = (corners[i], corners[(i + 1) % 3]);
        let (a, b) = if a.y <= b.y { (a, b) } else { (b, a) };
        if b.y < low || a.y > high {
            continue;
        }
        let at = |y: f64| match b.y > a.y {
            true => a.x + (b.x - a.x) * ((y - a.y) / (b.y - a.y)).clamp(0.0, 1.0),
            false => a.x,
        };
        let sides = match b.y > a.y {
            true => [at(low), at(high)],
            false => [a.x, b.x],
        };
        for x in sides {
            ends = [ends[0].min(x), ends[1].max(x)];
        }
    }
    (ends[0] <= ends[1]).then_some(ends)
}

/// A row in which the cells from a start up to an end are filled.
fn cells(start: usize, end: usize) -> Row {
    let below = |n: usize| match n {
        64.. => u64::MAX,
        n => (1 << n) - 1,
    };
    let word = |i: usize| {
        let [start, end] = [start, end].map(|n| n.saturating_sub(64 * i));
        below(end) & !below(start)
    };
    std::array::from_fn(word)
}

/// Moves all cells to the left.
fn shifted(row: &Row, by: usize) -> Row {
    let (words, bits) = (by / 64, by % 64);
    std::array::from_fn(|i| {
        let at = |i: usize| row.get(i).copied().unwrap_or(0);
        match bits {
            0 => at(i + words),
            _ => at(i + words) >> bits | at(i + words + 1) << (64 - bits),
        }
    })
}

/// The cells that an island touches.
struct Mask {
    rows: Vec<Row>,
    width: usize,
    /// Filled parts of rows with their row, start and length. Those that most likely do not fit
    /// come first.
    parts: Vec<[usize; 3]>,
}

impl Mask {
    /// `None` if it is larger than the grid.
    fn new(points: &[DVec2], triangles: &[[u32; 3]], size: DVec2, count: usize) -> Option<Self> {
        let [width, height] = (size - TINY).max(DVec2::ZERO).to_array();
        if width.max(height) >= count as f64 {
            return None;
        }
        let mut rows = vec![[0; WORDS]; height as usize + 1];
        draw(&mut rows, points, triangles, 0.0);
        let mut parts = Vec::new();
        for (y, row) in rows.iter().enumerate() {
            let mut start = None;
            for x in 0..=CELLS {
                let is_filled = x < CELLS && row[x / 64] >> (x % 64) & 1 == 1;
                match start {
                    None if is_filled => start = Some(x),
                    Some(from) if !is_filled => {
                        parts.push([y, from, x - from]);
                        start = None;
                    }
                    _ => {}
                }
            }
        }
        // Long ones first, and rows that are far away from each other
        parts.sort_by_key(|[y, _, length]| (Reverse(*length), (*y as u32).reverse_bits()));
        Some(Self {
            rows,
            width: width as usize + 1,
            parts,
        })
    }

    /// The lowest place where it touches nothing, and there the one on the left.
    fn find(&self, board: &[Row], from: usize, border: usize) -> Option<[usize; 2]> {
        let count = board.len();
        let last = [self.width, self.rows.len()].map(|size| count.checked_sub(border + size));
        let [Some(right), Some(top)] = last else {
            return None;
        };
        let all = cells(border, right + 1);
        'rows: for y in from.max(border)..=top {
            let mut free = all;
            for &[row, start, length] in &self.parts {
                // Places where this part would touch a filled cell
                let mut blocked = shifted(&board[y + row], start);
                let mut covered = 1;
                while covered < length {
                    let step = covered.min(length - covered);
                    let more = shifted(&blocked, step);
                    blocked.iter_mut().zip(more).for_each(|(a, b)| *a |= b);
                    covered += step;
                }
                free.iter_mut().zip(blocked).for_each(|(a, b)| *a &= !b);
                if free == [0; WORDS] {
                    continue 'rows;
                }
            }
            let word = free.iter().position(|word| *word != 0)?;
            return Some([64 * word + free[word].trailing_zeros() as usize, y]);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clai_mesh::primitives::grid;

    #[test]
    fn rows_of_cells() {
        let row = cells(60, 130);
        assert_eq!(row[..3], [0xf << 60, u64::MAX, 3]);
        assert_eq!(shifted(&row, 60), cells(0, 70));
        assert_eq!(cells(500, 600)[7], !0 << 52);
        assert_eq!(cells(5, 5), [0; WORDS]);
    }

    #[test]
    fn small_shapes_lie_in_the_holes_of_large_ones() {
        // A frame with a width of 1 around a hole, and a square that fits into the hole
        let corners = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
        let outer = corners.map(|(x, y)| dvec2(x, y));
        let inner = outer.map(|p| (p - 5.0) * 0.8 + 5.0);
        let mesh = grid(DVec2::ONE, [1, 1]).unwrap();
        let h = mesh.faces().flat_map(|f| mesh.face_halves(f)).next();
        let piece = |points: Vec<DVec2>, triangles| Piece {
            places: points.into_iter().map(|p| (h.unwrap(), p)).collect(),
            triangles,
        };
        let sides = (0..4u32).flat_map(|i| {
            let next = (i + 1) % 4;
            [[i, next, next + 4], [i, next + 4, i + 4]]
        });
        let frame = piece([outer, inner].concat(), sides.collect());
        let square = outer.map(|p| p * 0.75).to_vec();
        let square = piece(square, vec![[0, 1, 2], [0, 2, 3]]);
        let image = Frame {
            size: 1024.0,
            padding: 4.0,
            rotate: false,
        };
        let layout = arrange(&[frame, square], image);
        assert!(layout.scale > 100.0, "{}", layout.scale);
        let corner = layout.spots[1].corner / layout.scale;
        assert!(corner.cmpgt(DVec2::ONE).all() && corner.cmplt(DVec2::splat(1.6)).all());
    }
}
