//! Provides maintainer workflows for inspecting, reporting on, and repairing
//! RustUse repositories.

use anyhow::Result;
use clap::{Args, Subcommand};

use crate::output::Output;

pub mod check;
pub mod fix;
pub mod inspect;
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
    /// Run checks on one RustUse facade repository.
    Check(check::DevCheckArgs),

    /// Fix supported issues in one RustUse facade repository.
    Fix(fix::DevFixArgs),

    /// Inspect one RustUse facade repository.
    Inspect(inspect::DevInspectArgs),

    /// Create a new RustUse facade repository.
    New(new::DevNewArgs),

    /// Repair supported issues in one RustUse facade repository.
    Repair(repair::DevRepairArgs),

    /// Generate a RustUse development report.
    Report(report::DevReportArgs),

    /// Set up the RustUse maintainer workspace.
    Setup(setup::DevSetupArgs),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct DevCommandContext {
    pub non_interactive: bool,
    pub yes: bool,
}

pub fn run(args: DevArgs, output: Output, non_interactive: bool, yes: bool) -> Result<()> {
    let context = DevCommandContext {
        non_interactive,
        yes,
    };

    match args.command {
        Some(command) => run_command(command, output, context),
        None => interactive::run(output, context),
    }
}

fn run_command(command: DevCommands, output: Output, context: DevCommandContext) -> Result<()> {
    match command {
        DevCommands::Check(args) => check::run(args, output),
        DevCommands::Fix(args) => fix::run(args, output),
        DevCommands::Inspect(args) => inspect::run(args, output),
        DevCommands::New(args) => new::run(args, output),
        DevCommands::Repair(args) => repair::run(args, output),
        DevCommands::Report(args) => report::run(args, output, context),
        DevCommands::Setup(args) => setup::run(args, output),
    }
}
