//! Ground, rocks, and many things spread over a surface.

use super::modify::{LINKED, MAX_PLACES, put_copies};
use super::parts::generate;
use super::place::{KEEP, OFFSET, ground, meshes_of};
use super::shapes::{NAME, PLACE, add_group};
use crate::call::{Call, Fail, Plan, Ret, Selected, Target};
use crate::random::Random;
use crate::registry::{Default, Func, Kind, On, Options, Param, Topic};
use clai_mesh::glam::{DAffine3, DQuat, DVec2, DVec3};
use clai_mesh::{Ground, Site};
use clai_scene::{NodeId, Scene, Transform};
use std::f64::consts::TAU;
use std::time::Instant;

pub const TOPIC: Topic = Topic {
    name: "landscape",
    doc: "Terrain, rocks, and things spread at random. The same seed always gives the same result. \
          Make the ground level first, then build, put things on it with place_on, and spread \
          plants and stones last.",
    is_special: true,
    example: r#"local land = terrain("land", 30, {h = 3})
land:level({{-4, -3}, {4, -3}, {4, 3}, {-4, 3}}, {y = 0})
local hut = box("hut", {6, 3, 4, anchor = "bottom"})
local path = land:level({{0, 3}, {2, 8}, {0, 15}}, {w = 1.5})
scatter("stones", rock("stone1", 0.5), land, {count = 30, tilt = 1, avoid = {hut, path}, linked = true})"#,
    funcs: FUNCS,
};

const SEED: Param = Param::with(
    "seed",
    Kind::Int,
    Default::Int(1),
    "any number, each gives another result",
);

const FUNCS: &[Func] = &[
    Func {
        on: On::Global,
        name: "terrain",
        params: &[
            NAME,
            Param::required("size", Kind::Size2, "width (X) and depth (Z)"),
        ],
        options: Options {
            list: None,
            groups: &[
                &[
                    Param::with(
                        "h",
                        Kind::Num,
                        Default::Num(2.0),
                        "height from the lowest to the highest point",
                    ),
                    Param::with(
                        "kind",
                        Kind::Choice(&["hills", "mountains"]),
                        Default::Text("hills"),
                        "round hills or sharp ridges",
                    ),
                    Param::optional(
                        "every",
                        Kind::Num,
                        "distance from one hill to the next, a third of the longer side if missing",
                    ),
                    Param::with(
                        "rough",
                        Kind::Num,
                        Default::Num(0.4),
                        "how strong the small bumps are, from 0 to 1",
                    ),
                    SEED,
                    Param::optional(
                        "form",
                        Kind::Function,
                        "function(x, z) that returns the height, instead of random hills",
                    ),
                    Param::optional(
                        "seg",
                        Kind::Ints2,
                        "number of faces along each side, 64 along the longer one if missing",
                    ),
                    Param::with(
                        "base",
                        Kind::Num,
                        Default::Num(1.0),
                        "how far the closed block below it reaches under the lowest point, 0 for \
                         the surface alone",
                    ),
                ],
                PLACE,
            ],
        },
        returns: "object",
        doc: "Creates ground with the face tags top, side and bottom. Its position is on the \
              ground in the middle.",
        example: r#"terrain("land", 40, {h = 3, seed = 4})
terrain("crater", 20, {at = {40, 0, 0}, form = function(x, z)
  local r = math.sqrt(x * x + z * z)
  return 2 * math.exp(-(r - 5) ^ 2 / 4)
end})"#,
        run: |call| generate(call, "terrain"),
    },
    Func {
        on: On::Object,
        name: "level",
        params: &[Param::required(
            "points",
            Kind::Plan,
            "corners of the area in scene coordinates, or the points of a line if there is a w",
        )],
        options: Options {
            list: None,
            groups: &[&[
                Param::optional(
                    "w",
                    Kind::Num,
                    "width of a strip along the line, for roads and paths. It follows the ground \
                     from point to point",
                ),
                Param::optional(
                    "y",
                    Kind::Num,
                    "height in the scene, the average of the area if missing",
                ),
                Param::with(
                    "blend",
                    Kind::Num,
                    Default::Num(2.0),
                    "width of the slope around it",
                ),
            ]],
        },
        returns: "selection",
        doc: "Makes the ground level below a building or along a road, and returns the faces \
              there. The corners need not be at edges of the ground, but its faces should be \
              smaller than the area.",
        example: r#"local land = terrain("land", 40, {h = 4})
local site = land:level({{-5, -4}, {5, -4}, {5, 4}, {-5, 4}})
box("house", {8, 3, 6}):place_on(land)
land:level({{0, 5}, {3, 11}, {1, 20}}, {w = 2}):tag("road")"#,
        run: level,
    },
    Func {
        on: On::Global,
        name: "scatter",
        params: &[
            NAME,
            Param::required(
                "objects",
                Kind::Objects,
                "what is copied, chosen at random. One that is in the list twice comes twice as \
                 often",
            ),
            Param::required(
                "on",
                Kind::Target,
                "the ground, or the faces of it that get something",
            ),
        ],
        options: Options {
            list: None,
            groups: &[&[
                Param::optional(
                    "count",
                    Kind::Int,
                    "number of copies, as many as possible if only the distance is given",
                ),
                Param::optional(
                    "distance",
                    Kind::Num,
                    "smallest distance between two positions, far enough that nothing overlaps if \
                     missing",
                ),
                SEED,
                Param::optional(
                    "scale",
                    Kind::Range,
                    "smallest and largest factor for the size, 1 if missing",
                ),
                Param::with(
                    "turn",
                    Kind::Num,
                    Default::Num(360.0),
                    "turn each one by up to these degrees around Y",
                ),
                Param::with(
                    "tilt",
                    Kind::Num,
                    Default::Num(0.0),
                    "how far they lean with the slope, 0 for trees to 1 for stones and grass",
                ),
                Param::with(
                    "slope",
                    Kind::Num,
                    Default::Num(40.0),
                    "steepest ground in degrees that gets something",
                ),
                Param::optional(
                    "avoid",
                    Kind::Targets,
                    "objects or faces, as of a road, that nothing may be above or below",
                ),
                OFFSET,
                KEEP,
                LINKED,
            ]],
        },
        returns: "object",
        doc: "Spreads copies over the ground and returns a group with them. Each one stands with \
              its position on a random place, and so deep that its underside does not hang in the \
              air. Without keep, the originals become copies too.",
        example: r#"local land = terrain("land", 30)
local house = box("house", {6, 3, 5}):place_on(land)
local trunk = cylinder("trunk1", {r = 0.15, h = 1.2, anchor = "bottom"})
cone("crown", {r = 1, h = 3, at = {0, 1, 0}, anchor = "bottom", parent = trunk})
scatter("forest", trunk, land, {count = 30, scale = {0.7, 1.3}, avoid = house, linked = true})
scatter("stones", {rock("stone1", 0.4), rock("stone2", {0.5, 0.2, 0.3})}, land, {count = 20, tilt = 1, seed = 2})"#,
        run: scatter,
    },
    Func {
        on: On::Global,
        name: "rock",
        params: &[
            NAME,
            Param::required("size", Kind::Size3, "width, height and depth"),
        ],
        options: Options {
            list: None,
            groups: &[
                &[
                    SEED,
                    Param::with(
                        "rough",
                        Kind::Num,
                        Default::Num(0.4),
                        "how uneven it is, from 0 to 1",
                    ),
                    Param::with(
                        "detail",
                        Kind::Int,
                        Default::Int(2),
                        "1 for 80 triangles, each step has four times as many",
                    ),
                ],
                PLACE,
            ],
        },
        returns: "object",
        doc: "Creates a rock that stands on the position, with the face tags rock and bottom.",
        example: r#"rock("boulder", {1.6, 1.1, 1.3}, {seed = 7})
rock("pebble", 0.2, {at = {1.5, 0, 0}, detail = 1}):shade(0)"#,
        run: |call| generate(call, "rock"),
    },
];

fn flat(p: DVec3) -> DVec2 {
    DVec2::new(p.x, p.z)
}

fn level(call: &mut Call) -> Result<Ret, Fail> {
    let object = call.object()?;
    let Plan(points) = call.args.get("points")?;
    let (width, height): (Option<f64>, Option<f64>) = (call.args.opt("w")?, call.args.opt("y")?);
    let blend: f64 = call.args.get("blend")?;
    if blend < 0.0 || width.is_some_and(|width| width <= 0.0) {
        return Err(Fail::new(
            "'blend' must not be negative and 'w' must be larger than 0",
        ));
    }
    let scene = &mut call.state.scene;
    let world = scene.world(object)?;
    let name = scene.node(object)?.name().to_owned();
    let site = match width {
        Some(width) => {
            if points.len() < 2 {
                return Err(Fail::new("a line needs at least two points"));
            }
            let land = ground(scene, &[object], &DAffine3::IDENTITY)?;
            let on_land = points.iter().enumerate().map(|(i, p)| {
                let y = height.or_else(|| land.height(p.x, p.z));
                let y = y.ok_or_else(|| {
                    Fail(format!("point {} is not above or below '{name}'", i + 1))
                })?;
                Ok(DVec3::new(p.x, y, p.z))
            });
            let points = on_land.collect::<Result<_, Fail>>()?;
            Site::Strip { points, width }
        }
        None => {
            if points.len() < 3 {
                return Err(Fail::new(
                    "an area needs at least three points, a line needs its width 'w'",
                ));
            }
            let corners = points.into_iter().map(flat).collect();
            Site::Area { corners, height }
        }
    };
    let mut mesh = scene.mesh_mut(object)?;
    let selection = mesh.level(&site, blend, &world);
    let is_empty = mesh.count(&selection)? == 0;
    drop(mesh);
    if is_empty {
        return Err(Fail(format!(
            "no face of '{name}' has its centre there: either the place is beside it, or its faces \
             are too large"
        )));
    }
    Ok(Ret::Selection(Selected { object, selection }))
}

/// An object that is copied, turned and scaled as it is now, with its position at the origin.
struct Thing {
    object: NodeId,
    scale: DVec3,
    rotation: DQuat,
    /// Distance of the farthest point from the vertical axis through the position.
    radius: f64,
    /// The points it stands on.
    feet: Vec<DVec3>,
    /// The same as `radius` for these points.
    foot: f64,
}

impl Thing {
    fn new(scene: &Scene, object: NodeId) -> Result<Self, Fail> {
        let (scale, rotation, position) = scene.world(object)?.to_scale_rotation_translation();
        let mut points = Vec::new();
        for id in meshes_of(scene, object, &[])? {
            let place = DAffine3::from_translation(-position) * scene.world(id)?;
            let mesh = scene.mesh(id)?;
            points.extend(mesh.verts().map(|v| place.transform_point3(mesh.point(v))));
        }
        let low = points.iter().map(|p| p.y).fold(f64::INFINITY, f64::min);
        let high = points.iter().map(|p| p.y).fold(f64::NEG_INFINITY, f64::max);
        let radius =
            |points: &[DVec3]| points.iter().map(|p| flat(*p).length()).fold(0.0, f64::max);
        let mut feet = points.clone();
        feet.retain(|p| p.y <= low + 1e-4 * (high - low));
        Ok(Self {
            object,
            scale,
            rotation,
            radius: radius(&points),
            foot: radius(&feet),
            feet,
        })
    }
}

/// Distance from a place to a triangle as seen from above, 0 inside.
fn beside(place: DVec2, triangle: &[DVec3; 3]) -> f64 {
    let [a, b, c] = triangle.map(flat);
    let mut distance = f64::INFINITY;
    let mut sides = [0.0; 3];
    for (i, (p, q)) in [(a, b), (b, c), (c, a)].into_iter().enumerate() {
        let along = q - p;
        let t = ((place - p).dot(along) / along.length_squared().max(1e-300)).clamp(0.0, 1.0);
        distance = distance.min(place.distance(p + along * t));
        sides[i] = along.perp_dot(place - p);
    }
    let is_inside = sides.iter().all(|s| *s >= 0.0) || sides.iter().all(|s| *s <= 0.0);
    let has_area = (b - a).perp_dot(c - a) != 0.0;
    if is_inside && has_area { 0.0 } else { distance }
}

fn triangles_of(scene: &Scene, target: &Target) -> Result<Vec<[DVec3; 3]>, Fail> {
    match target {
        Target::Object(object) => {
            let mut triangles = Vec::new();
            for id in meshes_of(scene, *object, &[])? {
                triangles.extend(scene.mesh(id)?.triangles_in(None, &scene.world(id)?)?);
            }
            Ok(triangles)
        }
        Target::Faces(faces) => {
            let world = scene.world(faces.object)?;
            let mesh = scene.mesh(faces.object)?;
            Ok(mesh.triangles_in(Some(&faces.selection), &world)?)
        }
    }
}

/// How often in a row no place may be found before the ground counts as full.
const TRIES: u32 = 1000;

fn scatter(call: &mut Call) -> Result<Ret, Fail> {
    let objects: Vec<NodeId> = call.args.get("objects")?;
    let on: Target = call.args.get("on")?;
    let avoid: Vec<Target> = call.args.opt("avoid")?.unwrap_or_default();
    let (count, distance): (Option<u32>, Option<f64>) =
        (call.args.opt("count")?, call.args.opt("distance")?);
    let scale: DVec2 = call.args.opt("scale")?.unwrap_or(DVec2::ONE);
    let number = |name: &str| call.args.get::<f64>(name);
    let (turn, tilt, slope, offset) = (
        number("turn")?,
        number("tilt")?,
        number("slope")?,
        number("offset")?,
    );
    let mut random = Random::new(call.args.get("seed")?);
    let copying = [call.args.get("keep")?, call.args.get("linked")?];
    if objects.is_empty() {
        return Err(Fail::new("'objects' is empty"));
    }
    if count.is_none() && distance.is_none() {
        return Err(Fail::new("give 'count', 'distance' or both"));
    }
    if count.is_some_and(|count| count == 0 || count as usize > MAX_PLACES) {
        return Err(Fail(format!("'count' must be from 1 to {MAX_PLACES}")));
    }
    if distance.is_some_and(|distance| distance <= 0.0) {
        return Err(Fail::new("'distance' must be larger than 0"));
    }
    if !(scale.is_finite() && scale.x > 0.0 && scale.x <= scale.y) {
        return Err(Fail::new(
            "'scale' must be {from, to} with numbers larger than 0",
        ));
    }
    if !(0.0..=1.0).contains(&tilt) {
        return Err(Fail::new("'tilt' must be from 0 to 1"));
    }

    let scene = &mut call.state.scene;
    let surface = match &on {
        Target::Object(object) => *object,
        Target::Faces(faces) => faces.object,
    };
    for &object in &objects {
        if scene.subtree(object)?.contains(&surface) || scene.subtree(surface)?.contains(&object) {
            let name = scene.node(object)?.name();
            return Err(Fail(format!("'{name}' is a part of the ground itself")));
        }
    }
    let things: Vec<Thing> = objects
        .iter()
        .map(|&object| Thing::new(scene, object))
        .collect::<Result<_, _>>()?;
    let land = triangles_of(scene, &on)?;
    let mut blocked = Vec::new();
    for target in &avoid {
        blocked.extend(triangles_of(scene, target)?);
    }

    // Each part of the ground gets as much as it is large as seen from above
    let normal = |t: &[DVec3; 3]| (t[1] - t[0]).cross(t[2] - t[0]);
    let steepest = slope.to_radians().cos() - 1e-9;
    let mut total = 0.0;
    let mut parts: Vec<(f64, [DVec3; 3])> = Vec::new();
    for triangle in &land {
        let normal = normal(triangle);
        if normal.y > 1e-9 * normal.length() && normal.y >= steepest * normal.length() {
            total += normal.y;
            parts.push((total, *triangle));
        }
    }
    if parts.is_empty() {
        return Err(Fail(format!(
            "no part of the ground looks up and is less steep than {} degrees",
            crate::format::number(slope)
        )));
    }
    let land = Ground::new(land);
    let wanted = count.map_or(MAX_PLACES, |count| count as usize);
    let mut places: Vec<(NodeId, Transform)> = Vec::new();
    let mut taken: Vec<(DVec2, f64)> = Vec::new();
    let mut failures = 0;
    while places.len() < wanted && failures < TRIES {
        if Instant::now() > call.state.deadline {
            return Err(Fail::new(
                "the time limit is over, use fewer objects or 'linked'",
            ));
        }
        failures += 1;
        // Always the same amount of numbers, so that a small change does not move everything
        let at = random.share() * total;
        let (mut u, mut v) = (random.share(), random.share());
        let thing = &things[random.index(things.len())];
        let size = random.between(scale.x, scale.y);
        let angle = random.between(0.0, turn.to_radians());
        if u + v > 1.0 {
            (u, v) = (1.0 - u, 1.0 - v);
        }
        let index = parts.partition_point(|(sum, _)| *sum <= at);
        let Some((_, triangle)) = parts.get(index) else {
            continue;
        };
        let point = triangle[0] + (triangle[1] - triangle[0]) * u + (triangle[2] - triangle[0]) * v;
        let place = flat(point);
        // Something else of the ground is above it
        if land
            .height(place.x, place.y)
            .is_none_or(|y| y > point.y + 1e-6)
        {
            continue;
        }
        let radius = thing.radius * size;
        let is_free = taken.iter().all(|(other, other_radius)| {
            place.distance(*other) >= distance.unwrap_or(radius + other_radius)
        });
        if !is_free || blocked.iter().any(|t| beside(place, t) < radius) {
            continue;
        }
        let foot = thing.foot * size;
        let is_on_land = (0..8).all(|i| {
            let side = place + DVec2::from_angle(f64::from(i) * TAU / 8.0) * foot;
            land.height(side.x, side.y).is_some()
        });
        if !is_on_land {
            continue;
        }

        let up = DVec3::Y
            .lerp(normal(triangle).normalize(), tilt)
            .normalize();
        let lean = DQuat::from_rotation_arc(DVec3::Y, up) * DQuat::from_rotation_y(angle);
        let lifts = thing.feet.iter().filter_map(|foot| {
            let foot = lean * (*foot * size);
            Some(land.height(place.x + foot.x, place.y + foot.z)? - foot.y)
        });
        let y = lifts.min_by(f64::total_cmp).unwrap_or(point.y);
        let transform = Transform {
            translation: DVec3::new(place.x, y, place.y) + up * offset,
            rotation: (lean * thing.rotation).normalize(),
            scale: thing.scale * size,
        };
        places.push((thing.object, transform));
        taken.push((place, radius));
        failures = 0;
    }
    if places.is_empty() {
        return Err(Fail::new("there is no free place on the ground"));
    }
    if let Some(count) = count
        && places.len() < wanted
    {
        let found = places.len();
        let warning = format!("scatter: only {found} of {count} found a place");
        call.state.warnings.push(warning);
    }
    let group = add_group(call)?;
    put_copies(&mut call.state.scene, group, &places, copying)?;
    Ok(Ret::Object(group))
}
