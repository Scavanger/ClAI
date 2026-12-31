//! Command line entry point of ClAI.

use clap::Parser;

/// Headless polygon mesh modeller for AI agents.
#[derive(Debug, Parser)]
#[command(name = "clai", version, arg_required_else_help = true)]
struct Cli {}

fn main() {
    Cli::parse();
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
