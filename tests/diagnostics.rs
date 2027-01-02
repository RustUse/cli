//! Cross-check public diagnostics against the planner and the same fleet on disk.
mod common;

use std::fs;
use std::path::Path;

use common::{CliBinary, TempProject, run_raw_in};
use serde_json::Value;

fn json(root: &Path, args: &[&str]) -> Value {
    let mut flags = vec!["--json", "--non-interactive"];
    flags.extend_from_slice(args);
    let result = run_raw_in(&CliBinary::rustuse(), root, &flags);
    let data: Value = serde_json::from_slice(&result.stdout).unwrap_or_else(|e| {
        panic!(
            "{args:?}: {e}, stderr: {}",
            String::from_utf8_lossy(&result.stderr)
        )
    });
    assert_eq!(
        result.status.success(),
        data["passed"].as_bool().unwrap_or(true),
        "{args:?}: {data}"
    );
    data
}

fn issues(data: &Value) -> &[Value] {
    data["issues"]
        .as_array()
        .unwrap_or_else(|| panic!("missing issue list in {data}"))
}

fn count(data: &Value, code: &str) -> usize {
    issues(data)
        .iter()
        .filter(|issue| issue["code"] == code)
        .count()
}

fn number(data: &Value, key: &str) -> u64 {
    data[key]
        .as_u64()
        .unwrap_or_else(|| panic!("missing {key} in {data}"))
}

fn assert_totals(data: &Value, selected: &str) {
    assert_eq!(
        number(data, selected),
        number(data, "errors") + number(data, "warnings")
    );
    assert_eq!(
        number(data, selected),
        number(data, "fixable_issues") + number(data, "manual_review_issues")
    );
    assert!(number(data, "manifest_issues") <= number(data, selected));
    assert!(number(data, selected) <= number(data, "total_issues"));
}

#[test]
fn one_finding_per_field_and_repository_requirement() {
    let project = TempProject::new();
    project.write(
        "use-demo/Cargo.toml",
        "[package]\nname='use-demo'\nversion='0.2.0'\npublish=['internal']\n[workspace.package]\n",
    );
    let root = project.path().join("use-demo");
    let data = json(&root, &["ci", "check"]);
    for code in [
        "invalid-package-homepage",
        "invalid-package-documentation",
        "missing-package-readme-file",
        "missing-workspace-categories",
        "invalid-package-publish",
        "missing-crates-directory",
        "missing-crate-lib",
        "missing-facade-prelude",
    ] {
        assert_eq!(count(&data, code), 1, "{code}: {data}");
    }
    assert_eq!(count(&data, "missing-package-field"), 0);
    assert_eq!(count(&data, "missing-package-inherited-field"), 4);
    assert_eq!(count(&data, "missing-workspace-package-field"), 5);
    assert_eq!(count(&data, "missing-package-publish"), 0);
    for path in ["crates", "release-plz.toml", "README.md"] {
        assert_eq!(
            issues(&data).iter().filter(|i| i["path"] == path).count(),
            1,
            "{path}"
        );
    }
    assert_totals(&data, "selected_issues");

    project.write("use-demo/src/lib.rs", "");
    project.write("use-demo/src/prelude.rs", "");
    let after = json(&root, &["ci", "check"]);
    assert_eq!(
        count(&after, "missing-crate-lib") + count(&after, "missing-facade-prelude"),
        0
    );
}

#[test]
fn missing_root_is_one_error_and_zero_files() {
    let project = TempProject::new();
    project.create_dir("use-missing");
    let root = project.path().join("use-missing");
    let data = json(&root, &["ci", "check"]);
    assert_eq!(count(&data, "missing-root-manifest"), 1);
    assert_eq!(
        issues(&data)
            .iter()
            .filter(|i| i["path"] == "Cargo.toml")
            .count(),
        1
    );
    assert_eq!(data["fixable_issues"], 0);
    let report = json(&root, &["dev", "report"]);
    assert_eq!(report["manifests"], 0);
    assert_eq!(report["manifest_issues"], 1);
    let markdown = fs::read_to_string(root.join("rustuse-report.md")).unwrap();
    assert!(markdown.contains("| Root facade package | no |"));
    assert!(!markdown.contains("missing-facade-prelude"));
}

#[test]
fn fixable_matches_exact_default_plan_including_projected_workspace_settings() {
    let project = TempProject::root_with_facade("demo");
    let root = project.path().join("use-demo");
    let source = r"[package]
name='use-demo'
version='0.2.0'
license='MIT'
publish=false
[workspace.dependencies]
use-one={git='https://example.test/repo', version='0.2.0'}
use-two={version='0.2.0'}
[workspace.package]
license='Apache-2.0'
[lints.rust]
unused='deny'
";
    project.write("use-demo/Cargo.toml", source);
    project.write("use-demo/deny.toml", "# custom policy\n");
    for name in ["use-one", "use-two"] {
        project.write(
            &format!("use-demo/crates/{name}/Cargo.toml"),
            &format!("[package]\nname='{name}'\nversion='0.2.0'\n"),
        );
    }

    let all = json(&root, &["ci", "check"]);
    let automatic = json(&root, &["ci", "check", "--fixable"]);
    let preview = json(&root, &["dev", "fix", "--all"]);
    assert_totals(&all, "selected_issues");
    assert_totals(&automatic, "selected_issues");
    assert_eq!(automatic["manual_review_issues"], 0);
    assert_eq!(automatic["total_issues"], all["selected_issues"]);
    assert_eq!(automatic["selected_issues"], all["fixable_issues"]);
    assert_eq!(
        number(&all, "fixable_issues") + preview["skipped"].as_array().unwrap().len() as u64,
        number(&preview, "issues_selected")
    );
    assert_eq!(preview["files_written"], 0);
    assert_eq!(fs::read_to_string(root.join("Cargo.toml")).unwrap(), source);
    assert!(!root.join(".clippy.toml").exists());
    assert!(
        issues(&automatic)
            .iter()
            .all(|issue| issue["fixable"] == true)
    );
    for code in [
        "invalid-managed-file",
        "missing-package-categories",
        "invalid-package-publish",
        "package-field-not-inherited",
        "missing-package-readme-file",
    ] {
        assert!(count(&all, code) > 0, "{code}");
        assert_eq!(count(&automatic, code), 0, "{code}");
    }
    assert!(count(&automatic, "missing-managed-file") > 0);
    assert!(count(&automatic, "missing-package-inherited-field") > 0);
    assert_eq!(count(&automatic, "missing-lints-workspace"), 2);
    let paths = json(
        &root,
        &[
            "ci",
            "check",
            "--fixable",
            "--code",
            "missing-workspace-dependency-path",
        ],
    );
    assert_eq!(count(&all, "missing-workspace-dependency-path"), 2);
    assert_eq!(issues(&paths).len(), 1);
    assert!(
        issues(&paths)[0]["message"]
            .as_str()
            .unwrap()
            .contains("use-two.path")
    );

    let applied = json(&root, &["dev", "repair", "--all", "--write"]);
    assert_eq!(applied["files_written"], preview["files_changed"]);
    assert_eq!(
        fs::read_to_string(root.join("deny.toml")).unwrap(),
        "# custom policy\n"
    );
    let remaining = json(&root, &["ci", "check", "--fixable", "--deny-warnings"]);
    assert!(issues(&remaining).is_empty(), "{remaining}");
    assert_eq!(remaining["passed"], true);
    assert_eq!(
        json(&root, &["ci", "check", "--deny-warnings"])["passed"],
        false
    );
}

#[test]
fn unsafe_or_lossy_repair_plans_preserve_manual_findings() {
    for source in [
        "[package]\nname='use-other'\n[workspace]\n",
        "[package]\r\nname='use-demo'\nversion='0.2.0'\r\n[workspace]\n",
        "[package\n",
    ] {
        let project = TempProject::root_with_facade("demo");
        project.write("use-demo/Cargo.toml", source);
        let root = project.path().join("use-demo");
        let data = json(&root, &["ci", "check"]);
        assert_eq!(data["fixable_issues"], 0, "{source}");
        assert!(number(&data, "manual_review_issues") > 0);
        assert_eq!(fs::read_to_string(root.join("Cargo.toml")).unwrap(), source);
        assert!(!root.join(".clippy.toml").exists());
    }
}

#[test]
fn unreadable_managed_content_survives_fleet_inspection_and_blocks_writes() {
    let project = TempProject::root_with_facade("demo");
    let root = project.path().join("use-demo");
    fs::write(root.join("deny.toml"), [0xff]).unwrap();
    let data = json(
        project.path(),
        &["dev", "report", "--fleet", "--code", "read-managed-file"],
    );
    assert_eq!(data["errors"], 1);
    assert_eq!(data["manual_review_issues"], 1);
    assert_eq!(data["manifest_issues"], 0);
    assert_eq!(json(&root, &["ci", "check"])["fixable_issues"], 0);
    let write = run_raw_in(
        &CliBinary::rustuse(),
        &root,
        &["dev", "fix", "--all", "--write"],
    );
    assert!(!write.status.success());
    assert_eq!(fs::read(root.join("deny.toml")).unwrap(), [0xff]);
    assert!(!root.join(".clippy.toml").exists());
}

#[test]
fn fleet_inventory_and_totals_are_the_sum_of_the_same_facade_snapshots() {
    let project = TempProject::complete_facade();
    project.create_dir("use-missing");
    project.create_dir("use-");
    project.write("use-bad/Cargo.toml", "[bad\n");
    project.write(
        "use-old/Cargo.toml",
        "[workspace.package]\nversion='0.2.0'\n[workspace.dependencies]\n",
    );
    project.write(
        "use-old/crates/use-old/Cargo.toml",
        "[package]\nname='use-old'\nversion.workspace=true\n",
    );
    project.write(
        "use-old/crates/use-other/Cargo.toml",
        "[package]\nname='use-other'\nversion='0.1.0'\n",
    );
    project.write(
        "use-new/Cargo.toml",
        "[package]\nname='use-new'\nversion='0.2.0'\n[workspace.dependencies]\n",
    );
    project.write(
        "use-new/crates/renamed/Cargo.toml",
        "[package]\nname='use-new'\nversion='0.1.0'\n",
    );
    project.write(
        "use-new/crates/use-new/Cargo.toml",
        "[package]\nname='use-different'\nversion='0.1.0'\n",
    );
    project.write("use-new/crates/use-corrupt/Cargo.toml", "[bad\n");
    let fleet = project.path();
    let names = ["use-bad", "use-missing", "use-new", "use-old", "use-quant"];
    let facades = names.map(|name| json(&fleet.join(name), &["dev", "report"]));
    let summary = json(fleet, &["dev", "report", "--fleet"]);
    assert_totals(&summary, "issues");
    assert_eq!(summary["facades"], 5);
    assert_eq!(summary["manifests"], 10);
    assert_eq!(summary["child_crates"], 2);
    assert_eq!(summary["errors"], 7);
    for field in [
        "manifests",
        "child_crates",
        "errors",
        "warnings",
        "total_issues",
        "manifest_issues",
        "total_manifest_issues",
        "fixable_issues",
        "manual_review_issues",
    ] {
        assert_eq!(
            number(&summary, field),
            facades.iter().map(|f| number(f, field)).sum::<u64>(),
            "{field}"
        );
    }
    let markdown = fs::read_to_string(fleet.join("rustuse-fleet-report.md")).unwrap();
    assert!(markdown.contains("| error | `use-old` | `0.2.0` |"));
    assert!(markdown.contains("| error | `use-bad` | `<missing>` |"));
    assert!(markdown.contains("| `error` | `parse-manifest` | 2 |"));
    let legacy = json(&fleet.join("use-old"), &["ci", "check"]);
    assert_eq!(count(&legacy, "missing-package"), 1);
    assert_eq!(count(&legacy, "facade-child-name-collision"), 1);
    assert_eq!(count(&legacy, "missing-workspace-dependency"), 1);
    assert_eq!(count(&legacy, "missing-facade-prelude"), 0);
    let collisions = json(
        fleet,
        &[
            "dev",
            "report",
            "--fleet",
            "--code",
            "facade-child-name-collision",
        ],
    );
    assert_eq!(collisions["errors"], 3);
    assert_eq!(collisions["manual_review_issues"], 3);
    assert_eq!(collisions["fixable_issues"], 0);
    assert_eq!(collisions["total_issues"], summary["issues"]);
}

#[test]
fn selected_status_matches_markdown_text_and_json_without_hiding_overall_errors() {
    let project = TempProject::root_with_facade("demo");
    project.write(
        "use-demo/Cargo.toml",
        "[package]\nname='use-demo'\nversion='0.2.0'\n[workspace]\n",
    );
    project.write(
        "use-demo/crates/use-demo/Cargo.toml",
        "[package]\nname='use-demo'\nversion='0.2.0'\n",
    );
    for fleet in [false, true] {
        let root = if fleet {
            project.path().to_owned()
        } else {
            project.path().join("use-demo")
        };
        for (code, status, matches) in [
            ("missing-docs-rs-all-features", "warning", 2),
            ("parse-manifest", "ok", 0),
        ] {
            let mut flags = vec![
                "dev",
                "report",
                ".",
                "--code",
                code,
                "--fixable",
                "--output",
                "summary.md",
            ];
            if fleet {
                flags.push("--fleet");
            }
            let response = json(&root, &flags);
            assert_totals(&response, if fleet { "issues" } else { "selected_issues" });
            assert_eq!(response["status"], status);
            assert_eq!(response["overall_status"], "error");
            assert_eq!(response["manifest_issues"], matches);
            assert_eq!(response["fixable_issues"], matches);
            assert_eq!(response["manual_review_issues"], 0);
            assert!(
                number(&response, "total_manifest_issues") > number(&response, "manifest_issues")
            );
            let markdown = fs::read_to_string(root.join("summary.md")).unwrap();
            assert!(markdown.contains(&format!("- Status: **{status}**")));
            let human = run_raw_in(&CliBinary::rustuse(), &root, &flags);
            assert!(human.status.success());
            let text = String::from_utf8(human.stdout).unwrap();
            assert!(text.lines().any(|line| line == format!("status: {status}")));
            assert!(text.contains(&format!("fixable issues: {matches}")));
            assert_eq!(
                markdown,
                fs::read_to_string(root.join("summary.md")).unwrap()
            );
        }
    }
}

#[cfg(unix)]
#[test]
fn linked_facade_aliases_never_duplicate_fleet_totals() {
    let project = TempProject::root_with_facade("demo");
    let fleet = project.path();
    std::os::unix::fs::symlink(fleet.join("use-demo"), fleet.join("use-alias")).unwrap();
    let data = json(fleet, &["dev", "report", "--fleet"]);
    assert_eq!(data["facades"], 1);
    assert_eq!(data["manifests"], 1);
    assert_eq!(
        json(fleet, &["ci", "check", "use-alias"])["fixable_issues"],
        0
    );
}

#[test]
fn inherited_versions_and_orphan_paths_use_the_inspected_children() {
    let project = TempProject::root_with_facade("demo");
    let root = project.path().join("use-demo");
    project.write(
        "use-demo/Cargo.toml",
        r"[package]
name='use-demo'
version.workspace=true
[workspace.package]
version='0.2.0'
[workspace.dependencies]
use-one={version='0.1.0',path='crates/old-name'}
use-two={path='crates/use-two'}
old={version='0.1.0',path='./crates/use-gone'}
",
    );
    for name in ["use-one", "use-two"] {
        project.write(
            &format!("use-demo/crates/{name}/Cargo.toml"),
            &format!("[package]\nname='{name}'\nversion.workspace=true\n"),
        );
    }
    let data = json(&root, &["ci", "check"]);
    assert_eq!(count(&data, "mismatched-workspace-dependency-version"), 1);
    assert_eq!(count(&data, "orphan-workspace-dependency-path"), 1);
    assert_eq!(count(&data, "invalid-workspace-dependency-path"), 1);
    let paths = json(
        &root,
        &[
            "ci",
            "check",
            "--code",
            "invalid-workspace-dependency-path",
            "--code",
            "orphan-workspace-dependency-path",
        ],
    );
    assert_eq!(paths["fixable_issues"], 1);
    assert_eq!(paths["manual_review_issues"], 1);
    assert_eq!(count(&data, "invalid-package-version"), 0);
    let applied = json(
        &root,
        &[
            "dev",
            "fix",
            "--write",
            "--code",
            "missing-workspace-dependency-version",
        ],
    );
    assert_eq!(applied["files_written"], 1);
    let manifest = fs::read_to_string(root.join("Cargo.toml"))
        .unwrap()
        .parse::<toml::Table>()
        .unwrap();
    let dependencies = &manifest["workspace"]["dependencies"];
    assert_eq!(dependencies["use-two"]["version"].as_str(), Some("0.2.0"));
    assert_eq!(dependencies["use-one"]["version"].as_str(), Some("0.1.0"));
}

#[test]
fn duplicate_package_names_never_choose_an_arbitrary_dependency_path() {
    let project = TempProject::root_with_facade("demo");
    let root = project.path().join("use-demo");
    project.write("use-demo/Cargo.toml", "[workspace.dependencies]\n");
    for directory in ["first", "second"] {
        project.write(
            &format!("use-demo/crates/{directory}/Cargo.toml"),
            "[package]\nname='use-shared'\nversion='0.2.0'\n",
        );
    }
    let data = json(&root, &["ci", "check"]);
    assert_eq!(count(&data, "invalid-manifest"), 2);
    assert_eq!(count(&data, "missing-workspace-dependency"), 0);
    let conflicts = json(
        &root,
        &[
            "ci",
            "check",
            "--bucket",
            "package-shape",
            "--severity",
            "error",
            "--code",
            "invalid-manifest",
        ],
    );
    assert_eq!(conflicts["manual_review_issues"], 2);
    assert_eq!(conflicts["fixable_issues"], 0);
    assert_eq!(conflicts["total_issues"], data["total_issues"]);
}

#[test]
fn worktree_gitfiles_must_resolve_to_a_directory() {
    let project = TempProject::root_with_facade("demo");
    project.write("use-demo/.git", "gitdir: ../metadata/demo\n");
    let root = project.path().join("use-demo");
    assert_eq!(
        count(&json(&root, &["ci", "check"]), "missing-git-repository"),
        1
    );
    project.create_dir("metadata/demo");
    assert_eq!(
        count(&json(&root, &["ci", "check"]), "missing-git-repository"),
        0
    );
    let fleet = json(project.path(), &["dev", "report", "--fleet"]);
    assert_eq!(fleet["facades_with_git"], 1);
    assert_eq!(fleet["facades_missing_git"], 0);
}

#[test]
fn read_only_targets_block_automatic_classification_without_disabling_preview() {
    let project = TempProject::root_with_facade("demo");
    let root = project.path().join("use-demo");
    let path = root.join("Cargo.toml");
    let original = fs::metadata(&path).unwrap().permissions();
    let mut read_only = original.clone();
    read_only.set_readonly(true);
    fs::set_permissions(&path, read_only).unwrap();
    let checked = json(&root, &["ci", "check"]);
    let preview = json(&root, &["dev", "fix", "--all"]);
    fs::set_permissions(path, original).unwrap();
    assert_eq!(checked["fixable_issues"], 0);
    assert!(number(&preview, "files_changed") > 0);
    assert_eq!(preview["files_written"], 0);
    let eligible = json(&root, &["ci", "check", "--severity", "error", "--fixable"]);
    assert_eq!(count(&eligible, "missing-workspace"), 1);
    assert_eq!(eligible["passed"], false);
}

#[test]
fn a_nonexistent_facade_is_an_input_error_not_a_phantom_inventory() {
    let project = TempProject::new();
    let result = run_raw_in(
        &CliBinary::rustuse(),
        project.path(),
        &["dev", "report", "use-absent"],
    );
    assert!(!result.status.success());
    assert!(!project.path().join("use-absent").exists());
}

#[test]
fn empty_selection_does_not_erase_fleet_inventory_warnings() {
    let project = TempProject::complete_facade();
    let all = json(project.path(), &["dev", "report", "--fleet"]);
    assert_eq!(all["issues"], 0);
    assert!(number(&all, "missing_repositories") > 0);
    assert_eq!(all["status"], "warning");
    let selected = json(
        project.path(),
        &["dev", "report", "--fleet", "--severity", "error"],
    );
    assert_eq!(selected["status"], "ok");
    assert_eq!(selected["overall_status"], "warning");
}

#[test]
fn standalone_root_needs_no_child_scaffolding() -> std::io::Result<()> {
    let project = TempProject::complete_facade();
    let root = project.path().join("use-quant");
    let path = root.join("Cargo.toml");
    let original = fs::read_to_string(&path)?;
    let mut manifest = original.parse::<toml::Table>().unwrap();
    let workspace = manifest["workspace"].as_table_mut().unwrap();
    workspace.insert("members".into(), toml::Value::Array(Vec::new()));
    workspace.remove("dependencies");
    manifest.remove("dependencies");
    manifest.remove("features");
    let standalone = toml::to_string(&manifest).unwrap();
    fs::write(&path, &standalone)?;
    fs::write(root.join("src/prelude.rs"), "// Standalone prelude\n")?;

    // A real child takes precedence over an empty member declaration.
    let inspect = || json(&root, &["dev", "inspect"]);
    assert_eq!(count(&inspect(), "missing-standard-workspace-member"), 1);
    fs::remove_dir_all(root.join("crates/use-math"))?;
    for empty_dir in [true, false] {
        if !empty_dir {
            fs::remove_dir(root.join("crates"))?;
        }
        let data = inspect();
        assert!(issues(&data).is_empty(), "{data}");
        let check = json(&root, &["ci", "check", "--deny-warnings"]);
        assert_eq!(check["passed"], true);
        let fleet = json(project.path(), &["dev", "inspect", "--fleet"]);
        assert_eq!(fleet["results"][0]["architecture"], "root-package");
        assert_eq!(fleet["total_issues"], 0);
        let preview = json(&root, &["dev", "fix", "--all"]);
        assert_eq!(preview["files_changed"], 0);
        assert_eq!(fs::read_to_string(&path)?, standalone);
    }
    json(&root, &["dev", "report"]);
    let markdown = fs::read_to_string(root.join("rustuse-report.md"))?;
    assert!(markdown.contains("Structure status: **ok**"));
    assert!(markdown.contains("standalone root package"));
    fs::remove_file(root.join("src/prelude.rs"))?;
    assert_eq!(count(&inspect(), "missing-facade-prelude"), 1);
    Ok(())
}

#[test]
fn standalone_requires_explicit_unambiguous_evidence() {
    let project = TempProject::root_with_facade("demo");
    let root = project.path().join("use-demo");
    let inspect = || json(&root, &["dev", "inspect"]);
    for package in ["", "[package]\nname='use-other'"] {
        let text = format!("{package}\n[workspace]\nmembers=[]");
        project.write("use-demo/Cargo.toml", &text);
        assert_eq!(count(&inspect(), "missing-child-crates"), 1);
    }
    for members in ["", "members=false", "members=['crates/*']"] {
        let text = format!("[package]\nname='use-demo'\n[workspace]\n{members}");
        project.write("use-demo/Cargo.toml", &text);
        assert_eq!(count(&inspect(), "missing-child-crates"), 1);
    }
    project.create_dir("use-demo/crates/unfinished");
    project.write(
        "use-demo/Cargo.toml",
        "[package]\nname='use-demo'\n[workspace]\nmembers=[]",
    );
    assert_eq!(count(&inspect(), "missing-child-crates"), 1);
}

#[test]
fn standalone_keeps_default_selection_and_orphan_checks() {
    let project = TempProject::root_with_facade("demo");
    project.write(
        "use-demo/Cargo.toml",
        "[package]\nname='use-demo'\n[workspace]\nmembers=[]\n[workspace.dependencies]\n\
         use-old={version='1',path='crates/use-old'}",
    );
    let root = project.path().join("use-demo");
    let data = json(&root, &["dev", "inspect"]);
    assert_eq!(count(&data, "missing-workspace-default-members"), 1);
    assert_eq!(count(&data, "orphan-workspace-dependency-path"), 1);
    assert_eq!(count(&data, "missing-standard-workspace-member"), 0);
}
