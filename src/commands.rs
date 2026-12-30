//! Defines the public RustUse command surface and routes parsed commands to
//! their command adapters.

use std::io::{self, IsTerminal};

use anyhow::{Result, bail};
use clap::{ArgAction, Args, Subcommand};

use crate::rustuse::diagnostics::IssueFilter;
use crate::rustuse::facade::codes::{FacadeIssueBucket, FacadeIssueCode};
use crate::rustuse::facade::issue::FacadeIssueSeverity;
use crate::{cli::Cli, output::Output};

pub mod add;
pub mod catalog;
pub mod check;
pub mod ci;
pub mod completions;
pub mod dev;
mod diagnostics;
pub mod diff;
pub mod docs;
pub mod doctor;
pub mod ferris;
pub mod info;
pub mod init;
pub mod interactive;
pub mod list;
pub mod outdated;
pub mod remove;
pub mod search;
pub mod update;
pub mod upgrade;

/// Top-level commands accepted by the `rustuse` executable.
#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Add a RustUse crate as a Cargo dependency.
    Add(add::AddArgs),

    /// Discover, inspect, generate, search, and validate the RustUse catalog.
    Catalog(catalog::CatalogArgs),

    /// Check a Cargo project and its optional RustUse tracking state.
    Check(check::CheckArgs),

    /// Run stable, non-interactive RustUse validation for CI systems.
    Ci(ci::CiArgs),

    /// Generate a shell completion script for `rustuse`.
    Completions(completions::CompletionsArgs),

    /// Run RustUse repository maintenance and development workflows.
    Dev(dev::DevArgs),

    /// Compare RustUse crate versions or a facade against its catalog definition.
    Diff(diff::DiffArgs),

    /// Print URLs for RustUse website, API, or workspace documentation.
    Docs(docs::DocsArgs),

    /// Diagnose RustUse CLI, Cargo, and project configuration problems.
    Doctor(doctor::DoctorArgs),

    /// Print a friendly greeting from Ferris.
    #[command(visible_alias = "🦀")]
    Ferris(ferris::FerrisArgs),

    /// Show catalog metadata for a RustUse crate or primitive.
    Info(info::InfoArgs),

    /// Initialize optional RustUse project tracking with `rustuse.toml`.
    Init(init::InitArgs),

    /// Show the current project's optional `rustuse.toml` tracking state.
    List(list::ListArgs),

    /// Find outdated RustUse crate and primitive dependencies.
    Outdated(outdated::OutdatedArgs),

    /// Remove a RustUse crate from a Cargo project.
    Remove(remove::RemoveArgs),

    /// Search the RustUse catalog for crates and primitives.
    Search(search::SearchArgs),

    /// Update RustUse Cargo dependencies to their latest compatible versions.
    Update(update::UpdateArgs),

    /// Upgrade the installed RustUse CLI to the latest available release.
    Upgrade(upgrade::UpgradeArgs),
}

/// Shared positional argument containing a named RustUse item.
#[derive(Clone, Debug, Args)]
pub struct NamedCommandArgs {
    /// RustUse crate, primitive, facade, or package name.
    #[arg(value_name = "NAME")]
    pub name: String,
}

#[derive(Clone, Debug, Default, Args)]
pub(crate) struct DiagnosticFilterArgs {
    /// Restrict diagnostics to one or more stable issue codes.
    #[arg(long = "code", value_name = "CODE", action = ArgAction::Append)]
    codes: Vec<FacadeIssueCode>,

    /// Restrict diagnostics to one or more issue buckets.
    #[arg(long = "bucket", value_name = "BUCKET", action = ArgAction::Append)]
    buckets: Vec<FacadeIssueBucket>,

    /// Minimum diagnostic severity to include.
    #[arg(long = "severity", value_name = "SEVERITY")]
    minimum_severity: Option<FacadeIssueSeverity>,

    /// Include only issues eligible for automatic repair with --all.
    #[arg(long)]
    fixable: bool,
}

impl DiagnosticFilterArgs {
    pub(crate) fn issue_filter(&self) -> IssueFilter {
        IssueFilter {
            codes: self.codes.iter().copied().collect(),
            buckets: self.buckets.iter().copied().collect(),
            minimum_severity: self.minimum_severity,
            fixable_only: self.fixable,
        }
    }
}

/// All guided input, including repair selectors, follows the same policy.
/// Dialoguer reads stdin and draws its prompts on stderr.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Interaction {
    Terminal,
    Disabled(&'static str),
}

impl Interaction {
    fn resolve(non_interactive: bool, yes: bool, output: Output, terminal: bool) -> Self {
        if non_interactive {
            Self::Disabled("with `--non-interactive`")
        } else if yes {
            Self::Disabled("with `--yes`")
        } else if output.is_json() {
            Self::Disabled("with `--json`")
        } else if output.is_quiet() {
            Self::Disabled("with `--quiet`")
        } else if !terminal {
            Self::Disabled("outside an interactive terminal")
        } else {
            Self::Terminal
        }
    }

    fn require(self, command: &str, input: &str, guidance: &str) -> Result<()> {
        if let Self::Disabled(reason) = self {
            bail!("{input} is required {reason}. {guidance} for `{command}`");
        }
        Ok(())
    }
}

/// Routes parsed CLI arguments to a command or the guided interactive menu.
pub fn run(cli: Cli) -> Result<()> {
    let output = Output::new(cli.json, cli.quiet, cli.verbose);
    let interaction = Interaction::resolve(
        cli.non_interactive,
        cli.yes,
        output,
        io::stdin().is_terminal() && io::stderr().is_terminal() && io::stdout().is_terminal(),
    );

    // Clap allows the global flag in any position. Reject unsupported
    // combinations before a menu, an inspection or a mutation can start.
    if cli.fleet
        && !matches!(
            &cli.command,
            Some(Commands::Dev(dev::DevArgs {
                command: Some(dev::DevCommands::Report(_)),
            }))
        )
    {
        let name = match &cli.command {
            Some(Commands::Dev(args)) => {
                args.command.as_ref().map_or("dev", dev::DevCommands::name)
            },
            Some(Commands::Ci(_)) => "ci check",
            _ => "rustuse",
        };
        return output.result(
            name,
            Err(anyhow::anyhow!(
                "`--fleet` is supported only by `rustuse dev report`"
            )),
        );
    }
    match cli.command {
        Some(command) => run_command(command, output, interaction),
        None => interactive::run(output, interaction),
    }
}

/// Dispatches a selected top-level command to its command adapter.
fn run_command(command: Commands, output: Output, interaction: Interaction) -> Result<()> {
    match command {
        Commands::Add(args) => add::run(args, output),
        Commands::Catalog(args) => catalog::run(args, output),
        Commands::Check(args) => check::run(args, output),
        Commands::Ci(args) => ci::run(args, output),
        Commands::Completions(args) => completions::run(args),
        Commands::Dev(args) => dev::run(args, output, interaction),
        Commands::Diff(args) => diff::run(args, output),
        Commands::Docs(args) => docs::run(args, output),
        Commands::Doctor(args) => doctor::run(args, output),
        Commands::Ferris(args) => ferris::run(args, output),
        Commands::Info(args) => info::run(args, output),
        Commands::Init(args) => init::run(args, output),
        Commands::List(args) => list::run(args, output),
        Commands::Outdated(args) => outdated::run(args, output),
        Commands::Remove(args) => remove::run(args, output),
        Commands::Search(args) => search::run(args, output),
        Commands::Update(args) => update::run(args, output),
        Commands::Upgrade(args) => upgrade::run(args, output),
    }
}
