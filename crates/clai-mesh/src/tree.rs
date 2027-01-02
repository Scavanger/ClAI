//! Triangles in a hierarchy of boxes, to find those that are close to each other.

use crate::filter::{closest_on_triangle, ray_distance};
use crate::geometry::Bounds;
use glam::{DVec2, DVec3, dvec3};

/// The corners of a triangle and the number of what it belongs to.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Triangle {
    pub points: [DVec3; 3],
    pub id: u32,
}

#[derive(Clone, Copy, Debug)]
struct Node {
    bounds: Bounds,
    /// The triangles in this box.
    start: u32,
    end: u32,
    /// The second half of them. The first one follows directly behind this node. Zero if the box
    /// is not divided any more.
    second: u32,
}

/// Finds triangles by their place.
#[derive(Clone, Debug, Default)]
pub(crate) struct Tree {
    triangles: Vec<Triangle>,
    nodes: Vec<Node>,
}

/// Boxes with fewer triangles are not divided.
const LEAF: usize = 4;

/// Directions that are unlikely to hit an edge exactly.
const ODD: [DVec3; 3] = [
    dvec3(0.537_719, 0.833_907, 0.125_331),
    dvec3(-0.718_211, 0.301_177, 0.627_301),
    dvec3(0.213_309, -0.671_903, 0.709_253),
];

impl Tree {
    pub fn new(mut triangles: Vec<Triangle>) -> Self {
        let mut nodes = Vec::with_capacity(triangles.len());
        if !triangles.is_empty() {
            divide(&mut triangles, 0, &mut nodes);
        }
        Self { triangles, nodes }
    }

    fn is_leaf(&self, node: u32) -> bool {
        self.nodes[node as usize].second == 0
    }

    fn halves(&self, node: u32) -> [u32; 2] {
        [node + 1, self.nodes[node as usize].second]
    }

    fn own(&self, node: u32) -> &[Triangle] {
        let Node { start, end, .. } = self.nodes[node as usize];
        &self.triangles[start as usize..end as usize]
    }

    /// Calls a function for each pair of a triangle of this tree and one of another tree whose
    /// boxes are not farther apart than the distance. It ends when the function returns false.
    pub fn pairs(
        &self,
        other: &Self,
        distance: f64,
        mut found: impl FnMut(&Triangle, &Triangle) -> bool,
    ) {
        let mut open = vec![(0, 0)];
        if self.nodes.is_empty() || other.nodes.is_empty() {
            return;
        }
        while let Some((a, b)) = open.pop() {
            let (x, y) = (&self.nodes[a as usize], &other.nodes[b as usize]);
            if apart(&x.bounds, &y.bounds) > distance {
                continue;
            }
            match (self.is_leaf(a), other.is_leaf(b)) {
                (true, true) => {
                    for s in self.own(a) {
                        for t in other.own(b) {
                            if !found(s, t) {
                                return;
                            }
                        }
                    }
                }
                // The larger box is divided first
                (is_leaf, is_other_leaf)
                    if is_other_leaf || !is_leaf && x.end - x.start > y.end - y.start =>
                {
                    open.extend(self.halves(a).map(|a| (a, b)));
                }
                _ => open.extend(other.halves(b).map(|b| (a, b))),
            }
        }
    }

    /// Like [`Tree::pairs`] with itself, but each pair comes only once.
    pub fn own_pairs(&self, mut found: impl FnMut(&Triangle, &Triangle) -> bool) {
        let mut open = vec![(0, 0)];
        if self.nodes.is_empty() {
            return;
        }
        while let Some((a, b)) = open.pop() {
            let [x, y] = [a, b].map(|node| &self.nodes[node as usize]);
            if apart(&x.bounds, &y.bounds) > 0.0 {
                continue;
            }
            match (self.is_leaf(a), self.is_leaf(b)) {
                (true, true) => {
                    for (i, s) in self.own(a).iter().enumerate() {
                        let skipped = if a == b { i + 1 } else { 0 };
                        for t in &self.own(b)[skipped..] {
                            if !found(s, t) {
                                return;
                            }
                        }
                    }
                }
                _ if a == b => {
                    let [first, second] = self.halves(a);
                    open.extend([(first, first), (first, second), (second, second)]);
                }
                (is_leaf, is_other_leaf)
                    if is_other_leaf || !is_leaf && x.end - x.start > y.end - y.start =>
                {
                    open.extend(self.halves(a).map(|a| (a, b)));
                }
                _ => open.extend(self.halves(b).map(|b| (a, b))),
            }
        }
    }

    /// The shortest distance between triangles of both trees. `None` if it is larger than the
    /// limit.
    pub fn distance(&self, other: &Self, limit: f64) -> Option<f64> {
        if self.nodes.is_empty() || other.nodes.is_empty() {
            return None;
        }
        let between = |a: u32, b: u32| {
            apart(
                &self.nodes[a as usize].bounds,
                &other.nodes[b as usize].bounds,
            )
        };
        let mut best: Option<f64> = None;
        let mut open = vec![(between(0, 0), 0, 0)];
        while let Some((least, a, b)) = open.pop() {
            if least > best.unwrap_or(limit) {
                continue;
            }
            if self.is_leaf(a) && other.is_leaf(b) {
                for s in self.own(a) {
                    for t in other.own(b) {
                        let distance = distance(&s.points, &t.points);
                        if distance <= best.unwrap_or(limit) {
                            best = Some(distance);
                        }
                    }
                }
                if best == Some(0.0) {
                    return best;
                }
                continue;
            }
            let size = |tree: &Self, node: u32| {
                let Node { start, end, .. } = tree.nodes[node as usize];
                end - start
            };
            let divides_first =
                other.is_leaf(b) || !self.is_leaf(a) && size(self, a) > size(other, b);
            let mut next = match divides_first {
                true => self.halves(a).map(|a| (between(a, b), a, b)),
                false => other.halves(b).map(|b| (between(a, b), a, b)),
            };
            // The closer one comes next
            next.sort_by(|x, y| y.0.total_cmp(&x.0));
            open.extend(next);
        }
        best
    }

    /// The closest triangle to a point among those that are accepted.
    pub fn nearest(&self, point: DVec3, accepts: impl Fn(&Triangle) -> bool) -> Option<&Triangle> {
        let away = |node: u32| {
            let bounds = self.nodes[node as usize].bounds;
            point.clamp(bounds.min, bounds.max).distance(point)
        };
        let mut best: Option<(f64, &Triangle)> = None;
        let mut open = match self.nodes.is_empty() {
            true => Vec::new(),
            false => vec![(away(0), 0)],
        };
        while let Some((least, node)) = open.pop() {
            let limit = best.map_or(f64::INFINITY, |(distance, _)| distance);
            if least >= limit {
                continue;
            }
            if !self.is_leaf(node) {
                let mut next = self.halves(node).map(|node| (away(node), node));
                // The closer one comes next
                next.sort_by(|a, b| b.0.total_cmp(&a.0));
                open.extend(next);
                continue;
            }
            for triangle in self.own(node) {
                let distance = closest_on_triangle(point, triangle.points).distance(point);
                if distance < best.map_or(limit, |(distance, _)| distance) && accepts(triangle) {
                    best = Some((distance, triangle));
                }
            }
        }
        best.map(|(_, triangle)| triangle)
    }

    /// Whether a point is inside the closed surfaces that the triangles form.
    pub fn encloses(&self, point: DVec3) -> bool {
        // One ray may hit an edge between two triangles, but hardly two of them
        let votes = ODD.iter().filter(|&&ray| self.hits(point, ray) % 2 == 1);
        votes.count() >= 2
    }

    fn hits(&self, origin: DVec3, direction: DVec3) -> usize {
        let mut count = 0;
        let mut open = vec![0];
        while let Some(node) = open.pop() {
            let Some(Node { bounds, .. }) = self.nodes.get(node as usize) else {
                break;
            };
            if !is_on_ray(bounds, origin, direction) {
                continue;
            }
            match self.is_leaf(node) {
                true => {
                    let triangles = self.own(node).iter();
                    let hits = triangles.filter(|t| {
                        ray_distance(origin, direction, t.points).is_some_and(|d| d > 0.0)
                    });
                    count += hits.count();
                }
                false => open.extend(self.halves(node)),
            }
        }
        count
    }
}

/// Sorts the triangles into boxes. `first` is the number of the first one.
fn divide(triangles: &mut [Triangle], first: u32, nodes: &mut Vec<Node>) {
    let points = triangles.iter().flat_map(|t| t.points);
    let bounds = Bounds::of(points).unwrap_or(Bounds {
        min: DVec3::ZERO,
        max: DVec3::ZERO,
    });
    let at = nodes.len();
    nodes.push(Node {
        bounds,
        start: first,
        end: first + triangles.len() as u32,
        second: 0,
    });
    if triangles.len() <= LEAF {
        return;
    }
    let centers = triangles.iter().map(|t| center(&t.points));
    let size = Bounds::of(centers).map_or(DVec3::ZERO, Bounds::size);
    let axis = size.max_position();
    let half = triangles.len() / 2;
    let place = |t: &Triangle| center(&t.points)[axis];
    triangles.select_nth_unstable_by(half, |a, b| place(a).total_cmp(&place(b)));
    let (low, high) = triangles.split_at_mut(half);
    divide(low, first, nodes);
    nodes[at].second = nodes.len() as u32;
    divide(high, first + half as u32, nodes);
}

fn center(triangle: &[DVec3; 3]) -> DVec3 {
    triangle.iter().sum::<DVec3>() / 3.0
}

/// Distance between two boxes.
pub(crate) fn apart(a: &Bounds, b: &Bounds) -> f64 {
    let gaps = (a.min - b.max).max(b.min - a.max);
    gaps.max(DVec3::ZERO).length()
}

fn is_on_ray(bounds: &Bounds, origin: DVec3, direction: DVec3) -> bool {
    let (a, b) = (
        (bounds.min - origin) / direction,
        (bounds.max - origin) / direction,
    );
    let (enter, leave) = (a.min(b).max_element(), a.max(b).min_element());
    leave >= enter.max(0.0)
}

fn unit_normal([a, b, c]: &[DVec3; 3]) -> Option<DVec3> {
    (b - a).cross(c - a).try_normalize()
}

/// The line on which two triangles pass through each other. `None` if they only touch, or if
/// neither reaches farther than `slack` behind the other one.
pub(crate) fn crossing(a: &[DVec3; 3], b: &[DVec3; 3], slack: f64) -> Option<[DVec3; 2]> {
    let (normal_a, normal_b) = (unit_normal(a)?, unit_normal(b)?);
    let heights_a = a.map(|p| (p - b[0]).dot(normal_b));
    let heights_b = b.map(|p| (p - a[0]).dot(normal_a));
    let passes = |heights: &[f64; 3]| {
        heights.iter().any(|h| *h > slack) && heights.iter().any(|h| *h < -slack)
    };
    if !passes(&heights_a) || !passes(&heights_b) {
        return None;
    }
    let along = normal_a.cross(normal_b).try_normalize()?;
    // Both cross the line in which their planes meet
    let range = |triangle: &[DVec3; 3], heights: &[f64; 3]| {
        let sides = [(0, 1), (1, 2), (2, 0)].into_iter();
        let sides = sides.filter(|&(i, k)| (heights[i] > 0.0) != (heights[k] > 0.0));
        let places = sides.map(|(i, k)| {
            let t = heights[i] / (heights[i] - heights[k]);
            triangle[i].lerp(triangle[k], t).dot(along)
        });
        places.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), p| {
            (low.min(p), high.max(p))
        })
    };
    let (low_a, high_a) = range(a, &heights_a);
    let (low_b, high_b) = range(b, &heights_b);
    let (low, high) = (low_a.max(low_b), high_a.min(high_b));
    if high - low <= slack {
        return None;
    }
    // A point that is in both planes
    let [da, db] = [a[0].dot(normal_a), b[0].dot(normal_b)];
    let cos = normal_a.dot(normal_b);
    let square = 1.0 - cos * cos;
    let origin = normal_a * ((da - db * cos) / square) + normal_b * ((db - da * cos) / square);
    Some([origin + along * low, origin + along * high])
}

/// Whether a side of the first triangle separates it from the second one in the same plane. This
/// is the case for most neighbours and much faster than calculating the area.
fn are_beside(a: &[DVec3; 3], b: &[DVec3; 3], normal: DVec3, slack: f64) -> bool {
    (0..3).any(|i| {
        let outwards = (a[(i + 1) % 3] - a[i]).cross(normal);
        let least = -slack * outwards.length();
        b.iter().all(|p| (p - a[i]).dot(outwards) >= least)
    })
}

/// The area in which two triangles lie on each other and look in the same direction. They may be
/// as far apart as `slack`.
pub(crate) fn common_area(a: &[DVec3; 3], b: &[DVec3; 3], slack: f64) -> f64 {
    let (Some(normal), Some(other)) = (unit_normal(a), unit_normal(b)) else {
        return 0.0;
    };
    let is_flush =
        normal.dot(other) > 1.0 - 1e-6 && b.iter().all(|p| (p - a[0]).dot(normal).abs() <= slack);
    if !is_flush || are_beside(a, b, normal, slack) || are_beside(b, a, normal, slack) {
        return 0.0;
    }
    let (right, up) = normal.any_orthonormal_pair();
    let side = right.cross(up).dot(normal).signum();
    let flat = |p: &DVec3| DVec2::new((p - a[0]).dot(right) * side, (p - a[0]).dot(up));
    let mut shape: Vec<DVec2> = a.iter().map(flat).collect();
    let cutter: Vec<DVec2> = b.iter().map(flat).collect();
    for i in 0..3 {
        let (from, to) = (cutter[i], cutter[(i + 1) % 3]);
        let inside = |p: DVec2| (to - from).perp_dot(p - from);
        let mut cut = Vec::with_capacity(shape.len() + 1);
        for (k, &p) in shape.iter().enumerate() {
            let q = shape[(k + 1) % shape.len()];
            let (at_p, at_q) = (inside(p), inside(q));
            if at_p >= 0.0 {
                cut.push(p);
            }
            if (at_p >= 0.0) != (at_q >= 0.0) {
                cut.push(p.lerp(q, at_p / (at_p - at_q)));
            }
        }
        shape = cut;
    }
    match shape.len() {
        0..3 => 0.0,
        _ => crate::triangulate::area(&shape).abs(),
    }
}

/// Shortest distance between two triangles, zero if they cross.
fn distance(a: &[DVec3; 3], b: &[DVec3; 3]) -> f64 {
    if crossing(a, b, 0.0).is_some() {
        return 0.0;
    }
    let to = |p: &DVec3, triangle: &[DVec3; 3]| closest_on_triangle(*p, *triangle).distance(*p);
    let corners = a.iter().map(|p| to(p, b)).chain(b.iter().map(|p| to(p, a)));
    let side = |t: &[DVec3; 3], i: usize| [t[i], t[(i + 1) % 3]];
    let sides = (0..9).map(|i| between_lines(side(a, i / 3), side(b, i % 3)));
    corners.chain(sides).fold(f64::INFINITY, f64::min)
}

/// Shortest distance between two lines with ends.
fn between_lines([a, b]: [DVec3; 2], [c, d]: [DVec3; 2]) -> f64 {
    let (along, other, apart) = (b - a, d - c, a - c);
    let (aa, bb, ab) = (along.dot(along), other.dot(other), along.dot(other));
    let (to_a, to_b) = (along.dot(apart), other.dot(apart));
    let square = aa * bb - ab * ab;
    let s = match square > 1e-12 * aa * bb {
        true => ((ab * to_b - to_a * bb) / square).clamp(0.0, 1.0),
        // Parallel lines are equally far apart everywhere
        false => 0.0,
    };
    let on_line = |value: f64, length: f64| match length > 0.0 {
        true => (value / length).clamp(0.0, 1.0),
        false => 0.0,
    };
    let t = on_line(ab * s + to_b, bb);
    let s = on_line(ab * t - to_a, aa);
    (a + along * s).distance(c + other * t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Mesh;
    use crate::primitives::{cuboid, sphere};
    use glam::DAffine3;

    fn tree(mesh: &Mesh, place: DVec3) -> Tree {
        let place = DAffine3::from_translation(place);
        let triangles = mesh.triangles_in(None, &place).unwrap().into_iter();
        let triangles = triangles.enumerate();
        Tree::new(
            triangles
                .map(|(i, points)| Triangle {
                    points,
                    id: i as u32,
                })
                .collect(),
        )
    }

    fn pairs(a: &Tree, b: &Tree) -> Vec<(u32, u32)> {
        let mut pairs = Vec::new();
        a.pairs(b, 0.0, |s, t| {
            if crossing(&s.points, &t.points, 1e-9).is_some() {
                pairs.push((s.id, t.id));
            }
            true
        });
        pairs.sort_unstable();
        pairs
    }

    #[test]
    fn the_tree_finds_what_a_simple_search_finds() {
        let mesh = sphere(1.0, 24, 12).unwrap();
        let (a, b) = (tree(&mesh, DVec3::ZERO), tree(&mesh, dvec3(0.7, 0.3, 0.1)));
        let mut expected = Vec::new();
        for s in &a.triangles {
            for t in &b.triangles {
                if crossing(&s.points, &t.points, 1e-9).is_some() {
                    expected.push((s.id, t.id));
                }
            }
        }
        expected.sort_unstable();
        assert!(expected.len() > 20);
        assert_eq!(pairs(&a, &b), expected);

        let far = tree(&mesh, dvec3(2.3, 1.1, 0.4));
        let all = a.triangles.iter().flat_map(|s| {
            let others = far.triangles.iter();
            others.map(|t| distance(&s.points, &t.points))
        });
        let expected = all.fold(f64::INFINITY, f64::min);
        assert!(expected > 0.1);
        assert_eq!(a.distance(&far, 10.0), Some(expected));
        assert_eq!(a.distance(&far, expected / 2.0), None);
        assert_eq!(a.distance(&b, 1.0), Some(0.0));

        let mut count = 0;
        a.own_pairs(|s, t| {
            assert_ne!(s.id, t.id);
            assert!(crossing(&s.points, &t.points, 1e-9).is_none());
            count += 1;
            true
        });
        assert!(count >= 3 * a.triangles.len() / 2);
        Tree::default().own_pairs(|_, _| unreachable!());
        assert_eq!(Tree::default().distance(&a, 1.0), None);
    }

    #[test]
    fn points_are_inside_or_outside() {
        let block = tree(&cuboid(DVec3::ONE, [3; 3]).unwrap(), DVec3::ZERO);
        for (point, expected) in [
            (DVec3::ZERO, true),
            (dvec3(0.49, -0.49, 0.1), true),
            (dvec3(0.51, 0.0, 0.0), false),
            (dvec3(0.0, -3.0, 0.0), false),
        ] {
            assert_eq!(block.encloses(point), expected, "{point}");
        }
        assert!(!Tree::default().encloses(DVec3::ZERO));
    }

    #[test]
    fn triangles_that_touch_do_not_cross() {
        let floor = [DVec3::ZERO, dvec3(2.0, 0.0, 0.0), dvec3(0.0, 0.0, -2.0)];
        let upright = |y: f64| {
            [
                dvec3(0.2, y, -0.2),
                dvec3(0.8, y, -0.2),
                dvec3(0.5, y + 1.0, -0.2),
            ]
        };
        assert_eq!(crossing(&floor, &upright(0.0), 1e-9), None);
        assert_eq!(crossing(&floor, &upright(0.1), 1e-9), None);
        assert_eq!(distance(&floor, &upright(0.0)), 0.0);
        assert!((distance(&floor, &upright(0.1)) - 0.1).abs() < 1e-12);
        let [a, b] = crossing(&floor, &upright(-0.5), 1e-9).unwrap();
        assert!((a.distance(b) - 0.3).abs() < 1e-12);
        for p in [a, b] {
            assert!(p.y.abs() < 1e-12 && (p.z + 0.2).abs() < 1e-12, "{p}");
        }
        assert_eq!(distance(&floor, &upright(-0.5)), 0.0);
    }

    #[test]
    fn triangles_in_one_plane_share_an_area() {
        let a = [DVec3::ZERO, dvec3(1.0, 0.0, 0.0), dvec3(0.0, 1.0, 0.0)];
        let moved = |by: DVec3| a.map(|p| p + by);
        assert!((common_area(&a, &a, 1e-9) - 0.5).abs() < 1e-12);
        let half = common_area(&a, &moved(dvec3(0.5, 0.0, 0.0)), 1e-9);
        assert!((half - 0.125).abs() < 1e-12, "{half}");
        for other in [
            moved(DVec3::X),
            moved(DVec3::Z * 0.1),
            [a[0], a[2], a[1]],
            [a[0], a[1], DVec3::Z],
        ] {
            assert!(common_area(&a, &other, 1e-9) < 1e-12);
        }
    }

    #[test]
    fn distances_between_lines() {
        let line = [DVec3::ZERO, DVec3::X];
        for (other, expected) in [
            ([dvec3(0.5, 1.0, -1.0), dvec3(0.5, 1.0, 1.0)], 1.0),
            ([dvec3(3.0, 0.0, 0.0), dvec3(5.0, 0.0, 0.0)], 2.0),
            ([dvec3(0.2, 0.0, 2.0), dvec3(0.9, 0.0, 2.0)], 2.0),
            ([dvec3(2.0, 1.0, 0.0), dvec3(2.0, 1.0, 0.0)], 2f64.sqrt()),
        ] {
            assert!((between_lines(line, other) - expected).abs() < 1e-12);
            assert!((between_lines(other, line) - expected).abs() < 1e-12);
        }
    }
}
