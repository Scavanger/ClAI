//! Description of the script functions. One entry feeds the call itself, parameter checks,
//! error hints and the documentation.

use crate::call::{Call, Fail, Ret};

/// Where a function is available.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum On {
    /// As a global name.
    Global,
    /// As `object:name()`.
    Object,
    /// As `selection:name()`.
    Selection,
}

impl On {
    /// How a value of this kind is called in texts.
    pub fn noun(self) -> &'static str {
        match self {
            On::Global => "script",
            On::Object => "object",
            On::Selection => "selection",
        }
    }
}

/// What a parameter accepts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Num,
    Int,
    Bool,
    Text,
    Vec3,
    /// Three numbers, or one for all axes.
    Size3,
    /// Two numbers, or one for both.
    Size2,
    /// Three whole numbers, or one for all axes.
    Ints3,
    /// Two whole numbers, or one for both.
    Ints2,
    Choice(&'static [&'static str]),
    /// An object or its name.
    Object,
    /// Objects or names in a list, or one alone.
    Objects,
    Points,
    /// Lists of point numbers that start at 1.
    Corners,
    /// A place in the plane of an outline.
    Flat,
    /// Width and height, or one number for both.
    FlatSize,
    /// The points of a flat line.
    Outline,
    /// Several outlines in a list, or one alone.
    Outlines,
    /// Outlines with a position and a turn.
    Sections,
    /// Lowest and highest value. Both may be infinite.
    Range,
    /// Several numbers, or one.
    Nums,
    /// A line on the ground as seen from above.
    Plan,
    /// Several such lines, or one.
    Plans,
    /// An object, its name or some faces.
    Target,
    /// Several of these, or one.
    Targets,
    /// Faces of the object before the colon, or a tag query for them.
    Part,
    /// The lines of a plan, as a list or as one text.
    Rows,
    /// Objects by the letter that stands for them in a plan.
    Modules,
    Function,
}

impl Kind {
    pub fn label(self) -> String {
        match self {
            Kind::Num => "number".to_owned(),
            Kind::Int => "whole number".to_owned(),
            Kind::Bool => "true or false".to_owned(),
            Kind::Text => "text".to_owned(),
            Kind::Vec3 => "{x, y, z}".to_owned(),
            Kind::Size3 => "{x, y, z} or number".to_owned(),
            Kind::Size2 => "{x, z} or number".to_owned(),
            Kind::Ints3 => "whole number or {x, y, z}".to_owned(),
            Kind::Ints2 => "whole number or {x, z}".to_owned(),
            Kind::Choice(options) => {
                let quoted: Vec<String> = options.iter().map(|o| format!("\"{o}\"")).collect();
                quoted.join(" or ")
            }
            Kind::Object => "object or its name".to_owned(),
            Kind::Objects => "object or list of objects".to_owned(),
            Kind::Points => "list of {x, y, z}".to_owned(),
            Kind::Corners => "list of faces, each a list of point numbers".to_owned(),
            Kind::Flat => "{x, y}".to_owned(),
            Kind::FlatSize => "{x, y} or number".to_owned(),
            Kind::Outline => "list of {x, y}".to_owned(),
            Kind::Outlines => "list of outlines, each a list of {x, y}".to_owned(),
            Kind::Sections => "list of {outline, at = {x, y, z}, rot = {x, y, z}}".to_owned(),
            Kind::Range => "{from, to}".to_owned(),
            Kind::Nums => "number or list of numbers".to_owned(),
            Kind::Plan => "list of {x, z}".to_owned(),
            Kind::Plans => "list of lists of {x, z}".to_owned(),
            Kind::Target => "object, its name or a selection".to_owned(),
            Kind::Targets => "object or selection, or a list of them".to_owned(),
            Kind::Part => "selection or tag query".to_owned(),
            Kind::Rows => "list of texts".to_owned(),
            Kind::Modules => "table of objects by letter".to_owned(),
            Kind::Function => "function".to_owned(),
        }
    }

    /// Whether a table could be a value of this kind.
    pub fn takes_table(self) -> bool {
        !matches!(
            self,
            Kind::Num
                | Kind::Int
                | Kind::Bool
                | Kind::Text
                | Kind::Choice(_)
                | Kind::Target
                | Kind::Part
                | Kind::Function
        )
    }
}

/// What happens when a parameter is missing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Default {
    Required,
    /// The function handles it.
    Absent,
    Num(f64),
    Int(u32),
    Bool(bool),
    Text(&'static str),
    Zero2,
    Zero3,
}

#[derive(Debug, PartialEq)]
pub struct Param {
    pub name: &'static str,
    pub kind: Kind,
    pub default: Default,
    pub doc: &'static str,
}

impl Param {
    pub const fn required(name: &'static str, kind: Kind, doc: &'static str) -> Self {
        Self::with(name, kind, Default::Required, doc)
    }

    pub const fn optional(name: &'static str, kind: Kind, doc: &'static str) -> Self {
        Self::with(name, kind, Default::Absent, doc)
    }

    pub const fn with(name: &'static str, kind: Kind, default: Default, doc: &'static str) -> Self {
        Self {
            name,
            kind,
            default,
            doc,
        }
    }
}

/// Named values in a table that is passed as the last argument.
#[derive(Debug)]
pub struct Options {
    /// The option that takes the values without a name, as in `{1, 2, 3, seg = 4}`.
    pub list: Option<&'static str>,
    pub groups: &'static [&'static [Param]],
}

impl Options {
    pub const NONE: Self = Self {
        list: None,
        groups: &[],
    };

    pub fn iter(&self) -> impl Iterator<Item = &'static Param> + use<> {
        self.groups.iter().copied().flatten()
    }
}

pub struct Func {
    pub on: On,
    pub name: &'static str,
    pub params: &'static [Param],
    pub options: Options,
    /// Empty if nothing is returned.
    pub returns: &'static str,
    /// The first sentence is the summary.
    pub doc: &'static str,
    /// A complete script. Tests run it.
    pub example: &'static str,
    pub run: fn(&mut Call) -> Result<Ret, Fail>,
}

/// Functions that belong together in the documentation.
pub struct Topic {
    pub name: &'static str,
    pub doc: &'static str,
    /// Agents need it only for some models. The reference names its functions, and everything
    /// else about them is loaded when it is needed.
    pub is_special: bool,
    /// Shows how the functions work together, if their own examples do not.
    pub example: &'static str,
    pub funcs: &'static [Func],
}

pub static TOPICS: &[Topic] = &[
    crate::api::shapes::TOPIC,
    crate::api::scene::TOPIC,
    crate::api::object::TOPIC,
    crate::api::selection::TOPIC,
    crate::api::edit::TOPIC,
    crate::api::boolean::TOPIC,
    crate::api::files::TOPIC,
    crate::api::place::TOPIC,
    crate::api::curves::TOPIC,
    crate::api::smooth::TOPIC,
    crate::api::parts::TOPIC,
    crate::api::building::TOPIC,
    crate::api::landscape::TOPIC,
    crate::api::deform::TOPIC,
    crate::api::modify::TOPIC,
    crate::api::uv::TOPIC,
    crate::api::cleanup::TOPIC,
    crate::api::check::TOPIC,
    crate::api::game::TOPIC,
];

pub fn funcs() -> impl Iterator<Item = &'static Func> {
    TOPICS.iter().flat_map(|topic| topic.funcs)
}

/// Whether the reference only names this function.
pub fn is_special(func: &Func) -> bool {
    let is_same = |other: &Func| (other.on, other.name) == (func.on, func.name);
    let mut special = TOPICS.iter().filter(|topic| topic.is_special);
    special.any(|topic| topic.funcs.iter().any(is_same))
}

/// Names agents know from other programs.
const SYNONYMS: &[(&str, &str)] = &[
    ("angle", "rot"),
    ("auto_smooth", "shade"),
    ("ball", "sphere"),
    ("balustrade", "railing"),
    ("boulder", "rock"),
    ("carve", "subtract"),
    ("check", "lint"),
    ("ceiling", "floor"),
    ("clone", "duplicate"),
    ("collides", "overlaps"),
    ("collider", "hulls"),
    ("collision", "overlaps"),
    ("convex_hull", "hulls"),
    ("conform", "wrap"),
    ("copy", "duplicate"),
    ("cornice", "moulding"),
    ("cube", "box"),
    ("cuboid", "box"),
    ("cyl", "cylinder"),
    ("decimate", "reduce"),
    ("destroy", "delete"),
    ("difference", "subtract"),
    ("dimensions", "size"),
    ("flatten", "level"),
    ("landscape", "terrain"),
    ("donut", "torus"),
    ("drop", "place_on"),
    ("extrude_shape", "shape"),
    ("fix", "repair"),
    ("fence", "railing"),
    ("gate", "door"),
    ("height", "h"),
    ("hollow", "solidify"),
    ("instantiate", "instance"),
    ("intersection", "intersect"),
    ("intersections", "overlaps"),
    ("link", "instance"),
    ("lod", "export_game"),
    ("lods", "export_game"),
    ("linked_duplicate", "instance"),
    ("hose", "pipe"),
    ("grille", "vent"),
    ("ground", "terrain"),
    ("heightfield", "terrain"),
    ("knob", "lathe"),
    ("linear_array", "array"),
    ("load", "import"),
    ("location", "at"),
    ("mate", "attach"),
    ("modular", "layout"),
    ("molding", "moulding"),
    ("mount", "attach"),
    ("name", "rename"),
    ("ngon", "prism"),
    ("offset", "move"),
    ("origin", "anchor"),
    ("panel_line", "groove"),
    ("path_array", "array_along"),
    ("set_origin", "pivot"),
    ("points", "verts"),
    ("polar_array", "array_around"),
    ("plate", "shape"),
    ("pillar", "column"),
    ("polygon", "shape"),
    ("pos", "at"),
    ("pos", "position"),
    ("position", "at"),
    ("radial_array", "array_around"),
    ("radius", "r"),
    ("rectangle", "rect"),
    ("recalculate_normals", "repair"),
    ("remove", "delete"),
    ("remove_doubles", "merge"),
    ("revolve", "lathe"),
    ("ring", "torus"),
    ("rotation", "rot"),
    ("round", "fillet"),
    ("rounded_rect", "rect"),
    ("rope", "cable"),
    ("rest_on", "place_on"),
    ("save", "export"),
    ("screw", "bolt"),
    ("segments", "seg"),
    ("shade_flat", "shade"),
    ("shade_smooth", "shade"),
    ("shell", "solidify"),
    ("shrinkwrap", "wrap"),
    ("simplify", "reduce"),
    ("sides", "n"),
    ("skin", "loft"),
    ("slab", "floor"),
    ("smooth", "shade"),
    ("spin", "lathe"),
    ("spread", "distribute"),
    ("stack", "place_on"),
    ("staircase", "stairs"),
    ("subdivide_edges", "loop_cut"),
    ("subdivisions", "seg"),
    ("subsurf", "subdivide"),
    ("symmetrize", "mirror"),
    ("thicken", "solidify"),
    ("thickness", "depth"),
    ("tilemap", "layout"),
    ("texture_size", "size"),
    ("translate", "move"),
    ("tube", "pipe"),
    ("uv_project", "project"),
    ("uv_unwrap", "unwrap"),
    ("validate", "lint"),
    ("vec3", "vec"),
    ("vector3", "vec"),
    ("vertices", "verts"),
];

/// The candidate that was probably meant.
pub fn suggest<'a>(word: &str, candidates: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let word = word.to_lowercase();
    let candidates: Vec<&str> = candidates.into_iter().collect();
    let synonym = SYNONYMS
        .iter()
        .filter(|(known, _)| *known == word)
        .find_map(|(_, meant)| candidates.iter().find(|c| *c == meant));
    if let Some(found) = synonym {
        return Some(found);
    }
    let distance = |c: &&&str| strsim::damerau_levenshtein(&word, &c.to_lowercase());
    let closest = candidates.iter().min_by_key(distance)?;
    // One wrong letter in short words, more in longer ones
    let length = word.chars().count().max(closest.chars().count());
    (distance(&closest) <= length.div_ceil(4) && length > 1).then_some(closest)
}

/// Ends an error message about an unknown name: the probable name, or all that exist.
pub fn hint<'a>(word: &str, candidates: impl IntoIterator<Item = &'a str>) -> String {
    let candidates: Vec<&str> = candidates.into_iter().collect();
    match suggest(word, candidates.iter().copied()) {
        Some(meant) => format!(", did you mean '{meant}'?"),
        None if candidates.is_empty() => String::new(),
        None => format!(", there is: {}", candidates.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggestions_find_typos_and_synonyms() {
        let functions = ["box", "cylinder", "sphere", "move", "delete"];
        for (word, expected) in [
            ("cilinder", Some("cylinder")),
            ("Box", Some("box")),
            ("cube", Some("box")),
            ("spehre", Some("sphere")),
            ("translate", Some("move")),
            ("extrude", None),
            ("x", None),
        ] {
            assert_eq!(suggest(word, functions), expected, "{word}");
        }
        assert_eq!(hint("foo", ["r", "h"]), ", there is: r, h");
    }

    #[test]
    fn entries_are_complete_and_unique() {
        let mut names: Vec<(On, &str)> = funcs().map(|f| (f.on, f.name)).collect();
        let count = names.len();
        names.sort_by_key(|&(on, name)| (on.noun(), name));
        names.dedup();
        assert_eq!(names.len(), count);
        for func in funcs() {
            assert!(!func.example.is_empty(), "{}", func.name);
            assert!(func.doc.ends_with('.'), "{}", func.name);
            if let Some(list) = func.options.list {
                assert!(func.options.iter().any(|p| p.name == list));
            }
        }
    }
}
