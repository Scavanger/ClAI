//! What a script function gets and returns.

use clai_io::FileAccess;
use clai_mesh::glam::{DVec2, DVec3};
use clai_mesh::{Measurement, Selection};
use clai_render::Reference;
use clai_scene::{NodeId, Scene};
use mlua::Function;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

/// Everything a running script works on.
pub struct State {
    pub scene: Scene,
    /// Output of `print`.
    pub log: Vec<String>,
    pub warnings: Vec<String>,
    /// `None` if the script may not use files.
    pub files: Option<FileAccess>,
    /// Files that are written when the script has succeeded.
    pub writes: Vec<PendingFile>,
    /// Images that were compared already, by path.
    pub references: HashMap<String, Rc<Reference>>,
    pub deadline: Instant,
}

pub struct PendingFile {
    /// The path as the script has given it.
    pub shown: String,
    pub target: PathBuf,
    pub bytes: Vec<u8>,
}

/// Elements of the mesh of one object.
#[derive(Clone, Debug, PartialEq)]
pub struct Selected {
    pub object: NodeId,
    pub selection: Selection,
}

/// The value before the colon.
#[derive(Clone, Debug, PartialEq)]
pub enum This {
    Nothing,
    Object(NodeId),
    Selection(Selected),
}

/// One call of a script function with checked arguments.
pub struct Call<'a> {
    pub state: &'a mut State,
    pub this: This,
    pub args: Args,
}

impl Call<'_> {
    pub fn object(&self) -> Result<NodeId, Fail> {
        match self.this {
            This::Object(id) => Ok(id),
            _ => Err(Fail::new("internal error: called without an object")),
        }
    }

    pub fn selected(&self) -> Result<&Selected, Fail> {
        match &self.this {
            This::Selection(selected) => Ok(selected),
            _ => Err(Fail::new("internal error: called without a selection")),
        }
    }
}

/// Why a function failed, written for the author of the script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fail(pub String);

impl Fail {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl<E: std::error::Error> From<E> for Fail {
    fn from(error: E) -> Self {
        Self(error.to_string())
    }
}

/// A checked argument.
#[derive(Clone, Debug, PartialEq)]
pub enum Arg {
    Num(f64),
    Int(u32),
    Bool(bool),
    Text(String),
    Vec3(DVec3),
    Vec2(DVec2),
    Ints3([u32; 3]),
    Ints2([u32; 2]),
    Object(NodeId),
    Objects(Vec<NodeId>),
    Points(Vec<DVec3>),
    Corners(Vec<Vec<u32>>),
    Nums(Vec<f64>),
    Outline(Vec<DVec2>),
    Outlines(Vec<Vec<DVec2>>),
    Sections(Vec<Placed>),
    Plan(Plan),
    Plans(Vec<Plan>),
    Target(Target),
    Targets(Vec<Target>),
    Part(Part),
    Rows(Vec<String>),
    Modules(Vec<Module>),
    Function(Function),
}

/// Points on the ground, usually all at the same height.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan(pub Vec<DVec3>);

/// What an object is placed on or compared with.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Object(NodeId),
    /// Usually faces, the function checks it.
    Faces(Selected),
}

/// Some faces of an object.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Tags(String),
    Faces(Selected),
}

/// An object that a letter of a plan stands for, and how far it is turned.
#[derive(Clone, Debug, PartialEq)]
pub struct Module {
    pub letter: char,
    pub object: NodeId,
    pub degrees: f64,
}

/// An outline in the scene.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub outline: Vec<DVec2>,
    pub at: DVec3,
    pub rot: DVec3,
}

/// A Rust type an argument can be read as.
pub trait FromArg: Sized {
    fn from_arg(arg: &Arg) -> Option<Self>;
}

macro_rules! from_arg {
    ($($variant:ident => $ty:ty),* $(,)?) => {
        $(impl FromArg for $ty {
            fn from_arg(arg: &Arg) -> Option<Self> {
                match arg {
                    Arg::$variant(value) => Some(value.clone()),
                    _ => None,
                }
            }
        })*
    };
}

from_arg! {
    Num => f64,
    Int => u32,
    Bool => bool,
    Text => String,
    Vec3 => DVec3,
    Vec2 => DVec2,
    Ints3 => [u32; 3],
    Ints2 => [u32; 2],
    Object => NodeId,
    Objects => Vec<NodeId>,
    Points => Vec<DVec3>,
    Corners => Vec<Vec<u32>>,
    Nums => Vec<f64>,
    Outline => Vec<DVec2>,
    Outlines => Vec<Vec<DVec2>>,
    Sections => Vec<Placed>,
    Plan => Plan,
    Plans => Vec<Plan>,
    Target => Target,
    Targets => Vec<Target>,
    Part => Part,
    Rows => Vec<String>,
    Modules => Vec<Module>,
    Function => Function,
}

/// Arguments by parameter name, defaults included.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Args(pub Vec<(&'static str, Arg)>);

impl Args {
    pub fn opt<T: FromArg>(&self, name: &str) -> Result<Option<T>, Fail> {
        match self.0.iter().find(|(n, _)| *n == name) {
            None => Ok(None),
            Some((_, arg)) => T::from_arg(arg)
                .map(Some)
                .ok_or_else(|| Fail(format!("internal error: wrong type of '{name}'"))),
        }
    }

    pub fn get<T: FromArg>(&self, name: &str) -> Result<T, Fail> {
        self.opt(name)?
            .ok_or_else(|| Fail(format!("internal error: '{name}' is not declared")))
    }
}

/// What a function returns to the script.
#[derive(Clone, Debug, PartialEq)]
pub enum Ret {
    Nothing,
    Num(f64),
    Bool(bool),
    Text(String),
    Vec3(DVec3),
    Object(NodeId),
    Selection(Selected),
    Function(Function),
    List(Vec<Ret>),
    Fields(Vec<(String, Ret)>),
    /// Several values, as in `local cap, wall = ...`.
    Several(Vec<Ret>),
    /// The part of a selection for which a function of the script returns true. It gets each
    /// element and its number.
    Where {
        selected: Selected,
        elements: Vec<Measurement>,
        test: Function,
    },
    /// The result of a script that is a part of the program.
    Generated {
        source: &'static str,
        this: This,
        args: Args,
    },
}

impl Arg {
    /// The same value for a script.
    pub fn into_ret(self) -> Option<Ret> {
        let list = |values: Vec<Ret>| Ret::List(values);
        Some(match self {
            Arg::Num(n) => Ret::Num(n),
            Arg::Int(n) => Ret::Num(f64::from(n)),
            Arg::Bool(b) => Ret::Bool(b),
            Arg::Text(text) => Ret::Text(text),
            Arg::Vec3(v) => Ret::Vec3(v),
            Arg::Object(id) => Ret::Object(id),
            Arg::Objects(ids) => Ret::objects(ids),
            Arg::Points(points) => list(points.into_iter().map(Ret::Vec3).collect()),
            Arg::Nums(values) => list(values.into_iter().map(Ret::Num).collect()),
            Arg::Outline(points) => Ret::outline(points),
            Arg::Outlines(lines) => list(lines.into_iter().map(Ret::outline).collect()),
            Arg::Vec2(v) => Ret::nums(v.to_array()),
            Arg::Ints2(n) => Ret::nums(n.map(f64::from)),
            Arg::Ints3(n) => Ret::nums(n.map(f64::from)),
            Arg::Function(function) => Ret::Function(function),
            Arg::Plan(plan) => Ret::plan(plan),
            Arg::Plans(plans) => list(plans.into_iter().map(Ret::plan).collect()),
            _ => return None,
        })
    }
}

impl Ret {
    pub fn count(count: usize) -> Self {
        Ret::Num(count as f64)
    }

    fn nums<const N: usize>(numbers: [f64; N]) -> Self {
        Ret::List(numbers.map(Ret::Num).into())
    }

    pub fn outline(points: Vec<DVec2>) -> Self {
        let points = points.into_iter().map(|p| Ret::nums(p.to_array()));
        Ret::List(points.collect())
    }

    /// Lists of numbers, which are more precise than vectors.
    fn plan(Plan(points): Plan) -> Self {
        let points = points.into_iter().map(|p| Ret::nums(p.to_array()));
        Ret::List(points.collect())
    }

    pub fn objects(ids: Vec<NodeId>) -> Self {
        Ret::List(ids.into_iter().map(Ret::Object).collect())
    }
}
