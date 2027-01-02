//! The state behind the MCP tools: one scene with its history.

use crate::tools::{
    Action, Before, DocsArgs, InspectArgs, Mode, RunArgs, SessionArgs, ViewArgs, Views,
};
use clai_io::{FileAccess, project};
use clai_render::preview::Preview;
use clai_render::{Reference, RenderError, Renderer, Shot, Target};
use clai_scene::{History, NodeId, Scene};
use clai_script::{Settings, changes, docs, inspect};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// What a tool returns to the agent.
#[derive(Debug, Default)]
pub struct Reply {
    pub text: String,
    /// A PNG file.
    pub image: Option<Vec<u8>>,
}

impl Reply {
    fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            image: None,
        }
    }
}

pub struct Session {
    history: History,
    settings: Settings,
    /// Opened when the first image is needed.
    renderer: Option<Renderer>,
    /// The window for the user.
    preview: Option<Preview>,
    /// Projects that were opened or saved here and may be replaced without asking.
    own_files: HashSet<PathBuf>,
}

/// Arguments that do not fit get a message the agent can act on.
fn read<T: DeserializeOwned>(args: Value) -> Result<T, String> {
    serde_json::from_value(args).map_err(|error| format!("wrong arguments: {error}"))
}

impl Session {
    pub fn new(settings: Settings, preview: Option<Preview>) -> Self {
        Self {
            history: History::default(),
            settings,
            renderer: None,
            preview,
            own_files: HashSet::new(),
        }
    }

    /// Runs a tool. `None` if there is no tool with this name.
    pub fn call(&mut self, tool: &str, args: Value) -> Option<Result<Reply, String>> {
        let result = match tool {
            "run" => read(args).and_then(|args| self.run(&args)),
            "view" => read(args).and_then(|args| self.view(&args)),
            "inspect" => read(args).and_then(|args| self.inspect(&args)),
            "docs" => {
                read(args).and_then(|DocsArgs { query }| docs::lookup(&query).map(Reply::text))
            }
            "session" => read(args).and_then(|args| self.manage(&args)),
            _ => return None,
        };
        if let Some(preview) = &self.preview {
            preview.show(self.history.scene());
        }
        Some(result)
    }

    fn run(&mut self, args: &RunArgs) -> Result<Reply, String> {
        let mut scene = self.history.scene().clone();
        let result = clai_script::run(&mut scene, "script", &args.script, &self.settings);
        let report = result.map_err(|error| {
            let mut lines = error.log;
            lines.push(error.message);
            lines.join("\n")
        })?;
        if !report.changes.is_empty() {
            self.history.commit(scene);
        }
        let mut reply = Reply::text(report.to_string());
        if reply.text.is_empty() {
            reply.text.push_str("ok, nothing changed");
        }
        if let Some(view_args) = &args.view {
            // The script has succeeded, so this must not look like a failure
            match self.view(view_args) {
                Ok(view) => {
                    reply.image = view.image;
                    // The changes since the last step are known already
                    if view_args.reference.is_some() {
                        reply.text.push_str(&format!("\n{}", view.text));
                    }
                }
                Err(error) => reply.text.push_str(&format!("\nno image: {error}")),
            }
        }
        Ok(reply)
    }

    fn view(&mut self, args: &ViewArgs) -> Result<Reply, String> {
        let scene = self.history.scene();
        let shot = shot(scene, args)?;
        let reference = match &args.reference {
            Some(_) if args.before.is_some() => {
                return Err("use either 'reference' or 'before'".to_owned());
            }
            Some(path) => {
                let real = self.files()?.existing(path).map_err(|e| e.to_string())?;
                let bytes = std::fs::read(real);
                let bytes = bytes.map_err(|error| format!("cannot read '{path}': {error}"))?;
                let reference = Reference::read(&bytes);
                Some(reference.map_err(|error| format!("'{path}': {error}"))?)
            }
            None => None,
        };
        let before = args
            .before
            .as_ref()
            .map(|before| earlier(&self.history, before));
        let before = before.transpose()?;
        // What the focus names may not have existed yet
        let old_shot = before.map(|before| {
            self::shot(before, args).unwrap_or_else(|_| Shot {
                objects: args.only.then(Vec::new),
                focus: Vec::new(),
                ..shot.clone()
            })
        });

        let renderer = match self.renderer.take() {
            Some(renderer) => renderer,
            None => Renderer::new().map_err(|error| error.to_string())?,
        };
        let mut text = String::new();
        let result = match (&reference, before.zip(old_shot.as_ref())) {
            (Some(reference), _) => {
                let result = renderer.render_comparison(scene, &shot, reference);
                result.map(|(image, found)| {
                    text = found.to_string();
                    image
                })
            }
            (None, Some(before)) => {
                text = changes(scene, before.0).join("\n");
                renderer.render_change(before, (scene, &shot))
            }
            (None, None) => renderer.render(scene, &shot),
        };
        // After an error of the adapter, the next image starts with a new one
        if !matches!(result, Err(RenderError::Gpu(_))) {
            self.renderer = Some(renderer);
        }
        let image = result.map_err(|error| error.to_string())?;
        let png = image.to_png().map_err(|error| error.to_string())?;
        Ok(Reply {
            text,
            image: Some(png),
        })
    }

    fn inspect(&self, args: &InspectArgs) -> Result<Reply, String> {
        let scene = self.history.scene();
        Ok(Reply::text(match args.object.as_deref() {
            None | Some("") => inspect::scene(scene),
            Some(name) => inspect::object(scene, inspect::find(scene, name)?)?,
        }))
    }

    fn manage(&mut self, args: &SessionArgs) -> Result<Reply, String> {
        let path = || args.path.as_deref().ok_or("'path' is missing");
        let name = || args.name.as_deref().ok_or("'name' is missing");
        let steps = args.steps.unwrap_or(1);
        let before = self.history.scene().clone();
        let done = match args.action {
            Action::Status => return Ok(Reply::text(self.status())),
            Action::Save => return self.save(path()?, args.overwrite).map(Reply::text),
            Action::Checkpoint => {
                self.history.set_checkpoint(name()?);
                return Ok(Reply::text(format!("checkpoint '{}' set", name()?)));
            }
            Action::PreviewOn => {
                let preview = self.preview.as_ref().ok_or("there is no window here")?;
                let opened = preview.open(self.history.scene());
                opened.map_err(|error| format!("cannot open the preview window: {error}"))?;
                return Ok(Reply::text("the preview window is open"));
            }
            Action::PreviewOff => {
                if let Some(preview) = &self.preview {
                    preview.close();
                }
                return Ok(Reply::text("the preview window is closed"));
            }
            Action::New => {
                self.history.commit(Scene::new());
                return Ok(Reply::text("the scene is empty now"));
            }
            Action::Open => {
                self.open(path()?)?;
                return Ok(Reply::text(inspect::scene(self.history.scene())));
            }
            Action::Undo => match self.history.undo(steps) {
                0 => return Err("there is nothing to undo".to_owned()),
                done => format!("undid {done}, {} left", self.history.steps().0),
            },
            Action::Redo => match self.history.redo(steps) {
                0 => return Err("there is nothing to redo".to_owned()),
                done => format!("redid {done}, {} left", self.history.steps().1),
            },
            Action::Restore => {
                let name = name()?;
                if !self.history.restore(name) {
                    return Err(no_checkpoint(&self.history, name));
                }
                format!("restored '{name}'")
            }
        };
        let mut lines = vec![done];
        lines.extend(changes(self.history.scene(), &before));
        Ok(Reply::text(lines.join("\n")))
    }

    fn status(&self) -> String {
        let (undo, redo) = self.history.steps();
        let checkpoints: Vec<&str> = self.history.checkpoints().collect();
        let checkpoints = match checkpoints.is_empty() {
            true => "none".to_owned(),
            false => checkpoints.join(", "),
        };
        let window = match &self.preview {
            Some(preview) if preview.is_open() => "\npreview window: open".to_owned(),
            Some(preview) => preview.failure().map_or(String::new(), |error| {
                format!("\npreview window: closed after an error: {error}")
            }),
            None => String::new(),
        };
        let objects = self.history.scene().len();
        let directory = self.files().map(FileAccess::base).unwrap_or_default();
        format!(
            "{objects} objects, {undo} undo steps, {redo} redo steps\n\
             checkpoints: {checkpoints}\n\
             working directory: {directory}{window}"
        )
    }

    fn files(&self) -> Result<&FileAccess, String> {
        let files = self.settings.files.as_ref();
        files.ok_or_else(|| "files are not available here".to_owned())
    }

    fn open(&mut self, path: &str) -> Result<(), String> {
        check_extension(path)?;
        let files = self.files()?;
        let real = files.existing(path).map_err(|error| error.to_string())?;
        let bytes = std::fs::read(&real).map_err(|e| format!("cannot read '{path}': {e}"))?;
        let scene = project::open(&bytes).map_err(|error| format!("'{path}': {error}"))?;
        self.history.commit(scene);
        self.own_files.insert(real);
        Ok(())
    }

    fn save(&mut self, path: &str, overwrite: bool) -> Result<String, String> {
        check_extension(path)?;
        let files = self.files()?;
        let target = files.new_file(path).map_err(|error| error.to_string())?;
        if target.exists() && !overwrite && !self.own_files.contains(&target) {
            return Err(format!(
                "'{path}' already exists and was not opened here, use another name or \
                 overwrite = true"
            ));
        }
        let bytes = project::save(self.history.scene()).map_err(|error| error.to_string())?;
        replace_file(&target, &bytes).map_err(|e| format!("cannot write '{path}': {e}"))?;
        self.own_files.insert(target);
        Ok(format!("saved {path}, {} KB", bytes.len().div_ceil(1024)))
    }
}

fn check_extension(path: &str) -> Result<(), String> {
    let extension = Path::new(path).extension().unwrap_or_default();
    if extension.eq_ignore_ascii_case("clai") {
        return Ok(());
    }
    Err(
        "a project file ends with .clai, other formats are read and written by scripts: \
         import(path), export(path)"
            .to_owned(),
    )
}

/// Never leaves a half-written file behind, even if the program is stopped.
fn replace_file(target: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(directory) = target.parent() {
        std::fs::create_dir_all(directory)?;
    }
    let mut name = target.file_name().unwrap_or_default().to_owned();
    name.push(format!(".{}.tmp", std::process::id()));
    let temporary = target.with_file_name(name);
    let written =
        std::fs::write(&temporary, bytes).and_then(|()| std::fs::rename(&temporary, target));
    if written.is_err() {
        // The first error says more than one from cleaning up
        let _ = std::fs::remove_file(&temporary);
    }
    written
}

/// The scene some steps ago or at a checkpoint.
fn earlier<'a>(history: &'a History, before: &Before) -> Result<&'a Scene, String> {
    let steps = match before {
        Before::Steps(steps) => *steps,
        Before::Text(name) => match (history.checkpoint(name), name.parse()) {
            (Some(scene), _) => return Ok(scene),
            (None, Ok(steps)) => steps,
            (None, Err(_)) => return Err(no_checkpoint(history, name)),
        },
    };
    history
        .earlier(steps)
        .ok_or_else(|| match history.steps().0 {
            0 => "there is no earlier state".to_owned(),
            1 => "only 1 earlier state is known".to_owned(),
            known => format!("only {known} earlier states are known"),
        })
}

fn no_checkpoint(history: &History, name: &str) -> String {
    let names: Vec<&str> = history.checkpoints().collect();
    let all = match names.is_empty() {
        true => "none was set".to_owned(),
        false => format!("there is: {}", names.join(", ")),
    };
    format!("there is no checkpoint '{name}', {all}")
}

/// What to draw of a scene.
fn shot(scene: &Scene, args: &ViewArgs) -> Result<Shot, String> {
    let defaults: &[&str] = match (&args.reference, &args.before) {
        (Some(_), _) => &["front"],
        (None, Some(_)) => &["persp"],
        (None, None) => &["persp", "front", "right", "top"],
    };
    let names: Vec<&str> = match &args.views {
        None => defaults.to_vec(),
        Some(Views::One(name)) => vec![name],
        Some(Views::Several(names)) => names.iter().map(String::as_str).collect(),
    };
    let views: Result<Vec<_>, _> = names.into_iter().map(str::parse).collect();
    let section = args.section.as_deref().map(str::parse).transpose();
    let focus = match args.focus.as_deref() {
        Some(focus) => targets(scene, focus)?,
        None if args.only => return Err("'only' needs 'focus'".to_owned()),
        None => Vec::new(),
    };
    let mut objects = None;
    // Other objects would change the outline
    if args.only || args.reference.is_some() && !focus.is_empty() {
        let below = focus.iter().map(|target| scene.subtree(target.object));
        let below: Result<Vec<_>, _> = below.collect();
        objects = Some(below.map_err(|error| error.to_string())?.concat());
    }
    Ok(Shot {
        views: views.map_err(|error: clai_render::UnknownView| error.to_string())?,
        mode: match args.mode {
            Mode::Clay => clai_render::Mode::Clay,
            Mode::Wire => clai_render::Mode::Wire,
            Mode::Tags => clai_render::Mode::Tags,
            Mode::Normals => clai_render::Mode::Normals,
            Mode::Checker => clai_render::Mode::Checker,
            Mode::Distortion => clai_render::Mode::Distortion,
            Mode::Uv => clai_render::Mode::Uv,
        },
        objects,
        focus,
        section: section.map_err(|error: clai_render::UnknownSection| error.to_string())?,
        size: args.size,
    })
}

/// Reads `crate`, `leg*` or `crate:top | front`.
fn targets(scene: &Scene, focus: &str) -> Result<Vec<Target>, String> {
    let objects = |name: &str| -> Result<Vec<NodeId>, String> {
        if name.contains('*') {
            let found = scene.matching(name);
            let is_empty = found.is_empty();
            return (!is_empty)
                .then_some(found)
                .ok_or_else(|| format!("no object matches '{name}'"));
        }
        inspect::find(scene, name).map(|id| vec![id])
    };
    let whole = |object| Target {
        object,
        selection: None,
    };
    // The name of an object may contain a colon
    let (name, query) = match focus.split_once(':') {
        Some(parts) if scene.find(focus).is_none() => parts,
        _ => return Ok(objects(focus)?.into_iter().map(whole).collect()),
    };
    let parts = objects(name.trim())?.into_iter().map(|object| {
        let selection = inspect::find_part(scene, object, query)?;
        Ok(Target {
            object,
            selection: Some(selection),
        })
    });
    parts.collect()
}
