//! Luau host and the script API used by agents.

mod api;
mod args;
mod call;
pub mod docs;
mod faults;
mod format;
mod host;
pub mod inspect;
mod random;
mod registry;

pub use format::changes;
pub use host::{Report, RunError, Settings, run};

use clai_scene::Scene;
use std::time::Duration;

/// Checks that scripts build objects, have no access to files and can be stopped. Used by
/// `clai doctor`.
pub fn self_check() -> Result<String, String> {
    let run = |scene: &mut Scene, source: &str, settings: &Settings| {
        host::run(scene, "check", source, settings).map_err(|e| e.message)
    };
    let mut scene = Scene::new();
    let isolated = r#"
        for _, name in {"io", "require", "loadstring"} do
            assert(not pcall(function() return _G[name] end), name .. " is available")
        end
        assert(os.execute == nil, "os.execute is available")
        box("check", 1)
    "#;
    run(&mut scene, isolated, &Settings::default())?;
    if scene.find("check").is_none() {
        return Err("Luau: the script has not created its object".to_owned());
    }
    let short = Settings {
        time_limit: Duration::from_millis(20),
        ..Settings::default()
    };
    match run(&mut scene, "while true do end", &short) {
        Err(message) if message.contains("endless loop") => Ok("Luau".to_owned()),
        other => Err(format!("Luau: an endless loop was not stopped: {other:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn self_check_passes() {
        super::self_check().unwrap();
    }

    #[test]
    fn all_examples_run() {
        let directory = std::env::temp_dir().join(format!("clai-examples-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        // A dark box in front of a white wall
        let mut photo = clai_render::Image {
            width: 100,
            height: 150,
            pixels: vec![255; 4 * 100 * 150],
        };
        for (x, y) in (20..130).flat_map(|y| (30..70).map(move |x| (x, y))) {
            photo.pixels[4 * (100 * y + x)..][..3].fill(60);
        }
        std::fs::write(directory.join("photo.png"), photo.to_png().unwrap()).unwrap();
        let settings = Settings {
            files: Some(clai_io::FileAccess::new(&directory, &[]).unwrap()),
            ..Settings::default()
        };
        for func in registry::funcs() {
            let mut scene = Scene::new();
            let result = run(&mut scene, "example", func.example, &settings);
            assert!(result.is_ok(), "{}: {result:?}", docs::signature(func));
            for (id, _) in scene.iter() {
                if let Ok(mesh) = scene.mesh(id) {
                    mesh.validate().unwrap();
                }
            }
        }
        for topic in registry::TOPICS {
            let result = run(&mut Scene::new(), "example", topic.example, &settings);
            let report = result.unwrap_or_else(|error| panic!("{}: {error:?}", topic.name));
            assert!(report.warnings.is_empty(), "{}: {report:?}", topic.name);
        }
        assert!(directory.join("models/crate.obj").is_file());
        std::fs::remove_dir_all(&directory).unwrap();
    }

    /// Run with `UPDATE_DOCS=1` to write the file.
    #[test]
    fn reference_is_up_to_date() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../Doc/api.md");
        let current = docs::markdown();
        if std::env::var_os("UPDATE_DOCS").is_some() {
            std::fs::write(path, &current).unwrap();
        }
        let saved = std::fs::read_to_string(path).unwrap_or_default();
        assert!(
            saved == current,
            "Doc/api.md is outdated, run: UPDATE_DOCS=1 cargo test -p clai-script"
        );
    }
}
