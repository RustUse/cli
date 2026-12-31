//! Contracts shared by standalone, direct cargo-rustuse and Cargo dispatch.
mod common;

use std::fs;

use common::{ENTRIES, Entry, TempProject};
use serde_json::Value;

#[test]
fn check_gates_selected_errors_while_inspect_and_report_return_the_findings() {
    let project = TempProject::root_with_facade("demo");
    let root = project.path().join("use-demo");
    let source = fs::read(root.join("Cargo.toml")).unwrap();
    for entry in ENTRIES {
        let inspect = entry.json(&root, &["dev", "inspect", "--severity", "error"], 0);
        assert_eq!(inspect["command"], "dev inspect");
        assert_eq!(inspect["status"], "error");
        assert_eq!(inspect["errors"], 1);
        assert_eq!(inspect["issues"][0]["code"], "missing-workspace");
        assert_eq!(inspect["issues"][0]["fixable"], true);
        assert!(inspect.get("passed").is_none());
        let dev = entry.json(&root, &["dev", "check", "--severity", "error"], 1);
        let ci = entry.json(&root, &["ci", "check", "--severity", "error"], 1);
        let report = entry.json(&root, &["dev", "report", "--severity", "error"], 0);
        assert_eq!(dev["command"], "dev check");
        assert_eq!(ci["command"], "ci check");
        assert_eq!(report["command"], "dev report");
        assert_eq!(report["subject"], "facade");
        for check in [&dev, &ci] {
            assert_eq!(check["passed"], false);
            assert_eq!(check["issues"], inspect["issues"]);
            assert_eq!(check["facade"], inspect["root"]);
        }
        for key in [
            "status",
            "overall_status",
            "errors",
            "warnings",
            "manifest_issues",
            "total_manifest_issues",
            "fixable_issues",
            "manual_review_issues",
            "selected_issues",
            "total_issues",
            "root",
        ] {
            assert!(inspect.get(key).is_some(), "{key}");
            for response in [&ci, &dev, &report] {
                assert_eq!(response[key], inspect[key], "{key}");
            }
        }
        let human = entry.run(&root, &["dev", "inspect", "--severity", "error"]);
        let text = String::from_utf8(human.stdout).unwrap();
        assert!(text.contains("error missing-workspace:"));
        assert!(text.contains("[Cargo.toml]"));
        assert!(!text.contains("missing-managed-file"));
    }
    assert_eq!(fs::read(root.join("Cargo.toml")).unwrap(), source);
    assert!(!root.join("deny.toml").exists());
}

#[test]
fn warning_policy_and_empty_selection_match_in_dev_and_ci() {
    let project = TempProject::root_with_facade("demo");
    let root = project.path().join("use-demo");
    for entry in ENTRIES {
        for command in ["dev", "ci"] {
            let mut args = vec![
                command,
                "check",
                "--code",
                "missing-docs-rs-all-features",
                "--bucket",
                "package-shape",
                "--fixable",
                "--kind",
                "facade",
            ];
            for denied in [false, true] {
                if denied {
                    args.push("--deny-warnings");
                }
                let response = entry.json(&root, &args, i32::from(denied));
                assert_eq!(response["warnings"], 1);
                assert_eq!(response["errors"], 0);
                assert_eq!(response["passed"], !denied);
                assert_eq!(response["deny_warnings"], denied);
                assert_eq!(response["status"], "warning");
                assert_eq!(response["overall_status"], "error");
                assert_eq!(response["kind"], "facade");
                assert_eq!(response["issues"].as_array().unwrap().len(), 1);
            }
            args.extend(["--severity", "error"]);
            let empty = entry.json(&root, &args, 0);
            assert_eq!(empty["status"], "ok");
            assert_eq!(empty["passed"], true);
            assert_eq!(empty["selected_issues"], 0);
            assert!(empty["issues"].as_array().unwrap().is_empty());
        }
    }
}

#[test]
fn root_and_dev_menus_require_explicit_commands_in_automation() {
    let project = TempProject::root_with_facade("demo");
    let root = project.path().join("use-demo");
    for entry in ENTRIES {
        for (args, name, required) in [
            (vec![], "rustuse", "a command is required"),
            (vec!["dev"], "dev", "a dev subcommand is required"),
        ] {
            let response = entry.json(&root, &args, 1);
            assert_eq!(response["command"], name);
            assert_eq!(response["status"], "error");
            assert!(response["message"].as_str().unwrap().contains(required));
            for flag in ["--yes", "--non-interactive", "--quiet"] {
                let mut flags = args.clone();
                flags.push(flag);
                let result = entry.run(&root, &flags);
                assert_eq!(result.status.code(), Some(1));
                assert!(result.stdout.is_empty());
                let stderr = String::from_utf8_lossy(&result.stderr);
                assert!(stderr.contains(required) && stderr.contains(flag));
            }
        }
    }
}

#[test]
fn no_implicit_repairs_when_prompts_are_disabled_or_input_is_redirected() {
    for entry in ENTRIES {
        for command in ["fix", "repair"] {
            let project = TempProject::root_with_facade("demo");
            let root = project.path().join("use-demo");
            let original = fs::read(root.join("Cargo.toml")).unwrap();
            for flag in ["--yes", "--non-interactive", "--quiet", "--json"] {
                for args in [
                    vec![flag, "dev", command],
                    vec!["dev", command, "--write", flag],
                ] {
                    let result = entry.run(&root, &args);
                    assert_eq!(result.status.code(), Some(1), "{args:?}");
                    let stderr = String::from_utf8(result.stderr).unwrap();
                    assert!(
                        stderr.contains(flag)
                            && stderr.contains("--group")
                            && stderr.contains("--replace-managed"),
                        "{stderr}"
                    );
                    if flag == "--json" {
                        let data: Value = serde_json::from_slice(&result.stdout).unwrap();
                        assert_eq!(data["command"], format!("dev {command}"));
                        assert_eq!(data["status"], "error");
                    } else {
                        assert!(result.stdout.is_empty());
                    }
                }
            }
            let redirected = entry.run(&root, &["dev", command, "--write"]);
            assert!(!redirected.status.success());
            assert!(String::from_utf8_lossy(&redirected.stderr).contains("interactive terminal"));
            assert_eq!(fs::read(root.join("Cargo.toml")).unwrap(), original);
            assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
        }
    }
}

#[test]
fn equivalent_repairs_keep_the_invoked_name_and_require_explicit_write() {
    for entry in ENTRIES {
        let project = TempProject::root_with_facade("demo");
        let root = project.path().join("use-demo");
        project.write("use-demo/deny.toml", "# preserve\n");
        let source = fs::read(root.join("Cargo.toml")).unwrap();
        let mut previews = Vec::new();
        for command in ["fix", "repair"] {
            let flags = [
                "--yes",
                "dev",
                command,
                "--non-interactive",
                "--code",
                "missing-docs-rs-all-features",
                "--code",
                "missing-docs-rs-all-features",
            ];
            let mut preview = entry.json(&root, &flags, 0);
            assert_eq!(preview["command"], format!("dev {command}"));
            assert_eq!(preview["status"], "dry-run");
            assert_eq!(preview["mode"], "dry-run");
            assert_eq!(preview["issues_selected"], 1);
            assert_eq!(preview["files_changed"], 1);
            assert_eq!(preview["files_written"], 0);
            assert_eq!(preview["changes"][0]["wrote"], false);
            preview["command"] = Value::Null;
            previews.push(preview);
            let human = entry.run(&root, &flags);
            let text = String::from_utf8(human.stdout).unwrap();
            assert!(text.contains(&format!("RustUse dev {command}")));
            assert!(text.contains("status: dry-run"));
            assert!(text.contains("would write: Cargo.toml"));
            let review = entry.json(
                &root,
                &["dev", command, "--code", "invalid-managed-file", "--write"],
                0,
            );
            assert_eq!(review["status"], "review");
            assert_eq!(review["files_written"], 0);
            assert_eq!(review["skipped"][0]["path"], "deny.toml");
        }
        assert_eq!(previews[0], previews[1]);
        assert_eq!(fs::read(root.join("Cargo.toml")).unwrap(), source);
        let write = entry.json(
            &root,
            &[
                "dev",
                "repair",
                "--write",
                "--code",
                "missing-docs-rs-all-features",
            ],
            0,
        );
        assert_eq!(write["command"], "dev repair");
        assert_eq!(write["status"], "fixed");
        assert_eq!(write["files_written"], 1);
        let repeat = entry.json(
            &root,
            &[
                "dev",
                "fix",
                "--write",
                "--code",
                "missing-docs-rs-all-features",
            ],
            0,
        );
        assert_eq!(repeat["command"], "dev fix");
        assert_eq!(repeat["status"], "ok");
        assert_eq!(repeat["files_written"], 0);
        assert_eq!(
            fs::read_to_string(root.join("deny.toml")).unwrap(),
            "# preserve\n"
        );
    }
}

#[test]
fn fleet_flag_is_scoped_to_maintainer_workflows_in_every_position() {
    let project = TempProject::root_with_facade("demo");
    let root = project.path().join("use-demo");
    let source = fs::read(root.join("Cargo.toml")).unwrap();
    for entry in ENTRIES {
        for position in [0, 1, 2, 3] {
            let mut flags = vec!["dev", "report", "."];
            flags.insert(position, "--fleet");
            let fleet = entry.json(project.path(), &flags, 0);
            assert_eq!(fleet["command"], "dev report");
            assert_eq!(fleet["subject"], "fleet");
            assert_eq!(fleet["root"], fleet["fleet"]);
            assert_eq!(fleet["facades"], 1);
            assert_eq!(fleet["selected_issues"], fleet["issues"]);
            for command in ["fix", "repair"] {
                let mut flags = vec!["dev", command, ".", "--all", "--write"];
                flags.insert(position, "--fleet");
                let response = entry.json(&root, &flags, 1);
                assert_eq!(response["command"], format!("dev {command}"));
                assert_eq!(response["status"], "error");
                assert!(
                    response["message"]
                        .as_str()
                        .unwrap()
                        .contains("require --yes")
                );
            }
        }
        for args in [
            vec!["ci", "check"],
            vec!["dev"],
            vec!["init"],
            vec!["catalog", "check"],
        ] {
            let name = args.join(" ");
            let mut args = args;
            args.push("--fleet");
            let failure = entry.json(&root, &args, 1);
            assert_eq!(failure["command"], name);
            assert_eq!(failure["status"], "error");
        }
    }
    assert_eq!(fs::read(root.join("Cargo.toml")).unwrap(), source);
    assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
    assert!(!project.path().join("rustuse-report.md").exists());
}

#[test]
fn runtime_errors_are_one_json_object_and_checks_keep_their_exit_status_in_quiet_mode() {
    let project = TempProject::root_with_facade("demo");
    let root = project.path().join("use-demo");
    for entry in ENTRIES {
        for args in [
            vec!["dev", "check", "absent"],
            vec!["dev", "inspect", "absent"],
            vec!["ci", "check", "absent"],
            vec!["dev", "report", "absent"],
            vec!["dev", "report", "--output", "crates"],
            vec!["dev", "fix", "absent", "--all"],
            vec!["dev", "repair", "absent", "--all"],
        ] {
            let data = entry.json(&root, &args, 1);
            assert_eq!(data["status"], "error");
            assert_eq!(data["command"], args[..2].join(" "));
            assert!(!data["message"].as_str().unwrap().is_empty());
        }
        let quiet = entry.run(&root, &["dev", "check", "--quiet"]);
        assert_eq!(quiet.status.code(), Some(1));
        assert!(quiet.stdout.is_empty());
        let response = entry.json(&root, &["--quiet", "dev", "check"], 1);
        assert_eq!(response["passed"], false);
        assert!(!root.join("absent").exists());
    }
}

#[test]
fn repair_help_and_selector_conflicts_are_identical() {
    let project = TempProject::root_with_facade("demo");
    let root = project.path().join("use-demo");
    for command in ["fix", "repair"] {
        let help = Entry::Rustuse.run(&root, &["dev", command, "--help"]);
        assert!(help.status.success());
        let text = String::from_utf8(help.stdout).unwrap();
        for item in [
            "--group",
            "--code",
            "--replace-managed",
            "managed-files",
            "--write",
            "--all",
            "dry run",
        ] {
            assert!(text.contains(item), "{text}");
        }
        for pair in [
            ["--code", "missing-package"],
            ["--group", "managed-files"],
            ["--replace-managed", "deny.toml"],
        ] {
            let bad = Entry::Rustuse.run(
                &root,
                &["dev", command, "--all", pair[0], pair[1], "--write"],
            );
            assert_eq!(bad.status.code(), Some(2));
            assert!(bad.stdout.is_empty());
        }
    }
    assert_eq!(fs::read_dir(root).unwrap().count(), 2);
}

#[test]
fn previews_distinguish_planned_new_files_from_completed_creations() {
    for entry in ENTRIES {
        for command in ["fix", "repair"] {
            let project = TempProject::root_with_facade("demo");
            let root = project.path().join("use-demo");
            project.write("use-demo/deny.toml", "# keep\n");
            let mut args = vec!["dev", command, "--group", "managed-files"];
            let preview = entry.json(&root, &args, 0);
            assert_eq!(preview["status"], "review");
            assert_eq!(preview["new_files"], preview["files_changed"]);
            assert!(preview["new_files"].as_u64().unwrap() > 0);
            assert_eq!(preview["files_created"], 0);
            assert_eq!(preview["files_written"], 0);
            for change in preview["changes"].as_array().unwrap() {
                assert_eq!(change["new_file"], true);
                assert_eq!(change["created"], false);
                assert_eq!(change["wrote"], false);
            }
            let text = String::from_utf8(entry.run(&root, &args).stdout).unwrap();
            assert!(text.contains("files created: 0"));
            assert!(text.contains("would create: .clippy.toml"));
            assert!(!root.join(".clippy.toml").exists());

            args.push("--write");
            let applied = entry.json(&root, &args, 0);
            assert_eq!(applied["files_created"], preview["new_files"]);
            assert_eq!(applied["files_written"], preview["files_changed"]);
            for change in applied["changes"].as_array().unwrap() {
                assert_eq!(change["created"], true);
                assert_eq!(change["wrote"], true);
            }
            assert!(root.join(".clippy.toml").is_file());
            let repeat = entry.json(&root, &args, 0);
            assert_eq!(repeat["files_created"], 0);
            assert_eq!(repeat["files_written"], 0);
            assert_eq!(
                fs::read_to_string(root.join("deny.toml")).unwrap(),
                "# keep\n"
            );
        }
    }
}

#[test]
fn project_errors_and_greetings_produce_one_json_record() {
    let project = TempProject::new();
    project.write("rustuse.toml", "[broken");
    for entry in ENTRIES {
        for args in [
            vec!["doctor", "absent"],
            vec!["list", "absent"],
            vec!["list"],
            vec!["init", "absent"],
        ] {
            let record = entry.json(project.path(), &args, 1);
            assert_eq!(record["command"], args[0]);
            assert_eq!(record["status"], "error");
            assert!(!record["message"].as_str().unwrap().is_empty());
        }
        let greeting = entry.json(project.path(), &["ferris", "friends"], 0);
        assert_eq!(greeting["command"], "ferris");
        assert_eq!(greeting["status"], "ok");
        assert!(
            greeting["message"]
                .as_str()
                .unwrap()
                .contains("Ferris and Friends")
        );
    }
}

#[test]
fn missing_cargo_is_an_upgrade_error_in_json() {
    let project = TempProject::new();
    let result = common::CliBinary::rustuse()
        .command()
        .current_dir(project.path())
        .env("PATH", project.path())
        .env("CARGO_HOME", project.path())
        .env("CARGO_NET_OFFLINE", "true")
        .args(["upgrade", "--json"])
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1));
    let record: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(record["command"], "upgrade");
    assert_eq!(record["status"], "error");
    assert!(
        record["message"]
            .as_str()
            .unwrap()
            .contains("cargo install")
    );
}
