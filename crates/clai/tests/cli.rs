//! Tests of the finished program.

mod common;

use common::{Directory, write_photo};
use std::path::Path;
use std::process::{Command, Output, Stdio};

const EXAMPLES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples");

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
fn view_refuses_files_it_cannot_show() {
    let directory = Directory::new("view");
    let error = |file: &str| {
        // It would wait for the user if it opened a window
        let output = clai(directory.path(), &["view", file]);
        assert_eq!(output.status.code(), Some(1));
        lines(&output.stderr).join("\n")
    };
    assert!(error("missing.glb").starts_with("error: cannot read 'missing.glb'"));
    std::fs::write(directory.path().join("broken.glb"), "glTF").unwrap();
    assert!(error("broken.glb").starts_with("error: 'broken.glb': "));
    std::fs::write(directory.path().join("broken.clai"), "PK").unwrap();
    assert!(error("broken.clai").starts_with("error: 'broken.clai': "));
    assert_eq!(
        error("model.max"),
        "error: 'model.max' has no supported extension: .glb, .gltf, .obj, .fbx, .usd, .usda, .usdc, .usdz, .dae, .stl, .ply, .3mf, .clai"
    );
}

/// Other systems always have a display.
#[cfg(target_os = "linux")]
#[test]
fn view_needs_a_display() {
    let directory = Directory::new("view-no-display");
    let model = "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";
    std::fs::write(directory.path().join("a.obj"), model).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_clai"));
    command
        .args(["view", "a.obj"])
        .current_dir(directory.path());
    for name in ["DISPLAY", "WAYLAND_DISPLAY", "WAYLAND_SOCKET"] {
        command.env_remove(name);
    }
    let output = command.output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    let message = lines(&output.stderr).join("\n");
    assert!(message.contains("no display"), "{message}");
}

#[test]
fn docs_show_help() {
    let directory = std::env::temp_dir();
    let output = clai(&directory, &["docs", "torus"]);
    assert!(output.status.success());
    assert!(lines(&output.stdout)[0].starts_with("torus(name, {r, tube, "));
    assert_eq!(
        clai(&directory, &["docs", "hyperspace"]).status.code(),
        Some(1)
    );
}

#[test]
fn the_skill_can_be_installed_and_its_scripts_run() {
    let directory = Directory::new("skill");
    let printed = clai(directory.path(), &["skill"]);
    let text = String::from_utf8(printed.stdout).unwrap();
    assert!(text.starts_with("---\nname: clai\ndescription: "));
    for _ in 0..2 {
        let output = clai(directory.path(), &["skill", "--out", "skills"]);
        assert!(output.status.success());
    }
    let installed = directory.path().join("skills/clai/SKILL.md");
    assert_eq!(std::fs::read_to_string(installed).unwrap(), text);

    write_photo(&directory.path().join("photo.png"));
    let blocks = text.split("```lua\n").skip(1);
    let scripts: Vec<&str> = blocks.filter_map(|b| b.split("```").next()).collect();
    assert!(!scripts.is_empty());
    for script in scripts {
        std::fs::write(directory.path().join("skill.luau"), script).unwrap();
        let output = clai(directory.path(), &["run", "skill.luau"]);
        assert!(output.status.success(), "{:?}", lines(&output.stderr));
    }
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
        // Each of them exports its objects, which also looks for faults
        let report = [lines(&output.stdout), errors].concat();
        let is_written = |line: &String| line.starts_with("wrote ");
        assert!(report.iter().any(is_written), "{}", path.display());
        let is_fault = |line: &&String| line.contains("export: ");
        assert_eq!(report.iter().find(is_fault), None, "{}", path.display());
        count += 1;
    }
    assert!(count > 0);
    assert!(directory.path().join("lighthouse.glb").is_file());
}
