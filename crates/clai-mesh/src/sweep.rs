//! Shapes that are made from outlines: pulled along a line, turned around an axis or stretched
//! from one outline to the next.

use crate::curve::{Curve, spline};
use crate::edit::{EditError, refuse};
use crate::id::FaceId;
use crate::mesh::Mesh;
use crate::outline::{Profile, at_least_points, check_crossing};
use crate::primitives::{Shape, at_least, check_faces, circle};
use crate::select::Selection;
use crate::surface::CurvedSurface;
use crate::triangulate::{area, fill_profile};
use glam::{DAffine3, DVec2, DVec3, dvec2, dvec3};

/// How a profile follows a curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sweep {
    /// Turn from the start to the end, in degrees.
    pub twist: f64,
    /// Size at the end compared with the start. The end is a tip if it is zero.
    pub scale: f64,
    /// Whether the ends are closed.
    pub caps: bool,
}

impl Default for Sweep {
    fn default() -> Self {
        Self {
            twist: 0.0,
            scale: 1.0,
            caps: true,
        }
    }
}

/// How an outline turns around the Y axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lathe {
    /// Degrees from +Z towards +X, up to a full turn.
    pub angle: f64,
    /// Number of segments of a full turn.
    pub segments: u32,
    /// Whether the ends of the outline are connected with the axis, and the ends of a part of a
    /// turn closed.
    pub caps: bool,
    /// Whether the outline returns to its first point.
    pub is_closed: bool,
}

/// One outline of a [`loft`], a single point for a tip, and its place.
#[derive(Clone, Debug, PartialEq)]
pub struct Station {
    pub outline: Vec<DVec2>,
    pub place: DAffine3,
}

/// Lengths that are only rounding, relative to the size.
const SAME: f64 = 1e-9;

/// Gives a flat shape a thickness, centred at Z = 0. Its faces are tagged `front` (+Z), `back`,
/// `side` and, in its holes, `hole`. Without a thickness, only the front remains.
pub fn extrude(profile: &Profile, depth: f64) -> Result<Mesh, EditError> {
    if depth < 0.0 {
        return refuse("the depth must not be negative");
    }
    let place = |z: f64| DAffine3::from_translation(DVec3::Z * z);
    let sections = match depth == 0.0 {
        true => vec![DAffine3::IDENTITY],
        false => vec![place(-depth / 2.0), place(depth / 2.0)],
    };
    let sections: Vec<Section> = sections.iter().map(|at| Section::of(profile, at)).collect();
    let fill = fill_profile(&profile.lines);
    let mut skin = Skin::new(&sections, false)?;
    skin.walls(|line| if line == 0 { "side" } else { "hole" });
    if depth > 0.0 {
        skin.cap(0, &fill, "back");
    }
    skin.cap(sections.len() - 1, &fill, "front");
    Ok(skin.shape.build()?)
}

/// Moves a profile along a curve. Its Y axis points up, where that is possible. The faces are
/// tagged `side`, `start`, `end` and, in its holes, with the given name.
pub fn sweep(
    profile: &Profile,
    curve: &Curve,
    shape: Sweep,
    hole: &str,
) -> Result<Mesh, EditError> {
    if shape.scale < 0.0 {
        return refuse("the scale must not be negative");
    }
    if curve.is_closed() && (shape.scale != 1.0 || shape.twist % 360.0 != 0.0) {
        return refuse("a closed path needs a scale of 1 and a twist of full turns");
    }
    let places = curve.sections(shape.twist, shape.scale)?;
    let sections: Vec<Section> = places.iter().map(|at| Section::of(profile, at)).collect();
    let points: Vec<Vec<DVec3>> = sections.iter().map(|section| section.0.concat()).collect();
    curve.check_bends(&points)?;

    let mut skin = Skin::new(&sections, curve.is_closed())?;
    skin.walls(|line| if line == 0 { "side" } else { hole });
    if shape.caps && !curve.is_closed() {
        let fill = fill_profile(&profile.lines);
        skin.cap(0, &fill, "start");
        skin.cap(sections.len() - 1, &fill, "end");
    }
    Ok(skin.shape.build()?)
}

/// Turns an outline around the Y axis. X is the distance from the axis. Parts that look straight
/// up or down are tagged `top` and `bottom`, all others `side`, and the ends of a part of a
/// turn `start` and `end`.
pub fn lathe(outline: &[DVec2], shape: Lathe) -> Result<Mesh, EditError> {
    const NAME: &str = "the outline";
    at_least("segments", 3, &[shape.segments])?;
    if !(shape.angle > 0.0 && shape.angle <= 360.0) {
        return refuse("the angle must be larger than 0 and at most 360");
    }
    let mut line = outline.to_vec();
    let mut is_closed = shape.is_closed;
    let mut has_caps = shape.caps;
    if let [first, _, .., last] = line[..]
        && first.distance(last) <= SAME
    {
        line.pop();
        is_closed = true;
    }
    at_least_points(&line, if is_closed { 3 } else { 2 }, NAME)?;
    if let Some(i) = line.iter().position(|p| p.x < 0.0) {
        return refuse(format!(
            "point {} has a negative distance from the axis, draw only one half",
            i + 1
        ));
    }
    let size = line.iter().map(|p| p.abs().max_element());
    let size = size.fold(0.0, f64::max);
    for p in line.iter_mut().filter(|p| p.x <= SAME * size) {
        p.x = 0.0;
    }
    if line.iter().all(|p| p.x == 0.0) {
        return refuse("all points are on the axis");
    }
    check_crossing(&line, is_closed, NAME)?;
    // Together with the axis it encloses an area
    let (first, last) = (line[0], line[line.len() - 1]);
    if !is_closed {
        let on_axis = |p: DVec2| dvec2(0.0, p.y);
        let axis = [on_axis(last), on_axis(first)];
        let whole = area(&[&line[..], &axis].concat());
        let slack = SAME * size * size;
        // A flat disc looks up
        if whole < -slack || (whole.abs() <= slack && last.x > first.x) {
            line.reverse();
        }
        has_caps &= whole.abs() > slack;
        if has_caps {
            let ends = [line[0], line[line.len() - 1]];
            if ends[0].x > 0.0 {
                line.insert(0, on_axis(ends[0]));
            }
            if ends[1].x > 0.0 {
                line.push(on_axis(ends[1]));
            }
            if check_crossing(&line, false, NAME).is_err() {
                return refuse(
                    "the lines that close the outline towards the axis would cross it, use caps = \
                     false, or closed = true if it returns to its first point",
                );
            }
        }
    } else if area(&line) < 0.0 {
        line.reverse();
    }

    let is_full = shape.angle == 360.0;
    let steps = f64::from(shape.segments) * shape.angle / 360.0;
    let steps = (steps - 1e-6).ceil().max(1.0) as u32;
    let count = line.len() as u64 * u64::from(steps);
    check_faces(count)?;
    // Backwards, so that the outline looks in the direction of the turn
    let section = |i: u32| {
        let i = f64::from(steps - i);
        let (sin, cos) = match is_full {
            true => circle(i, f64::from(steps)),
            false => (shape.angle * i / f64::from(steps)).to_radians().sin_cos(),
        };
        let point = |p: &DVec2| dvec3(p.x * sin, p.y, p.x * cos);
        Section(vec![line.iter().map(point).collect()])
    };
    let sections = if is_full { steps } else { steps + 1 };
    let sections: Vec<Section> = (0..sections).map(section).collect();
    let mut skin = Skin::new(&sections, is_full)?;
    let pieces = if is_closed {
        line.len()
    } else {
        line.len() - 1
    };
    let mut round: Vec<(CurvedSurface, Vec<FaceId>)> = Vec::new();
    for j in 0..pieces {
        let (a, b) = (line[j], line[(j + 1) % line.len()]);
        if a.x == 0.0 && b.x == 0.0 {
            continue;
        }
        let is_flat = (b.y - a.y).abs() <= SAME * size;
        let tag = match is_flat {
            true if b.x > a.x => "bottom",
            true => "top",
            false => "side",
        };
        if is_flat && (a.x == 0.0 || b.x == 0.0) {
            skin.disc(j, b.x == 0.0, tag);
            continue;
        }
        let faces = skin.strip(0, j, tag);
        if !is_flat {
            round.push((CurvedSurface::around_y(a, b), faces));
        }
    }
    if !is_full && has_caps {
        let fill = fill_profile(&[line.clone()]);
        skin.cap(0, &fill, "end");
        skin.cap(sections.len() - 1, &fill, "start");
    }
    let (mut mesh, faces) = skin.shape.build_mapped()?;
    for (surface, strip) in round {
        let strip = strip.iter().filter_map(|f| faces[f.index()]);
        let strip = Selection::of_faces(&mesh, strip);
        mesh.set_surface(&strip, surface)?;
    }
    Ok(mesh)
}

/// Connects outlines with each other. They may have different numbers of points. With more than
/// one step, the surface between them is smooth. The faces are tagged `side`, `start` and
/// `end`.
pub fn loft(stations: &[Station], steps: u32, caps: bool) -> Result<Mesh, EditError> {
    if stations.len() < 2 {
        return refuse("at least 2 sections are needed");
    }
    let mut stations = stations.to_vec();
    let mut names = ["start", "end"];
    // The outlines look in the direction in which they follow each other
    let along = |pair: &[Station]| {
        let way = pair[1].place.translation - pair[0].place.translation;
        way.dot(pair[0].place.matrix3.z_axis + pair[1].place.matrix3.z_axis)
    };
    if stations.windows(2).map(along).sum::<f64>() < 0.0 {
        stations.reverse();
        names.reverse();
    }
    let last = stations.len() - 1;
    let count = stations.iter().map(|s| s.outline.len()).max().unwrap_or(0);
    let mut lines: Vec<Vec<DVec2>> = Vec::with_capacity(stations.len());
    for (i, station) in stations.iter().enumerate() {
        let name = match names[0] {
            "start" => format!("section {}", i + 1),
            _ => format!("section {}", last - i + 1),
        };
        if let [tip] = station.outline[..] {
            if i != 0 && i != last {
                return refuse(format!(
                    "{name} is a single point, only the ends can be tips"
                ));
            }
            lines.push(vec![tip; count]);
            continue;
        }
        let profile = Profile::new(&station.outline, &[]);
        let profile = match profile {
            Ok(profile) => profile,
            Err(error) => return refuse(format!("{name}: {error}")),
        };
        let line = divided(&profile.lines[0], count);
        let before = lines.last().filter(|line| line[0] != line[line.len() - 1]);
        lines.push(match before {
            Some(before) => aligned(line, before),
            None => line,
        });
    }
    if count < 3 {
        return refuse("at least one section needs an outline");
    }

    let place = |(line, station): (&Vec<DVec2>, &Station)| -> Vec<DVec3> {
        let point = |p: &DVec2| station.place.transform_point3(p.extend(0.0));
        line.iter().map(point).collect()
    };
    let mut rings: Vec<Vec<DVec3>> = lines.iter().zip(&stations).map(place).collect();
    if steps > 1 && rings.len() > 2 {
        rings = smooth(&rings, steps)?;
    }
    let sections: Vec<Section> = rings.into_iter().map(|ring| Section(vec![ring])).collect();
    let mut skin = Skin::new(&sections, false)?;
    skin.walls(|_| "side");
    if caps {
        for (section, line, name) in [(0, 0, names[0]), (sections.len() - 1, last, names[1])] {
            if stations[line].outline.len() > 1 {
                skin.cap(section, &fill_profile(&lines[line..=line]), name);
            }
        }
    }
    Ok(skin.shape.build()?)
}

/// Adds sections in between, so that each point follows a smooth curve.
fn smooth(rings: &[Vec<DVec3>], steps: u32) -> Result<Vec<Vec<DVec3>>, EditError> {
    let middle = |ring: &Vec<DVec3>| ring.iter().sum::<DVec3>() / ring.len() as f64;
    let middles: Vec<DVec3> = rings.iter().map(middle).collect();
    // The same for all points, so that sections stay flat
    let gaps: Vec<f64> = middles
        .windows(2)
        .map(|pair| pair[0].distance(pair[1]))
        .collect();
    if let Some(i) = gaps.iter().position(|gap| *gap <= SAME) {
        return refuse(format!(
            "sections {} and {} are in the same place, which cannot be smooth",
            i + 1,
            i + 2
        ));
    }
    let lines = (0..rings[0].len()).map(|j| {
        let line: Vec<DVec3> = rings.iter().map(|ring| ring[j]).collect();
        spline(&line, &gaps, false, steps)
    });
    let lines: Vec<Vec<DVec3>> = lines.collect();
    let ring = |i: usize| lines.iter().map(|line| line[i]).collect();
    Ok((0..lines[0].len()).map(ring).collect())
}

/// Divides the longest sides of a closed line until it has this number of points.
fn divided(line: &[DVec2], count: usize) -> Vec<DVec2> {
    let n = line.len();
    let length = |i: usize| line[i].distance(line[(i + 1) % n]);
    let mut pieces = vec![1_usize; n];
    for _ in n..count {
        let size = |i: &usize| length(*i) / pieces[*i] as f64;
        // The first one of equal sides
        let longest = (0..n).rev().max_by(|a, b| size(a).total_cmp(&size(b)));
        pieces[longest.unwrap_or(0)] += 1;
    }
    let side = |i: usize| {
        let (a, b, count) = (line[i], line[(i + 1) % n], pieces[i]);
        (0..count).map(move |k| a.lerp(b, k as f64 / count as f64))
    };
    (0..n).flat_map(side).collect()
}

/// Lets a closed line start at the point that fits best to the start of another one, whatever
/// their sizes and positions are.
fn aligned(mut line: Vec<DVec2>, like: &[DVec2]) -> Vec<DVec2> {
    let centered = |line: &[DVec2]| -> Vec<DVec2> {
        let middle = line.iter().sum::<DVec2>() / line.len() as f64;
        let size = line.iter().map(|p| p.distance(middle)).sum::<f64>() / line.len() as f64;
        line.iter().map(|p| (p - middle) / size).collect()
    };
    let (own, other) = (centered(&line), centered(like));
    let distance = |shift: usize| -> f64 {
        let own = own.iter().cycle().skip(shift);
        other
            .iter()
            .zip(own)
            .map(|(a, b)| a.distance_squared(*b))
            .sum()
    };
    let (mut best, mut least) = (0, distance(0) * (1.0 - 1e-6) - 1e-9);
    for shift in 1..line.len() {
        let distance = distance(shift);
        if distance < least {
            (best, least) = (shift, distance * (1.0 - 1e-6) - 1e-9);
        }
    }
    line.rotate_left(best);
    line
}

/// The points of each line of a profile at one place.
struct Section(Vec<Vec<DVec3>>);

impl Section {
    fn of(profile: &Profile, place: &DAffine3) -> Self {
        let point = |p: &DVec2| place.transform_point3(p.extend(0.0));
        let lines = profile.lines.iter();
        Self(lines.map(|line| line.iter().map(point).collect()).collect())
    }
}

/// The surface between sections that all have the same number of points.
struct Skin {
    shape: Shape,
    /// Point of each section, line and corner.
    points: Vec<Vec<Vec<u32>>>,
    /// Whether the last section is connected with the first one.
    is_closed: bool,
}

impl Skin {
    /// Points in the same place as the one before or as the first of their line become one, at
    /// the axis of a lathe or at a tip.
    fn new(sections: &[Section], is_closed: bool) -> Result<Self, EditError> {
        let corners: usize = sections[0].0.iter().map(Vec::len).sum();
        check_faces(corners as u64 * sections.len() as u64)?;
        let mut shape = Shape::default();
        let mut points: Vec<Vec<Vec<u32>>> = Vec::with_capacity(sections.len());
        for (i, section) in sections.iter().enumerate() {
            let mut lines = Vec::with_capacity(section.0.len());
            for (l, line) in section.0.iter().enumerate() {
                let mut indices: Vec<u32> = Vec::with_capacity(line.len());
                for (k, &point) in line.iter().enumerate() {
                    let index = if i > 0 && sections[i - 1].0[l][k] == point {
                        points[i - 1][l][k]
                    } else if k > 0 && line[0] == point {
                        indices[0]
                    } else {
                        shape.polygons.point(point)
                    };
                    indices.push(index);
                }
                lines.push(indices);
            }
            points.push(lines);
        }
        Ok(Self {
            shape,
            points,
            is_closed,
        })
    }

    /// Adds the faces along all lines, with a tag for each line.
    fn walls<'a>(&mut self, tag: impl Fn(usize) -> &'a str) {
        for l in 0..self.points[0].len() {
            for k in 0..self.points[0][l].len() {
                self.strip(l, k, tag(l));
            }
        }
    }

    /// Adds the faces that one side of a line describes from section to section.
    fn strip(&mut self, l: usize, k: usize, tag: &str) -> Vec<FaceId> {
        let count = self.points.len();
        let next = (k + 1) % self.points[0][l].len();
        let pairs = if self.is_closed { count } else { count - 1 };
        let mut faces = Vec::with_capacity(pairs);
        for i in 0..pairs {
            let [a, b] = [i, (i + 1) % count].map(|i| &self.points[i][l]);
            let corners = [a[k], a[next], b[next], b[k]];
            faces.push(FaceId(self.shape.polygons.sizes.len() as u32));
            self.shape.face(corners, &[tag]);
        }
        faces
    }

    /// Adds a flat face between the axis of a lathe and the outline, in place of thin triangles.
    /// It is next to point `k` or, if the line ends at the axis, before the point after it.
    fn disc(&mut self, k: usize, ends_at_axis: bool, tag: &str) {
        let next = (k + 1) % self.points[0][0].len();
        let (center, rim) = if ends_at_axis { (next, k) } else { (k, next) };
        let mut corners: Vec<u32> = self.points.iter().map(|lines| lines[0][rim]).collect();
        if !self.is_closed {
            corners.insert(0, self.points[0][0][center]);
        }
        if ends_at_axis {
            corners.reverse();
        }
        self.shape.face(corners, &[tag]);
    }

    /// Closes the first section or another one.
    fn cap(&mut self, section: usize, fill: &[Vec<(usize, usize)>], tag: &str) {
        for polygon in fill {
            let corners = polygon.iter().map(|&(l, k)| self.points[section][l][k]);
            let mut corners: Vec<u32> = corners.collect();
            if section == 0 && self.points.len() > 1 {
                corners.reverse();
            }
            // At a tip there is nothing to close
            if corners.iter().any(|&corner| corner != corners[0]) {
                self.shape.face(corners, &[tag]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outline::{circle, rectangle};

    #[test]
    fn outlines_get_more_points_and_fit_together() {
        let square = rectangle(DVec2::ONE).unwrap();
        let line = divided(&square, 8);
        assert_eq!(line.len(), 8);
        assert_eq!(line[1], dvec2(0.5, 0.0));
        let ring = circle(3.0, 8).unwrap();
        let line = aligned(line, &ring);
        // The middle of the right side belongs to the first point of the circle
        assert_eq!(line[0], dvec2(0.5, 0.0));
        // What fits already stays as it is
        assert_eq!(aligned(ring.clone(), &ring), ring);
        assert_eq!(aligned(square.clone(), &circle(1.0, 4).unwrap()).len(), 4);
    }
}
