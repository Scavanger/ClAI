//! `clai view`: shows a file in a window and follows its changes.

use clai_io::{Format, IoError, Layout, project};
use clai_render::preview;
use clai_scene::Scene;
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, SystemTime};

/// Time between two looks at the files.
const INTERVAL: Duration = Duration::from_millis(200);

#[derive(Debug, clap::Args)]
pub struct Options {
    /// A model, such as a .glb or .obj file, or a project (.clai)
    file: PathBuf,
}

/// Returns when the user closes the window.
pub fn run(options: &Options) -> ExitCode {
    match view(&options.file) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn view(path: &Path) -> Result<(), String> {
    let mut source = Source::new(path);
    let scene = source.load()?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let window = preview::Options {
        title: format!("ClAI - {name}"),
        takes_focus: true,
    };
    preview::run(&window, |preview| {
        preview.open(&scene)?;
        while preview.is_open() {
            std::thread::sleep(INTERVAL);
            match source.reload() {
                None => {}
                Some(Ok(scene)) => preview.show(&scene),
                Some(Err(message)) => preview.report(&message),
            }
        }
        Ok(())
    })
}

/// Time of the last change and size of a file. `None` if there is no such file.
type Stamp = Option<(SystemTime, u64)>;

fn stamp(path: &Path) -> Stamp {
    let data = std::fs::metadata(path).ok()?;
    Some((data.modified().ok()?, data.len()))
}

/// A file on the disk that other programs may change.
struct Source {
    path: PathBuf,
    /// This file and those it refers to, as they were when they were read.
    files: Vec<(PathBuf, Stamp)>,
    /// How the files were at the last look.
    last: Vec<Stamp>,
}

impl Source {
    fn new(path: &Path) -> Self {
        Self {
            path: path.to_owned(),
            files: Vec::new(),
            last: Vec::new(),
        }
    }

    fn load(&mut self) -> Result<Scene, String> {
        let Self { path, files, .. } = self;
        let shown = path.display();
        let extension = path.extension().unwrap_or_default();
        let format = match extension.eq_ignore_ascii_case("clai") {
            true => None,
            false => Some(Format::of(path).map_err(|error| format!("{error}, .clai"))?),
        };
        files.clear();
        let mut read = |path: &Path| {
            // Taken first, so that a change while reading is noticed
            files.push((path.to_owned(), stamp(path)));
            let bytes = std::fs::read(path);
            bytes.map_err(|error| format!("cannot read '{}': {error}", path.display()))
        };
        let bytes = read(path)?;
        let Some(format) = format else {
            return project::open(&bytes).map_err(|error| format!("'{shown}': {error}"));
        };
        let mut read_other = |other: &str| {
            // Others could lead to a server, which would be contacted without a question
            let is_absolute = |part| matches!(part, Component::Prefix(_) | Component::RootDir);
            if Path::new(other).components().any(is_absolute) {
                let message = format!("the path '{other}' is not relative to the file");
                return Err(IoError::new(message));
            }
            read(&path.with_file_name(other)).map_err(IoError::new)
        };
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let mut scene = Scene::new();
        let imported = clai_io::import(
            &mut scene,
            format,
            Layout::default(),
            &name,
            &bytes,
            &mut read_other,
        )
        .map_err(|error| format!("'{shown}': {error}"))?;
        for warning in imported.warnings {
            eprintln!("{shown}: {warning}");
        }
        Ok(scene)
    }

    /// Loads the model again if a file has changed. Waits until nobody writes to it any more.
    fn reload(&mut self) -> Option<Result<Scene, String>> {
        let now: Vec<Stamp> = self.files.iter().map(|(path, _)| stamp(path)).collect();
        let has_changed = self.files.iter().map(|(_, read)| read).ne(&now);
        let is_settled = self.last == now;
        self.last = now;
        (has_changed && is_settled).then(|| self.load())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const TRIANGLE: &str = "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";

    fn names(scene: &Scene) -> Vec<&str> {
        scene.iter().map(|(_, node)| node.name()).collect()
    }

    /// An empty directory for one test.
    fn directory(name: &str) -> PathBuf {
        let name = format!("clai-view-{name}-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn changes_are_loaded_when_they_are_complete() {
        let directory = directory("changes");
        let path = directory.join("model.obj");
        fs::write(&path, format!("o first\n{TRIANGLE}")).unwrap();
        let mut source = Source::new(&path);
        assert_eq!(names(&source.load().unwrap()), ["first"]);
        assert!(source.reload().is_none());
        assert!(source.reload().is_none());

        fs::write(&path, "o sec").unwrap();
        assert!(source.reload().is_none());
        fs::write(&path, format!("o second\n{TRIANGLE}")).unwrap();
        // It has changed again since the last look
        assert!(source.reload().is_none());
        let scene = source.reload().unwrap().unwrap();
        assert_eq!(names(&scene), ["second"]);
        assert!(source.reload().is_none());

        fs::remove_file(&path).unwrap();
        assert!(source.reload().is_none());
        let error = source.reload().unwrap().unwrap_err();
        assert!(error.starts_with("cannot read '"), "{error}");
        // It is reported once
        assert!(source.reload().is_none());
        assert!(source.reload().is_none());

        fs::write(&path, format!("o third\n{TRIANGLE}")).unwrap();
        assert!(source.reload().is_none());
        assert_eq!(names(&source.reload().unwrap().unwrap()), ["third"]);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn files_next_to_the_model_belong_to_it() {
        let directory = directory("neighbours");
        let mut scene = Scene::new();
        clai_io::import(
            &mut scene,
            Format::Obj,
            Layout::default(),
            "part",
            TRIANGLE.as_bytes(),
            &mut |_| unreachable!(),
        )
        .unwrap();
        let objects = scene.children(None);
        let files = clai_io::export(
            &scene,
            &objects,
            Format::Gltf,
            Layout::default(),
            "model.gltf",
        )
        .unwrap()
        .files;
        assert_eq!(files.len(), 2);
        for file in &files {
            fs::write(directory.join(&file.name), &file.bytes).unwrap();
        }
        let mut source = Source::new(&directory.join("model.gltf"));
        assert_eq!(source.load().unwrap().len(), scene.len());
        source.reload();

        let data = directory.join(&files[1].name);
        fs::remove_file(&data).unwrap();
        assert!(source.reload().is_none());
        assert!(source.reload().unwrap().is_err());
        fs::write(&data, &files[1].bytes).unwrap();
        source.reload();
        assert!(source.reload().unwrap().is_ok());

        let text = String::from_utf8(files[0].bytes.clone()).unwrap();
        let elsewhere = text.replace(&files[1].name, "/elsewhere.bin");
        assert_ne!(text, elsewhere);
        fs::write(directory.join("model.gltf"), elsewhere).unwrap();
        let error = source.load().unwrap_err();
        assert!(error.contains("not relative"), "{error}");
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn projects_are_loaded() {
        let directory = directory("projects");
        let mut scene = Scene::new();
        scene.add("group", None).unwrap();
        let path = directory.join("a.CLAI");
        fs::write(&path, project::save(&scene).unwrap()).unwrap();
        assert_eq!(names(&Source::new(&path).load().unwrap()), ["group"]);
        fs::remove_dir_all(directory).unwrap();
    }
}
