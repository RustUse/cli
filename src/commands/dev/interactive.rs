//! Guided maintainer menu shown when `rustuse dev` runs without a subcommand.
//!
//! This layer collects missing inputs and delegates to dev command
//! implementations.

use std::path::PathBuf;

use anyhow::Result;
use dialoguer::{Confirm, Input, Select, theme::ColorfulTheme};

use super::{
    DevCommands, new::DevNewArgs, repair::DevRepairArgs, report::DevReportArgs, setup::DevSetupArgs,
};
use crate::commands::{
    DiagnosticFilterArgs,
    diagnostics::{CheckArgs, CheckKind, InspectArgs},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DevMenuAction {
    Check,
    Fix,
    Inspect,
    Repair,
    Report,
    Setup,
    New,
    Exit,
}

impl DevMenuAction {
    const ALL: [Self; 8] = [
        Self::Check,
        Self::Fix,
        Self::Inspect,
        Self::Repair,
        Self::Report,
        Self::Setup,
        Self::New,
        Self::Exit,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::Check => "Check a RustUse facade",
            Self::Fix => "Preview facade fixes (dev fix)",
            Self::Inspect => "Inspect a RustUse facade",
            Self::Repair => "Preview facade repairs (dev repair)",
            Self::Report => "Generate a RustUse development report",
            Self::Setup => "Set up a RustUse development workspace",
            Self::New => "Create a new RustUse facade repository",
            Self::Exit => "Exit",
        }
    }
}

/// Collect arguments only. The same dispatch and safeguards apply to
/// explicit invocations and the menu. A guided repair is always a preview.
pub(super) fn prompt_command() -> Result<Option<DevCommands>> {
    let actions = DevMenuAction::ALL;
    let labels = actions.map(DevMenuAction::label);
    let selected = prompt_select("What RustUse dev task do you want to run?", &labels, 0)?;

    let command = match actions[selected] {
        DevMenuAction::Check => DevCommands::Check(CheckArgs {
            target: InspectArgs::new(prompt_path("Path to check", ".")?),
            kind: CheckKind::Auto,
            deny_warnings: prompt_confirm("Fail when warnings are found?", false)?,
        }),
        DevMenuAction::Fix => {
            DevCommands::Fix(DevRepairArgs::interactive(prompt_path("Path to fix", ".")?))
        },
        DevMenuAction::Inspect => {
            DevCommands::Inspect(InspectArgs::new(prompt_path("Path to inspect", ".")?))
        },
        DevMenuAction::Repair => DevCommands::Repair(DevRepairArgs::interactive(prompt_path(
            "Path to repair",
            ".",
        )?)),
        DevMenuAction::Report => DevCommands::Report(DevReportArgs {
            path: prompt_path("Path to report", ".")?,
            output: None,
            fleet: prompt_confirm("Generate a fleet report?", false)?,
            filter: DiagnosticFilterArgs::default(),
        }),
        DevMenuAction::Setup => DevCommands::Setup(DevSetupArgs {
            path: prompt_path("Path to RustUse development workspace", ".")?,
        }),
        DevMenuAction::New => DevCommands::New(DevNewArgs {
            path: prompt_path("Path for new facade repository", ".")?,
        }),
        DevMenuAction::Exit => return Ok(None),
    };
    Ok(Some(command))
}

fn prompt_path(prompt: &str, default: &str) -> Result<PathBuf> {
    let value = Input::<String>::with_theme(&ColorfulTheme::default())
        .with_prompt(prompt)
        .default(default.to_owned())
        .interact_text()?;

    Ok(PathBuf::from(value))
}

fn prompt_confirm(prompt: &str, default: bool) -> Result<bool> {
    Ok(Confirm::with_theme(&ColorfulTheme::default())
        .with_prompt(prompt)
        .default(default)
        .interact()?)
}

fn prompt_select(prompt: &str, items: &[&str], default: usize) -> Result<usize> {
    Ok(Select::with_theme(&ColorfulTheme::default())
        .with_prompt(prompt)
        .items(items)
        .default(default)
        .interact()?)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::DevMenuAction;
    use crate::{commands::Interaction, output::Output};

    fn validate_interactive_mode(
        non_interactive: bool,
        yes: bool,
        json: bool,
        terminal: bool,
    ) -> anyhow::Result<()> {
        Interaction::resolve(
            non_interactive,
            yes,
            Output::new(json, false, false),
            terminal,
        )
        .require("rustuse dev", "a dev subcommand", "See --help")
    }

    #[test]
    fn dev_menu_labels_are_non_empty_and_unique() {
        let labels = DevMenuAction::ALL.map(DevMenuAction::label);

        assert_labels_are_valid(&labels);
    }

    #[test]
    fn dev_menu_exposes_all_current_dev_commands() {
        assert_eq!(
            DevMenuAction::ALL,
            [
                DevMenuAction::Check,
                DevMenuAction::Fix,
                DevMenuAction::Inspect,
                DevMenuAction::Repair,
                DevMenuAction::Report,
                DevMenuAction::Setup,
                DevMenuAction::New,
                DevMenuAction::Exit,
            ]
        );
    }

    #[test]
    fn navigation_actions_are_last() {
        assert_eq!(
            DevMenuAction::ALL.last().copied(),
            Some(DevMenuAction::Exit)
        );
    }

    #[test]
    fn interactive_mode_accepts_a_terminal_session() {
        assert!(validate_interactive_mode(false, false, false, true).is_ok());
    }

    #[test]
    fn interactive_mode_rejects_non_interactive_execution() {
        assert!(validate_interactive_mode(true, false, false, true).is_err());
    }

    #[test]
    fn interactive_mode_rejects_yes_without_a_subcommand() {
        assert!(validate_interactive_mode(false, true, false, true).is_err());
    }

    #[test]
    fn interactive_mode_rejects_json_without_a_subcommand() {
        assert!(validate_interactive_mode(false, false, true, true).is_err());
    }

    #[test]
    fn interactive_mode_rejects_non_terminal_input() {
        assert!(validate_interactive_mode(false, false, false, false).is_err());
    }

    fn assert_labels_are_valid(labels: &[&str]) {
        assert!(labels.iter().all(|label| !label.trim().is_empty()));

        let unique: HashSet<_> = labels.iter().copied().collect();

        assert_eq!(unique.len(), labels.len());
    }
}
