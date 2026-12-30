//! Adds RustUse crates to a Cargo project.

use anyhow::Result;
use clap::{Args, ValueEnum};

use crate::{
    output::Output,
    rustuse::adoption::{self, AdoptionRequest},
};

use super::{NamedCommandArgs, unavailable};

#[derive(Debug, Args)]
pub struct AddArgs {
    #[command(flatten)]
    pub name: NamedCommandArgs,

    /// Adoption mode. This release supports Cargo dependencies.
    #[arg(long, value_enum, default_value_t = AddMode::Cargo)]
    pub mode: AddMode,

    /// Show the intended adoption without writing changes.
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum AddMode {
    /// Add the published crate as a Cargo dependency.
    Cargo,

    #[value(hide = true)]
    Own,
}

pub fn run(args: AddArgs, output: Output) -> Result<()> {
    if args.mode == AddMode::Own {
        return unavailable::reject("add", unavailable::OWN, output);
    }

    let root = output.result("add", std::env::current_dir().map_err(Into::into))?;

    let result = output.result(
        "add",
        adoption::adopt(AdoptionRequest {
            root: &root,
            name: &args.name.name,
            dry_run: args.dry_run,
        }),
    )?;

    let message = format!(
        "name={}, mode=cargo, dry_run={}",
        result.name, result.dry_run
    );

    output.record("add", result.status(), &message)
}
