//! Runs scripts in a sandboxed Luau state.

use crate::api::{bounds_fields, shapes::rotation};
use crate::args;
use crate::call::{Args, Call, Fail, PendingFile, Ret, Selected, State, This};
use crate::docs;
use crate::format;
use crate::registry::{Func, On, funcs, hint, is_special, suggest};
use clai_io::FileAccess;
use clai_mesh::{Measurement, Selection, SelectionError};
use clai_scene::{NodeId, Scene, Transform};
use mlua::chunk::Compiler;
use mlua::{
    Error, Function, Lua, MetaMethod, MultiValue, Table, UserData, UserDataFields, UserDataMethods,
    UserDataRegistry, Value, VmState,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Limits for one script.
#[derive(Clone, Debug)]
pub struct Settings {
    pub time_limit: Duration,
    /// Memory for Luau values in bytes. Meshes do not count.
    pub memory_limit: usize,
    /// Directories the script may use. `None` turns file functions off.
    pub files: Option<FileAccess>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            time_limit: Duration::from_secs(30),
            memory_limit: 256 << 20,
            files: None,
        }
    }
}

/// The result of a script that succeeded.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Output of `print`.
    pub log: Vec<String>,
    /// One line for each object that is different now.
    pub changes: Vec<String>,
    /// What imports had to change or leave out.
    pub warnings: Vec<String>,
    /// Paths of the written files.
    pub files: Vec<String>,
}

/// The remaining ones rarely say anything new.
const MAX_WARNINGS: usize = 10;

/// One line for each entry. Empty if there is nothing to report.
impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let mut lines: Vec<String> = Vec::new();
        lines.extend(self.log.iter().chain(&self.changes).cloned());
        let warnings = self.warnings.iter().take(MAX_WARNINGS);
        lines.extend(warnings.map(|warning| format!("warning: {warning}")));
        if self.warnings.len() > MAX_WARNINGS {
            let rest = self.warnings.len() - MAX_WARNINGS;
            lines.push(format!("... and {rest} more warnings"));
        }
        lines.extend(self.files.iter().map(|file| format!("wrote {file}")));
        f.write_str(&lines.join("\n"))
    }
}

/// The result of a script that failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct RunError {
    /// Starts with the name of the script and the line, if known.
    pub message: String,
    /// Output of `print` before the error.
    pub log: Vec<String>,
}

/// Runs a script. If it fails, the scene stays as it was and no files are written.
pub fn run(
    scene: &mut Scene,
    name: &str,
    source: &str,
    settings: &Settings,
) -> Result<Report, RunError> {
    let state = Rc::new(RefCell::new(State {
        scene: scene.clone(),
        log: Vec::new(),
        warnings: Vec::new(),
        files: settings.files.clone(),
        writes: Vec::new(),
        references: HashMap::new(),
        deadline: Instant::now() + settings.time_limit,
    }));
    let result = execute(&state, name, source, settings);
    let mut state = state.borrow_mut();
    let state = &mut *state;
    let result = result
        .map_err(|error| explain(&error, settings))
        .and_then(|()| write_files(&state.writes));
    let log = std::mem::take(&mut state.log);
    match result {
        Ok(files) => {
            state.scene.compact();
            let changes = format::changes(&state.scene, scene);
            *scene = std::mem::take(&mut state.scene);
            Ok(Report {
                log,
                changes,
                warnings: std::mem::take(&mut state.warnings),
                files,
            })
        }
        Err(message) => Err(RunError { message, log }),
    }
}

fn write_files(files: &[PendingFile]) -> Result<Vec<String>, String> {
    for file in files {
        let directory = file.target.parent().map_or(Ok(()), std::fs::create_dir_all);
        directory
            .and_then(|()| std::fs::write(&file.target, &file.bytes))
            .map_err(|error| format!("cannot write '{}': {error}", file.shown))?;
    }
    Ok(files.iter().map(|file| file.shown.clone()).collect())
}

type Shared = Rc<RefCell<State>>;

/// The Luau functions behind `object:name` and `selection:name`.
struct Methods(HashMap<(On, &'static str), Function>);

/// The global names that scripts of the program use. They do not see what the user's script has
/// defined.
struct Builtins(Table);

/// The name of scripts of the program in error messages, which users never see.
const GENERATOR: &str = "generator";

const TIME_LIMIT: &str = "time limit reached";

fn execute(state: &Shared, name: &str, source: &str, settings: &Settings) -> mlua::Result<()> {
    let lua = Lua::new();
    lua.set_app_data(state.clone());

    let globals = lua.globals();
    // Loading code or files would leave the sandbox, the others only invite mistakes
    for name in [
        "require",
        "loadstring",
        "collectgarbage",
        "getfenv",
        "setfenv",
        "newproxy",
    ] {
        globals.raw_set(name, Value::Nil)?;
    }
    let mut methods = HashMap::new();
    for func in funcs() {
        let function = wrap(&lua, func)?;
        match func.on {
            On::Global => globals.raw_set(func.name, function)?,
            on => {
                methods.insert((on, func.name), function);
            }
        }
    }
    lua.set_app_data(Methods(methods));
    globals.raw_set("print", lua.create_function(print)?)?;
    let meta = lua.create_table()?;
    meta.raw_set("__index", lua.create_function(unknown_global)?)?;
    globals.set_metatable(Some(meta))?;
    // The same script always gives the same result
    lua.load("math.randomseed(1)").exec()?;
    lua.set_app_data(Builtins(globals));

    lua.sandbox(true)?;
    lua.set_memory_limit(settings.memory_limit)?;
    let deadline = state.borrow().deadline;
    let calls = Cell::new(0u32);
    let expired = Cell::new(false);
    lua.set_interrupt(move |lua| {
        // Luau calls this very often, reading the clock every time would slow it down
        calls.set(calls.get().wrapping_add(1));
        if calls.get().is_multiple_of(64) && Instant::now() > deadline {
            expired.set(true);
        }
        // From then on every call fails, so that a loop around pcall ends as well
        if expired.get() {
            return Err(Error::runtime(format!("{}{TIME_LIMIT}", position(lua, 0))));
        }
        Ok(VmState::Continue)
    });
    lua.load(source).set_name(format!("={name}")).exec()
}

fn wrap(lua: &Lua, func: &'static Func) -> mlua::Result<Function> {
    lua.create_function(move |lua, values: MultiValue| {
        let state = shared(lua)?;
        let result = {
            let mut state = state
                .try_borrow_mut()
                .map_err(|_| Error::runtime("internal error: nested call"))?;
            if Instant::now() > state.deadline {
                Err(Fail::new(TIME_LIMIT))
            } else {
                invoke(func, values.into_vec(), &mut state)
            }
        };
        match result {
            Ok(Ret::Several(values)) => {
                let values = values.into_iter().map(|value| to_luau(lua, value));
                values.collect::<mlua::Result<MultiValue>>()
            }
            Ok(Ret::Where {
                selected,
                elements,
                test,
            }) => {
                // The state is not borrowed here, so the function may call others
                let mut keep = Vec::with_capacity(elements.len());
                for (i, element) in elements.into_iter().enumerate() {
                    let result: Value = test.call((ElementHandle(element), i + 1))?;
                    keep.push(result.as_boolean().unwrap_or(!result.is_nil()));
                }
                let selection = selected.selection.pick(|i| keep[i]);
                let picked = Selected {
                    object: selected.object,
                    selection,
                };
                to_luau(lua, Ret::Selection(picked)).map(|value| MultiValue::from_iter([value]))
            }
            Ok(Ret::Generated { source, this, args }) => {
                // If it fails half-way, nothing remains of it
                let before = state.borrow().scene.clone();
                let generated = generate(lua, source, this, args);
                generated.map_err(|error| {
                    state.borrow_mut().scene = before;
                    let Some(message) = message(&error) else {
                        return error;
                    };
                    // The line in the script of the program would only confuse
                    let inner = message.strip_prefix(GENERATOR);
                    let inner = inner.and_then(|rest| rest.split_once(": "));
                    let message = inner.map_or(message, |(_, text)| text);
                    let at = position(lua, 1);
                    Error::runtime(format!("{at}{}: {message}", func.name))
                })
            }
            Ok(value) => to_luau(lua, value).map(|value| MultiValue::from_iter([value])),
            Err(Fail(message)) => {
                let at = position(lua, 1);
                Err(Error::runtime(format!("{at}{}: {message}", func.name)))
            }
        }
    })
}

/// Runs a script of the program with checked arguments. It creates objects without a place, which
/// they get afterwards, unless it sets `o.placed`.
fn generate(lua: &Lua, source: &str, this: This, args: Args) -> mlua::Result<MultiValue> {
    let fail = |Fail(message)| Error::runtime(message);
    let options = lua.create_table()?;
    for (name, arg) in args.0.iter().cloned() {
        let value = arg.into_ret();
        let value = value.ok_or_else(|| Error::runtime("internal error: no value"))?;
        options.raw_set(name, to_luau(lua, value)?)?;
    }
    // A selection is followed by its object
    let this = match this {
        This::Nothing => vec![],
        This::Object(id) => vec![Ret::Object(id)],
        This::Selection(selected) => {
            let object = Ret::Object(selected.object);
            vec![Ret::Selection(selected), object]
        }
    };
    let mut values = vec![Value::Table(options.clone())];
    for value in this {
        values.push(to_luau(lua, value)?);
    }
    let builtins = lua.app_data_ref::<Builtins>().map(|table| table.0.clone());
    let builtins = builtins.ok_or_else(|| Error::runtime("internal error: no globals"))?;
    // Optimised code would look up global names where the user's script may have replaced them
    let compiler = Compiler::new().set_optimization_level(0);
    let script = lua.load(source).set_name(format!("={GENERATOR}"));
    let script = script.set_compiler(compiler).set_environment(builtins);
    let result: MultiValue = script.call(MultiValue::from_iter(values))?;
    if let Some(ObjectHandle(id)) = result.front().and_then(args::handle)
        && !options.raw_get::<bool>("placed")?
        && let Some(at) = args.opt("at").map_err(fail)?
    {
        let state = shared(lua)?;
        let scene = &mut state.borrow_mut().scene;
        let rot = args.get("rot").map_err(fail)?;
        let transform = Transform {
            translation: at,
            rotation: rotation(rot),
            ..Transform::default()
        };
        let parent = args.opt("parent").map_err(fail)?;
        scene
            .attach(id, parent, transform)
            .map_err(Error::external)?;
    }
    Ok(result)
}

fn invoke(func: &'static Func, values: Vec<Value>, state: &mut State) -> Result<Ret, Fail> {
    let this = match func.on {
        On::Global => This::Nothing,
        On::Object => values
            .first()
            .and_then(args::handle::<ObjectHandle>)
            .map_or(This::Nothing, |handle| This::Object(handle.0)),
        On::Selection => values
            .first()
            .and_then(args::handle::<SelectionHandle>)
            .map_or(This::Nothing, |handle| This::Selection(handle.0)),
    };
    let values = match (func.on, &this) {
        (On::Global, _) => &values[..],
        (on, This::Nothing) => {
            return Err(Fail(format!(
                "write a colon before the name: {}:{}(...){}",
                on.noun(),
                func.name,
                usage(func)
            )));
        }
        _ => &values[1..],
    };
    if let This::Object(id) = this {
        state.scene.node(id)?;
    }
    let args = args::read(func, values, &state.scene).map_err(|Fail(message)| {
        let usage = usage(func);
        match message.contains(&docs::signature(func)) {
            true => Fail(message),
            false => Fail(message + &usage),
        }
    })?;
    (func.run)(&mut Call { state, this, args })
}

/// Ends an error message about a call with the signature, if the reference only names the function.
fn usage(func: &Func) -> String {
    match is_special(func) {
        true => format!("\nusage: {}", docs::signature(func)),
        false => String::new(),
    }
}

fn shared(lua: &Lua) -> mlua::Result<Shared> {
    lua.app_data_ref::<Shared>()
        .map(|state| Rc::clone(&state))
        .ok_or_else(|| Error::runtime("internal error: no state"))
}

/// Script name and line of a function on the call stack, as Luau writes it.
fn position(lua: &Lua, level: usize) -> String {
    let line = lua.inspect_stack(level, |debug| {
        let source = debug.source().short_src.map(|s| s.into_owned());
        source.zip(debug.current_line())
    });
    match line.flatten() {
        Some((source, line)) => format!("{source}:{line}: "),
        None => String::new(),
    }
}

/// The text of an error that a script has caused, with its position.
fn message(error: &Error) -> Option<&str> {
    match error {
        Error::CallbackError { cause, .. } | Error::WithContext { cause, .. } => message(cause),
        Error::RuntimeError(message) | Error::SyntaxError { message, .. } => {
            let message = message.split("\nstack traceback:").next();
            Some(message.unwrap_or_default().trim_end())
        }
        _ => None,
    }
}

/// The message of an error without technical details.
fn explain(error: &Error, settings: &Settings) -> String {
    if let Some(message) = message(error) {
        return match message.strip_suffix(TIME_LIMIT) {
            Some(position) => format!(
                "{position}stopped after {} s, is there an endless loop?",
                settings.time_limit.as_secs_f64()
            ),
            None => message.to_owned(),
        };
    }
    match error {
        Error::CallbackError { cause, .. } | Error::WithContext { cause, .. } => {
            explain(cause, settings)
        }
        Error::MemoryError(_) => format!(
            "the script needs more than {} MB of memory",
            settings.memory_limit >> 20
        ),
        other => other.to_string(),
    }
}

fn unknown_global(lua: &Lua, (_, key): (Value, Value)) -> mlua::Result<()> {
    let name = key.to_string()?;
    let globals = funcs().filter(|f| f.on == On::Global).map(|f| f.name);
    let special = funcs().find(|f| f.name == name && is_special(f));
    let hint = match (suggest(&name, globals), special) {
        (_, Some(func)) => usage(func),
        (Some(meant), None) => format!(", did you mean '{meant}'?"),
        (None, None) => String::new(),
    };
    let message = format!("{}unknown name '{name}'{hint}", position(lua, 1));
    Err(Error::runtime(message))
}

/// Limit for the output of `print` in bytes.
const MAX_LOG: usize = 64 << 10;

fn print(lua: &Lua, values: MultiValue) -> mlua::Result<()> {
    let state = shared(lua)?;
    let mut state = state.borrow_mut();
    let texts: Vec<String> = values
        .iter()
        .map(|value| format::value(value, &state.scene))
        .collect();
    let line = texts.join(" ");
    let used: usize = state.log.iter().map(String::len).sum();
    if used + line.len() <= MAX_LOG {
        state.log.push(line);
        return Ok(());
    }
    Err(Error::runtime(format!(
        "{}print: more than {} KB of output",
        position(lua, 1),
        MAX_LOG >> 10
    )))
}

/// An object as scripts see it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ObjectHandle(pub NodeId);

/// A selection as scripts see it.
#[derive(Clone, Debug)]
pub struct SelectionHandle(pub Selected);

/// One element as the function for `where` sees it.
#[derive(Clone, Copy, Debug)]
pub struct ElementHandle(pub Measurement);

fn to_luau(lua: &Lua, value: Ret) -> mlua::Result<Value> {
    Ok(match value {
        Ret::Nothing => Value::Nil,
        Ret::Num(n) => Value::Number(n),
        Ret::Bool(b) => Value::Boolean(b),
        Ret::Text(text) => Value::String(lua.create_string(text)?),
        Ret::Vec3(v) => Value::Vector(mlua::Vector::new(v.x as f32, v.y as f32, v.z as f32)),
        Ret::Object(id) => Value::UserData(lua.create_userdata(ObjectHandle(id))?),
        Ret::Selection(selected) => {
            Value::UserData(lua.create_userdata(SelectionHandle(selected))?)
        }
        Ret::Function(function) => Value::Function(function),
        Ret::List(values) => {
            let table = lua.create_table()?;
            for value in values {
                table.raw_push(to_luau(lua, value)?)?;
            }
            Value::Table(table)
        }
        Ret::Fields(fields) => {
            let table = lua.create_table()?;
            for (name, value) in fields {
                table.raw_set(name, to_luau(lua, value)?)?;
            }
            Value::Table(table)
        }
        Ret::Several(_) | Ret::Where { .. } | Ret::Generated { .. } => {
            return Err(Error::runtime("internal error: nested result"));
        }
    })
}

fn method(lua: &Lua, on: On, key: &Value) -> mlua::Result<Function> {
    let name = key.to_string()?;
    let methods = lua.app_data_ref::<Methods>();
    let found = methods.and_then(|m| m.0.get(&(on, name.as_str())).cloned());
    found.ok_or_else(|| {
        let noun = on.noun();
        let names = funcs().filter(|f| f.on == on).map(|f| f.name);
        let other = funcs().find(|f| f.on != on && f.on != On::Global && f.name == name);
        let hint = match other {
            Some(f) if f.on == On::Selection => {
                let usage = usage(f);
                format!(", but selections have it: object:faces():{name}{usage}")
            }
            Some(f) => format!(", but objects have it{}", usage(f)),
            None => hint(&name, names),
        };
        let at = position(lua, 1);
        Error::runtime(format!("{at}{noun} has no function '{name}'{hint}"))
    })
}

impl UserData for ObjectHandle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Index, |lua, _, key: Value| {
            method(lua, On::Object, &key)
        });
        methods.add_meta_method(MetaMethod::ToString, |lua, this, ()| {
            Ok(format::object(this.0, &shared(lua)?.borrow().scene))
        });
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| {
            Ok(args::handle::<ObjectHandle>(&other).as_ref() == Some(this))
        });
    }
}

type ElementValue = fn(&Measurement) -> Ret;

const ELEMENT_VALUES: [(&str, ElementValue); 4] = [
    ("center", |m| Ret::Vec3(m.center)),
    ("normal", |m| Ret::Vec3(m.normal)),
    ("size", |m| Ret::Num(m.size)),
    ("bounds", |m| bounds_fields(m.bounds)),
];

/// The values are fields. Selections have functions with the same names, so agents also write
/// `f:center()`, and that works as well.
impl UserData for ElementHandle {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        for (name, value) in ELEMENT_VALUES {
            fields.add_field_method_get(name, move |lua, this| to_luau(lua, value(&this.0)));
        }
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        for (name, value) in ELEMENT_VALUES {
            methods.add_method(name, move |lua, this, ()| to_luau(lua, value(&this.0)));
        }
        // Only called for names that are neither
        methods.add_meta_method(
            MetaMethod::Index,
            |lua, _, key: Value| -> mlua::Result<()> {
                let name = key.to_string()?;
                let hint = hint(&name, ELEMENT_VALUES.map(|(name, _)| name));
                // The lookup of fields and methods is a function in between
                let at = position(lua, 2);
                let message = format!("{at}where: an element has no '{name}'{hint}");
                Err(Error::runtime(message))
            },
        );
    }

    fn register(registry: &mut UserDataRegistry<Self>) {
        // Without it, `f:center()` would find the field and try to call a vector
        registry.enable_namecall();
        Self::add_fields(registry);
        Self::add_methods(registry);
    }
}

type Combine = fn(&Selection, &Selection) -> Result<Selection, SelectionError>;

impl UserData for SelectionHandle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Index, |lua, _, key: Value| {
            method(lua, On::Selection, &key)
        });
        methods.add_meta_method(MetaMethod::ToString, |lua, this, ()| {
            Ok(format::selection(&this.0, &shared(lua)?.borrow().scene))
        });
        methods.add_meta_method(MetaMethod::Len, |lua, this, ()| {
            let state = shared(lua)?;
            let state = state.borrow();
            let mesh = state.scene.mesh(this.0.object).map_err(Error::external)?;
            mesh.count(&this.0.selection).map_err(Error::external)
        });
        let operators: [(MetaMethod, &str, Combine); 3] = [
            (MetaMethod::Add, "+", Selection::union),
            (MetaMethod::Sub, "-", Selection::difference),
            (MetaMethod::Mul, "*", Selection::intersection),
        ];
        for (operator, symbol, combine) in operators {
            methods.add_meta_function(operator, move |lua, (a, b): (Value, Value)| {
                let fail = |message: &str| {
                    let at = position(lua, 1);
                    Error::runtime(format!("{at}{symbol}: {message}"))
                };
                let sides = [a, b].map(|side| args::handle::<SelectionHandle>(&side));
                let [Some(a), Some(b)] = sides else {
                    return Err(fail("both sides must be selections"));
                };
                if a.0.object != b.0.object {
                    return Err(fail("the selections belong to different objects"));
                }
                let combined = combine(&a.0.selection, &b.0.selection);
                Ok(SelectionHandle(Selected {
                    object: a.0.object,
                    selection: combined.map_err(|e| fail(&e.to_string()))?,
                }))
            });
        }
    }
}
