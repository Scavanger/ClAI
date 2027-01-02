//! Parts of buildings. They are written in Luau, like the details of the topic parts.

use super::parts::generate;
use super::shapes::{NAME, PLACE};
use crate::registry::{Default, Func, Kind, On, Options, Param, Topic};

pub const TOPIC: Topic = Topic {
    name: "building",
    doc: "Houses and other buildings. A plan is a list of {x, z} points as seen from \
          above, relative to the position of the object. Windows and doors cut their opening into \
          a wall themselves. The source can be read like that of the parts.",
    is_special: true,
    example: r#"local plan = {{-3, -2}, {3, -2}, {3, 2}, {-3, 2}}
floor("ground", plan)
local house = wall("house", plan, {closed = true})
door("entry", {1, 2.1}, {wall = house, at = {-1, 0, 2}, trim = 0.08})
window("window1", {1.2, 1.3}, {wall = house, at = {1.5, 0.9, 2}, panes = {2, 2}})
roof("roof", {6.24, 4.24}, {at = {0, 2.7, 0}, courses = 0.3})"#,
    funcs: FUNCS,
};

const PLAN: Param = Param::required("points", Kind::Plan, "plan of the line");

pub const SIZE: Param = Param::required("size", Kind::FlatSize, "width and height");

const FORM: Param = Param::with(
    "form",
    Kind::Choice(&["flat", "arch", "pointed", "circle"]),
    Default::Text("flat"),
    "flat or arched at the top, or round all over",
);

const DOOR_FORM: Param = Param::with(
    "form",
    Kind::Choice(&["flat", "arch", "pointed"]),
    Default::Text("flat"),
    "how it ends at the top",
);

const RISE: Param = Param::optional(
    "rise",
    Kind::Num,
    "height of the arch alone, half a circle if missing, less for a flatter one",
);

/// The place of something in a wall.
const WALL: &[Param] = &[
    Param::optional(
        "wall",
        Kind::Object,
        "wall or other closed object that gets the opening and becomes the parent. Then at is the \
         place in the scene, which only has to be near the wall, and rot is not used",
    ),
    Param::with(
        "at",
        Kind::Vec3,
        Default::Zero3,
        "bottom middle on the outside of the wall, relative to the parent if there is no wall",
    ),
    Param::with(
        "rot",
        Kind::Vec3,
        Default::Zero3,
        "degrees around X, then Y, then Z, the outside is at the front (+Z)",
    ),
    Param::optional("parent", Kind::Object, "object this one moves with"),
];

const TRIM: Param = Param::with(
    "trim",
    Kind::Num,
    Default::Num(0.0),
    "width of a casing on the wall around it, 0 for none",
);

const INSET: Param = Param::optional(
    "inset",
    Kind::Num,
    "distance of the frame from the outside of the wall, in the middle of the wall if missing",
);

const fn steps(doc: &'static str) -> Param {
    Param::optional("steps", Kind::Int, doc)
}

const STYLES: Kind = Kind::Choice(&["bars", "rails", "glass", "pickets"]);

const CLOSED: Param = Param::with(
    "closed",
    Kind::Bool,
    Default::Bool(false),
    "whether the line returns to its first point",
);

const FUNCS: &[Func] = &[
    Func {
        on: On::Global,
        name: "wall",
        params: &[NAME, PLAN],
        options: Options {
            list: None,
            groups: &[
                &[
                    Param::with("h", Kind::Num, Default::Num(2.7), "height"),
                    Param::with("depth", Kind::Num, Default::Num(0.24), "thickness"),
                    CLOSED,
                    Param::with(
                        "line",
                        Kind::Choice(&["center", "outside", "inside"]),
                        Default::Text("center"),
                        "which part of the wall the points describe",
                    ),
                ],
                PLACE,
            ],
        },
        returns: "object",
        doc: "Creates a wall along a line with clean corners and the face tags outside, inside, \
              top, bottom and end. An open wall has its outside on the right as seen along the \
              line, which is the front if it goes to +X.",
        example: r#"local house = wall("house", {{-4, -3}, {4, -3}, {4, 3}, {-4, 3}}, {closed = true})
wall("partition", {{1, -2.88}, {1, 0.5}, {3.88, 0.5}}, {depth = 0.1})
door("entry", {1, 2.1}, {wall = house, at = {0, 0, 3}})
window("window1", {1.2, 1.3}, {wall = house, at = {2.5, 0.9, 3}, panes = {2, 2}})"#,
        run: |call| generate(call, "wall"),
    },
    Func {
        on: On::Object,
        name: "opening",
        params: &[SIZE],
        options: Options {
            list: None,
            groups: &[&[
                Param::required(
                    "at",
                    Kind::Vec3,
                    "bottom middle in scene coordinates, which only has to be near the wall",
                ),
                FORM,
                RISE,
            ]],
        },
        returns: "selection, {at, rot, depth}",
        doc: "Cuts a hole through a wall or another closed object, wherever its closest upright \
              side is. Returns the faces inside of it, tagged reveal, and the place for something \
              that is put there: the bottom middle on the outside, the rotation and the thickness \
              of the wall.",
        example: r#"local w = wall("w", {{0, 0}, {5, 0}, {5, -4}})
w:opening({1.4, 2.2}, {at = {1.5, 0, 0}, form = "arch"})
local faces, place = w:opening(0.8, {at = {5, 1.4, -2}, form = "circle"})
box("shelf", {0.8, 0.03, 0.4, at = place.at, rot = place.rot})"#,
        run: |call| generate(call, "opening"),
    },
    Func {
        on: On::Global,
        name: "archway",
        params: &[SIZE],
        options: Options {
            list: None,
            groups: &[&[
                Param::with(
                    "form",
                    Kind::Choice(&["flat", "arch", "pointed", "circle"]),
                    Default::Text("arch"),
                    "flat or arched at the top, or round all over",
                ),
                RISE,
                Param::with(
                    "grow",
                    Kind::Num,
                    Default::Num(0.0),
                    "makes it larger by this distance on all sides, for frames around it",
                ),
                Param::with(
                    "steps",
                    Kind::Int,
                    Default::Int(8),
                    "number of segments of a quarter circle",
                ),
            ]],
        },
        returns: "outline",
        doc: "Returns the outline of an opening with an arch that stands on {0, 0}, for shape and \
              sweep.",
        example: r#"local hole = archway({1, 2}, {form = "pointed"})
shape("frame", archway({1, 2}, {form = "pointed", grow = 0.1}), {depth = 0.1, holes = hole})"#,
        run: |call| generate(call, "archway"),
    },
    Func {
        on: On::Global,
        name: "window",
        params: &[NAME, SIZE],
        options: Options {
            list: None,
            groups: &[
                WALL,
                &[
                    FORM,
                    RISE,
                    Param::with(
                        "panes",
                        Kind::Ints2,
                        Default::Int(1),
                        "number of panes side by side and one above the other",
                    ),
                    Param::with("frame", Kind::Num, Default::Num(0.06), "width of the frame"),
                    Param::with(
                        "bar",
                        Kind::Num,
                        Default::Num(0.03),
                        "width of the bars between the panes",
                    ),
                    Param::with("depth", Kind::Num, Default::Num(0.07), "depth of the frame"),
                    INSET,
                    Param::with(
                        "sill",
                        Kind::Num,
                        Default::Num(0.05),
                        "how far the board below it sticks out of the wall, 0 for none",
                    ),
                    TRIM,
                    Param::with(
                        "glass",
                        Kind::Bool,
                        Default::Bool(true),
                        "whether it has glass",
                    ),
                ],
            ],
        },
        returns: "object",
        doc: "Creates a window with the face tags frame, glass, sill and trim. With a wall, it \
              cuts the opening and finds its place in it.",
        example: r#"local w = wall("w", {{-3, 0}, {3, 0}})
window("window1", {1, 1.3}, {wall = w, at = {-1.5, 0.9, 0}, panes = {2, 3}, trim = 0.08})
window("window2", {1.2, 1.8}, {wall = w, at = {0.5, 0.6, 0}, form = "arch", panes = {2, 4}})
window("window3", 0.6, {wall = w, at = {2.2, 1.5, 0}, form = "circle"})"#,
        run: |call| generate(call, "window"),
    },
    Func {
        on: On::Global,
        name: "door",
        params: &[NAME, SIZE],
        options: Options {
            list: None,
            groups: &[
                WALL,
                &[
                    DOOR_FORM,
                    RISE,
                    Param::with(
                        "style",
                        Kind::Choice(&["panels", "plain", "glass", "planks"]),
                        Default::Text("panels"),
                        "what the leaf looks like",
                    ),
                    Param::with(
                        "panels",
                        Kind::Ints2,
                        Default::Int(2),
                        "number of panels or panes side by side and one above the other",
                    ),
                    Param::with("leaves", Kind::Int, Default::Int(1), "1 or 2"),
                    Param::with(
                        "hinge",
                        Kind::Choice(&["left", "right"]),
                        Default::Text("left"),
                        "side of the hinge as seen from outside, for a single leaf",
                    ),
                    Param::with(
                        "open",
                        Kind::Num,
                        Default::Num(0.0),
                        "how far it is open in degrees, negative to the outside",
                    ),
                    Param::with(
                        "handle",
                        Kind::Choice(&["lever", "knob", "none"]),
                        Default::Text("lever"),
                        "handles on both sides",
                    ),
                    Param::with("frame", Kind::Num, Default::Num(0.05), "width of the frame"),
                    Param::with("depth", Kind::Num, Default::Num(0.1), "depth of the frame"),
                    Param::with(
                        "leaf",
                        Kind::Num,
                        Default::Num(0.04),
                        "thickness of the leaf",
                    ),
                    Param::optional(
                        "inset",
                        Kind::Num,
                        "distance of the frame from the outside of the wall, flush with the inside \
                         if missing",
                    ),
                    TRIM,
                ],
            ],
        },
        returns: "object",
        doc: "Creates a door frame with one or two leaves below it, which are objects with their \
              position at the hinge, for example entry_leaf of entry. Turn them around Y to open \
              the door later. The face tags are frame, trim, leaf, panel, glass, ledge and handle.",
        example: r#"local w = wall("w", {{-3, 0}, {3, 0}})
door("entry", {1, 2.1}, {wall = w, at = {-1.5, 0, 0}, trim = 0.08, open = 30})
door("gate", {1.8, 2.3}, {wall = w, at = {1, 0, 0}, form = "arch", style = "planks", leaves = 2})"#,
        run: |call| generate(call, "door"),
    },
    Func {
        on: On::Global,
        name: "floor",
        params: &[NAME, PLAN],
        options: Options {
            list: None,
            groups: &[
                &[
                    Param::with("h", Kind::Num, Default::Num(0.2), "thickness"),
                    Param::optional(
                        "holes",
                        Kind::Plans,
                        "one or several plans of holes, for stairs and shafts",
                    ),
                ],
                PLACE,
            ],
        },
        returns: "object",
        doc: "Creates a floor, ceiling or platform whose top is at the height of its position, with \
              the face tags top, bottom, side and hole.",
        example: r#"local plan = {{-4, -3}, {4, -3}, {4, 3}, {-4, 3}}
floor("ground", plan)
floor("upper", plan, {at = {0, 2.9, 0}, holes = {{1, -2}, {3.5, -2}, {3.5, -1}, {1, -1}}})"#,
        run: |call| generate(call, "floor"),
    },
    Func {
        on: On::Global,
        name: "stairs",
        params: &[NAME],
        options: Options {
            list: None,
            groups: &[
                &[
                    Param::required("h", Kind::Num, "height of the floor they lead to"),
                    Param::with("w", Kind::Num, Default::Num(1.0), "width"),
                    Param::with(
                        "kind",
                        Kind::Choice(&["solid", "slab", "open"]),
                        Default::Text("solid"),
                        "filled down to the ground, with a sloped underside, or boards with air \
                         between them",
                    ),
                    Param::with(
                        "turn",
                        Kind::Num,
                        Default::Num(0.0),
                        "90 or 180 for a landing in the middle and a turn to the left, negative to \
                         the right",
                    ),
                    Param::with("going", Kind::Num, Default::Num(0.28), "depth of a step"),
                    steps(
                        "how often one steps up, about every 0.175 if missing. The last step is \
                         the floor they lead to",
                    ),
                    Param::with(
                        "railing",
                        Kind::Choice(&["none", "left", "right", "both"]),
                        Default::Text("none"),
                        "sides with a railing, as seen on the way up",
                    ),
                    Param::with(
                        "style",
                        STYLES,
                        Default::Text("bars"),
                        "style of the railing",
                    ),
                ],
                PLACE,
            ],
        },
        returns: "object",
        doc: "Creates stairs that start at the position and lead to the back (-Z), with the face \
              tags tread, riser, side, bottom, landing and stringer, and those of a railing.",
        example: r#"stairs("steps", {h = 0.5, w = 2})
stairs("flight", {h = 2.9, kind = "slab", turn = 90, railing = "both", at = {3, 0, 0}})"#,
        run: |call| generate(call, "stairs"),
    },
    Func {
        on: On::Global,
        name: "spiral_stairs",
        params: &[NAME],
        options: Options {
            list: None,
            groups: &[
                &[
                    Param::required("h", Kind::Num, "height of the floor they lead to"),
                    Param::with("r", Kind::Num, Default::Num(0.9), "outer radius"),
                    Param::with("pole", Kind::Num, Default::Num(0.08), "radius of the pole"),
                    Param::with(
                        "turn",
                        Kind::Num,
                        Default::Num(360.0),
                        "degrees from the bottom to the top, from the front (+Z) towards +X",
                    ),
                    steps("how often one steps up, about every 0.19 if missing"),
                    Param::with(
                        "railing",
                        Kind::Bool,
                        Default::Bool(true),
                        "whether it has a railing",
                    ),
                ],
                PLACE,
            ],
        },
        returns: "object",
        doc: "Creates a spiral staircase around the Y axis, with the face tags pole, tread, side, \
              bar and rail.",
        example: r#"spiral_stairs("spiral", {h = 2.9, turn = 300})"#,
        run: |call| generate(call, "spiral_stairs"),
    },
    Func {
        on: On::Global,
        name: "railing",
        params: &[
            NAME,
            Param::required(
                "points",
                Kind::Plan,
                "{x, z}, or {x, y, z} on a slope or on steps, each gets a post",
            ),
        ],
        options: Options {
            list: None,
            groups: &[
                &[
                    Param::with("h", Kind::Num, Default::Num(0.9), "height"),
                    Param::with(
                        "style",
                        STYLES,
                        Default::Text("bars"),
                        "what is between the posts, pickets make a garden fence",
                    ),
                    Param::with(
                        "gap",
                        Kind::Num,
                        Default::Num(0.12),
                        "distance from one bar or picket to the next",
                    ),
                    Param::with(
                        "every",
                        Kind::Num,
                        Default::Num(1.5),
                        "largest distance between two posts",
                    ),
                    Param::with(
                        "r",
                        Kind::Num,
                        Default::Num(0.02),
                        "half the thickness of the posts",
                    ),
                    CLOSED,
                ],
                PLACE,
            ],
        },
        returns: "object",
        doc: "Creates a railing or fence along a line, which may also go up, with the face tags \
              post, rail, bar, glass and picket.",
        example: r#"railing("balcony", {{0, 3, 0}, {0, 3, 1.2}, {3, 3, 1.2}, {3, 3, 0}}, {style = "glass"})
railing("fence", {{-5, 0, 3}, {5, 0, 3}}, {style = "pickets", h = 1, every = 2, r = 0.04})"#,
        run: |call| generate(call, "railing"),
    },
    Func {
        on: On::Global,
        name: "roof",
        params: &[
            NAME,
            Param::required(
                "size",
                Kind::FlatSize,
                "width (X) and depth (Z) of the house, measured on the outside of its walls",
            ),
        ],
        options: Options {
            list: None,
            groups: &[
                &[
                    Param::with(
                        "kind",
                        Kind::Choice(&["gable", "hip", "shed", "gambrel", "mansard"]),
                        Default::Text("gable"),
                        "two slopes, four slopes, one slope that is low at the front, or two or \
                         four slopes that are steep in their lower part",
                    ),
                    Param::with("pitch", Kind::Num, Default::Num(35.0), "slope in degrees"),
                    Param::optional(
                        "ridge",
                        Kind::Choice(&["x", "z"]),
                        "direction of the ridge, along the longer side if missing",
                    ),
                    Param::with("h", Kind::Num, Default::Num(0.2), "thickness"),
                    Param::optional(
                        "overhang",
                        Kind::Num,
                        "how far it reaches beyond the walls at the eaves, 0.4 if missing, or 0.15 \
                         for steep ones",
                    ),
                    Param::with(
                        "verge",
                        Kind::Num,
                        Default::Num(0.2),
                        "the same at the gables",
                    ),
                    Param::with(
                        "gable",
                        Kind::Num,
                        Default::Num(0.24),
                        "thickness of the walls that close the gables, 0 for none",
                    ),
                    Param::with(
                        "courses",
                        Kind::Num,
                        Default::Num(0.0),
                        "height of a row of tiles or shingles, which overlap, 0 for a smooth roof",
                    ),
                    Param::with(
                        "steep",
                        Kind::Num,
                        Default::Num(65.0),
                        "slope of the lower part of gambrel and mansard roofs",
                    ),
                    Param::optional(
                        "share",
                        Kind::Num,
                        "how much of the way to the ridge the lower part covers, from 0 to 1",
                    ),
                ],
                PLACE,
            ],
        },
        returns: "object",
        doc: "Creates a roof whose position is in the middle at the height of the upper edge of the \
              walls. Its face tags are roof, soffit, eave and verge. The walls in the gables are \
              objects below it, for example roof_gable1 of roof at the front or right end, and can \
              get windows.",
        example: r#"local plan = {{-4, -3}, {4, -3}, {4, 3}, {-4, 3}}
wall("walls", plan, {closed = true, line = "outside"})
roof("roof", {8, 6}, {at = {0, 2.7, 0}, courses = 0.3})
window("attic", 0.8, {wall = "roof_gable1", at = {4, 3.2, 0}, form = "circle"})"#,
        run: |call| generate(call, "roof"),
    },
    Func {
        on: On::Global,
        name: "arch",
        params: &[NAME, SIZE],
        options: Options {
            list: None,
            groups: &[
                &[
                    Param::with("depth", Kind::Num, Default::Num(0.4), "depth along Z"),
                    Param::with("ring", Kind::Num, Default::Num(0.3), "width of the stones"),
                    Param::with(
                        "form",
                        Kind::Choice(&["arch", "pointed"]),
                        Default::Text("arch"),
                        "round or pointed",
                    ),
                    RISE,
                    Param::with(
                        "stones",
                        Kind::Int,
                        Default::Int(0),
                        "number of single stones in the arch, an odd number has a larger one at \
                         the top, 0 for one smooth piece",
                    ),
                ],
                PLACE,
            ],
        },
        returns: "object",
        doc: "Creates an arch around an opening of this size that stands on the position, for \
              gates, arcades and bridges. Its face tags are front, back and side, or stone, key \
              and pier.",
        example: r#"arch("gate", {2.4, 3}, {stones = 13})
arch("arcade1", {1.6, 2.6}, {ring = 0.2, at = {4, 0, 0}}):array(4, {1.8, 0, 0})"#,
        run: |call| generate(call, "arch"),
    },
    Func {
        on: On::Global,
        name: "column",
        params: &[NAME],
        options: Options {
            list: None,
            groups: &[
                &[
                    Param::required("h", Kind::Num, "height with base and capital"),
                    Param::required("r", Kind::Num, "radius of the shaft at the bottom"),
                    Param::optional(
                        "r2",
                        Kind::Num,
                        "radius at the top, a little less than r if missing",
                    ),
                    Param::with(
                        "flutes",
                        Kind::Int,
                        Default::Int(0),
                        "number of grooves along the shaft, 20 to 24 are usual",
                    ),
                    Param::with(
                        "square",
                        Kind::Bool,
                        Default::Bool(false),
                        "a square pillar instead of a round one",
                    ),
                    Param::with(
                        "base",
                        Kind::Bool,
                        Default::Bool(true),
                        "whether it has a base",
                    ),
                    Param::with(
                        "capital",
                        Kind::Bool,
                        Default::Bool(true),
                        "whether it has a capital",
                    ),
                    Param::with(
                        "seg",
                        Kind::Int,
                        Default::Int(32),
                        "number of segments around the axis",
                    ),
                ],
                PLACE,
            ],
        },
        returns: "object",
        doc: "Creates a column that stands on the position, with the face tags base, shaft and \
              capital.",
        example: r#"column("column1", {h = 3, r = 0.18, flutes = 20}):array(4, {1.5, 0, 0})
column("pillar", {h = 3, r = 0.2, square = true, at = {0, 0, 3}})"#,
        run: |call| generate(call, "column"),
    },
    Func {
        on: On::Global,
        name: "moulding",
        params: &[NAME, PLAN],
        options: Options {
            list: None,
            groups: &[
                &[
                    Param::with(
                        "profile",
                        Kind::Choice(&["cornice", "skirting", "round", "steps"]),
                        Default::Text("cornice"),
                        "its shape, use sweep for one of your own",
                    ),
                    Param::with("w", Kind::Num, Default::Num(0.08), "how far it sticks out"),
                    Param::with("h", Kind::Num, Default::Num(0.1), "height"),
                    Param::with(
                        "side",
                        Kind::Choice(&["outside", "inside"]),
                        Default::Text("outside"),
                        "side of the line that it is on, which is the same as for wall",
                    ),
                    Param::with(
                        "offset",
                        Kind::Num,
                        Default::Num(0.0),
                        "distance from the line, half the thickness of a wall on the same line",
                    ),
                    CLOSED,
                ],
                PLACE,
            ],
        },
        returns: "object",
        doc: "Creates a cornice, skirting board or string course along a wall, with clean corners \
              and the face tag moulding. Its lower edge is at the height of the position.",
        example: r#"local plan = {{-2, -1.5}, {2, -1.5}, {2, 1.5}, {-2, 1.5}}
wall("walls", plan, {closed = true})
moulding("cornice", plan, {closed = true, offset = 0.12, w = 0.2, h = 0.25, at = {0, 2.45, 0}})
moulding("skirting", plan, {closed = true, offset = 0.12, side = "inside", profile = "skirting", w = 0.015})"#,
        run: |call| generate(call, "moulding"),
    },
];
