//! Turns Luau values into checked arguments.

use crate::call::{Arg, Args, Fail, Module, Part, Placed, Plan, Target};
use crate::host::{ObjectHandle, SelectionHandle};
use crate::registry::{Default, Func, Kind, Param, hint, suggest};
use clai_mesh::glam::{DVec2, DVec3};
use clai_scene::Scene;
use mlua::{Table, Value};

/// Reads the arguments of a call. For methods, `values` does not contain the object.
pub fn read(func: &Func, values: &[Value], scene: &Scene) -> Result<Args, Fail> {
    let mut args = Args::default();
    let mut rest = values;
    for param in func.params {
        let mut taken = 1;
        if options_follow(func, param, rest) {
            set(&mut args, param, &Value::Nil, scene, "value")?;
            taken = 0;
        } else if let Some(vector) = loose_vector(param.kind, rest) {
            args.0.push((param.name, vector));
            taken = 3;
        } else {
            let value = rest.first().unwrap_or(&Value::Nil);
            set(&mut args, param, value, scene, "value")?;
        }
        rest = &rest[taken.min(rest.len())..];
    }
    if !func.options.groups.is_empty() {
        let value = rest.first().unwrap_or(&Value::Nil);
        read_options(func, value, scene, &mut args)?;
        rest = &rest[1.min(rest.len())..];
    }
    if rest.iter().any(|value| !value.is_nil()) {
        let expected = func.params.len() + usize::from(!func.options.groups.is_empty());
        return Err(Fail(format!(
            "too many values, it takes {expected}: {}",
            crate::docs::signature(func)
        )));
    }
    Ok(args)
}

/// Whether an optional value was left out before the options, as in `edges({sharp = 30})`.
fn options_follow(func: &Func, param: &Param, rest: &[Value]) -> bool {
    let [Value::Table(table)] = rest else {
        return false;
    };
    if func.options.groups.is_empty() || param.default == Default::Required {
        return false;
    }
    let is_option = |option: &Param| table.contains_key(option.name).unwrap_or(false);
    !param.kind.takes_table() || (table.raw_len() == 0 && func.options.iter().any(is_option))
}

/// Three separate numbers where a vector is expected, as in `move(0, 1, 0)`.
fn loose_vector(kind: Kind, values: &[Value]) -> Option<Arg> {
    if !matches!(kind, Kind::Vec3 | Kind::Size3) {
        return None;
    }
    let [x, y, z] = values.get(..3)? else {
        return None;
    };
    let vector = DVec3::new(number(x)?, number(y)?, number(z)?);
    vector.is_finite().then_some(Arg::Vec3(vector))
}

fn read_options(func: &Func, value: &Value, scene: &Scene, args: &mut Args) -> Result<(), Fail> {
    let find = |name: &str| func.options.iter().find(|p| p.name == name);
    let list = func.options.list.and_then(find);
    let table = match (value, list) {
        (Value::Table(table), _) => Some(table),
        (Value::Nil, _) => None,
        // The most important option on its own, as in `box("crate", 2)`
        (value, Some(list)) => {
            set(args, list, value, scene, "option")?;
            None
        }
        (value, None) => {
            return Err(Fail(format!(
                "expected a table with options, got {}: {}",
                describe(value, scene),
                crate::docs::signature(func)
            )));
        }
    };
    if let Some(table) = table {
        if table.raw_len() > 0 {
            let Some(list) = list else {
                return Err(Fail(format!(
                    "the options need names: {}",
                    crate::docs::signature(func)
                )));
            };
            // A size from a variable, as in `box("lid", {size, at = p})`
            let first: Value = table.raw_get(1)?;
            let is_whole = matches!(first, Value::Table(_) | Value::Vector(_));
            let value = match is_whole && table.raw_len() == 1 {
                true => &first,
                false => value,
            };
            set(args, list, value, scene, "option")?;
        }
        for pair in table.pairs::<Value, Value>() {
            let (key, value) = pair?;
            let Value::String(name) = key else {
                continue;
            };
            let name = name.to_string_lossy();
            let Some(param) = find(&name) else {
                let names = func.options.iter().map(|p| p.name);
                return Err(Fail(format!(
                    "unknown option '{name}'{}",
                    hint(&name, names)
                )));
            };
            if args.0.iter().any(|(n, _)| *n == param.name) {
                return Err(Fail(format!("'{name}' is given twice")));
            }
            set(args, param, &value, scene, "option")?;
        }
    }
    for param in func.options.iter() {
        if args.0.iter().all(|(n, _)| *n != param.name) {
            set(args, param, &Value::Nil, scene, "option")?;
        }
    }
    Ok(())
}

fn set(
    args: &mut Args,
    param: &Param,
    value: &Value,
    scene: &Scene,
    what: &str,
) -> Result<(), Fail> {
    let arg = if value.is_nil() {
        match param.default {
            Default::Absent => return Ok(()),
            Default::Required => {
                return Err(Fail(format!(
                    "{what} '{}' is missing ({}): {}",
                    param.name,
                    param.kind.label(),
                    param.doc
                )));
            }
            default => default_arg(param.kind, default),
        }
    } else {
        convert(param.kind, value, scene).map_err(|problem| {
            Fail(match problem {
                Problem::Type => format!(
                    "'{}' must be {}, got {}",
                    param.name,
                    param.kind.label(),
                    describe(value, scene)
                ),
                Problem::Other(problem) => format!("'{}': {problem}", param.name),
            })
        })?
    };
    args.0.push((param.name, arg));
    Ok(())
}

fn default_arg(kind: Kind, default: Default) -> Arg {
    match (default, kind) {
        (Default::Int(n), Kind::Ints3) => Arg::Ints3([n; 3]),
        (Default::Int(n), Kind::Ints2) => Arg::Ints2([n; 2]),
        (Default::Int(n), _) => Arg::Int(n),
        (Default::Num(n), _) => Arg::Num(n),
        (Default::Bool(b), _) => Arg::Bool(b),
        (Default::Text(text), _) => Arg::Text(text.to_owned()),
        (Default::Zero2, _) => Arg::Vec2(DVec2::ZERO),
        (Default::Zero3 | Default::Required | Default::Absent, _) => Arg::Vec3(DVec3::ZERO),
    }
}

enum Problem {
    /// The value has the wrong type.
    Type,
    Other(String),
}

fn convert(kind: Kind, value: &Value, scene: &Scene) -> Result<Arg, Problem> {
    let arg = match kind {
        Kind::Num => finite(value).map(Arg::Num),
        Kind::Int => whole(value).map(Arg::Int),
        Kind::Bool => value.as_boolean().map(Arg::Bool),
        Kind::Text => text(value).map(Arg::Text),
        Kind::Vec3 => vector(value).map(Arg::Vec3),
        Kind::Size3 => single(value)
            .map(DVec3::splat)
            .or_else(|| vector(value))
            .map(Arg::Vec3),
        Kind::Size2 => single(value)
            .map(DVec2::splat)
            .or_else(|| list(value, finite).map(DVec2::from_array))
            .map(Arg::Vec2),
        Kind::Ints3 => whole(value)
            .map(|n| [n; 3])
            .or_else(|| list(value, whole))
            .map(Arg::Ints3),
        Kind::Ints2 => whole(value)
            .map(|n| [n; 2])
            .or_else(|| list(value, whole))
            .map(Arg::Ints2),
        Kind::Choice(options) => {
            let text = text(value).ok_or(Problem::Type)?;
            if !options.contains(&text.as_str()) {
                return Err(Problem::Type);
            }
            Some(Arg::Text(text))
        }
        Kind::Object => return object(value, scene).map(Arg::Object),
        Kind::Objects => {
            let Some(table) = value.as_table() else {
                return object(value, scene).map(|id| Arg::Objects(vec![id]));
            };
            let objects = items(table).map(|item| object(&item, scene));
            return objects.collect::<Result<_, _>>().map(Arg::Objects);
        }
        Kind::Points => {
            let table = value.as_table().ok_or(Problem::Type)?;
            let points = items(table).enumerate().map(|(i, item)| {
                vector(&item).ok_or_else(|| wrong_item(i, "{x, y, z}", &item, scene))
            });
            return points.collect::<Result<_, _>>().map(Arg::Points);
        }
        Kind::Corners => {
            let table = value.as_table().ok_or(Problem::Type)?;
            let faces = items(table).enumerate().map(|(i, item)| {
                let numbers = item.as_table().and_then(|face| {
                    let corners = items(face).map(|corner| whole(&corner));
                    corners.collect::<Option<Vec<u32>>>()
                });
                let expected = "a list of whole numbers";
                numbers.ok_or_else(|| wrong_item(i, expected, &item, scene))
            });
            return faces.collect::<Result<_, _>>().map(Arg::Corners);
        }
        Kind::Flat => flat(value).map(Arg::Vec2),
        Kind::FlatSize => single(value)
            .map(DVec2::splat)
            .or_else(|| flat(value))
            .map(Arg::Vec2),
        Kind::Outline => return outline(value, scene).map(Arg::Outline),
        Kind::Outlines => {
            let table = value.as_table().ok_or(Problem::Type)?;
            // One outline alone starts with a point
            if table
                .raw_get(1)
                .is_ok_and(|first: Value| flat(&first).is_some())
            {
                return outline(value, scene).map(|line| Arg::Outlines(vec![line]));
            }
            let outlines = items(table).enumerate().map(|(i, item)| {
                outline(&item, scene)
                    .map_err(|problem| in_item(i, problem, "a list of {x, y}", &item, scene))
            });
            return outlines.collect::<Result<_, _>>().map(Arg::Outlines);
        }
        Kind::Sections => {
            let table = value.as_table().ok_or(Problem::Type)?;
            let sections = items(table).enumerate().map(|(i, item)| {
                let expected = "{outline, at = {x, y, z}}";
                section(&item, scene).map_err(|problem| in_item(i, problem, expected, &item, scene))
            });
            return sections.collect::<Result<_, _>>().map(Arg::Sections);
        }
        Kind::Range => list(value, |v| number(v).filter(|n| !n.is_nan()))
            .map(|range| Arg::Vec2(DVec2::from_array(range))),
        Kind::Nums => match value.as_table() {
            Some(table) => items(table)
                .map(|item| finite(&item))
                .collect::<Option<_>>()
                .map(Arg::Nums),
            None => finite(value).map(|n| Arg::Nums(vec![n])),
        },
        Kind::Plan => return plan(value, scene).map(Arg::Plan),
        Kind::Plans => {
            let table = value.as_table().ok_or(Problem::Type)?;
            let first: Value = table.raw_get(1).unwrap_or(Value::Nil);
            if on_ground(&first).is_some() {
                return plan(value, scene).map(|plan| Arg::Plans(vec![plan]));
            }
            let plans = items(table).enumerate().map(|(i, item)| {
                plan(&item, scene)
                    .map_err(|problem| in_item(i, problem, "a list of {x, z}", &item, scene))
            });
            return plans.collect::<Result<_, _>>().map(Arg::Plans);
        }
        Kind::Target => return target(value, scene).map(Arg::Target),
        Kind::Targets => {
            let Some(table) = value.as_table() else {
                return target(value, scene).map(|target| Arg::Targets(vec![target]));
            };
            let targets = items(table).map(|item| target(&item, scene));
            return targets.collect::<Result<_, _>>().map(Arg::Targets);
        }
        Kind::Part => match handle::<SelectionHandle>(value) {
            Some(SelectionHandle(selected)) => Some(Arg::Part(Part::Faces(selected))),
            None => text(value).map(|tags| Arg::Part(Part::Tags(tags))),
        },
        Kind::Rows => match text(value) {
            Some(text) => Some(Arg::Rows(without_indent(&text))),
            None => {
                let table = value.as_table().ok_or(Problem::Type)?;
                let rows = items(table).enumerate().map(|(i, item)| {
                    text(&item).ok_or_else(|| wrong_item(i, "a text", &item, scene))
                });
                return rows.collect::<Result<_, _>>().map(Arg::Rows);
            }
        },
        Kind::Modules => return modules(value, scene).map(Arg::Modules),
        Kind::Function => value.as_function().cloned().map(Arg::Function),
    };
    arg.ok_or(Problem::Type)
}

fn target(value: &Value, scene: &Scene) -> Result<Target, Problem> {
    match handle::<SelectionHandle>(value) {
        Some(SelectionHandle(selected)) => Ok(Target::Faces(selected)),
        None => object(value, scene).map(Target::Object),
    }
}

/// The lines of a text without the spaces that all of them start with.
fn without_indent(text: &str) -> Vec<String> {
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    let is_empty = |line: &&str| line.is_empty();
    let first = lines.iter().take_while(|line| is_empty(line)).count();
    let last = lines.iter().rev().take_while(|line| is_empty(line)).count();
    let lines = lines.get(first..lines.len() - last).unwrap_or(&[]);
    let indent = |line: &&str| line.len() - line.trim_start_matches(' ').len();
    let filled = lines.iter().filter(|line| !is_empty(line));
    let indent = filled.map(indent).min().unwrap_or(0);
    let cut = |line: &&str| line.get(indent..).unwrap_or("").to_owned();
    lines.iter().map(cut).collect()
}

/// `{W = wall, D = {door, 90}}`, in the order of the letters.
fn modules(value: &Value, scene: &Scene) -> Result<Vec<Module>, Problem> {
    let table = value.as_table().ok_or(Problem::Type)?;
    let mut modules = Vec::new();
    for pair in table.pairs::<Value, Value>() {
        let (key, value) = pair.map_err(|_| Problem::Type)?;
        let key = match (&key, text(&key)) {
            (_, Some(key)) => key,
            // Digits without quotes
            (key, None) => number(key).map_or(String::new(), |n| n.to_string()),
        };
        let mut letters = key.chars();
        let (Some(letter), None) = (letters.next(), letters.next()) else {
            return Err(Problem::Other(format!("'{key}' is not a single letter")));
        };
        let wrong = || {
            Problem::Other(format!(
                "'{letter}' must be an object or {{object, degrees}}, got {}",
                describe(&value, scene)
            ))
        };
        let (found, degrees) = match value.as_table() {
            Some(pair) if (1..=2).contains(&pair.raw_len()) => {
                let first: Value = pair.raw_get(1).unwrap_or(Value::Nil);
                let second: Value = pair.raw_get(2).unwrap_or(Value::Nil);
                let degrees = match second.is_nil() {
                    true => Some(0.0),
                    false => finite(&second),
                };
                (object(&first, scene), degrees.ok_or_else(wrong)?)
            }
            _ => (object(&value, scene), 0.0),
        };
        let object = found.map_err(|problem| match problem {
            Problem::Type => wrong(),
            Problem::Other(problem) => Problem::Other(format!("'{letter}': {problem}")),
        })?;
        modules.push(Module {
            letter,
            object,
            degrees,
        });
    }
    modules.sort_by_key(|module| module.letter);
    Ok(modules)
}

/// The points of a flat line.
fn outline(value: &Value, scene: &Scene) -> Result<Vec<DVec2>, Problem> {
    let table = value.as_table().ok_or(Problem::Type)?;
    let point = |(i, item): (usize, Value)| {
        flat(&item).ok_or_else(|| wrong_item(i, "{x, y}", &item, scene))
    };
    items(table).enumerate().map(point).collect()
}

/// The points of a line on the ground.
fn plan(value: &Value, scene: &Scene) -> Result<Plan, Problem> {
    let table = value.as_table().ok_or(Problem::Type)?;
    let point = |(i, item): (usize, Value)| {
        on_ground(&item).ok_or_else(|| wrong_item(i, "{x, z}", &item, scene))
    };
    let points = items(table).enumerate().map(point);
    points.collect::<Result<_, _>>().map(Plan)
}

/// `{x, z}`, or a point with its height.
fn on_ground(value: &Value) -> Option<DVec3> {
    let point = list(value, finite).map(|[x, z]| DVec3::new(x, 0.0, z));
    point.or_else(|| vector(value))
}

/// `{outline, at = {x, y, z}, rot = {x, y, z}}`.
fn section(value: &Value, scene: &Scene) -> Result<Placed, Problem> {
    let table = value.as_table().ok_or(Problem::Type)?;
    let first: Value = table.raw_get(1).unwrap_or(Value::Nil);
    if table.raw_len() != 1 {
        return Err(Problem::Type);
    }
    let mut placed = Placed {
        outline: outline(&first, scene)?,
        at: DVec3::ZERO,
        rot: DVec3::ZERO,
    };
    for pair in table.pairs::<Value, Value>() {
        let (Value::String(name), value) = pair.map_err(|_| Problem::Type)? else {
            continue;
        };
        let name = name.to_string_lossy();
        let target = match name.as_str() {
            "at" => &mut placed.at,
            "rot" => &mut placed.rot,
            _ => {
                let hint = hint(&name, ["at", "rot"]);
                return Err(Problem::Other(format!("unknown option '{name}'{hint}")));
            }
        };
        *target = vector(&value).ok_or_else(|| {
            Problem::Other(format!(
                "'{name}' must be {{x, y, z}}, got {}",
                describe(&value, scene)
            ))
        })?;
    }
    Ok(placed)
}

/// Says in which entry of a list a problem is.
fn in_item(index: usize, problem: Problem, expected: &str, item: &Value, scene: &Scene) -> Problem {
    match problem {
        Problem::Type => wrong_item(index, expected, item, scene),
        Problem::Other(problem) => Problem::Other(format!("entry {}: {problem}", index + 1)),
    }
}

fn wrong_item(index: usize, expected: &str, item: &Value, scene: &Scene) -> Problem {
    Problem::Other(format!(
        "entry {} must be {expected}, got {}",
        index + 1,
        describe(item, scene)
    ))
}

/// The entries of a list. Gaps end up as nil.
fn items(table: &Table) -> impl Iterator<Item = Value> {
    (1..=table.raw_len()).map(|i| table.raw_get(i).unwrap_or(Value::Nil))
}

fn object(value: &Value, scene: &Scene) -> Result<clai_scene::NodeId, Problem> {
    if let Some(name) = text(value) {
        return find(&name, scene).map_err(|fail| Problem::Other(fail.0));
    }
    let id = handle::<ObjectHandle>(value).ok_or(Problem::Type)?.0;
    match scene.node(id) {
        Ok(_) => Ok(id),
        Err(error) => Err(Problem::Other(error.to_string())),
    }
}

/// The object with this name.
pub fn find(name: &str, scene: &Scene) -> Result<clai_scene::NodeId, Fail> {
    scene.find(name).ok_or_else(|| {
        let names = scene.iter().map(|(_, node)| node.name());
        let hint = match suggest(name, names) {
            Some(meant) => format!(", did you mean '{meant}'?"),
            None => String::new(),
        };
        Fail(format!("there is no object named '{name}'{hint}"))
    })
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Integer(n) => Some(*n as f64),
        Value::Number(n) => Some(*n),
        _ => None,
    }
}

fn finite(value: &Value) -> Option<f64> {
    number(value).filter(|n| n.is_finite())
}

/// One number for all axes, also as `{1, seg = 2}` in a table with options.
fn single(value: &Value) -> Option<f64> {
    finite(value).or_else(|| list(value, finite).map(|[n]| n))
}

fn whole(value: &Value) -> Option<u32> {
    let n = number(value)?;
    (n.fract() == 0.0 && n >= 0.0 && n <= f64::from(u32::MAX)).then_some(n as u32)
}

fn text(value: &Value) -> Option<String> {
    value.as_string().map(|s| s.to_string_lossy())
}

/// `{x, y, z}`, `{x = ..., y = ..., z = ...}` or a Luau vector.
fn vector(value: &Value) -> Option<DVec3> {
    match value {
        Value::Vector(v) => {
            let vector = DVec3::new(widen(v.x()), widen(v.y()), widen(v.z()));
            vector.is_finite().then_some(vector)
        }
        Value::Table(table) if table.raw_len() == 0 => {
            let axis = |name| finite(&table.raw_get::<Value>(name).ok()?);
            Some(DVec3::new(axis("x")?, axis("y")?, axis("z")?))
        }
        _ => list(value, finite).map(DVec3::from_array),
    }
}

/// `{x, y}`, also with a third value of zero.
fn flat(value: &Value) -> Option<DVec2> {
    let point = || vector(value).filter(|v| v.z == 0.0).map(|v| v.truncate());
    list(value, finite).map(DVec2::from_array).or_else(point)
}

fn list<T, const N: usize>(value: &Value, read: impl Fn(&Value) -> Option<T>) -> Option<[T; N]> {
    let table = value.as_table().filter(|table| table.raw_len() == N)?;
    let values: Option<Vec<T>> = items(table).map(|item| read(&item)).collect();
    values?.try_into().ok()
}

/// Luau vectors only have single precision. Going through the shortest decimal form gives
/// back the number the script has written, 0.1 instead of 0.10000000149.
fn widen(value: f32) -> f64 {
    value.to_string().parse().unwrap_or(f64::from(value))
}

/// The handle inside a Luau value.
pub fn handle<T: Clone + 'static>(value: &Value) -> Option<T> {
    Some(value.as_userdata()?.borrow::<T>().ok()?.clone())
}

/// A short description for error messages.
fn describe(value: &Value, scene: &Scene) -> String {
    if let Some(object) = handle::<ObjectHandle>(value) {
        return match scene.node(object.0) {
            Ok(node) => format!("object '{}'", node.name()),
            Err(_) => "a deleted object".to_owned(),
        };
    }
    if handle::<SelectionHandle>(value).is_some() {
        return "a selection".to_owned();
    }
    match value {
        Value::String(s) => format!("\"{}\"", s.to_string_lossy()),
        Value::Table(table) if table.raw_len() > 0 => {
            format!("a list with {} entries", table.raw_len())
        }
        Value::Table(_) => "a table".to_owned(),
        Value::Function(_) => "a function".to_owned(),
        Value::Boolean(b) => b.to_string(),
        value => match number(value) {
            Some(n) => crate::format::number(n),
            None => value.type_name().to_owned(),
        },
    }
}
