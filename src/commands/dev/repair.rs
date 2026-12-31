//! CLI adapter for repairing one RustUse facade repository.

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use clap::{ArgAction, Args};
use dialoguer::{MultiSelect, theme::ColorfulTheme};

use crate::{
    commands::Interaction,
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
    RepairChoice {
        group: FacadeFixGroup::ManagedFiles,
        label: "Managed files",
        description: "create missing templates and preserve existing files",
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
        format!("{} ({}) — {}", self.label, self.group, self.description)
    }
}

/// Preview repairs across a fleet or repair a single facade.
#[derive(Debug, Args)]
pub struct DevRepairArgs {
    #[arg(from_global)]
    fleet: bool,
    #[arg(from_global)]
    yes: bool,
    /// Exact use-* name in fleet mode. Repeat for a narrower scope.
    #[arg(long = "repo", value_name = "NAME", requires = "fleet")]
    repos: Vec<String>,
    /// Include local Git status and selected repair destinations in a fleet preview.
    #[arg(long, requires = "fleet", conflicts_with = "write")]
    qualify: bool,

    /// Compare against a saved qualified JSON preview. Implies --qualify.
    #[arg(
        long,
        requires = "fleet",
        conflicts_with = "write",
        value_name = "FILE"
    )]
    baseline: Option<PathBuf>,

    /// Path to a facade repository or fleet root.
    #[arg(default_value = ".", value_name = "PATH")]
    pub path: PathBuf,

    /// Select all supported repairs. Preserve existing managed files.
    #[arg(long, conflicts_with_all = ["codes", "groups", "replace_managed"])]
    pub all: bool,

    /// Restrict repairs to a stable issue code.
    ///
    /// Repeat for multiple codes. Without selectors, an interactive
    /// terminal can prompt for groups. Automation requires a selector.
    #[arg(
        long = "code",
        value_name = "CODE",
        action = ArgAction::Append
    )]
    pub codes: Vec<FacadeIssueCode>,

    /// Restrict repairs to a repair group.
    ///
    /// Repeat for multiple groups. Groups are facade-wiring, workspace-shape,
    /// workspace-dependencies, package-metadata and managed-files.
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

    /// Write the selected plan. Fleet automation requires --yes and an explicit selector.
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
            fleet: false,
            yes: false,
            repos: Vec::new(),
            qualify: false,
            baseline: None,
            all: false,
            codes: Vec::new(),
            groups: Vec::new(),
            replace_managed: Vec::new(),
            write: false,
        }
    }
}

pub(super) fn run(
    command: &'static str,
    args: DevRepairArgs,
    output: Output,
    interaction: Interaction,
) -> Result<()> {
    let interaction = if args.fleet && std::env::var_os("CI").is_some() {
        Interaction::Disabled("in CI")
    } else {
        interaction
    };
    if args.fleet && args.write && !args.yes && interaction != Interaction::Terminal {
        return output.result(
            command,
            Err(anyhow::anyhow!(
                "unauthorized: unattended fleet writes require --yes"
            )),
        );
    }
    if args.fleet && !args.replace_managed.is_empty() {
        return output.result(
            command,
            Err(anyhow::anyhow!("--replace-managed requires one facade")),
        );
    }
    let options = output.result(
        command,
        resolve_options(&args, command, interaction, select_targets_interactively),
    )?;
    if args.fleet {
        return crate::rustuse::fleet::run(
            command,
            &args.path,
            &Default::default(),
            None,
            Some(crate::rustuse::fleet::execution::Request {
                names: &args.repos,
                options: &options,
                yes: args.yes,
                qualify: args.qualify || args.baseline.is_some(),
                baseline: args.baseline.as_deref(),
            }),
            output,
        );
    }
    let result = output.result(command, repair_engine::run(&args.path, options))?;
    result.render(command, output)
}

fn resolve_options(
    args: &DevRepairArgs,
    command: &str,
    interaction: Interaction,
    prompt: impl FnOnce(FixMode) -> Result<Vec<FacadeFixTarget>>,
) -> Result<FacadeFixOptions> {
    let mode = if args.write {
        FixMode::Write
    } else {
        FixMode::DryRun
    };
    let mut options = FacadeFixOptions::new(mode);
    // The engine interprets an empty target list as all repairs. Only
    // explicit --all may reach it with that representation.
    if args.all {
        return Ok(options);
    }
    for target in args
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
    {
        options = options.with_target(target);
    }
    if options.targets.is_empty() {
        interaction.require(
            command,
            "a repair selector",
            if args.fleet {
                "Use --all, --code or --group"
            } else {
                "Use --all, --code, --group or --replace-managed"
            },
        )?;
        for target in prompt(mode)? {
            options = options.with_target(target);
        }
    }
    if options.targets.is_empty() {
        bail!("no facade repair groups were selected");
    }
    Ok(options)
}

fn select_targets_interactively(mode: FixMode) -> Result<Vec<FacadeFixTarget>> {
    let labels = REPAIR_CHOICES
        .iter()
        .copied()
        .map(RepairChoice::display)
        .collect::<Vec<_>>();

    let selected = MultiSelect::with_theme(&ColorfulTheme::default())
        .with_prompt(match mode {
            FixMode::DryRun => "Select repair groups to preview",
            FixMode::Write => "Select repair groups to write",
        })
        .items(&labels)
        .interact()
        .context("failed to read facade repair selections")?;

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

    use super::{DevRepairArgs, FixMode, Interaction, REPAIR_CHOICES, resolve_options};
    use crate::rustuse::facade::fix::{FacadeFixGroup, FacadeFixTarget};

    fn unexpected_prompt(_: FixMode) -> anyhow::Result<Vec<FacadeFixTarget>> {
        panic!("repair selection must not prompt")
    }

    #[test]
    fn interactive_arguments_default_to_a_dry_run() {
        let args = DevRepairArgs::interactive(PathBuf::from("."));

        assert_eq!(args.path, PathBuf::from("."));
        assert!(!args.all);
        assert!(args.codes.is_empty());
        assert!(args.groups.is_empty());
        assert!(args.replace_managed.is_empty());
        assert!(!args.write);
    }

    #[test]
    fn all_resolves_to_an_explicit_all_selection() {
        let args = DevRepairArgs {
            path: PathBuf::from("."),
            fleet: false,
            yes: false,
            repos: Vec::new(),
            qualify: false,
            baseline: None,
            all: true,
            codes: Vec::new(),
            groups: Vec::new(),
            replace_managed: Vec::new(),
            write: false,
        };

        let options = resolve_options(
            &args,
            "dev repair",
            Interaction::Terminal,
            unexpected_prompt,
        )
        .unwrap();
        assert!(options.targets.is_empty());
        assert!(!options.mode.writes_files());
    }

    #[test]
    fn duplicate_targets_are_removed_in_first_seen_order() {
        let mut args = DevRepairArgs::interactive(".".into());
        args.groups = vec![
            FacadeFixGroup::WorkspaceShape,
            FacadeFixGroup::ManagedFiles,
            FacadeFixGroup::WorkspaceShape,
        ];
        let options =
            resolve_options(&args, "dev fix", Interaction::Terminal, unexpected_prompt).unwrap();
        assert_eq!(
            options.targets,
            [
                FacadeFixTarget::Group(FacadeFixGroup::WorkspaceShape),
                FacadeFixTarget::Group(FacadeFixGroup::ManagedFiles)
            ]
        );
    }

    #[test]
    fn all_interactive_groups_can_be_selected_by_name() {
        assert_eq!(REPAIR_CHOICES.len(), 5);
        for choice in REPAIR_CHOICES {
            assert_eq!(
                choice.group.as_str().parse::<FacadeFixGroup>(),
                Ok(choice.group)
            );
            assert!(choice.display().contains(choice.group.as_str()));
        }
    }

    #[test]
    fn empty_interactive_selection_never_becomes_all_repairs() {
        for write in [false, true] {
            let mut args = DevRepairArgs::interactive(".".into());
            args.write = write;
            let error = resolve_options(&args, "dev fix", Interaction::Terminal, |mode| {
                assert_eq!(mode.writes_files(), write);
                Ok(Vec::new())
            })
            .unwrap_err();
            assert!(error.to_string().contains("no facade repair groups"));
        }
    }

    #[test]
    fn automation_never_falls_back_to_a_prompt_or_an_empty_target_list() {
        for command in ["dev fix", "dev repair"] {
            let mut args = DevRepairArgs::interactive(".".into());
            for write in [false, true] {
                args.write = write;
                for (non_interactive, yes, json, quiet, terminal) in [
                    (true, false, false, false, true),
                    (false, true, false, false, true),
                    (false, false, true, false, true),
                    (false, false, false, true, true),
                    (false, false, false, false, false),
                ] {
                    let mode = Interaction::resolve(
                        non_interactive,
                        yes,
                        crate::output::Output::new(json, quiet, false),
                        terminal,
                    );
                    assert!(resolve_options(&args, command, mode, unexpected_prompt).is_err());
                }
            }
        }
    }
}
