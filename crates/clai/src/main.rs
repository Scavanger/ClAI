//! Command line entry point of ClAI.

mod doctor;
mod server;

use clap::{Parser, Subcommand};
use std::process::ExitCode;

/// Headless polygon mesh modeller for AI agents.
#[derive(Debug, Parser)]
#[command(name = "clai", version, arg_required_else_help = true)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Check that all bundled libraries and the graphics adapter work
    Doctor,
}

fn main() -> ExitCode {
    match Cli::parse().command {
        Command::Doctor => doctor::run(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn command_line_definition_is_valid() {
        Cli::command().debug_assert();
    }
}
