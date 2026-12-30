//! Generates shell completion scripts for the `rustuse` command.

use std::io;

use anyhow::Result;
use clap::{Args, Command, CommandFactory};
use clap_complete::{Shell, generate};

use crate::cli::Cli;

const BIN_NAME: &str = "rustuse";

/// Arguments for generating a shell completion script.
#[derive(Clone, Copy, Debug, Args)]
pub(crate) struct CompletionsArgs {
    /// Shell to generate a completion script for.
    #[arg(value_enum)]
    shell: Shell,
}

/// Generates the requested completion script and writes it to standard output.
pub(super) fn run(args: CompletionsArgs) -> Result<()> {
    let mut command = completion_command();
    let mut stdout = io::stdout().lock();

    generate(args.shell, &mut command, BIN_NAME, &mut stdout);

    Ok(())
}

// clap_complete enumerates hidden subcommands too. Project only the visible
// children of the two groups with reserved names, keeping all leaf arguments
// and aliases from the parser.
fn completion_command() -> Command {
    let cli = Cli::command();
    visible_group(BIN_NAME, &cli)
        .version(env!("CARGO_PKG_VERSION"))
        .propagate_version(true)
        .mut_subcommand("dev", |dev| visible_group("dev", &dev))
}

fn visible_group(name: &'static str, group: &Command) -> Command {
    let mut visible = Command::new(name)
        .args(group.get_arguments().cloned())
        .subcommands(
            group
                .get_subcommands()
                .filter(|cmd| !cmd.is_hide_set())
                .cloned(),
        );
    if let Some(about) = group.get_about() {
        visible = visible.about(about.clone());
    }
    visible
}
