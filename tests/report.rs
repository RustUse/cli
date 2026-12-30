//! `dev report` against temporary root and facade fixtures.

mod common;

use std::path::PathBuf;

use common::{CliBinary, TempProject, run_raw_in};

fn facade_report(project: &TempProject, facade_name: &str) -> String {
    let bin = CliBinary::rustuse();
    let facade = project.path().join(facade_name);
    let output = run_raw_in(&bin, &facade, &["dev", "report", "."]);

    assert!(
        output.status.success(),
        "facade report should succeed, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let report_path = facade.join("rustuse-report.md");
    std::fs::read_to_string(&report_path)
        .unwrap_or_else(|error| panic!("failed to read {}: {error}", report_path.display()))
}

fn summary_count(report: &str, label: &str) -> usize {
    let prefix = format!("- {label}: `");
    let line = report
        .lines()
        .find(|line| line.starts_with(&prefix))
        .unwrap_or_else(|| panic!("missing `{label}` summary in report:\n{report}"));

    line.strip_prefix(&prefix)
        .and_then(|value| value.strip_suffix('`'))
        .unwrap_or_else(|| panic!("invalid `{label}` summary line: {line}"))
        .parse()
        .unwrap_or_else(|error| panic!("invalid `{label}` count in `{line}`: {error}"))
}

#[test]
fn dev_report_fleet_writes_root_report() {
    let project = TempProject::root_with_facade("bar");
    let bin = CliBinary::rustuse();

    let output = run_raw_in(&bin, project.path(), &["dev", "report", ".", "--fleet"]);

    assert!(output.status.success(), "fleet report should succeed");
    let report_path = project.path().join("rustuse-fleet-report.md");
    let report = std::fs::read_to_string(&report_path)
        .unwrap_or_else(|error| panic!("failed to read {}: {error}", report_path.display()));
    assert!(
        report.contains("RustUse Fleet Report"),
        "missing fleet report heading:\n{report}"
    );
}

#[test]
fn dev_report_facade_writes_facade_report() {
    let project = TempProject::facade("bar");
    let bin = CliBinary::rustuse();

    let output = run_raw_in(&bin, project.path(), &["dev", "report", "."]);

    assert!(output.status.success(), "facade report should succeed");
    let report_path = project.path().join("rustuse-report.md");
    let report = std::fs::read_to_string(&report_path)
        .unwrap_or_else(|error| panic!("failed to read {}: {error}", report_path.display()));
    assert!(
        report.contains("RustUse Facade Report"),
        "missing facade report heading:\n{report}"
    );
}

#[test]
fn dev_report_facade_surfaces_facade_child_name_collision() {
    let project = TempProject::root_with_facade("quant");
    project.write(
        "use-quant/crates/use-quant/Cargo.toml",
        "[package]\nname = \"use-quant\"\nversion = \"0.1.0\"\n",
    );
    let report = facade_report(&project, "use-quant");
    assert!(
        report.contains("| `error` | `facade-child-name-collision` | 1 |"),
        "manifest summary should count one canonical collision issue:\n{report}"
    );
    assert!(report.contains("crates/use-quant"));
}

#[test]
fn dev_report_facade_counts_same_named_child_as_one_non_fixable_error() {
    let normal = TempProject::root_with_facade("robotics");
    normal.write(
        "use-robotics/Cargo.toml",
        "[workspace]\nmembers = [\"crates/*\"]\nresolver = \"3\"\n",
    );
    normal.write(
        "use-robotics/crates/use-sensor/Cargo.toml",
        "[package]\nname = \"use-sensor\"\nversion = \"0.1.0\"\n",
    );

    let collision = TempProject::root_with_facade("robotics");
    collision.write(
        "use-robotics/Cargo.toml",
        "[workspace]\nmembers = [\"crates/*\"]\nresolver = \"3\"\n",
    );
    collision.write(
        "use-robotics/crates/use-robotics/Cargo.toml",
        "[package]\nname = \"use-robotics\"\nversion = \"0.1.0\"\n",
    );

    let normal_report = facade_report(&normal, "use-robotics");
    let collision_report = facade_report(&collision, "use-robotics");

    assert_eq!(
        summary_count(&collision_report, "Issues"),
        summary_count(&normal_report, "Issues") + 1
    );
    assert_eq!(
        summary_count(&collision_report, "Errors"),
        summary_count(&normal_report, "Errors") + 1
    );
    assert_eq!(
        summary_count(&collision_report, "Warnings"),
        summary_count(&normal_report, "Warnings")
    );
    assert_eq!(
        summary_count(&collision_report, "Fixable issues"),
        summary_count(&normal_report, "Fixable issues")
    );
    assert!(
        collision_report.contains("| `error` | `facade-child-name-collision` | 1 |"),
        "manifest summary should count one collision issue:\n{collision_report}"
    );
    assert!(
        collision_report.contains(
            "| error | `facade-child-name-collision` | `crates/use-robotics/Cargo.toml` |"
        ),
        "collision should be an error on the child manifest:\n{collision_report}"
    );
    assert!(
        collision_report
            .contains("| `child` | `use-robotics` | `crates/use-robotics/Cargo.toml` |"),
        "same-named package should remain classified as a child:\n{collision_report}"
    );
    assert!(
        !collision_report.contains("missing-facade-prelude"),
        "a missing root package must not produce a root prelude warning:\n{collision_report}"
    );

    let fixable_issue_types = collision_report
        .split_once("### Fixable Issue Types")
        .and_then(|(_, remainder)| remainder.split_once("### Priority Issues"))
        .map(|(section, _)| section)
        .expect("report should contain fixable and priority issue sections");
    assert!(
        !fixable_issue_types.contains("facade-child-name-collision"),
        "collision must not be listed as fixable:\n{fixable_issue_types}"
    );
}

#[test]
fn dev_report_fleet_surfaces_facade_child_name_collision() {
    let project = TempProject::root_with_facade("quant");
    project.write(
        "use-quant/crates/legacy-name/Cargo.toml",
        "[package]\nname = \"use-quant\"\nversion = \"0.1.0\"\n",
    );
    let bin = CliBinary::rustuse();

    let output = run_raw_in(&bin, project.path(), &["dev", "report", ".", "--fleet"]);
    assert!(output.status.success(), "fleet report should succeed");

    let report = std::fs::read_to_string(project.path().join("rustuse-fleet-report.md"))
        .expect("failed to read fleet report");
    assert!(report.contains("facade-child-name-collision"));
}

#[test]
fn dev_report_facade_filters_issue_sections_and_retains_total_count() {
    let project = TempProject::root_with_facade("filter-report");
    project.write(
        "use-filter-report/Cargo.toml",
        "[package]\nname = \"use-filter-report\"\nversion = \"0.1.0\"\n\n[workspace]\nmembers = [\"crates/*\"]\nresolver = \"3\"\n",
    );
    let bin = CliBinary::rustuse();
    let facade = project.path().join("use-filter-report");

    let output = run_raw_in(
        &bin,
        &facade,
        &[
            "dev",
            "report",
            "--code",
            "missing-workspace-default-members",
            ".",
        ],
    );
    assert!(output.status.success());

    let report = std::fs::read_to_string(facade.join("rustuse-report.md"))
        .expect("failed to read filtered facade report");
    assert!(report.contains("- Issues: `1`"), "{report}");
    assert!(report.contains("- Total issues: `"), "{report}");
    assert!(
        report.contains("missing-workspace-default-members"),
        "{report}"
    );
    assert!(
        !report.contains("| warning | `missing-git-repository`"),
        "filtered priority issues should omit unrelated codes:\n{report}"
    );
}

#[test]
fn dev_report_fleet_filters_formal_issues_with_facade_provenance() {
    let project = TempProject::root_with_facade("filter-fleet");
    project.write(
        "use-filter-fleet/Cargo.toml",
        "[package]\nname = \"use-filter-fleet\"\nversion = \"0.1.0\"\n\n[workspace]\nmembers = [\"crates/*\"]\nresolver = \"3\"\n",
    );
    let bin = CliBinary::rustuse();

    let output = run_raw_in(
        &bin,
        project.path(),
        &[
            "dev",
            "report",
            "--fleet",
            "--code",
            "missing-workspace-default-members",
            ".",
        ],
    );
    assert!(output.status.success());

    let report = std::fs::read_to_string(project.path().join("rustuse-fleet-report.md"))
        .expect("failed to read filtered fleet report");
    assert!(report.contains("- Cargo manifest issues: `1`"), "{report}");
    assert!(
        report.contains("- Total Cargo manifest issues: `"),
        "{report}"
    );
    assert!(report.contains("`use-filter-fleet`"), "{report}");
    assert!(
        report.contains("missing-workspace-default-members"),
        "{report}"
    );
    assert!(!report.contains("`missing-package-publish`"), "{report}");
}

#[test]
fn dev_report_fleet_surfaces_one_missing_root_manifest_issue() {
    let bin = CliBinary::rustuse();
    let project = TempProject::new();
    project.create_dir("use-missing-root");

    let output = run_raw_in(
        &bin,
        project.path(),
        &[
            "--json",
            "dev",
            "report",
            ".",
            "--fleet",
            "--code",
            "missing-root-manifest",
        ],
    );
    assert!(
        output.status.success(),
        "fleet report should succeed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let response: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("fleet report should emit JSON");
    assert_eq!(response["manifest_issues"], 1, "{response:#}");
    assert_eq!(response["errors"], 1, "{response:#}");
}

#[test]
fn dev_report_help_lists_output_option() {
    let project = TempProject::new();
    let bin = CliBinary::rustuse();

    let output = run_raw_in(&bin, project.path(), &["dev", "report", "--help"]);

    assert!(
        output.status.success(),
        "dev report help should succeed, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("--output <PATH>"),
        "dev report help should list --output:\n{stdout}"
    );
}

#[test]
fn dev_report_facade_writes_custom_output_path() {
    let project = TempProject::facade("custom-output");
    let bin = CliBinary::rustuse();
    let custom_output = "reports/facade-health.md";

    let output = run_raw_in(
        &bin,
        project.path(),
        &["dev", "report", ".", "--output", custom_output],
    );

    assert!(
        output.status.success(),
        "facade report should succeed, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let report_path = project.path().join(custom_output);
    let report = std::fs::read_to_string(&report_path)
        .unwrap_or_else(|error| panic!("failed to read {}: {error}", report_path.display()));

    assert!(
        report.contains("RustUse Facade Report"),
        "missing facade report heading:\n{report}"
    );

    let default_report_path = project.path().join("rustuse-report.md");
    assert!(
        !default_report_path.exists(),
        "default report should not be created when --output is supplied: {}",
        default_report_path.display()
    );
}

#[test]
fn dev_report_fleet_writes_custom_output_path() {
    let project = TempProject::root_with_facade("custom-output");
    let bin = CliBinary::rustuse();
    let custom_output = "reports/fleet-health.md";

    let output = run_raw_in(
        &bin,
        project.path(),
        &[
            "--json",
            "dev",
            "report",
            ".",
            "--fleet",
            "--output",
            custom_output,
        ],
    );

    assert!(
        output.status.success(),
        "fleet report should succeed, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let report_path = project.path().join(custom_output);
    let report = std::fs::read_to_string(&report_path)
        .unwrap_or_else(|error| panic!("failed to read {}: {error}", report_path.display()));

    assert!(
        report.contains("RustUse Fleet Report"),
        "missing fleet report heading:\n{report}"
    );

    let default_report_path = project.path().join("rustuse-fleet-report.md");
    assert!(
        !default_report_path.exists(),
        "default report should not be created when --output is supplied: {}",
        default_report_path.display()
    );

    let response: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("fleet report should emit JSON");

    assert_eq!(
        PathBuf::from(
            response["output"]
                .as_str()
                .expect("output should be a path string")
        ),
        PathBuf::from(custom_output)
    );
}

#[test]
fn dev_report_facade_resolves_relative_output_from_current_directory() {
    let project = TempProject::root_with_facade("custom-output");
    let bin = CliBinary::rustuse();
    let custom_output = "reports/facade-health.md";

    let output = run_raw_in(
        &bin,
        project.path(),
        &[
            "dev",
            "report",
            "use-custom-output",
            "--output",
            custom_output,
        ],
    );

    assert!(
        output.status.success(),
        "facade report should succeed, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let facade = project.path().join("use-custom-output");
    let cwd_report = project.path().join(custom_output);
    let facade_relative_report = facade.join(custom_output);
    let default_report = facade.join("rustuse-report.md");

    assert!(
        cwd_report.exists(),
        "expected report at {}",
        cwd_report.display()
    );
    assert!(
        !facade_relative_report.exists(),
        "report should not be written relative to the inspected facade: {}",
        facade_relative_report.display()
    );
    assert!(
        !default_report.exists(),
        "default facade report should not be created when --output is supplied: {}",
        default_report.display()
    );
}

#[test]
fn dev_report_facade_accepts_absolute_output_path() {
    let project = TempProject::facade("absolute-output");
    let bin = CliBinary::rustuse();
    let report_path = project
        .path()
        .join("absolute-reports")
        .join("facade-health.md");
    let output_arg = report_path
        .to_str()
        .expect("temporary report path should be valid UTF-8");

    let output = run_raw_in(
        &bin,
        project.path(),
        &["dev", "report", ".", "--output", output_arg],
    );

    assert!(
        output.status.success(),
        "facade report should succeed, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        report_path.exists(),
        "expected report at {}",
        report_path.display()
    );

    let report = std::fs::read_to_string(&report_path)
        .unwrap_or_else(|error| panic!("failed to read {}: {error}", report_path.display()));
    assert!(
        report.contains("RustUse Facade Report"),
        "missing facade report heading:\n{report}"
    );

    let default_report_path = project.path().join("rustuse-report.md");
    assert!(
        !default_report_path.exists(),
        "default report should not be created when --output is supplied: {}",
        default_report_path.display()
    );
}
