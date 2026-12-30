//! CLI adapter for repairing one RustUse facade repository.

use std::io::IsTerminal;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::{ArgAction, Args};
use dialoguer::{MultiSelect, theme::ColorfulTheme};

use crate::{
    output::Output,
    rustuse::facade::codes::FacadeIssueCode,
    rustuse::facade::fix::{
        self as repair_engine, FacadeFixGroup, FacadeFixOptions, FacadeFixTarget, FixMode,
        ManagedFileName,
    },
};

const REPAIR_CHOICES: &[RepairChoice] = &[
    RepairChoice {
        group: FacadeFixGroup::FacadeWiring,
        label: "Facade wiring",
        description: "optional child dependencies and facade features",
    },
    RepairChoice {
        group: FacadeFixGroup::WorkspaceShape,
        label: "Workspace shape",
        description: "members, resolver, shared metadata, and lints",
    },
    RepairChoice {
        group: FacadeFixGroup::WorkspaceDependencies,
        label: "Workspace dependencies",
        description: "child dependency versions and paths",
    },
    RepairChoice {
        group: FacadeFixGroup::PackageMetadata,
        label: "Package metadata",
        description: "inherited fields, documentation, and package lints",
    },
];

#[derive(Clone, Copy, Debug)]
struct RepairChoice {
    group: FacadeFixGroup,
    label: &'static str,
    description: &'static str,
}

impl RepairChoice {
    fn display(self) -> String {
        format!("{} — {}", self.label, self.description)
    }
}

#[derive(Debug)]
enum RepairSelection {
    All,
    Targets(Vec<FacadeFixTarget>),
}

/// Repair supported issues in one RustUse facade repository.
#[derive(Debug, Args)]
pub struct DevRepairArgs {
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
    ///
    /// May be supplied multiple times.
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

impl DevRepairArgs {
    /// Creates a dry-run repair request for the guided maintainer menu.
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

pub fn run(args: DevRepairArgs, output: Output) -> Result<()> {
    let selection = resolve_selection(&args)?;

    run_with_selection(&args.path, selection, args.write, output)
}

fn run_with_selection(
    path: &Path,
    selection: RepairSelection,
    write: bool,
    output: Output,
) -> Result<()> {
    let mode = if write {
        FixMode::Write
    } else {
        FixMode::DryRun
    };

    let options = match selection {
        RepairSelection::All => FacadeFixOptions::new(mode),
        RepairSelection::Targets(targets) => targets
            .into_iter()
            .fold(FacadeFixOptions::new(mode), |options, target| {
                options.with_target(target)
            }),
    };

    repair_engine::run(path, options, output)?;

    Ok(())
}

fn resolve_selection(args: &DevRepairArgs) -> Result<RepairSelection> {
    if args.all {
        return Ok(RepairSelection::All);
    }

    let targets = explicit_targets(args);

    if !targets.is_empty() {
        return Ok(RepairSelection::Targets(targets));
    }

    select_targets_interactively().map(RepairSelection::Targets)
}

fn explicit_targets(args: &DevRepairArgs) -> Vec<FacadeFixTarget> {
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

    deduplicate_targets(&targets)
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
            "`rustuse dev repair` requires an interactive terminal when no selectors are supplied. \
             Use `--all`, `--code`, `--group`, or `--replace-managed`"
        );
    }

    let labels = REPAIR_CHOICES
        .iter()
        .copied()
        .map(RepairChoice::display)
        .collect::<Vec<_>>();

    let selected = MultiSelect::with_theme(&ColorfulTheme::default())
        .with_prompt("Select the repair groups to apply")
        .items(&labels)
        .interact()
        .context("failed to read facade repair selections")?;

    if selected.is_empty() {
        bail!("no facade repair groups were selected");
    }

    selected
        .into_iter()
        .map(|index| {
            let choice = REPAIR_CHOICES
                .get(index)
                .context("interactive facade repair selection was out of bounds")?;

            Ok(FacadeFixTarget::Group(choice.group))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{DevRepairArgs, RepairSelection, deduplicate_targets, resolve_selection};
    use crate::rustuse::facade::fix::{FacadeFixGroup, FacadeFixTarget};

    #[test]
    fn interactive_arguments_default_to_a_dry_run() {
        let args = DevRepairArgs::interactive(PathBuf::from("."));

        assert_eq!(args.path, PathBuf::from("."));
        assert!(!args.all);
        assert!(args.codes.is_empty());
        assert!(args.groups.is_empty());
        assert!(!args.write);
    }

    #[test]
    fn all_resolves_to_an_explicit_all_selection() {
        let args = DevRepairArgs {
            path: PathBuf::from("."),
            all: true,
            codes: Vec::new(),
            groups: Vec::new(),
            replace_managed: Vec::new(),
            write: false,
        };

        assert!(matches!(resolve_selection(&args), Ok(RepairSelection::All)));
    }

    #[test]
    fn duplicate_targets_are_removed_in_first_seen_order() {
        let target = FacadeFixTarget::Group(FacadeFixGroup::WorkspaceShape);
        let targets = deduplicate_targets(&[target, target]);

        assert_eq!(targets, [target]);
    }
}
