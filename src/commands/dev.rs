//! Provides maintainer workflows for inspecting, reporting on, and repairing
//! RustUse repositories.

use anyhow::Result;
use clap::{Args, Subcommand};

use crate::output::Output;

use super::{Interaction, diagnostics, unavailable};

pub mod interactive;
pub mod repair;
pub mod report;

#[derive(Debug, Args)]
pub struct DevArgs {
    #[command(subcommand)]
    pub command: Option<DevCommands>,
}

#[derive(Debug, Subcommand)]
pub enum DevCommands {
    /// Validate a facade or fleet. Fail on selected errors or denied warnings.
    Check(diagnostics::CheckArgs),

    /// Preview facade or fleet repairs. Write only for one facade. Equivalent to dev repair.
    Fix(repair::DevRepairArgs),

    /// Show facade or fleet findings without failing on diagnostic errors.
    Inspect(diagnostics::InspectArgs),

    #[command(hide = true, about = unavailable::NEW)]
    New(unavailable::ReservedArgs),

    /// Preview facade or fleet repairs. Write only for one facade. Equivalent to dev fix.
    Repair(repair::DevRepairArgs),

    /// Generate a RustUse development report.
    Report(report::DevReportArgs),

    #[command(hide = true, about = unavailable::SETUP)]
    Setup(unavailable::ReservedArgs),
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
        DevCommands::New(_) => unavailable::reject(name, unavailable::NEW, output),
        DevCommands::Report(args) => {
            let complete = output.result(name, report::run(args, output))?;
            anyhow::ensure!(complete, "fleet report is incomplete");
            Ok(())
        },
        DevCommands::Setup(_) => unavailable::reject(name, unavailable::SETUP, output),
    }
}
