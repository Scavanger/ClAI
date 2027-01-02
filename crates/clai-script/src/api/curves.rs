//! Functions that make objects from flat outlines and lines.

use super::edit::raise;
use super::shapes::{ANCHOR, CAPS, NAME, PLACE, add_shape, rotation};
use crate::call::{Call, Fail, Placed, Ret};
use crate::format::number;
use crate::registry::{Default, Func, Kind, On, Options, Param, Topic};
use clai_mesh::glam::{DAffine3, DVec2, DVec3};
use clai_mesh::outline::{Profile, circle, rectangle, round_corners};
use clai_mesh::sweep::{self, Lathe, Station, Sweep};
use clai_mesh::{Curve, EditError, Path};

pub const TOPIC: Topic = Topic {
    name: "curves",
    doc: "Flat plates with holes, pipes, turned parts and smooth bodies, made from outlines. An \
          outline is a list of {x, y} points, made by hand in a loop or by circle, rect and \
          fillet, with x to the right and y up as seen from the front. Points along a path are \
          relative to the position of the object.",
    is_special: true,
    example: r#"-- A flat plate with holes, a pipe with round bends, a turned knob and a grip between two outlines
local holes = {circle(0.004, {at = {-0.03, 0}}), circle(0.004, {at = {0.03, 0}})}
shape("flange", rect({0.08, 0.03}, {r = 0.01}), {depth = 0.004, holes = holes})
pipe("tube", {{0, 0, 0}, {0, 0, 0.1}, {0, 0.08, 0.1}}, {r = 0.01, wall = 0.001})
local line = {{0, 0}, {0.01, 0}, {0.006, 0.01}, {0.015, 0.02}, {0, 0.025}}
lathe("knob", fillet(line, 0.003, {closed = false}), {at = {0, 0.075, 0.1}})
loft("grip", {{rect(0.02), at = {0.1, 0, 0}}, {circle(0.006), at = {0.1, 0, 0.08}}})"#,
    funcs: FUNCS,
};

const OUTLINE: Param = Param::required(
    "outline",
    Kind::Outline,
    "points around the shape in any direction, the last one is connected with the first",
);

const AT: Param = Param::with("at", Kind::Flat, Default::Zero2, "position of the middle");

const CORNER_STEPS: Param = Param::with(
    "steps",
    Kind::Int,
    Default::Int(4),
    "number of segments of a round corner of 90 degrees",
);

const HOLES: Param = Param::optional(
    "holes",
    Kind::Outlines,
    "one or several outlines of holes, their walls are tagged hole",
);

const SMOOTH: Param = Param::with(
    "smooth",
    Kind::Bool,
    Default::Bool(false),
    "a smooth curve through the points instead of straight lines",
);

const CLOSED: Param = Param::with(
    "closed",
    Kind::Bool,
    Default::Bool(false),
    "whether the line returns to its first point",
);

const STEPS: Param = Param::with(
    "steps",
    Kind::Int,
    Default::Int(6),
    "number of segments in a bend of 90 degrees, or from point to point if it is smooth",
);

const POINTS: Param = Param::required("points", Kind::Points, "path of the middle");

/// More would be a mistake in the script.
const MAX_STEPS: u32 = 1000;

const FUNCS: &[Func] = &[
    Func {
        on: On::Global,
        name: "circle",
        params: &[Param::required("r", Kind::Num, "radius")],
        options: Options {
            list: None,
            groups: &[&[
                Param::with("seg", Kind::Int, Default::Int(24), "number of points"),
                AT,
            ]],
        },
        returns: "outline",
        doc: "Returns the outline of a circle.",
        example: r#"shape("washer", circle(0.01), {depth = 0.002, holes = circle(0.005)})"#,
        run: |call| {
            let line = circle(call.args.get("r")?, call.args.get("seg")?)?;
            Ok(placed(line, call.args.get("at")?))
        },
    },
    Func {
        on: On::Global,
        name: "rect",
        params: &[Param::required("size", Kind::FlatSize, "width and height")],
        options: Options {
            list: None,
            groups: &[&[
                Param::with("r", Kind::Num, Default::Num(0.0), "radius of the corners"),
                CORNER_STEPS,
                AT,
            ]],
        },
        returns: "outline",
        doc: "Returns the outline of a rectangle, with round corners if wanted.",
        example: r#"shape("phone", rect({0.07, 0.15}, {r = 0.01}), {depth = 0.008})"#,
        run: |call| {
            let line = rectangle(call.args.get("size")?)?;
            let radius: f64 = call.args.get("r")?;
            let line = rounded(call, "rect", &line, true, &[radius; 4])?;
            Ok(placed(line, call.args.get("at")?))
        },
    },
    Func {
        on: On::Global,
        name: "fillet",
        params: &[
            Param::required("outline", Kind::Outline, "points of the line"),
            Param::required(
                "r",
                Kind::Nums,
                "radius of all corners, or a list with one for each point, 0 keeps it sharp",
            ),
        ],
        options: Options {
            list: None,
            groups: &[&[
                CORNER_STEPS,
                Param::with(
                    "closed",
                    Kind::Bool,
                    Default::Bool(true),
                    "false for a line with two ends, as for lathe",
                ),
            ]],
        },
        returns: "outline",
        doc: "Returns an outline with round corners. A radius that does not fit is reduced, with a \
              warning.",
        example: r#"local corner = {{0, 0}, {0.1, 0}, {0.1, 0.02}, {0.02, 0.02}, {0.02, 0.08}, {0, 0.08}}
shape("angle", fillet(corner, {0, 0, 0.004, 0.01, 0.004, 0}), {depth = 0.05})"#,
        run: |call| {
            let line: Vec<DVec2> = call.args.get("outline")?;
            let mut radii: Vec<f64> = call.args.get("r")?;
            if let [radius] = radii[..] {
                radii = vec![radius; line.len()];
            }
            if radii.len() != line.len() {
                return Err(Fail(format!(
                    "'r' needs one radius for all or one for each of the {} points, got {}",
                    line.len(),
                    radii.len()
                )));
            }
            let line = rounded(call, "fillet", &line, call.args.get("closed")?, &radii)?;
            Ok(Ret::outline(line))
        },
    },
    Func {
        on: On::Global,
        name: "shape",
        params: &[NAME, OUTLINE],
        options: Options {
            list: Some("depth"),
            groups: &[
                &[
                    Param::required(
                        "depth",
                        Kind::Num,
                        "thickness along Z, 0 for a flat face that looks to the front",
                    ),
                    HOLES,
                ],
                PLACE,
                ANCHOR,
            ],
        },
        returns: "object",
        doc: "Creates a plate from an outline, with the face tags front (+Z), back, side and hole. \
              It stands upright, rot = {-90, 0, 0} lays it down with the front up.",
        example: r#"local holes = {circle(0.008, {at = {-0.03, 0}}), circle(0.008, {at = {0.03, 0}}), rect(0.02)}
local plate = shape("plate", rect({0.1, 0.04}, {r = 0.01}), {depth = 0.005, holes = holes})
plate:edges({sharp = 30}):bevel(0.0005)"#,
        run: |call| {
            let profile = profile(call, &call.args.get::<Vec<DVec2>>("outline")?)?;
            let mesh = sweep::extrude(&profile, call.args.get("depth")?);
            add_shape(call, mesh)
        },
    },
    Func {
        on: On::Global,
        name: "sweep",
        params: &[NAME, OUTLINE, POINTS],
        options: Options {
            list: None,
            groups: &[
                &[
                    Param::with(
                        "bend",
                        Kind::Num,
                        Default::Num(0.0),
                        "radius of the bends at the points, 0 for sharp corners",
                    ),
                    SMOOTH,
                    STEPS,
                    CLOSED,
                    Param::with(
                        "twist",
                        Kind::Num,
                        Default::Num(0.0),
                        "turn from the start to the end in degrees",
                    ),
                    Param::with(
                        "scale",
                        Kind::Num,
                        Default::Num(1.0),
                        "size at the end compared with the start, 0 for a tip",
                    ),
                    HOLES,
                    CAPS,
                ],
                PLACE,
            ],
        },
        returns: "object",
        doc: "Moves an outline along a path, for rails, frames, mouldings and cables. Its faces are \
              tagged side, start and end. The outline keeps y up where the path is not steep, and \
              x points to the left along the path.",
        example: r#"local path = {{0, 0.9, 0}, {1.5, 0.9, 0}, {2.5, 0.3, 0}, {2.5, 0.3, 1}}
sweep("handrail", rect({0.04, 0.06}, {r = 0.015}), path, {bend = 0.15})
local frame = {{-0.3, -0.2, 0}, {0.3, -0.2, 0}, {0.3, 0.2, 0}, {-0.3, 0.2, 0}}
sweep("frame", rect({0.02, 0.04}), frame, {closed = true, at = {0, 2, 0}})"#,
        run: |call| {
            let profile = profile(call, &call.args.get::<Vec<DVec2>>("outline")?)?;
            let curve = path(call, "sweep", Some(call.args.get("bend")?), 0.0)?;
            let shape = Sweep {
                twist: call.args.get("twist")?,
                scale: call.args.get("scale")?,
                caps: call.args.get("caps")?,
            };
            add_shape(call, sweep::sweep(&profile, &curve, shape, "hole"))
        },
    },
    Func {
        on: On::Global,
        name: "pipe",
        params: &[NAME, POINTS],
        options: Options {
            list: None,
            groups: &[
                &[
                    Param::required("r", Kind::Num, "outer radius"),
                    Param::optional(
                        "wall",
                        Kind::Num,
                        "thickness of the wall, without it the pipe is solid",
                    ),
                    Param::with(
                        "seg",
                        Kind::Int,
                        Default::Int(16),
                        "number of segments around the pipe",
                    ),
                    Param::optional(
                        "bend",
                        Kind::Num,
                        "radius of the bends at the points, 3 * r if missing, 0 for sharp corners",
                    ),
                    SMOOTH,
                    STEPS,
                    CLOSED,
                    CAPS,
                ],
                PLACE,
            ],
        },
        returns: "object",
        doc: "Creates a round pipe, rod or hose along a path, with the face tags side, start and \
              end, and inside if it has a wall. With eight segments or more it looks round.",
        example: r#"pipe("exhaust", {{0, 0, 0}, {0, 0, -1}, {0.3, 0, -1.2}, {0.3, 0.5, -1.2}}, {r = 0.03, wall = 0.002})
pipe("hose", {{1, 0, 0}, {1.2, 0.3, 0}, {1.5, 0.1, 0.3}, {1.8, 0.4, 0}}, {r = 0.01, smooth = true})"#,
        run: pipe,
    },
    Func {
        on: On::Global,
        name: "lathe",
        params: &[
            NAME,
            Param::required(
                "outline",
                Kind::Outline,
                "line of {distance from the axis, height}, usually from the bottom to the top",
            ),
        ],
        options: Options {
            list: None,
            groups: &[
                &[
                    Param::with(
                        "seg",
                        Kind::Int,
                        Default::Int(32),
                        "number of segments of a full turn",
                    ),
                    SMOOTH,
                    STEPS,
                    CLOSED,
                    Param::with(
                        "angle",
                        Kind::Num,
                        Default::Num(360.0),
                        "degrees from the front (+Z) towards +X",
                    ),
                    Param::with(
                        "caps",
                        Kind::Bool,
                        Default::Bool(true),
                        "whether the ends of the line are closed towards the axis, false for an \
                         open surface",
                    ),
                ],
                PLACE,
            ],
        },
        returns: "object",
        doc: "Turns an outline around the Y axis, for bottles, wheels, knobs and columns. Faces that \
              look straight up or down are tagged top and bottom, all others side. Less than a full \
              turn has the ends start and end.",
        example: r#"lathe("knob", fillet({{0, 0}, {0.015, 0}, {0.015, 0.01}, {0.022, 0.02}, {0, 0.02}}, 0.003, {closed = false}))
local vase = lathe("vase", {{0.05, 0}, {0.09, 0.1}, {0.04, 0.22}, {0.05, 0.26}}, {smooth = true, at = {0.3, 0, 0}})
vase:faces("top"):delete()
vase:solidify(0.004)
lathe("seal", circle(0.01, {at = {0.1, 0}}), {closed = true, at = {0.6, 0, 0}})"#,
        run: lathe,
    },
    Func {
        on: On::Global,
        name: "loft",
        params: &[
            NAME,
            Param::required(
                "sections",
                Kind::Sections,
                "outlines in their order with their positions, which look to +Z unless they are \
                 turned, and may have different numbers of points",
            ),
        ],
        options: Options {
            list: None,
            groups: &[
                &[
                    Param::with(
                        "smooth",
                        Kind::Bool,
                        Default::Bool(false),
                        "a smooth surface through the sections instead of straight lines",
                    ),
                    Param::with(
                        "steps",
                        Kind::Int,
                        Default::Int(6),
                        "number of segments from section to section if it is smooth",
                    ),
                    CAPS,
                ],
                PLACE,
            ],
        },
        returns: "object",
        doc: "Connects outlines with each other, for hulls, ducts, handles and blades. Its faces \
              are tagged side, start and end. An outline with a single point makes a tip.",
        example: r#"loft("duct", {{rect({0.4, 0.3}), at = {0, 0, 0}}, {circle(0.12), at = {0, 0.1, 0.5}}})
loft("hull", {
  {{{0, 0}}, at = {1, 0.1, 1.5}},
  {rect({0.4, 0.3}, {r = 0.1}), at = {1, 0, 0.8}},
  {rect({0.6, 0.4}, {r = 0.15}), at = {1, 0, -0.5}},
}, {smooth = true})"#,
        run: |call| {
            let sections: Vec<Placed> = call.args.get("sections")?;
            let station = |section: Placed| Station {
                outline: section.outline,
                place: DAffine3::from_rotation_translation(rotation(section.rot), section.at),
            };
            let stations: Vec<Station> = sections.into_iter().map(station).collect();
            let steps = match call.args.get("smooth")? {
                true => steps(call)?,
                false => 1,
            };
            add_shape(call, sweep::loft(&stations, steps, call.args.get("caps")?))
        },
    },
    Func {
        on: On::Selection,
        name: "extrude_along",
        params: &[Param::required(
            "points",
            Kind::Points,
            "scene coordinates that the centre of the faces moves through",
        )],
        options: Options {
            list: None,
            groups: &[&[
                Param::with(
                    "twist",
                    Kind::Num,
                    Default::Num(0.0),
                    "turn from the start to the end in degrees",
                ),
                Param::with(
                    "scale",
                    Kind::Num,
                    Default::Num(1.0),
                    "size at the end compared with the start",
                ),
            ]],
        },
        returns: "selection, walls",
        doc: "Extrudes faces along a line, for handles, pipes and horns. The faces turn with the \
              line. Returns the faces at the end and the walls.",
        example: r#"local pot = box("pot", {0.3, 0.2, 0.3, seg = 3})
local side = pot:faces("right", {near = {0.15, 0, 0}})
local from = side:center()
side:extrude_along({from + vec(0.08, 0, 0), from + vec(0.1, 0.05, 0)}, {scale = 0.8})"#,
        run: |call| {
            let path = Path {
                points: call.args.get("points")?,
                twist: call.args.get("twist")?,
                scale: call.args.get("scale")?,
            };
            if path.scale <= 0.0 {
                return Err(Fail::new("'scale' must be larger than zero"));
            }
            raise(call, |mesh, faces| mesh.extrude_along(faces, &path))
        },
    },
];

fn placed(line: Vec<DVec2>, at: DVec2) -> Ret {
    Ret::outline(line.into_iter().map(|p| p + at).collect())
}

fn steps(call: &Call) -> Result<u32, Fail> {
    let steps = call.args.get("steps")?;
    match (1..=MAX_STEPS).contains(&steps) {
        true => Ok(steps),
        false => Err(Fail(format!("'steps' must be from 1 to {MAX_STEPS}"))),
    }
}

fn warn_reduced(call: &mut Call, function: &str, what: &str, reduced: Option<[f64; 2]>) {
    if let Some(radii) = reduced {
        let [fits, wanted] = radii.map(number);
        call.state.warnings.push(format!(
            "{function}: only {what} of {fits} fits at some corners, not {wanted}"
        ));
    }
}

/// A flat line with round corners.
fn rounded(
    call: &mut Call,
    function: &str,
    line: &[DVec2],
    is_closed: bool,
    radii: &[f64],
) -> Result<Vec<DVec2>, Fail> {
    if radii.iter().any(|radius| *radius < 0.0) {
        return Err(Fail::new("'r' must not be negative"));
    }
    let steps = steps(call)?;
    let mut raised: Vec<DVec3> = line.iter().map(|p| p.extend(0.0)).collect();
    drop_repeated_end(&mut raised, is_closed);
    let rounded = round_corners(&raised, is_closed, radii, steps);
    warn_reduced(call, function, "a radius", rounded.reduced);
    Ok(rounded.points.iter().map(|p| p.truncate()).collect())
}

fn drop_repeated_end(points: &mut Vec<DVec3>, is_closed: bool) {
    if let (true, [first, _, .., last]) = (is_closed, &points[..])
        && first.distance(*last) < 1e-9
    {
        points.pop();
    }
}

fn profile(call: &Call, outline: &[DVec2]) -> Result<Profile, Fail> {
    let holes: Vec<Vec<DVec2>> = call.args.opt("holes")?.unwrap_or_default();
    Ok(Profile::new(outline, &holes)?)
}

/// The path of a sweep or pipe. Without a radius for the bends, they get the usual one where it
/// fits.
fn path(call: &mut Call, function: &str, wanted: Option<f64>, usual: f64) -> Result<Curve, Fail> {
    let bend = wanted.unwrap_or(usual);
    let points: Vec<DVec3> = call.args.get("points")?;
    let (is_closed, is_smooth) = (call.args.get("closed")?, call.args.get("smooth")?);
    let steps = steps(call)?;
    if bend < 0.0 {
        return Err(Fail::new("'bend' must not be negative"));
    }
    if is_smooth {
        if wanted.is_some_and(|bend| bend > 0.0) {
            return Err(Fail::new("use either 'bend' or 'smooth'"));
        }
        return Ok(Curve::with_steps(&points, is_closed, steps)?);
    }
    if bend == 0.0 {
        return Ok(Curve::new(&points, is_closed, false)?);
    }
    let (curve, reduced) = Curve::with_bends(&points, is_closed, bend, steps)?;
    if wanted.is_some() {
        warn_reduced(call, function, "a bend", reduced);
    }
    Ok(curve)
}

fn pipe(call: &mut Call) -> Result<Ret, Fail> {
    let (radius, segments): (f64, u32) = (call.args.get("r")?, call.args.get("seg")?);
    let wall: Option<f64> = call.args.opt("wall")?;
    let holes = match wall {
        Some(wall) if wall > 0.0 && wall < radius => vec![circle(radius - wall, segments)?],
        Some(_) => {
            return Err(Fail::new(
                "'wall' must be larger than 0 and smaller than 'r'",
            ));
        }
        None => Vec::new(),
    };
    let profile = Profile::new(&circle(radius, segments)?, &holes)?;
    let bend: Option<f64> = call.args.opt("bend")?;
    let curve = path(call, "pipe", bend, 3.0 * radius)?;
    let shape = Sweep {
        caps: call.args.get("caps")?,
        ..Sweep::default()
    };
    let mut mesh = sweep::sweep(&profile, &curve, shape, "inside")?;
    // Thin pipes have few segments and still look round. Fewer than eight are meant to be seen
    if (8..24).contains(&segments) {
        mesh.set_smooth_angle(360.0 / f64::from(segments) + 15.0)?;
    }
    add_shape::<EditError>(call, Ok(mesh))
}

fn lathe(call: &mut Call) -> Result<Ret, Fail> {
    let mut outline: Vec<DVec2> = call.args.get("outline")?;
    let mut is_closed: bool = call.args.get("closed")?;
    if call.args.get("smooth")? {
        let points: Vec<DVec3> = outline.iter().map(|p| p.extend(0.0)).collect();
        let curve = Curve::with_steps(&points, is_closed, steps(call)?)?;
        let is_outside = outline.iter().all(|p| p.x >= 0.0);
        outline = curve.points().iter().map(|p| p.truncate()).collect();
        if is_outside {
            // A curve may swing over the axis between its points
            outline.iter_mut().for_each(|p| p.x = p.x.max(0.0));
        }
        is_closed = false;
    }
    let shape = Lathe {
        angle: call.args.get("angle")?,
        segments: call.args.get("seg")?,
        caps: call.args.get("caps")?,
        is_closed,
    };
    let mesh: Result<_, EditError> = sweep::lathe(&outline, shape);
    add_shape(call, mesh)
}
