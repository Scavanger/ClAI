//! Laying all charts flat, and dividing those that cannot lie flat as a whole.

use crate::Options;
use crate::flatten::{Fault, Places, USUAL, flatten};
use crate::pack::{bounds, smallest_box};
use crate::seams::Parts;
use crate::surface::{NONE, Surface};
use crate::{atlas, refuse};
use clai_mesh::glam::DVec2;
use clai_mesh::{EditError, FaceId, HalfId};
use std::collections::{BTreeMap, HashMap, HashSet};

/// The faces of an island and the places of their corners.
pub(crate) type Island = (Vec<FaceId>, Places);

/// Lays each chart flat in its real size. One that does not work loses the parts that are in the
/// way.
pub(crate) fn lay_flat(
    surface: &mut Surface,
    parts: &Parts,
    options: &Options,
) -> Result<Vec<Island>, EditError> {
    let mut islands = Vec::new();
    let mut refused: HashSet<(u32, u32)> = HashSet::new();
    let mut groups = surface.groups.len() as u32..NONE;
    let all: Vec<FaceId> = surface.faces().collect();
    let mut open = connected(surface, &all);
    open.reverse();
    while let Some(chart) = open.pop() {
        // Each connected part needs its own group
        let group = groups.next().unwrap_or(0);
        for f in &chart {
            surface.groups[f.index()] = group;
        }
        let fault = match flatten(surface, &chart, options.straighten, USUAL) {
            Ok(places) => {
                islands.push((chart, places));
                continue;
            }
            Err(fault) => fault,
        };
        if options.only_seams {
            let center = surface.mesh.face_center(chart[0]);
            return refuse(format!(
                "the {} faces around ({:.3}, {:.3}, {:.3}) cannot lie flat without strong \
                 distortion, mark more seams there or leave out seams = \"only\"",
                chart.len(),
                center.x,
                center.y,
                center.z
            ));
        }
        match divide(surface, &chart, parts, fault, &mut refused) {
            Some(groups_of) => {
                let first = groups.start;
                for (f, group) in chart.iter().zip(groups_of) {
                    surface.groups[f.index()] = first + group;
                    groups.start = groups.start.max(first + group + 1);
                }
                let mut pieces = connected(surface, &chart);
                pieces.reverse();
                open.extend(pieces);
            }
            None => by_atlas(surface, chart, &mut groups, options, &mut islands),
        }
    }
    if !options.only_seams {
        absorb(surface, parts, options, &refused, &mut islands);
    }
    Ok(islands)
}

/// Largest distortion of an island that narrow ones join.
const NEARLY_EXACT: [f64; 2] = [1.1, 1.3];
/// How much more space an island may take than its parts alone.
const WASTE: f64 = 1.3;

/// Joins narrow islands with a neighbour, if they fit there.
fn absorb(
    surface: &mut Surface,
    parts: &Parts,
    options: &Options,
    refused: &HashSet<(u32, u32)>,
    islands: &mut Vec<Island>,
) {
    let mesh = surface.mesh;
    let mut index_of: HashMap<FaceId, usize> = HashMap::new();
    for (i, (faces, _)) in islands.iter().enumerate() {
        index_of.extend(faces.iter().map(|&f| (f, i)));
    }
    let widths: Vec<f64> = islands
        .iter()
        .map(|(faces, _)| {
            let halves = faces.iter().flat_map(|&f| mesh.face_halves(f));
            let border = halves.filter(|&h| surface.joined(h).is_none());
            let around: f64 = border.map(|h| mesh.edge_length(h.edge())).sum();
            2.0 * faces.iter().map(|&f| mesh.face_area(f)).sum::<f64>() / around
        })
        .collect();
    let part = |f: FaceId| parts.of_face[f.index()];
    // For each wide island the narrow ones that want to join it
    let mut guests: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, (faces, _)) in islands.iter().enumerate() {
        if widths[i] > 0.5 * parts.narrow {
            continue;
        }
        let mut shared: BTreeMap<usize, f64> = BTreeMap::new();
        for h in faces.iter().flat_map(|&f| mesh.face_halves(f)) {
            let (Some(f), Some(other)) = (mesh.face(h), surface.across(h)) else {
                continue;
            };
            let host = index_of[&other];
            let is_possible = widths[host] > 2.0 * widths[i]
                && surface.normal(f).dot(surface.normal(other)) > 0.0
                && !refused.contains(&(part(other), part(f)));
            if host != i && is_possible {
                *shared.entry(host).or_default() += mesh.edge_length(h.edge());
            }
        }
        let longest = shared.into_iter().max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((host, _)) = longest {
            guests.entry(host).or_default().push(i);
        }
    }
    let mut is_gone = vec![false; islands.len()];
    for (host, mut guests) in guests {
        // Another one may have taken it
        if is_gone[host] {
            continue;
        }
        let group = surface.groups[islands[host].0[0].index()];
        for _ in 0..4 {
            guests.retain(|&i| !is_gone[i]);
            if guests.is_empty() {
                break;
            }
            let mut faces = islands[host].0.clone();
            for &i in &guests {
                faces.extend(&islands[i].0);
            }
            let old: Vec<u32> = faces.iter().map(|f| surface.groups[f.index()]).collect();
            faces.iter().for_each(|f| surface.groups[f.index()] = group);
            let owners = faces.clone();
            let reset = |surface: &mut Surface| {
                for (f, group) in owners.iter().zip(&old) {
                    surface.groups[f.index()] = *group;
                }
            };
            let fault = match flatten(surface, &faces, options.straighten, NEARLY_EXACT) {
                Ok(places) => {
                    let alone = [host].into_iter().chain(guests.iter().copied());
                    let alone: f64 = alone.map(|i| smallest_box(&islands[i].1)).sum();
                    if smallest_box(&places) > WASTE * alone {
                        reset(surface);
                        break;
                    }
                    guests.iter().for_each(|&i| is_gone[i] = true);
                    is_gone[host] = true;
                    islands.push((faces, places));
                    is_gone.push(false);
                    break;
                }
                Err(fault) => fault,
            };
            reset(surface);
            let blamed: HashSet<usize> = match &fault {
                Fault::Shape => break,
                Fault::Distorted(faces) => faces.iter().map(|f| index_of[f]).collect(),
                Fault::Crossing(pairs) => pairs.iter().flatten().map(|f| index_of[f]).collect(),
            };
            let count = guests.len();
            guests.retain(|i| !blamed.contains(i));
            if guests.len() == count {
                break;
            }
        }
    }
    let mut gone = is_gone.into_iter();
    islands.retain(|_| gone.next() == Some(false));
}

/// An island that is longer than this leaves much of the image empty, relative to the side of a
/// square with the area of all islands.
const LONG: f64 = 1.8;

/// Cuts long strips, such as pipes and mouldings, into pieces that fit next to each other.
pub(crate) fn shorten(surface: &mut Surface, islands: &mut Vec<Island>) {
    let mesh = surface.mesh;
    let faces = islands.iter().flat_map(|(faces, _)| faces);
    let side = faces.map(|&f| mesh.face_area(f)).sum::<f64>().sqrt();
    let groups = surface.groups.iter().filter(|group| **group != NONE);
    let mut group = groups.max().map_or(0, |group| group + 1);
    for (faces, places) in std::mem::take(islands) {
        let [min, max] = bounds(places.iter().map(|(_, place)| *place));
        let size = max - min;
        let axis = usize::from(size.y > size.x);
        if size[axis] <= LONG * side || size[axis] < 3.0 * size[1 - axis] {
            islands.push((faces, places));
            continue;
        }
        let place_of: HashMap<HalfId, DVec2> = places.iter().copied().collect();
        let length = size[axis] / (size[axis] / (1.1 * side)).ceil();
        for &f in &faces {
            let corners = mesh.face_halves(f).map(|h| place_of[&h][axis] - min[axis]);
            let middle = corners.sum::<f64>() / mesh.face_halves(f).count() as f64;
            surface.groups[f.index()] = group + (middle / length) as u32;
        }
        group += (size[axis] / length) as u32 + 1;
        for piece in connected(surface, &faces) {
            let halves = piece.iter().flat_map(|&f| mesh.face_halves(f));
            let places = halves.map(|h| (h, place_of[&h])).collect();
            islands.push((piece, places));
        }
    }
}

/// Faces that are connected within their groups.
fn connected(surface: &Surface, faces: &[FaceId]) -> Vec<Vec<FaceId>> {
    let mut done: HashSet<FaceId> = HashSet::new();
    let mut charts = Vec::new();
    for &first in faces {
        if !done.insert(first) {
            continue;
        }
        let mut chart = vec![first];
        let mut i = 0;
        while let Some(&f) = chart.get(i) {
            i += 1;
            for h in surface.mesh.face_halves(f) {
                chart.extend(surface.joined(h).filter(|&next| done.insert(next)));
            }
        }
        charts.push(chart);
    }
    charts
}

/// A new group for each face of a chart that cannot lie flat: what is in the way goes into other
/// ones. If that is unclear, all parts are joined anew or stay alone. `None` for a single part.
/// Remembers which parts did not fit to the largest one.
fn divide(
    surface: &Surface,
    chart: &[FaceId],
    parts: &Parts,
    fault: Fault,
    refused: &mut HashSet<(u32, u32)>,
) -> Option<Vec<u32>> {
    let part = |f: &FaceId| parts.of_face[f.index()];
    let mut areas: HashMap<u32, f64> = HashMap::new();
    for f in chart {
        *areas.entry(part(f)).or_default() += surface.mesh.face_area(*f);
    }
    if areas.len() < 2 {
        return None;
    }
    let order = |a: u32, b: u32| areas[&a].total_cmp(&areas[&b]).then(b.cmp(&a));
    let largest = chart.iter().map(part).max_by(|a, b| order(*a, *b))?;
    let mut removed: HashSet<u32> = match fault {
        Fault::Shape => HashSet::new(),
        Fault::Distorted(faces) => faces.iter().map(part).collect(),
        Fault::Crossing(pairs) => {
            let pairs = pairs.iter().map(|[a, b]| [part(a), part(b)]);
            pairs
                .map(|[a, b]| if order(a, b).is_lt() { a } else { b })
                .collect()
        }
    };
    removed.remove(&largest);
    refused.extend(removed.iter().map(|&part| (largest, part)));
    let others: Vec<FaceId> = match removed.is_empty() {
        true => chart.to_vec(),
        false => {
            let others = chart.iter().filter(|f| removed.contains(&part(f)));
            others.copied().collect()
        }
    };
    let joined = parts.join(surface, &others);
    let group = |f: &FaceId| match joined[f.index()] {
        NONE => 0,
        chart => chart + 1,
    };
    let groups: Vec<u32> = chart.iter().map(group).collect();
    let is_same = groups.iter().all(|group| *group == groups[0]);
    Some(match is_same {
        true => chart.iter().map(part).collect(),
        false => groups,
    })
}

/// Lets the atlas library divide the chart. Single faces always lie flat.
fn by_atlas(
    surface: &mut Surface,
    chart: Vec<FaceId>,
    groups: &mut std::ops::Range<u32>,
    options: &Options,
    islands: &mut Vec<Island>,
) {
    let pieces = atlas::divide(surface.mesh, &chart);
    for (piece, group) in pieces.iter().zip(&mut *groups) {
        for f in piece {
            surface.groups[f.index()] = group;
        }
    }
    for piece in connected(surface, &chart) {
        match flatten(surface, &piece, options.straighten, USUAL) {
            Ok(places) => islands.push((piece, places)),
            Err(_) => {
                for (f, group) in piece.into_iter().zip(&mut *groups) {
                    surface.groups[f.index()] = group;
                    islands.push((vec![f], atlas::single(surface.mesh, f)));
                }
            }
        }
    }
}
