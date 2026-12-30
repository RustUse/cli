//! `ci` is the stable CI automation entrypoint.

mod common;

use common::{CliBinary, TempProject, run_help, run_raw, run_raw_in};

#[test]
fn ci_help_lists_workflows() {
    let bin = CliBinary::rustuse();
    let stdout = run_help(&bin, &["ci"]);

    assert!(
        stdout.contains("check"),
        "ci help missing `check`:\n{stdout}"
    );
}

#[test]
fn ci_without_subcommand_fails() {
    let bin = CliBinary::rustuse();
    let output = run_raw(&bin, &["ci"]);

    assert!(
        !output.status.success(),
        "bare `ci` should require a subcommand"
    );
}

#[test]
fn ci_check_deny_warnings_fails_on_incomplete_facade() {
    let bin = CliBinary::rustuse();
    let project = TempProject::new();
    let output = run_raw_in(
        &bin,
        project.path(),
        &["ci", "check", "--deny-warnings", "."],
    );

    assert!(
        !output.status.success(),
        "ci check should fail for an incomplete facade when warnings are denied"
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("--deny-warnings"),
        "stderr missing denial context:\n{stderr}"
    );
}

#[test]
fn ci_check_fails_on_facade_child_name_collision() {
    let bin = CliBinary::rustuse();
    let project = TempProject::root_with_facade("quant");
    project.write(
        "use-quant/crates/use-quant/Cargo.toml",
        "[package]\nname = \"use-quant\"\nversion = \"0.1.0\"\n",
    );
    let facade = project.path().join("use-quant");

    let output = run_raw_in(&bin, &facade, &["ci", "check", "--deny-warnings", "."]);

    assert!(
        !output.status.success(),
        "facade child collision should fail as an error"
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("facade-child-name-collision"),
        "ci output should include the stable issue code:\n{stdout}"
    );
}

#[test]
fn ci_check_filters_the_complete_issue_set_by_code_and_severity() {
    let bin = CliBinary::rustuse();
    let project = TempProject::root_with_facade("filter");
    project.write(
        "use-filter/Cargo.toml",
        "[package]\nname = \"use-filter\"\nversion = \"0.1.0\"\n\n[workspace]\nmembers = [\"crates/*\"]\nresolver = \"3\"\n",
    );
    let facade = project.path().join("use-filter");

    let warning = run_raw_in(
        &bin,
        &facade,
        &[
            "ci",
            "check",
            "--code",
            "missing-workspace-default-members",
            "--deny-warnings",
            ".",
        ],
    );
    assert!(!warning.status.success());
    let stdout = String::from_utf8_lossy(&warning.stdout);
    assert!(
        stdout.contains("missing-workspace-default-members"),
        "{stdout}"
    );
    assert!(!stdout.contains("missing-git-repository"), "{stdout}");

    let errors_only = run_raw_in(&bin, &facade, &["ci", "check", "--severity", "error", "."]);
    assert!(
        errors_only.status.success(),
        "warning-only fixture should pass an error filter: {}",
        String::from_utf8_lossy(&errors_only.stderr)
    );
}

#[test]
fn ci_check_fixable_filter_uses_repair_descriptors() {
    let bin = CliBinary::rustuse();
    let project = TempProject::root_with_facade("fixable");
    project.write(
        "use-fixable/Cargo.toml",
        "[package]\nname = \"use-fixable\"\nversion = \"0.1.0\"\n\n[workspace]\nmembers = [\"crates/*\"]\nresolver = \"3\"\n",
    );
    let facade = project.path().join("use-fixable");

    let output = run_raw_in(
        &bin,
        &facade,
        &["ci", "check", "--fixable", "--deny-warnings", "."],
    );
    assert!(!output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("missing-workspace-default-members"),
        "{stdout}"
    );
    assert!(
        !stdout.contains("missing-required-file"),
        "unimplemented file restoration must not be advertised as fixable:\n{stdout}"
    );
}

#[test]
fn ci_check_surfaces_one_missing_root_manifest_issue() {
    let bin = CliBinary::rustuse();
    let project = TempProject::new();
    project.create_dir("use-missing-root");
    let facade = project.path().join("use-missing-root");

    let output = run_raw_in(
        &bin,
        &facade,
        &[
            "--json",
            "ci",
            "check",
            "--code",
            "missing-root-manifest",
            ".",
        ],
    );
    assert!(!output.status.success());

    let response: serde_json::Value = serde_json::from_slice(&output.stdout)
        .expect("ci check should emit a JSON response before failing");
    let issues = response["issues"]
        .as_array()
        .expect("ci response should contain issues");
    assert_eq!(issues.len(), 1, "{response:#}");
    assert_eq!(issues[0]["code"], "missing-root-manifest");
}

#[test]
fn ci_check_suppresses_github_descendants_when_container_is_missing() {
    let bin = CliBinary::rustuse();
    let project = TempProject::root_with_facade("github-container");
    let facade = project.path().join("use-github-container");

    let output = run_raw_in(&bin, &facade, &["--json", "ci", "check", "."]);
    let response: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("ci check should emit JSON");
    let github_issues = response["issues"]
        .as_array()
        .expect("ci response should contain issues")
        .iter()
        .filter(|issue| {
            issue["path"]
                .as_str()
                .is_some_and(|path| path.replace('\\', "/").starts_with(".github"))
        })
        .collect::<Vec<_>>();

    assert_eq!(github_issues.len(), 1, "{response:#}");
    assert_eq!(github_issues[0]["code"], "missing-github-ci-cd-surface");
    assert_eq!(github_issues[0]["path"], ".github");
}

#[test]
fn ci_check_suppresses_workflow_files_when_workflows_container_is_missing() {
    let bin = CliBinary::rustuse();
    let project = TempProject::root_with_facade("workflow-container");
    project.write(
        "use-workflow-container/.github/dependabot.yml",
        "version: 2\n",
    );
    let facade = project.path().join("use-workflow-container");

    let output = run_raw_in(&bin, &facade, &["--json", "ci", "check", "."]);
    let response: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("ci check should emit JSON");
    let workflow_issues = response["issues"]
        .as_array()
        .expect("ci response should contain issues")
        .iter()
        .filter(|issue| {
            issue["path"]
                .as_str()
                .is_some_and(|path| path.replace('\\', "/").starts_with(".github/workflows"))
        })
        .collect::<Vec<_>>();

    assert_eq!(workflow_issues.len(), 1, "{response:#}");
    assert_eq!(workflow_issues[0]["code"], "missing-github-ci-cd-surface");
    assert_eq!(
        workflow_issues[0]["path"]
            .as_str()
            .expect("workflow issue should have a path")
            .replace('\\', "/"),
        ".github/workflows",
        "{response:#}"
    );
}
