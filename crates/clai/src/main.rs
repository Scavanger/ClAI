//! Command line entry point of ClAI.

mod doctor;
mod run;
mod server;
mod session;
mod skill;
mod tools;
mod view;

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
    /// Run a Luau script that builds and exports models
    Run(run::Options),
    /// Serve an AI agent over the Model Context Protocol
    Mcp(server::Options),
    /// Show a model or project in a window, and again whenever the file changes
    View(view::Options),
    /// Print or install the skill that teaches agents how to use ClAI
    Skill(skill::Options),
    /// Show help for script functions
    Docs {
        /// A function or topic, all if missing
        topic: Option<String>,
    },
    /// Check that all bundled libraries and the graphics adapter work
    Doctor,
}

fn main() -> ExitCode {
    match Cli::parse().command {
        Command::Run(options) => run::run(&options),
        Command::Mcp(options) => server::run(&options),
        Command::View(options) => view::run(&options),
        Command::Skill(options) => skill::run(&options),
        Command::Docs { topic } => docs(topic.as_deref().unwrap_or_default()),
        Command::Doctor => doctor::run(),
    }
}

fn docs(topic: &str) -> ExitCode {
    match clai_script::docs::lookup(topic) {
        Ok(text) => {
            print!("{text}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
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
