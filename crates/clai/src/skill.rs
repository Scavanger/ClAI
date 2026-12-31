//! `clai skill`: the instructions that teach agents how to use ClAI.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Part of the program, so that it always fits its version.
const SKILL: &str = include_str!("../../../skills/clai/SKILL.md");

#[derive(Debug, clap::Args)]
pub struct Options {
    /// Directory with skills in which to install it, for example ~/.claude/skills. Replaces an
    /// older version
    #[arg(long, value_name = "DIR")]
    out: Option<PathBuf>,
}

/// Installs the skill, or prints it if no directory is given.
pub fn run(options: &Options) -> ExitCode {
    let Some(directory) = &options.out else {
        print!("{SKILL}");
        return ExitCode::SUCCESS;
    };
    match install(directory) {
        Ok(path) => {
            println!("wrote {}", path.display());
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("error: cannot write to '{}': {error}", directory.display());
            ExitCode::FAILURE
        }
    }
}

fn install(directory: &Path) -> std::io::Result<PathBuf> {
    let directory = directory.join("clai");
    std::fs::create_dir_all(&directory)?;
    let path = directory.join("SKILL.md");
    std::fs::write(&path, SKILL)?;
    Ok(path)
}
