//! Provides stable, non-interactive RustUse validation commands for CI systems.

use anyhow::Result;
use clap::{Args, Subcommand};

use crate::output::Output;

use super::diagnostics::{self, CheckArgs};

#[derive(Debug, Args)]
pub struct CiArgs {
    #[command(subcommand)]
    pub command: CiCommand,
}

#[derive(Debug, Subcommand)]
pub enum CiCommand {
    /// Check a RustUse facade repository for rule violations.
    Check(CheckArgs),
}

pub fn run(args: CiArgs, output: Output) -> Result<()> {
    match args.command {
        CiCommand::Check(args) => diagnostics::check("ci check", args, output),
    }
}
