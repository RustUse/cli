//! Reserved names must never claim a successful operation or inspect a target.
mod common;

use std::fs;

use common::{CliBinary, ENTRIES, TempProject, run_help, run_success};
use serde_json::Value;

const RESERVED: [&str; 7] = [
    "check",
    "diff",
    "outdated",
    "remove",
    "update",
    "dev new",
    "dev setup",
];

fn assert_unavailable(record: &Value, command: &str) {
    assert_eq!(record["command"], command);
    assert_eq!(record["status"], "error");
    assert_eq!(record["code"], "not-implemented");
    let Some(message) = record["message"].as_str() else {
        panic!("missing failure message in {record}")
    };
    assert!(
        message.contains(command) && message.contains("not implemented"),
        "{message}"
    );
    for field in ["errors", "warnings", "issues", "passed"] {
        assert!(record.get(field).is_none() && !message.contains(&format!("{field}:")));
    }
}

#[test]
fn reserved_commands_fail_without_inspecting_or_mutating_the_target() {
    let project = TempProject::new();
    project.write("Cargo.toml", "broken [manifest");
    project.write("rustuse.toml", "# keep\n");
    let root = project.path();
    for entry in ENTRIES {
        for command in RESERVED {
            let mut args: Vec<_> = command.split_whitespace().collect();
            let result = entry.run(root, &args);
            assert_eq!(result.status.code(), Some(1), "{command}: {result:?}");
            assert!(result.stdout.is_empty());
            let error = String::from_utf8(result.stderr).unwrap();
            assert!(
                error.contains(command) && error.contains("not implemented"),
                "{error}"
            );
            assert!(!error.contains("errors:") && !error.contains("warnings:"));

            let mut fleet = args.clone();
            fleet.push("--fleet");
            let rejected = entry.json(root, &fleet, 1);
            assert_eq!(rejected["command"], command);
            assert!(rejected["message"].as_str().unwrap().contains("--fleet"));

            args.extend(["missing path", "--non-interactive", "--yes", "--quiet"]);
            assert_unavailable(&entry.json(root, &args, 1), command);
            let mut flags = vec!["--json"];
            flags.extend(command.split_whitespace());
            flags.push(".");
            let result = entry.run(root, &flags);
            assert_eq!(result.status.code(), Some(1));
            assert_unavailable(&serde_json::from_slice(&result.stdout).unwrap(), command);
        }
    }
    assert_eq!(fs::read_dir(root).unwrap().count(), 2);
    assert_eq!(
        fs::read(root.join("Cargo.toml")).unwrap(),
        b"broken [manifest"
    );
    assert_eq!(fs::read(root.join("rustuse.toml")).unwrap(), b"# keep\n");
}

#[test]
fn own_mode_cannot_fall_back_to_cargo_or_claim_a_preview() {
    let project = TempProject::new();
    for entry in ENTRIES {
        for name in ["use-geometry", "unknown-entry"] {
            let mut args = vec!["add", name, "--mode", "own"];
            for dry_run in [false, true] {
                if dry_run {
                    args.push("--dry-run");
                }
                let result = entry.json(project.path(), &args, 1);
                assert_unavailable(&result, "add");
                assert!(result["message"].as_str().unwrap().contains("--mode own"));
            }
        }
        let plan = entry.json(
            project.path(),
            &["add", "use-geometry", "--mode", "cargo", "--dry-run"],
            0,
        );
        assert_eq!(plan["status"], "dry-run");
    }
    assert_eq!(fs::read_dir(project.path()).unwrap().count(), 0);
}

#[test]
fn public_help_lists_only_available_commands_and_direct_help_explains_reservations() {
    let bin = CliBinary::rustuse();
    let root = run_help(&bin, &[]);
    let dev = run_help(&bin, &["dev"]);
    for command in RESERVED {
        let args: Vec<_> = command.split_whitespace().collect();
        let parent = if args.len() == 1 { &root } else { &dev };
        assert!(
            !parent
                .lines()
                .any(|line| line.split_whitespace().next() == args.last().copied()),
            "{command}"
        );
        assert!(
            run_help(&bin, &args).contains("not implemented"),
            "{command}"
        );
    }
    for name in ["check", "inspect", "fix", "repair", "report"] {
        assert!(
            dev.lines()
                .any(|line| line.split_whitespace().next() == Some(name))
        );
    }
    let add = run_help(&bin, &["add"]);
    assert!(add.contains("cargo") && !add.contains("own:") && !add.contains("Copy the source"));
}

#[test]
fn completions_offer_supported_checks_without_reserved_commands() {
    let bin = CliBinary::rustuse();
    let powershell = run_success(&bin, &["completions", "powershell"]);
    for name in [
        "check",
        "diff",
        "outdated",
        "remove",
        "update",
        "dev;new",
        "dev;setup",
    ] {
        assert!(!powershell.contains(&format!("'rustuse;{name}'")), "{name}");
    }
    for name in [
        "dev;check",
        "ci;check",
        "catalog;check",
        "dev;repair",
        "add",
        "upgrade",
    ] {
        assert!(powershell.contains(&format!("'rustuse;{name}'")), "{name}");
    }
    assert!(powershell.contains("--replace-managed") && powershell.contains("--non-interactive"));
    let bash = run_success(&bin, &["completions", "bash"]);
    assert!(
        !bash.contains("rustuse__subcmd__outdated")
            && !bash.contains("rustuse__subcmd__dev__subcmd__setup")
    );
    assert!(bash.contains("rustuse__subcmd__dev__subcmd__check"));
    assert!(!bash.contains("cargo own"));
}
