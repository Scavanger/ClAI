//! Ready-made details. They are written in Luau and use the same functions as any other script.

use super::shapes::{ANCHOR, NAME, PLACE};
use crate::call::{Call, Fail, Ret};
use crate::registry::{Default, Func, Kind, On, Options, Param, Topic};

pub const TOPIC: Topic = Topic {
    name: "parts",
    doc: "Ready-made details, groove makes panel lines. All of them are scripts: ask for bolt.luau \
          or another name to read it as a start for your own version.",
    is_special: true,
    example: r#"local unit = box("unit", {0.5, 0.3, 0.3, at = {0, 0.15, 0}})
unit:faces("right"):vent(7, {border = 0.05, depth = 0.01, slanted = true})
unit:cut({-0.1, 0, 0}, {1, 0, 0}):groove(0.004, 0.004)
unit:edges({sharp = 30}):bevel(0.0015)
handle("grip", {w = 0.12, h = 0.035, r = 0.005, foot = 0.01, at = {0.08, 0.05, 0.15}, rot = {90, 0, 0}, parent = unit})
bolt("bolt1", {r = 0.004, head = "socket", at = {0.22, 0.3, 0.12}}):array(2, {0, 0, -0.24})"#,
    funcs: FUNCS,
};

macro_rules! sources {
    ($($name:literal),* $(,)?) => {
        /// The scripts by the name of their function. They get a table with all arguments, and
        /// the object or selection before the colon.
        const SOURCES: &[(&str, &str)] =
            &[$(($name, include_str!(concat!("../generators/", $name, ".luau")))),*];
    };
}

sources![
    "bolt",
    "gear",
    "thread",
    "handle",
    "cable",
    "vent",
    "groove",
    "wall",
    "opening",
    "archway",
    "window",
    "door",
    "floor",
    "stairs",
    "spiral_stairs",
    "railing",
    "roof",
    "arch",
    "column",
    "moulding",
    "terrain",
    "rock",
];

/// The script behind a function, if it is not written in Rust.
pub fn source(name: &str) -> Option<&'static str> {
    SOURCES
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, text)| *text)
}

/// Lets a script of the program answer the call.
pub fn generate(call: &mut Call, name: &str) -> Result<Ret, Fail> {
    Ok(Ret::Generated {
        source: source(name).ok_or_else(|| Fail::new("internal error: no script"))?,
        this: call.this.clone(),
        args: std::mem::take(&mut call.args),
    })
}

const fn seg(default: u32) -> Param {
    Param::with(
        "seg",
        Kind::Int,
        Default::Int(default),
        "number of segments around the axis",
    )
}

const PITCH: Param = Param::optional(
    "pitch",
    Kind::Num,
    "distance from one turn of the thread to the next, 0.3 * r if missing",
);

const FUNCS: &[Func] = &[
    Func {
        on: On::Global,
        name: "bolt",
        params: &[NAME],
        options: Options {
            list: None,
            groups: &[
                &[
                    Param::required(
                        "r",
                        Kind::Num,
                        "radius of the shaft, 0.004 for M8. The head is 1.6 to 1.9 times as wide",
                    ),
                    Param::with(
                        "h",
                        Kind::Num,
                        Default::Num(0.0),
                        "length below the head, 0 for a head alone, which is enough where the \
                         shaft is hidden",
                    ),
                    Param::with(
                        "head",
                        Kind::Choice(&["hex", "socket", "round", "flat"]),
                        Default::Text("hex"),
                        "hexagonal, cylindrical, domed or countersunk, which ends at the surface",
                    ),
                    Param::with(
                        "thread",
                        Kind::Bool,
                        Default::Bool(false),
                        "whether the shaft has a real thread, which needs many faces",
                    ),
                    PITCH,
                    seg(16),
                ],
                PLACE,
            ],
        },
        returns: "object",
        doc: "Creates a bolt whose head sits on the position and looks up, with the face tags \
              head, shaft, tip and drive.",
        example: r#"local lid = cylinder("lid", {r = 0.1, h = 0.01})
bolt("bolt1", {r = 0.004, head = "socket", at = {0.08, 0.005, 0}, parent = lid}):array_around(8)
bolt("screw", {r = 0.004, h = 0.03, thread = true, at = {0.2, 0, 0}})"#,
        run: |call| generate(call, "bolt"),
    },
    Func {
        on: On::Global,
        name: "gear",
        params: &[NAME],
        options: Options {
            list: None,
            groups: &[
                &[
                    Param::required("teeth", Kind::Int, "number of teeth"),
                    Param::required(
                        "r",
                        Kind::Num,
                        "radius at the middle of the teeth, where two gears touch",
                    ),
                    Param::required("h", Kind::Num, "thickness"),
                    Param::with(
                        "bore",
                        Kind::Num,
                        Default::Num(0.0),
                        "radius of the hole for the axle",
                    ),
                ],
                PLACE,
                ANCHOR,
            ],
        },
        returns: "object",
        doc: "Creates a spur gear around the Y axis with the face tags teeth, top, bottom and \
              hole. Gears fit if r / teeth is the same for both and their distance is the sum of \
              both r. The first tooth points to +Z, so turn the other gear by 180 / teeth if it \
              has an even number of teeth and stands in this direction.",
        example: r#"gear("drive", {teeth = 12, r = 0.03, h = 0.01, bore = 0.006})
local wheel = gear("wheel", {teeth = 36, r = 0.09, h = 0.01, bore = 0.01, at = {0, 0, 0.12}, rot = {0, 5, 0}})
wheel:edges({sharp = 50}):bevel(0.0004)"#,
        run: |call| generate(call, "gear"),
    },
    Func {
        on: On::Global,
        name: "thread",
        params: &[NAME],
        options: Options {
            list: None,
            groups: &[
                &[
                    Param::required("r", Kind::Num, "outer radius"),
                    Param::required("h", Kind::Num, "height"),
                    PITCH,
                    seg(24),
                ],
                PLACE,
                ANCHOR,
            ],
        },
        returns: "object",
        doc: "Creates a threaded rod along Y with the face tags thread, top and bottom. Subtract \
              a slightly larger one for the thread of a nut or bottle cap.",
        example: r#"thread("rod", {r = 0.004, h = 0.04})
local nut = prism("nut", {n = 6, r = 0.0075, h = 0.0065})
nut:subtract(thread("tap", {r = 0.0042, h = 0.02, pitch = 0.0012}))"#,
        run: |call| generate(call, "thread"),
    },
    Func {
        on: On::Global,
        name: "handle",
        params: &[NAME],
        options: Options {
            list: None,
            groups: &[
                &[
                    Param::required("w", Kind::Num, "distance between the feet, along X"),
                    Param::required("h", Kind::Num, "how far the grip is away from the surface"),
                    Param::required("r", Kind::Num, "radius of the bar"),
                    Param::optional("bend", Kind::Num, "radius of the corners"),
                    Param::with(
                        "foot",
                        Kind::Num,
                        Default::Num(0.0),
                        "radius of round plates at the ends, 0 for none",
                    ),
                    Param::with(
                        "flat",
                        Kind::Bool,
                        Default::Bool(false),
                        "a flat bar instead of a round one",
                    ),
                    seg(12),
                ],
                PLACE,
            ],
        },
        returns: "object",
        doc: "Creates a U-shaped handle that stands on the position and points up, with the face \
              tags grip, foot and bottom. rot = {90, 0, 0} puts it on a front side.",
        example: r#"local door = box("door", {0.6, 0.8, 0.03})
handle("pull", {w = 0.16, h = 0.04, r = 0.006, foot = 0.012, at = {0, 0.3, 0.015}, rot = {90, 0, 0}, parent = door})"#,
        run: |call| generate(call, "handle"),
    },
    Func {
        on: On::Global,
        name: "cable",
        params: &[
            NAME,
            Param::required(
                "points",
                Kind::Points,
                "where it is fastened, relative to the position of the object",
            ),
        ],
        options: Options {
            list: None,
            groups: &[
                &[
                    Param::required("r", Kind::Num, "radius"),
                    Param::with(
                        "sag",
                        Kind::Num,
                        Default::Num(0.1),
                        "how far it hangs down between two points, as a part of their distance",
                    ),
                    Param::with(
                        "steps",
                        Kind::Int,
                        Default::Int(10),
                        "number of segments from point to point",
                    ),
                    seg(8),
                ],
                PLACE,
            ],
        },
        returns: "object",
        doc: "Creates a cable, rope or chain line that hangs from point to point, with the face \
              tags side, start and end.",
        example: r#"cable("wire", {{0, 3, 0}, {4, 3, 0}, {8, 3.5, 1}}, {r = 0.01, sag = 0.08})"#,
        run: |call| generate(call, "cable"),
    },
    Func {
        on: On::Selection,
        name: "vent",
        params: &[Param::required(
            "count",
            Kind::Int,
            "number of slots in each face",
        )],
        options: Options {
            list: None,
            groups: &[&[
                Param::required("depth", Kind::Num, "depth of the slots"),
                Param::required(
                    "border",
                    Kind::Num,
                    "distance of the slots from the edge of the face",
                ),
                Param::with(
                    "bar",
                    Kind::Num,
                    Default::Num(0.6),
                    "width of the bars between the slots, as a part of the width of a slot",
                ),
                Param::with(
                    "slanted",
                    Kind::Bool,
                    Default::Bool(false),
                    "slots with a slanted floor, as between the blades of a louver",
                ),
                Param::with(
                    "upright",
                    Kind::Bool,
                    Default::Bool(false),
                    "slots from the bottom to the top instead of from side to side",
                ),
            ]],
        },
        returns: "selection",
        doc: "Cuts a row of slots into each selected flat face, for vents and grilles. Returns \
              the floors of the slots, tagged vent.",
        example: r#"local case = box("case", {0.4, 0.3, 0.2})
case:faces("front"):vent(8, {border = 0.03, depth = 0.01, slanted = true})
case:faces("right"):vent(5, {border = 0.04, depth = 0.01, upright = true})"#,
        run: |call| generate(call, "vent"),
    },
    Func {
        on: On::Selection,
        name: "groove",
        params: &[
            Param::required("width", Kind::Num, "width of the groove"),
            Param::required("depth", Kind::Num, "depth of the groove"),
        ],
        options: Options::NONE,
        returns: "selection",
        doc: "Cuts a groove along edges of a closed object, for panel lines and seams. Create the \
              edges with cut or loop_cut first, and cut all grooves before you bevel. Returns the \
              new faces, tagged groove.",
        example: r#"local hull = box("hull", {2, 1, 1})
hull:cut({0.3, 0, 0}, {1, 0, 0}):groove(0.01, 0.008)
hull:faces("front"):cut({0, 0.2, 0}, {0, 1, 0}):groove(0.01, 0.008)"#,
        run: |call| generate(call, "groove"),
    },
];
