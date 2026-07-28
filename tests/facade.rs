//! Facade maintainer workflows exposed through `dev` and `ci`.

mod common;

use common::{CliBinary, run_help, run_raw};

#[test]
fn dev_help_lists_facade_workflows() {
    let bin = CliBinary::rustuse();
    let stdout = run_help(&bin, &["dev"]);

    for subcommand in ["inspect", "report"] {
        assert!(
            stdout.contains(subcommand),
            "dev help missing `{subcommand}`:\n{stdout}"
        );
    }
}

#[test]
fn dev_without_subcommand_fails_non_interactively() {
    let bin = CliBinary::rustuse();
    let output = run_raw(&bin, &["--non-interactive", "dev"]);

    assert!(
        !output.status.success(),
        "bare `dev` should require a subcommand when non-interactive"
    );
}

#[test]
fn dev_inspect_runs_real_backend() {
    let bin = CliBinary::rustuse();
    let temp = common::TempProject::facade("demo");

    let output = common::run_raw_in(&bin, temp.path(), &["dev", "inspect", "."]);

    assert!(
        output.status.success(),
        "expected success for `dev inspect .`, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("RustUse facade inspect"),
        "inspect output missing summary:\n{stdout}"
    );
}

#[test]
fn ci_check_accepts_the_complete_canonical_facade() {
    let bin = CliBinary::rustuse();
    let project = common::TempProject::complete_facade();
    let facade = project.path().join("use-quant");

    let output = common::run_raw_in(&bin, &facade, &["ci", "check", "--deny-warnings", "."]);
    assert!(
        output.status.success(),
        "complete canonical facade should pass: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("errors: 0; warnings: 0"), "{stdout}");
}

#[test]
fn ci_check_reports_facade_child_name_collision_once_by_package_name() {
    let bin = CliBinary::rustuse();
    let project = common::TempProject::root_with_facade("quant");
    project.write(
        "use-quant/crates/legacy-name/Cargo.toml",
        "[package]\nname = \"use-quant\"\nversion = \"0.1.0\"\n",
    );
    let facade = project.path().join("use-quant");

    let output = common::run_raw_in(&bin, &facade, &["ci", "check", "."]);

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        stdout.matches("facade-child-name-collision").count(),
        1,
        "facade child collision should appear once:\n{stdout}"
    );
    assert!(
        stdout.contains("legacy-name"),
        "diagnostic should include the matching child directory:\n{stdout}"
    );
}

#[test]
fn ci_check_detects_colliding_package_or_directory_name() {
    let bin = CliBinary::rustuse();

    let matching_directory = common::TempProject::root_with_facade("quant");
    matching_directory.write(
        "use-quant/crates/use-quant/Cargo.toml",
        "[package]\nname = \"different-package\"\nversion = \"0.1.0\"\n",
    );
    let facade = matching_directory.path().join("use-quant");
    let output = common::run_raw_in(&bin, &facade, &["ci", "check", "."]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("facade-child-name-collision"),
        "a colliding child directory must trigger the rule:\n{stdout}"
    );

    let matching_package = common::TempProject::root_with_facade("quant");
    matching_package.write(
        "use-quant/crates/other-name/Cargo.toml",
        "[package]\nname = \"use-quant\"\nversion = \"0.1.0\"\n",
    );
    let facade = matching_package.path().join("use-quant");
    let output = common::run_raw_in(&bin, &facade, &["ci", "check", "."]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("facade-child-name-collision"),
        "package name must trigger the rule even with a different directory:\n{stdout}"
    );
}

#[test]
fn ci_check_allows_a_child_with_a_different_name_from_the_facade() {
    let bin = CliBinary::rustuse();
    let project = common::TempProject::root_with_facade("robotics");
    project.write(
        "use-robotics/Cargo.toml",
        "[workspace]\nmembers = [\"crates/*\"]\nresolver = \"3\"\n",
    );
    project.write(
        "use-robotics/crates/use-sensor/Cargo.toml",
        "[package]\nname = \"use-sensor\"\nversion = \"0.1.0\"\n",
    );

    let facade = project.path().join("use-robotics");
    let output = common::run_raw_in(&bin, &facade, &["ci", "check", "."]);
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert!(
        !stdout.contains("facade-child-name-collision"),
        "a differently named child must not trigger a collision:\n{stdout}"
    );
}

#[test]
fn ci_check_reports_a_same_named_child_as_one_error() {
    let bin = CliBinary::rustuse();
    let project = common::TempProject::root_with_facade("robotics");
    project.write(
        "use-robotics/Cargo.toml",
        "[workspace]\nmembers = [\"crates/*\"]\nresolver = \"3\"\n",
    );
    project.write(
        "use-robotics/crates/use-robotics/Cargo.toml",
        "[package]\nname = \"use-robotics\"\nversion = \"0.1.0\"\n",
    );

    let facade = project.path().join("use-robotics");
    let output = common::run_raw_in(&bin, &facade, &["ci", "check", "."]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let expected_path = std::path::Path::new("crates")
        .join("use-robotics")
        .join("Cargo.toml");

    assert_eq!(
        stdout.matches("facade-child-name-collision").count(),
        1,
        "same-named child collision should appear exactly once:\n{stdout}"
    );
    assert!(
        stdout.contains("error facade-child-name-collision"),
        "same-named child collision should be an error:\n{stdout}"
    );
    assert!(
        stdout.contains(
            "Child crate `use-robotics` has the same name as the facade. Move the facade package to the repository root and remove the same-named child package."
        ),
        "same-named child collision should explain the required repository shape:\n{stdout}"
    );
    assert!(
        stdout.contains(&expected_path.display().to_string()),
        "collision should point to the child manifest:\n{stdout}"
    );
}

#[test]
fn ci_check_reports_docs_rs_all_features_policy() {
    let bin = CliBinary::rustuse();

    let missing = common::TempProject::facade("docs-missing");
    let output = common::run_raw_in(&bin, missing.path(), &["ci", "check", "."]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("missing-docs-rs-all-features"),
        "missing docs.rs all-features policy should be reported:\n{stdout}"
    );

    let invalid = common::TempProject::facade("docs-invalid");
    invalid.write(
        "Cargo.toml",
        "[package]\nname = \"use-docs-invalid\"\nversion = \"0.1.0\"\n\n[package.metadata.docs.rs]\nall-features = false\n",
    );
    let output = common::run_raw_in(&bin, invalid.path(), &["ci", "check", "."]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("invalid-docs-rs-all-features"),
        "invalid docs.rs all-features policy should be reported:\n{stdout}"
    );
}

#[test]
fn ci_check_reports_child_package_directory_mismatch() {
    let bin = CliBinary::rustuse();
    let temp = common::TempProject::facade("directory");
    temp.write(
        "crates/actual-directory/Cargo.toml",
        "[package]\nname = \"use-different-name\"\nversion = \"0.1.0\"\n",
    );

    let output = common::run_raw_in(&bin, temp.path(), &["ci", "check", "."]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("package-name-directory-mismatch"),
        "child package directory mismatch should be reported:\n{stdout}"
    );
}

#[test]
fn dev_fix_repairs_workspace_default_members_from_the_selected_issue() {
    let bin = CliBinary::rustuse();
    let project = common::TempProject::root_with_facade("repair");
    project.write(
        "use-repair/Cargo.toml",
        "[package]\nname = \"use-repair\"\nversion = \"0.1.0\"\n\n[workspace]\nmembers = [\"crates/*\"]\nresolver = \"3\"\n",
    );
    let facade = project.path().join("use-repair");
    let manifest_path = facade.join("Cargo.toml");

    let dry_run = common::run_raw_in(
        &bin,
        &facade,
        &[
            "dev",
            "fix",
            "--code",
            "missing-workspace-default-members",
            ".",
        ],
    );
    assert!(
        dry_run.status.success(),
        "default-members dry run should succeed: {}",
        String::from_utf8_lossy(&dry_run.stderr)
    );
    let stdout = String::from_utf8_lossy(&dry_run.stdout);
    assert!(stdout.contains("issues selected: 1"), "{stdout}");
    assert!(stdout.contains("files changed: 1"), "{stdout}");
    assert!(
        !std::fs::read_to_string(&manifest_path)
            .expect("failed to read dry-run manifest")
            .contains("default-members"),
        "dry run must not write the manifest"
    );

    let write = common::run_raw_in(
        &bin,
        &facade,
        &[
            "dev",
            "fix",
            "--code",
            "missing-workspace-default-members",
            "--write",
            ".",
        ],
    );
    assert!(
        write.status.success(),
        "default-members write should succeed: {}",
        String::from_utf8_lossy(&write.stderr)
    );
    let manifest = std::fs::read_to_string(&manifest_path).expect("failed to read fixed manifest");
    assert!(manifest.contains("default-members = [\".\"]"), "{manifest}");

    let second_plan = common::run_raw_in(
        &bin,
        &facade,
        &[
            "dev",
            "fix",
            "--code",
            "missing-workspace-default-members",
            ".",
        ],
    );
    assert!(second_plan.status.success());
    let stdout = String::from_utf8_lossy(&second_plan.stdout);
    assert!(stdout.contains("issues selected: 0"), "{stdout}");
    assert!(stdout.contains("files changed: 0"), "{stdout}");
}

#[test]
fn dev_fix_repairs_invalid_lints_workspace_from_the_selected_issue() {
    let bin = CliBinary::rustuse();
    let project = common::TempProject::complete_facade();
    let facade = project.path().join("use-quant");
    let manifest_path = facade.join("Cargo.toml");

    let original = std::fs::read_to_string(&manifest_path).expect("failed to read facade manifest");

    let invalid = original.replace("[lints]\nworkspace = true", "[lints]\nworkspace = false");

    assert_ne!(
        original, invalid,
        "canonical fixture should contain `[lints] workspace = true`"
    );

    std::fs::write(&manifest_path, invalid).expect("failed to write invalid facade manifest");

    let dry_run = common::run_raw_in(
        &bin,
        &facade,
        &["dev", "fix", "--code", "invalid-lints-workspace", "."],
    );

    assert!(
        dry_run.status.success(),
        "dry run should succeed: {}",
        String::from_utf8_lossy(&dry_run.stderr)
    );

    let stdout = String::from_utf8_lossy(&dry_run.stdout);

    assert!(stdout.contains("issues selected: 1"), "{stdout}");
    assert!(stdout.contains("files changed: 1"), "{stdout}");

    let unchanged =
        std::fs::read_to_string(&manifest_path).expect("failed to read dry-run manifest");

    assert!(
        unchanged.contains("[lints]\nworkspace = false"),
        "dry run must not modify Cargo.toml:\n{unchanged}"
    );

    let write = common::run_raw_in(
        &bin,
        &facade,
        &[
            "dev",
            "fix",
            "--code",
            "invalid-lints-workspace",
            "--write",
            ".",
        ],
    );

    assert!(
        write.status.success(),
        "write should succeed: {}",
        String::from_utf8_lossy(&write.stderr)
    );

    let repaired =
        std::fs::read_to_string(&manifest_path).expect("failed to read repaired manifest");

    assert!(
        repaired.contains("[lints]\nworkspace = true"),
        "repair should set lint inheritance:\n{repaired}"
    );

    assert!(
        !repaired.contains("[lints]\nworkspace = false"),
        "invalid value should be removed:\n{repaired}"
    );

    assert!(
        !repaired.contains("[lints.workspace]"),
        "repair must not create a nested lints.workspace table:\n{repaired}"
    );

    let second_plan = common::run_raw_in(
        &bin,
        &facade,
        &["dev", "fix", "--code", "invalid-lints-workspace", "."],
    );

    assert!(
        second_plan.status.success(),
        "second plan should succeed: {}",
        String::from_utf8_lossy(&second_plan.stderr)
    );

    let stdout = String::from_utf8_lossy(&second_plan.stdout);

    assert!(stdout.contains("issues selected: 0"), "{stdout}");
    assert!(stdout.contains("files changed: 0"), "{stdout}");
}

#[test]
fn ci_check_deny_warnings_fails_on_incomplete_repo() {
    let bin = CliBinary::rustuse();
    let temp = common::TempProject::new();

    let output = common::run_raw_in(&bin, temp.path(), &["ci", "check", "--deny-warnings", "."]);

    assert!(
        !output.status.success(),
        "expected `ci check --deny-warnings` to fail on incomplete repo"
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("deny-warnings") || stderr.contains("warning"),
        "stderr missing deny-warnings failure context:\n{stderr}"
    );
}

#[test]
fn dev_report_writes_default_markdown_report() {
    let bin = CliBinary::rustuse();
    let temp = common::TempProject::facade("report");

    let output = common::run_raw_in(&bin, temp.path(), &["dev", "report", "."]);

    assert!(
        output.status.success(),
        "expected success for `dev report .`, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let report_path = temp.path().join("rustuse-report.md");
    assert!(
        report_path.is_file(),
        "expected report file at {}",
        report_path.display()
    );
}
