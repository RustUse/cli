//! Provides maintainer workflows for inspecting, reporting on, and repairing
//! RustUse repositories.

use anyhow::Result;
use clap::{Args, Subcommand};

use crate::output::Output;

use super::{Interaction, diagnostics};

pub mod interactive;
pub mod new;
pub mod repair;
pub mod report;
pub mod setup;

#[derive(Debug, Args)]
pub struct DevArgs {
    #[command(subcommand)]
    pub command: Option<DevCommands>,
}

#[derive(Debug, Subcommand)]
pub enum DevCommands {
    /// Validate a facade. Fail on selected errors or denied warnings.
    Check(diagnostics::CheckArgs),

    /// Preview or write selected facade repairs. Equivalent to dev repair.
    Fix(repair::DevRepairArgs),

    /// Show facade findings without failing on diagnostic errors.
    Inspect(diagnostics::InspectArgs),

    /// Create a new RustUse facade repository.
    New(new::DevNewArgs),

    /// Preview or write selected facade repairs. Equivalent to dev fix.
    Repair(repair::DevRepairArgs),

    /// Generate a RustUse development report.
    Report(report::DevReportArgs),

    /// Set up the RustUse maintainer workspace.
    Setup(setup::DevSetupArgs),
}

impl DevCommands {
    pub(crate) const fn name(&self) -> &'static str {
        match self {
            Self::Check(_) => "dev check",
            Self::Fix(_) => "dev fix",
            Self::Inspect(_) => "dev inspect",
            Self::New(_) => "dev new",
            Self::Repair(_) => "dev repair",
            Self::Report(_) => "dev report",
            Self::Setup(_) => "dev setup",
        }
    }
}

pub(crate) fn run(args: DevArgs, output: Output, interaction: Interaction) -> Result<()> {
    let command = match args.command {
        Some(command) => command,
        None => {
            output.result(
                "dev",
                interaction.require("rustuse dev", "a dev subcommand", "See --help"),
            )?;
            let Some(command) = interactive::prompt_command()? else {
                return Ok(());
            };
            command
        },
    };

    let name = command.name();
    match command {
        DevCommands::Check(args) => diagnostics::check(name, args, output),
        DevCommands::Fix(args) | DevCommands::Repair(args) => {
            repair::run(name, args, output, interaction)
        },
        DevCommands::Inspect(args) => diagnostics::inspect(name, args, output),
        DevCommands::New(args) => new::run(args, output),
        DevCommands::Report(args) => output.result(name, report::run(args, output)),
        DevCommands::Setup(args) => setup::run(args, output),
    }
}
