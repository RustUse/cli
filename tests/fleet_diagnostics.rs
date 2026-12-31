mod common;
use common::{ENTRIES, Entry, TempProject};

#[test]
fn mixed_inventory_is_ordered_and_consistent_across_commands() {
    let project = TempProject::complete_facade();
    project.create_dir("use-empty");
    project.create_dir("docs");
    project.create_dir("other/use-ignored");
    project.write("use-bad/Cargo.toml", "[package");
    project.write("use-old/Cargo.toml", "[workspace]\nmembers=['crates/*']");
    project.write(
        "use-old/crates/use-old/Cargo.toml",
        "[package]\nname='use-old'\nversion='0.1.0'",
    );
    let root = project.path();
    for entry in ENTRIES {
        let inspect = entry.json(root, &["--fleet", "dev", "inspect"], 0);
        assert_eq!(inspect["facades"], 4);
        assert_eq!(inspect["present_repositories"], 5);
        assert_eq!(inspect["facades_missing_git"], 3);
        assert_eq!(inspect["manifests"], 5);
        assert_eq!(inspect["child_crates"], 1);
        assert_eq!(inspect["migration_candidates"], 1);
        assert_eq!(inspect["complete"], true);
        let rows = inspect["results"].as_array().unwrap();
        for (row, (name, kind)) in rows.iter().zip([
            ("use-bad", "invalid"),
            ("use-empty", "incomplete"),
            ("use-old", "legacy-virtual"),
            ("use-quant", "root-package"),
        ]) {
            assert_eq!(row["name"], name);
            assert_eq!(row["architecture"], kind);
            assert_eq!(
                row["selected_issues"],
                row["issues"].as_array().unwrap().len()
            );
        }
        let check = entry.json(root, &["dev", "--fleet", "check"], 1);
        assert_eq!(check["passed"], false);
        assert_eq!(inspect["results"], check["results"]);
        let report = entry.json(root, &["dev", "report", "--fleet"], 0);
        let fix = entry.json(root, &["dev", "fix", "--all", "--fleet"], 0);
        for response in [&check, &report, &fix] {
            for key in [
                "overall_status",
                "selected_status",
                "errors",
                "warnings",
                "selected_issues",
                "total_issues",
                "manifest_issues",
                "fixable_issues",
                "manual_review_issues",
                "facades",
                "manifests",
                "present_repositories",
            ] {
                assert_eq!(inspect[key], response[key], "{key}");
            }
        }
        assert_eq!(fix["blocked_facades"], 2);
        assert_eq!(fix["planned_issues"], inspect["fixable_issues"]);
        assert_eq!(fix["results"][3]["plan"]["files_changed"], 0);
    }
}

#[test]
fn selected_policy_is_independent_of_inventory_and_overall_errors() {
    let project = TempProject::root_with_facade("demo");
    for entry in ENTRIES {
        let mut args = vec![
            "dev",
            "check",
            "--fleet",
            "--code",
            "missing-docs-rs-all-features",
            "--bucket",
            "package-shape",
            "--fixable",
        ];
        let result = entry.json(project.path(), &args, 0);
        assert_eq!(result["overall_status"], "error");
        assert_eq!(result["status"], "warning");
        assert_eq!(result["passed"], true);
        assert_eq!(result["warnings"], 1);
        assert_eq!(result["results"][0]["issues"].as_array().unwrap().len(), 1);
        args.push("--deny-warnings");
        assert_eq!(entry.json(project.path(), &args, 1)["passed"], false);
        args.extend(["--severity", "error"]);
        assert_eq!(entry.json(project.path(), &args, 0)["selected_issues"], 0);
        let quiet = entry.run(project.path(), &["dev", "check", "--fleet", "--quiet"]);
        assert!(!quiet.status.success() && quiet.stdout.is_empty());
        let human = entry.run(project.path(), &["dev", "inspect", "--fleet", "--verbose"]);
        assert!(human.status.success());
        assert!(
            String::from_utf8(human.stdout)
                .unwrap()
                .contains("use-demo")
        );
        assert!(!human.stderr.is_empty());
    }
}

#[test]
fn empty_fleet_is_visible_and_never_passes_validation() {
    let project = TempProject::new();
    let root = project.path();
    assert_eq!(
        Entry::Rustuse.json(root, &["dev", "inspect", "--fleet"], 0)["facades"],
        0
    );
    assert_eq!(
        Entry::Rustuse.json(root, &["dev", "check", "--fleet"], 1)["passed"],
        false
    );
    assert_eq!(
        Entry::Rustuse.json(root, &["dev", "check", "--fleet", "--kind", "facade"], 1)["status"],
        "error"
    );
    assert_eq!(
        Entry::Rustuse.json(root, &["dev", "inspect", "absent", "--fleet"], 1)["status"],
        "error"
    );
}

#[cfg(unix)]
#[test]
fn aliases_are_skipped_and_unsafe_nested_inputs_produce_partial_results() {
    use std::os::unix::fs::symlink;
    let project = TempProject::complete_facade();
    let root = project.path();
    symlink(root.join("use-quant"), root.join("use-alias")).unwrap();
    project.create_dir("use-linked/crates");
    symlink(
        root.join("use-quant"),
        root.join("use-linked/crates/use-quant"),
    )
    .unwrap();
    for cmd in ["inspect", "check", "report", "fix", "repair"] {
        let mut args = vec!["dev", cmd, "--fleet"];
        if matches!(cmd, "fix" | "repair") {
            args.push("--all");
        }
        let result = Entry::Rustuse.json(root, &args, 1);
        assert_eq!(result["complete"], false);
        assert_eq!(result["facades"], 1);
        assert_eq!(result["failures"][0]["stage"], "inspection");
        assert_eq!(result["skipped_links"].as_array().unwrap().len(), 1);
    }
    assert!(
        std::fs::read_to_string(root.join("rustuse-fleet-report.md"))
            .unwrap()
            .contains("Incomplete fleet inspection")
    );
}

#[cfg(windows)]
#[test]
fn windows_junction_does_not_duplicate_a_facade() {
    let project = TempProject::complete_facade();
    let root = project.path();
    let status = std::process::Command::new("cmd.exe")
        .current_dir(root)
        .args(["/d", "/c", "mklink", "/J", "use-alias", "use-quant"])
        .status()
        .unwrap();
    assert!(status.success());
    let data = Entry::Rustuse.json(root, &["dev", "inspect", "--fleet"], 0);
    assert_eq!(data["facades"], 1);
    assert_eq!(data["skipped_links"].as_array().unwrap().len(), 1);
}
