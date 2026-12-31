//! `clai run`: runs one script in an empty scene.

use clai_io::FileAccess;
use clai_scene::Scene;
use clai_script::Settings;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

#[derive(Debug, clap::Args)]
pub struct Options {
    /// The script, or - to read it from the standard input
    script: PathBuf,
    #[command(flatten)]
    limits: Limits,
}

/// What scripts may do.
#[derive(Debug, clap::Args)]
pub struct Limits {
    /// Another directory scripts may use besides the working directory
    #[arg(long, value_name = "DIR")]
    allow: Vec<PathBuf>,
    /// Seconds after which a script is stopped
    #[arg(long, value_name = "SECONDS", default_value_t = 30.0, value_parser = seconds)]
    time_limit: f64,
}

impl Limits {
    pub fn settings(&self, directory: &Path) -> Result<Settings, String> {
        let files = FileAccess::new(directory, &self.allow)
            .map_err(|error| format!("cannot open an allowed directory: {error}"))?;
        Ok(Settings {
            time_limit: Duration::from_secs_f64(self.time_limit),
            files: Some(files),
            ..Settings::default()
        })
    }
}

fn seconds(text: &str) -> Result<f64, String> {
    let seconds: f64 = text.parse().map_err(|_| "not a number".to_owned())?;
    let is_valid = seconds > 0.0 && Duration::try_from_secs_f64(seconds).is_ok();
    is_valid
        .then_some(seconds)
        .ok_or_else(|| "must be larger than zero".to_owned())
}

/// Prints the result, or the error to the error output.
pub fn run(options: &Options) -> ExitCode {
    match execute(options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn execute(options: &Options) -> Result<(), String> {
    let (name, source) = load(&options.script)?;
    let settings = options.limits.settings(Path::new("."))?;
    match clai_script::run(&mut Scene::new(), &name, &source, &settings) {
        Ok(report) => {
            let text = report.to_string();
            if !text.is_empty() {
                println!("{text}");
            }
            Ok(())
        }
        Err(error) => {
            for line in error.log {
                println!("{line}");
            }
            Err(error.message)
        }
    }
}

/// Name and text of the script.
fn load(path: &Path) -> Result<(String, String), String> {
    let shown = path.display();
    if path == Path::new("-") {
        let mut source = String::new();
        std::io::stdin()
            .read_to_string(&mut source)
            .map_err(|error| format!("cannot read the script: {error}"))?;
        return Ok(("script".to_owned(), source));
    }
    let source =
        std::fs::read_to_string(path).map_err(|error| format!("cannot read '{shown}': {error}"))?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    Ok((name.into_owned(), source))
}
