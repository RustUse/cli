//! CLI adapter for repairing one RustUse facade repository.

use std::io::IsTerminal;
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use clap::{ArgAction, Args};
use dialoguer::{MultiSelect, theme::ColorfulTheme};

use crate::{
    output::Output,
    rustuse::facade::codes::FacadeIssueCode,
    rustuse::facade::fix::{
        self, FacadeFixGroup, FacadeFixOptions, FacadeFixTarget, FixMode, ManagedFileName,
    },
};

const FIX_CHOICES: &[FixChoice] = &[
    FixChoice {
        group: FacadeFixGroup::FacadeWiring,
        label: "Facade wiring",
        description: "optional child dependencies and facade features",
    },
    FixChoice {
        group: FacadeFixGroup::WorkspaceShape,
        label: "Workspace shape",
        description: "members, resolver, shared metadata, and lints",
    },
    FixChoice {
        group: FacadeFixGroup::WorkspaceDependencies,
        label: "Workspace dependencies",
        description: "child dependency versions and paths",
    },
    FixChoice {
        group: FacadeFixGroup::PackageMetadata,
        label: "Package metadata",
        description: "inherited fields, documentation, and package lints",
    },
];

#[derive(Clone, Copy, Debug)]
struct FixChoice {
    group: FacadeFixGroup,
    label: &'static str,
    description: &'static str,
}

impl FixChoice {
    fn display(self) -> String {
        format!("{} — {}", self.label, self.description)
    }
}

/// Repair supported issues in one RustUse facade repository.
#[derive(Debug, Args)]
pub struct DevFixArgs {
    /// Path to the facade repository.
    #[arg(default_value = ".")]
    pub path: PathBuf,

    /// Select all supported repairs. Preserve existing managed files.
    #[arg(long, conflicts_with_all = ["codes", "groups", "replace_managed"])]
    pub all: bool,

    /// Restrict repairs to a stable issue code.
    ///
    /// May be supplied multiple times. When no selectors are supplied, an
    /// interactive repair-group selector is shown.
    #[arg(
        long = "code",
        value_name = "CODE",
        action = ArgAction::Append
    )]
    pub codes: Vec<FacadeIssueCode>,

    /// Restrict repairs to a repair group.
    #[arg(
        long = "group",
        value_name = "GROUP",
        action = ArgAction::Append
    )]
    pub groups: Vec<FacadeFixGroup>,

    /// Select an existing managed file for complete replacement by its template.
    /// Use its exact repository-relative name. Repeat for more files. Preview unless --write is set.
    #[arg(long, value_name = "FILE", action = ArgAction::Append)]
    pub(crate) replace_managed: Vec<ManagedFileName>,

    /// Write the planned repairs.
    ///
    /// Without this flag, the command performs a dry run.
    #[arg(long)]
    pub write: bool,
}

impl DevFixArgs {
    /// Creates a dry-run fix request for the guided maintainer menu.
    pub(crate) fn interactive(path: PathBuf) -> Self {
        Self {
            path,
            all: false,
            codes: Vec::new(),
            groups: Vec::new(),
            replace_managed: Vec::new(),
            write: false,
        }
    }
}

pub fn run(args: DevFixArgs, output: Output) -> Result<()> {
    let targets = resolve_targets(&args)?;

    run_with_targets(&args.path, targets, args.write, output)
}

pub(crate) fn run_with_targets(
    path: &std::path::Path,
    targets: Vec<FacadeFixTarget>,
    write: bool,
    output: Output,
) -> Result<()> {
    let mode = if write {
        FixMode::Write
    } else {
        FixMode::DryRun
    };

    let options = targets
        .into_iter()
        .fold(FacadeFixOptions::new(mode), |options, target| {
            options.with_target(target)
        });

    fix::run(path, options, output)?;

    Ok(())
}

fn resolve_targets(args: &DevFixArgs) -> Result<Vec<FacadeFixTarget>> {
    if args.all {
        return Ok(Vec::new());
    }

    if !args.codes.is_empty() || !args.groups.is_empty() || !args.replace_managed.is_empty() {
        let targets = args
            .codes
            .iter()
            .copied()
            .map(FacadeFixTarget::Issue)
            .chain(args.groups.iter().copied().map(FacadeFixTarget::Group))
            .chain(
                args.replace_managed
                    .iter()
                    .copied()
                    .map(FacadeFixTarget::ReplaceManaged),
            )
            .collect::<Vec<_>>();

        return Ok(deduplicate_targets(&targets));
    }

    select_targets_interactively()
}

fn deduplicate_targets(targets: &[FacadeFixTarget]) -> Vec<FacadeFixTarget> {
    let mut unique = Vec::with_capacity(targets.len());

    for &target in targets {
        if !unique.contains(&target) {
            unique.push(target);
        }
    }

    unique
}

pub(crate) fn select_targets_interactively() -> Result<Vec<FacadeFixTarget>> {
    if !std::io::stdin().is_terminal() {
        bail!(
            "`rustuse dev fix` requires an interactive terminal when no selectors are supplied. \
             Use `--all`, `--code`, `--group`, or `--replace-managed`"
        );
    }

    let labels = FIX_CHOICES
        .iter()
        .copied()
        .map(FixChoice::display)
        .collect::<Vec<_>>();

    let selected = MultiSelect::with_theme(&ColorfulTheme::default())
        .with_prompt("Select the rules to fix")
        .items(&labels)
        .interact()
        .context("failed to read facade fix selections")?;

    if selected.is_empty() {
        bail!("no facade fix rules were selected");
    }

    selected
        .into_iter()
        .map(|index| {
            let choice = FIX_CHOICES
                .get(index)
                .context("interactive facade fix selection was out of bounds")?;

            Ok(FacadeFixTarget::Group(choice.group))
        })
        .collect()
}
