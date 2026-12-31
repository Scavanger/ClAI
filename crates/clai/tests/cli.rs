//! Tests of the finished program.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const EXAMPLES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples");

/// An empty directory that is removed at the end of the test.
struct Directory(PathBuf);

impl Directory {
    fn new(name: &str) -> Self {
        let name = format!("clai-{name}-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn clai(directory: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_clai"))
        .args(args)
        .current_dir(directory)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn lines(bytes: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(bytes);
    text.lines().map(str::to_owned).collect()
}

#[test]
fn run_builds_and_exports() {
    let directory = Directory::new("run");
    let script = r#"
        print("hello")
        box("crate", {1, 0.6, 0.6})
        export("models/crate.glb")
    "#;
    std::fs::write(directory.path().join("crate.luau"), script).unwrap();
    let output = clai(directory.path(), &["run", "crate.luau"]);
    assert!(output.status.success());
    assert_eq!(
        lines(&output.stdout),
        ["hello", "+ crate 8v 6f, closed", "wrote models/crate.glb"]
    );
    assert!(directory.path().join("models/crate.glb").is_file());
}

#[test]
fn run_reports_errors() {
    let directory = Directory::new("errors");
    let write = |name: &str, text: &str| {
        std::fs::write(directory.path().join(name), text).unwrap();
    };
    write("wrong.luau", "print('first')\nbox('a', {sise = 1})");
    write("endless.luau", "while true do end");
    let error = |args: &[&str]| {
        let output = clai(directory.path(), args);
        assert_eq!(output.status.code(), Some(1));
        (lines(&output.stdout), lines(&output.stderr).join("\n"))
    };
    let (printed, message) = error(&["run", "wrong.luau"]);
    assert_eq!(printed, ["first"]);
    assert_eq!(
        message,
        "error: wrong.luau:2: box: unknown option 'sise', did you mean 'size'?"
    );
    let (_, message) = error(&["run", "endless.luau", "--time-limit", "0.1"]);
    assert!(message.contains("stopped after 0.1 s"), "{message}");
    let (_, message) = error(&["run", "missing.luau"]);
    assert!(message.starts_with("error: cannot read 'missing.luau'"));
}

#[test]
fn allow_adds_a_directory() {
    let (work, other) = (Directory::new("work"), Directory::new("other"));
    let target = other.path().join("a.obj").display().to_string();
    let script = format!("box('a', 1) export([[{target}]])");
    std::fs::write(work.path().join("a.luau"), script).unwrap();
    assert!(!clai(work.path(), &["run", "a.luau"]).status.success());
    let allowed = other.path().display().to_string();
    let output = clai(work.path(), &["run", "a.luau", "--allow", &allowed]);
    assert!(output.status.success(), "{:?}", lines(&output.stderr));
    assert!(other.path().join("a.obj").is_file());
}

#[test]
fn docs_show_help() {
    let directory = std::env::temp_dir();
    let output = clai(&directory, &["docs", "torus"]);
    assert!(output.status.success());
    assert!(lines(&output.stdout)[0].starts_with("torus(name, {r, tube, "));
    assert_eq!(
        clai(&directory, &["docs", "nothing"]).status.code(),
        Some(1)
    );
}

#[test]
fn examples_run() {
    let directory = Directory::new("examples");
    let mut count = 0;
    for entry in std::fs::read_dir(EXAMPLES).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|extension| extension != "luau") {
            continue;
        }
        let output = clai(directory.path(), &["run", path.to_str().unwrap()]);
        let errors = lines(&output.stderr);
        assert!(output.status.success(), "{}: {errors:?}", path.display());
        count += 1;
    }
    assert!(count > 0);
    assert!(directory.path().join("lighthouse.glb").is_file());
}
