use clap::Parser;

use crate::commands::Commands;

/// RustUse command-line adoption and maintenance helper.
///
/// `rustuse` helps find, inspect, adopt, validate, and maintain RustUse crates.
///
/// `rustuse.toml` is optional for Cargo adoption. Use `rustuse init` to opt into
/// managed tracking.
///
/// Use `rustuse dev inspect` and `rustuse dev report` for maintainer workflows.
/// Use `rustuse ci check` as the stable automation entry point for CI systems.
///
/// Run `rustuse` without a subcommand to open the guided interactive menu.
#[derive(Debug, Parser)]
#[command(name = "rustuse", version, propagate_version = true)]
pub(crate) struct Cli {
    #[arg(
        short = 'v',
        long,
        global = true,
        help = "Show additional execution details."
    )]
    pub verbose: bool,

    #[arg(
        short = 'q',
        long,
        global = true,
        conflicts_with = "verbose",
        help = "Only print essential output."
    )]
    pub quiet: bool,

    #[arg(long, global = true, help = "Emit machine-readable JSON output.")]
    pub json: bool,

    #[arg(
        long,
        global = true,
        help = "Skip prompts. Supply required commands and repair selectors."
    )]
    pub yes: bool,

    #[arg(
        long,
        global = true,
        help = "Disable prompts and fail when required input has no default."
    )]
    pub non_interactive: bool,

    #[arg(
        long,
        global = true,
        help = "Use a fleet directory for dev inspect, check, report, fix or repair (preview only)."
    )]
    pub fleet: bool,

    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::Cli;

    #[test]
    fn cli_configuration_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn cli_has_expected_about_text() {
        let command = Cli::command();
        let about = command.get_about().map(ToString::to_string);

        assert_eq!(
            about.as_deref(),
            Some("RustUse command-line adoption and maintenance helper")
        );
    }

    #[test]
    fn cli_has_global_fleet_option() {
        let command = Cli::command();

        let fleet = command
            .get_arguments()
            .find(|argument| argument.get_id() == "fleet")
            .expect("expected the global --fleet option");

        assert_eq!(fleet.get_long(), Some("fleet"));
        assert!(fleet.is_global_set());
    }

    #[test]
    fn cli_recognizes_supported_and_reserved_top_level_commands() {
        let command = Cli::command();
        let commands: Vec<_> = command
            .get_subcommands()
            .map(|command| command.get_name())
            .collect();

        assert_eq!(
            commands,
            [
                "add",
                "catalog",
                "check",
                "ci",
                "completions",
                "dev",
                "diff",
                "docs",
                "doctor",
                "ferris",
                "info",
                "init",
                "list",
                "outdated",
                "remove",
                "search",
                "update",
                "upgrade",
            ]
        );
    }
}

#[cfg(test)]
mod readme_tests {
    use std::collections::BTreeSet;

    use clap::{Command, CommandFactory};

    use super::Cli;
    use crate::rustuse::catalog;

    const README: &str = include_str!("../README.md");

    fn collect_commands(group: &Command, prefix: &str, commands: &mut BTreeSet<String>) {
        for cmd in group.get_subcommands().filter(|cmd| !cmd.is_hide_set()) {
            let name = format!("{prefix} {}", cmd.get_name());
            if cmd.has_subcommands() {
                collect_commands(cmd, &name, commands);
            } else {
                commands.insert(name);
            }
        }
    }

    #[test]
    fn readme_command_surface_matches_public_commands() {
        let mut public = BTreeSet::new();
        collect_commands(&Cli::command(), "rustuse", &mut public);
        let reference = README
            .split_once("## Command surface")
            .unwrap()
            .1
            .split_once("## Global flags")
            .unwrap()
            .0;
        let documented: BTreeSet<_> = reference
            .lines()
            .filter(|line| line.starts_with("rustuse "))
            .map(|line| {
                line.split_whitespace()
                    .take_while(|word| !word.starts_with(['[', '<', '-']))
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect();
        assert_eq!(documented, public);
    }

    #[test]
    fn readme_examples_parse_and_use_known_catalog_entries() {
        // Check syntax and availability without executing any documented writes.
        let cli = Cli::command();
        for line in README
            .lines()
            .filter_map(|line| {
                line.strip_prefix("rustuse ")
                    .or_else(|| line.strip_prefix("cargo rustuse "))
            })
            .filter(|line| !line.contains(['[', '<']))
        {
            let args = std::iter::once("rustuse").chain(line.split_whitespace());
            let parsed = cli
                .clone()
                .try_get_matches_from(args)
                .unwrap_or_else(|error| panic!("{line}: {error}"));
            let (mut cmd, mut matches) = (&cli, &parsed);
            while let Some((name, child)) = matches.subcommand() {
                cmd = cmd.find_subcommand(name).unwrap();
                assert!(!cmd.is_hide_set(), "unavailable example: {line}");
                matches = child;
            }
            match cmd.get_name() {
                "search" => {
                    let query = matches.get_one::<String>("query").unwrap();
                    assert!(!catalog::search(query).is_empty(), "{line}");
                },
                "info" | "docs" | "add" => {
                    if let Some(name) = matches.get_one::<String>("name") {
                        assert!(catalog::find_by_name(name).is_some(), "{line}");
                    }
                    if cmd.get_name() == "add" {
                        assert_eq!(matches.get_raw("mode").unwrap().next().unwrap(), "cargo");
                    }
                },
                _ => {},
            }
        }
    }
}
