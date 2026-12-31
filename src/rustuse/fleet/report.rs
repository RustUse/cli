//! Markdown report generation for a local `RustUse` fleet.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::Serialize;

use crate::output::Output;
use crate::rustuse::diagnostics::{
    DiagnosticIssueRef, DiagnosticSurface, FilteredDiagnostics, IssueFilter,
};
use crate::rustuse::facade::codes::{FacadeIssueBucket, FacadeIssueCode};
use crate::rustuse::facade::issue::FacadeIssueSeverity;
use crate::rustuse::fleet::diagnostics::FleetDiagnostics;
use crate::rustuse::fleet::manifest::facade_version;
use crate::rustuse::report::markdown::{write_markdown_report, yes_no};

const FLEET_REPORT_FILE_NAME: &str = "rustuse-fleet-report.md";
const TOP_FACADE_OFFENDER_LIMIT: usize = 15;
const TOP_MANIFEST_OFFENDER_LIMIT: usize = 15;

#[derive(Debug, Serialize)]
struct FleetReportResponse<'a> {
    complete: bool,
    failures: &'a [super::inspect::Failure],
    skipped_links: &'a [PathBuf],
    present_repositories: usize,
    selected_status: &'static str,
    command: &'static str,
    subject: &'static str,
    status: String,
    overall_status: String,
    root: PathBuf,
    fleet: PathBuf,
    fleet_name: String,
    output: PathBuf,
    repositories: usize,
    missing_repositories: usize,
    facades: usize,
    facades_with_git: usize,
    facades_missing_git: usize,
    child_crates: usize,
    manifests: usize,
    issues: usize,
    selected_issues: usize,
    total_issues: usize,
    manifest_issues: usize,
    total_manifest_issues: usize,
    fixable_issues: usize,
    manual_review_issues: usize,
    errors: usize,
    warnings: usize,
    invalid_categories: usize,
}

pub(crate) fn generate_markdown_report(
    diagnostics: &FleetDiagnostics,
    destination: Option<&Path>,
    filter: &IssueFilter,
    output: Output,
) -> Result<()> {
    let selected = FilteredDiagnostics::from_fleet(diagnostics, filter);
    let mut report = build_report(diagnostics, &selected, filter.is_active());
    if !diagnostics.failures.is_empty() {
        report.insert_str(
            0,
            "**Incomplete fleet inspection. Counts cover inspected facades only.**\n\n",
        );
        report.push_str("\n## Operational failures\n\n");
        for failure in &diagnostics.failures {
            let _ = writeln!(
                report,
                "- {} {}: {}",
                failure.stage,
                failure.path.display(),
                failure.message
            );
        }
    }
    let output_path = destination
        .map(Path::to_path_buf)
        .unwrap_or_else(|| default_fleet_report_path(&diagnostics.fleet));

    write_markdown_report(&output_path, &report)?;

    let response = FleetReportResponse {
        complete: diagnostics.failures.is_empty(),
        failures: &diagnostics.failures,
        present_repositories: diagnostics.present_repositories(),
        selected_status: selected.status(),
        skipped_links: &diagnostics.skipped_links,
        command: "dev report",
        subject: "fleet",
        status: report_status(diagnostics, &selected, filter.is_active()).to_owned(),
        overall_status: diagnostics.status().to_owned(),
        root: diagnostics.fleet.clone(),
        fleet: diagnostics.fleet.clone(),
        fleet_name: diagnostics.name.clone(),
        output: output_path,
        repositories: diagnostics.repos.len(),
        missing_repositories: diagnostics.missing_fleet_repo_count(),
        facades: diagnostics.facade_count(),
        facades_with_git: diagnostics.facade_git_count(),
        facades_missing_git: diagnostics.missing_facade_git_count(),
        child_crates: diagnostics.child_crate_count(),
        manifests: diagnostics.manifest_count(),
        issues: selected.selected_issue_count(),
        selected_issues: selected.selected_issue_count(),
        total_issues: selected.total_issue_count,
        manifest_issues: selected.manifest_issue_count(),
        total_manifest_issues: diagnostics.manifest_issue_count(),
        fixable_issues: selected.fixable_count(),
        manual_review_issues: selected.manual_review_count(),
        errors: selected.error_count(),
        warnings: selected.warning_count(),
        invalid_categories: invalid_category_count(&selected.issues),
    };

    render(output, &response)
}

fn render(output: Output, response: &FleetReportResponse<'_>) -> Result<()> {
    if output.is_json() {
        return output.json(response);
    }

    output.line(format!(
        "RustUse fleet report - fleet: {}",
        response.fleet.display()
    ))?;
    output.line(format!("status: {}", response.status))?;
    output.line(format!("overall fleet status: {}", response.overall_status))?;
    output.line(format!("facades: {}", response.facades))?;
    output.line(format!("child crates: {}", response.child_crates))?;
    output.line(format!("manifests: {}", response.manifests))?;
    output.line(format!("errors: {}", response.errors))?;
    output.line(format!("warnings: {}", response.warnings))?;
    output.line(format!(
        "issues: {}/{} selected",
        response.issues, response.total_issues
    ))?;
    output.line(format!(
        "manifest issues: {}/{} selected",
        response.manifest_issues, response.total_manifest_issues
    ))?;
    output.line(format!("fixable issues: {}", response.fixable_issues))?;
    output.line(format!(
        "manual review issues: {}",
        response.manual_review_issues
    ))?;
    for failure in response.failures {
        output.line(format!(
            "incomplete: {}: {}",
            failure.path.display(),
            failure.message
        ))?;
    }
    output.line(format!("wrote: {}", response.output.display()))
}

fn default_fleet_report_path(fleet: &Path) -> PathBuf {
    fleet.join(FLEET_REPORT_FILE_NAME)
}

pub(super) fn report_status(
    diagnostics: &FleetDiagnostics,
    selected: &FilteredDiagnostics<'_>,
    filter_active: bool,
) -> &'static str {
    if !diagnostics.failures.is_empty() {
        "error"
    } else if filter_active {
        selected.status()
    } else {
        diagnostics.status()
    }
}

fn build_report(
    diagnostics: &FleetDiagnostics,
    selected: &FilteredDiagnostics<'_>,
    filter_active: bool,
) -> String {
    let mut markdown = String::new();

    write_summary(&mut markdown, diagnostics, selected, filter_active);
    write_contents(&mut markdown);
    write_fleet_repositories(&mut markdown, diagnostics);
    write_remediation_summary(&mut markdown, selected);
    write_facade_health(&mut markdown, diagnostics, selected);
    write_manifest_health(&mut markdown, diagnostics, selected);
    write_facade_inventory(&mut markdown, diagnostics);
    write_notes(&mut markdown);

    markdown
}

fn write_summary(
    markdown: &mut String,
    diagnostics: &FleetDiagnostics,
    selected: &FilteredDiagnostics<'_>,
    filter_active: bool,
) {
    let selected_manifest_issues = manifest_issues(&selected.issues);
    let fixable_issues = selected.fixable_count();
    let manual_review_issues = selected.manual_review_count();

    markdown.push_str("# RustUse Fleet Report\n\n");
    markdown.push_str("## Summary\n\n");

    let _ = writeln!(markdown, "- Fleet: `{}`", diagnostics.fleet.display());
    let _ = writeln!(markdown, "- Fleet name: `{}`", diagnostics.name);
    let _ = writeln!(
        markdown,
        "- CLI repository present: {}",
        yes_no(diagnostics.has_cli())
    );
    let _ = writeln!(
        markdown,
        "- Documentation repository present: {}",
        yes_no(diagnostics.has_docs())
    );
    let _ = writeln!(
        markdown,
        "- Standard fleet name: {}",
        if diagnostics.name == "rustuse" {
            "yes"
        } else {
            "no, expected `rustuse`"
        }
    );
    let _ = writeln!(
        markdown,
        "- Fleet repositories missing: `{}`",
        diagnostics.missing_fleet_repo_count()
    );
    let _ = writeln!(
        markdown,
        "- `use-*` facades: `{}`",
        diagnostics.facade_count()
    );
    let _ = writeln!(
        markdown,
        "- Facades inspected: `{}`",
        diagnostics.facade_count()
    );
    let _ = writeln!(
        markdown,
        "- Facades with `.git`: `{}`",
        diagnostics.facade_git_count()
    );
    let _ = writeln!(
        markdown,
        "- Facades missing `.git`: `{}`",
        diagnostics.missing_facade_git_count()
    );
    let _ = writeln!(
        markdown,
        "- Child crates detected: `{}`",
        diagnostics.child_crate_count()
    );
    let _ = writeln!(
        markdown,
        "- Cargo manifests inspected: `{}`",
        diagnostics.manifest_count()
    );
    let _ = writeln!(
        markdown,
        "- Issues: `{}` (`{}` error(s), `{}` warning(s))",
        selected.selected_issue_count(),
        selected.error_count(),
        selected.warning_count()
    );

    if filter_active {
        let _ = writeln!(markdown, "- Total issues: `{}`", selected.total_issue_count);
    }

    let _ = writeln!(
        markdown,
        "- Cargo manifest issues: `{}` (`{}` error(s), `{}` warning(s))",
        selected_manifest_issues.len(),
        error_count(&selected_manifest_issues),
        warning_count(&selected_manifest_issues)
    );

    if filter_active {
        let _ = writeln!(
            markdown,
            "- Total Cargo manifest issues: `{}`",
            diagnostics.manifest_issue_count()
        );
    }

    let _ = writeln!(
        markdown,
        "- Automatically repairable issues: `{fixable_issues}`"
    );
    let _ = writeln!(
        markdown,
        "- Manual review required: `{manual_review_issues}`"
    );
    let _ = writeln!(
        markdown,
        "- Invalid crates.io category slugs: `{}`",
        invalid_category_count(&selected.issues)
    );
    let _ = writeln!(
        markdown,
        "- Status: **{}**",
        report_status(diagnostics, selected, filter_active)
    );
    let _ = writeln!(
        markdown,
        "- Overall fleet status: **{}**",
        diagnostics.status()
    );

    markdown.push('\n');

    let missing_git = diagnostics.missing_facade_git_names().collect::<Vec<_>>();

    if !missing_git.is_empty() {
        markdown.push_str("- Facades missing `.git`: ");

        for (index, name) in missing_git.iter().enumerate() {
            if index > 0 {
                markdown.push_str(", ");
            }

            let _ = write!(markdown, "`{name}`");
        }

        markdown.push_str("\n\n");
    }
}

fn write_contents(markdown: &mut String) {
    markdown.push_str("## Contents\n\n");
    markdown.push_str("- [Fleet Repositories](#fleet-repositories)\n");
    markdown.push_str("- [Remediation Summary](#remediation-summary)\n");
    markdown.push_str(
        "  - [Automatically Repairable Issue Types](#automatically-repairable-issue-types)\n",
    );
    markdown.push_str("  - [Manual Review Issue Types](#manual-review-issue-types)\n");
    markdown.push_str("- [Facade Diagnostic Health](#facade-diagnostic-health)\n");
    markdown.push_str("  - [Fleet Issue Summary](#fleet-issue-summary)\n");
    markdown.push_str("  - [Fleet Issue Area Summary](#fleet-issue-area-summary)\n");
    markdown.push_str("  - [Facade Diagnostic Summary](#facade-diagnostic-summary)\n");
    markdown.push_str("  - [Top Facade Offenders](#top-facade-offenders)\n");
    markdown.push_str("- [Cargo Manifest Health](#cargo-manifest-health)\n");
    markdown.push_str("  - [Manifest Issue Summary](#manifest-issue-summary)\n");
    markdown.push_str("  - [Manifest Shape Summary](#manifest-shape-summary)\n");
    markdown.push_str("  - [Manifest Summary by Facade](#manifest-summary-by-facade)\n");
    markdown.push_str("  - [Top Manifest Offenders](#top-manifest-offenders)\n");
    markdown.push_str("- [Facade Inventory](#facade-inventory)\n");
    markdown.push_str("- [Notes](#notes)\n\n");
}

fn write_fleet_repositories(markdown: &mut String, diagnostics: &FleetDiagnostics) {
    markdown.push_str("## Fleet Repositories\n\n");
    markdown.push_str("| Repository | Present | Git |\n");
    markdown.push_str("|---|---:|---:|\n");

    for repo in &diagnostics.repos {
        let _ = writeln!(
            markdown,
            "| `{}` | {} | {} |",
            repo.name,
            yes_no(repo.present),
            yes_no(repo.has_git)
        );
    }

    markdown.push('\n');
}

fn write_remediation_summary(markdown: &mut String, selected: &FilteredDiagnostics<'_>) {
    let fixable_issues = selected.fixable_count();
    let manual_review_issues = selected.manual_review_count();

    markdown.push_str("## Remediation Summary\n\n");

    if selected.issues.is_empty() {
        markdown.push_str("- No selected issues require action.\n\n");
        return;
    }

    let _ = writeln!(
        markdown,
        "- Automatically repairable: `{fixable_issues}` issue(s)."
    );
    let _ = writeln!(
        markdown,
        "- Manual review required: `{manual_review_issues}` issue(s)."
    );

    if selected.error_count() > 0 {
        markdown.push_str("- Resolve errors before performing broad warning cleanup.\n");
    }

    markdown.push('\n');

    write_repairability_issue_types(
        markdown,
        "### Automatically Repairable Issue Types",
        &selected.issues,
        true,
    );
    write_repairability_issue_types(
        markdown,
        "### Manual Review Issue Types",
        &selected.issues,
        false,
    );
}

fn write_repairability_issue_types(
    markdown: &mut String,
    heading: &str,
    issues: &[DiagnosticIssueRef<'_>],
    repairable: bool,
) {
    let mut summary = BTreeMap::<FacadeIssueCode, usize>::new();

    for issue in issues.iter().filter(|issue| issue.repairable == repairable) {
        *summary.entry(issue.code).or_default() += 1;
    }

    markdown.push_str(heading);
    markdown.push_str("\n\n");

    if summary.is_empty() {
        markdown.push_str("- None.\n\n");
        return;
    }

    let mut rows = summary.into_iter().collect::<Vec<_>>();

    rows.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));

    markdown.push_str("| Code | Count |\n");
    markdown.push_str("|---|---:|\n");

    for (code, count) in rows {
        let _ = writeln!(markdown, "| `{}` | {count} |", code.as_str());
    }

    markdown.push('\n');
}

fn write_facade_health(
    markdown: &mut String,
    diagnostics: &FleetDiagnostics,
    selected: &FilteredDiagnostics<'_>,
) {
    markdown.push_str("## Facade Diagnostic Health\n\n");

    let _ = writeln!(
        markdown,
        "- Facades inspected: `{}`",
        diagnostics.facade_count()
    );
    let _ = writeln!(
        markdown,
        "- Issues: `{}` (`{}` error(s), `{}` warning(s))",
        selected.selected_issue_count(),
        selected.error_count(),
        selected.warning_count()
    );
    let _ = writeln!(
        markdown,
        "- Automatically repairable: `{}`",
        selected.fixable_count()
    );
    let _ = writeln!(
        markdown,
        "- Manual review required: `{}`",
        selected.manual_review_count()
    );

    markdown.push('\n');

    write_issue_code_summary(markdown, "### Fleet Issue Summary", &selected.issues);
    write_issue_bucket_summary(markdown, "### Fleet Issue Area Summary", &selected.issues);
    write_facade_diagnostic_summary(markdown, diagnostics, &selected.issues);
    write_facade_top_offenders(
        markdown,
        diagnostics,
        &selected.issues,
        TOP_FACADE_OFFENDER_LIMIT,
    );
}

fn write_manifest_health(
    markdown: &mut String,
    diagnostics: &FleetDiagnostics,
    selected: &FilteredDiagnostics<'_>,
) {
    let selected_manifest_issues = manifest_issues(&selected.issues);

    markdown.push_str("## Cargo Manifest Health\n\n");

    let _ = writeln!(
        markdown,
        "- Facades inspected: `{}`",
        diagnostics.facade_count()
    );
    let _ = writeln!(
        markdown,
        "- Manifests inspected: `{}`",
        diagnostics.manifest_count()
    );
    let _ = writeln!(
        markdown,
        "- Issues: `{}` (`{}` error(s), `{}` warning(s))",
        selected_manifest_issues.len(),
        error_count(&selected_manifest_issues),
        warning_count(&selected_manifest_issues)
    );
    let _ = writeln!(
        markdown,
        "- Invalid crates.io category slugs: `{}`",
        invalid_category_count(&selected_manifest_issues)
    );

    markdown.push('\n');

    write_issue_code_summary(
        markdown,
        "### Manifest Issue Summary",
        &selected_manifest_issues,
    );
    write_issue_bucket_summary(
        markdown,
        "### Manifest Shape Summary",
        &selected_manifest_issues,
    );
    write_manifest_summary_by_facade(markdown, diagnostics, &selected_manifest_issues);
    write_manifest_top_offenders(
        markdown,
        diagnostics,
        &selected_manifest_issues,
        TOP_MANIFEST_OFFENDER_LIMIT,
    );
}

fn write_issue_code_summary(
    markdown: &mut String,
    heading: &str,
    issues: &[DiagnosticIssueRef<'_>],
) {
    if issues.is_empty() {
        return;
    }

    let mut summary = BTreeMap::<(&'static str, FacadeIssueCode), usize>::new();

    for issue in issues {
        let key = (issue.severity.as_str(), issue.code);
        *summary.entry(key).or_default() += 1;
    }

    let mut rows = summary
        .into_iter()
        .map(|((severity, code), count)| (severity, code, count))
        .collect::<Vec<_>>();

    rows.sort_by(|left, right| {
        right
            .2
            .cmp(&left.2)
            .then_with(|| left.0.cmp(right.0))
            .then_with(|| left.1.cmp(&right.1))
    });

    markdown.push_str(heading);
    markdown.push_str("\n\n");
    markdown.push_str("| Severity | Code | Count |\n");
    markdown.push_str("|---|---|---:|\n");

    for (severity, code, count) in rows {
        let _ = writeln!(markdown, "| `{severity}` | `{}` | {count} |", code.as_str());
    }

    markdown.push('\n');
}

fn write_issue_bucket_summary(
    markdown: &mut String,
    heading: &str,
    issues: &[DiagnosticIssueRef<'_>],
) {
    if issues.is_empty() {
        return;
    }

    let mut buckets = BTreeMap::<FacadeIssueBucket, usize>::new();

    for issue in issues {
        *buckets.entry(issue.bucket()).or_default() += 1;
    }

    let mut rows = buckets.into_iter().collect::<Vec<_>>();

    rows.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));

    markdown.push_str(heading);
    markdown.push_str("\n\n");
    markdown.push_str("| Shape Area | Issues |\n");
    markdown.push_str("|---|---:|\n");

    for (bucket, count) in rows {
        let _ = writeln!(markdown, "| {} | {count} |", bucket.as_str());
    }

    markdown.push('\n');
}

fn write_facade_diagnostic_summary(
    markdown: &mut String,
    diagnostics: &FleetDiagnostics,
    issues: &[DiagnosticIssueRef<'_>],
) {
    markdown.push_str("### Facade Diagnostic Summary\n\n");
    markdown.push_str(
        "| Status | Facade | Manifests | Issues | Errors | Warnings | Automatic | Manual |\n",
    );
    markdown.push_str("|---|---|---:|---:|---:|---:|---:|---:|\n");

    for facade in &diagnostics.facade_diagnostics {
        let selected = issues_for_facade(issues, &facade.facade.name);
        let errors = error_count(&selected);
        let warnings = warning_count(&selected);
        let automatic = repairable_issue_count(&selected);
        let manual = selected.len().saturating_sub(automatic);

        let _ = writeln!(
            markdown,
            "| {} | `{}` | {} | {} | {} | {} | {} | {} |",
            issue_status(errors, warnings),
            facade.facade.name,
            facade.manifest.manifest_count(),
            selected.len(),
            errors,
            warnings,
            automatic,
            manual
        );
    }

    markdown.push('\n');
}

fn write_facade_top_offenders(
    markdown: &mut String,
    diagnostics: &FleetDiagnostics,
    issues: &[DiagnosticIssueRef<'_>],
    limit: usize,
) {
    let mut facades_with_issues = diagnostics
        .facade_diagnostics
        .iter()
        .filter_map(|facade| {
            let selected = issues_for_facade(issues, &facade.facade.name);

            (!selected.is_empty()).then_some((facade, selected))
        })
        .collect::<Vec<_>>();

    if facades_with_issues.is_empty() {
        return;
    }

    facades_with_issues.sort_by(|left, right| {
        right
            .1
            .len()
            .cmp(&left.1.len())
            .then_with(|| left.0.facade.name.cmp(&right.0.facade.name))
    });

    markdown.push_str("### Top Facade Offenders\n\n");

    let _ = writeln!(
        markdown,
        "Showing the top {} facade(s) by total diagnostic issue count.",
        limit.min(facades_with_issues.len())
    );

    markdown.push('\n');
    markdown
        .push_str("| Rank | Status | Facade | Issues | Errors | Warnings | Automatic | Manual |\n");
    markdown.push_str("|---:|---|---|---:|---:|---:|---:|---:|\n");

    for (index, (facade, selected)) in facades_with_issues.iter().take(limit).enumerate() {
        let errors = error_count(selected);
        let warnings = warning_count(selected);
        let automatic = repairable_issue_count(selected);
        let manual = selected.len().saturating_sub(automatic);

        let _ = writeln!(
            markdown,
            "| {} | {} | `{}` | {} | {} | {} | {} | {} |",
            index + 1,
            issue_status(errors, warnings),
            facade.facade.name,
            selected.len(),
            errors,
            warnings,
            automatic,
            manual
        );
    }

    markdown.push('\n');
}

fn write_manifest_summary_by_facade(
    markdown: &mut String,
    diagnostics: &FleetDiagnostics,
    issues: &[DiagnosticIssueRef<'_>],
) {
    markdown.push_str("### Manifest Summary by Facade\n\n");
    markdown.push_str("| Status | Facade | Manifests | Errors | Warnings | Invalid Categories |\n");
    markdown.push_str("|---|---|---:|---:|---:|---:|\n");

    for facade in &diagnostics.facade_diagnostics {
        let selected = issues_for_facade(issues, &facade.facade.name);
        let errors = error_count(&selected);
        let warnings = warning_count(&selected);

        let _ = writeln!(
            markdown,
            "| {} | `{}` | {} | {} | {} | {} |",
            issue_status(errors, warnings),
            facade.facade.name,
            facade.manifest.manifest_count(),
            errors,
            warnings,
            invalid_category_count(&selected)
        );
    }

    markdown.push('\n');
}

fn write_manifest_top_offenders(
    markdown: &mut String,
    diagnostics: &FleetDiagnostics,
    issues: &[DiagnosticIssueRef<'_>],
    limit: usize,
) {
    let mut facades_with_issues = diagnostics
        .facade_diagnostics
        .iter()
        .filter_map(|facade| {
            let selected = issues_for_facade(issues, &facade.facade.name);

            (!selected.is_empty()).then_some((facade, selected))
        })
        .collect::<Vec<_>>();

    if facades_with_issues.is_empty() {
        return;
    }

    facades_with_issues.sort_by(|left, right| {
        right
            .1
            .len()
            .cmp(&left.1.len())
            .then_with(|| left.0.facade.name.cmp(&right.0.facade.name))
    });

    markdown.push_str("### Top Manifest Offenders\n\n");

    let _ = writeln!(
        markdown,
        "Showing the top {} facade(s) by manifest issue count.",
        limit.min(facades_with_issues.len())
    );

    markdown.push('\n');
    markdown.push_str(
        "| Rank | Status | Facade | Manifests | Issues | Errors | Warnings | Invalid Categories |\n",
    );
    markdown.push_str("|---:|---|---|---:|---:|---:|---:|---:|\n");

    for (index, (facade, selected)) in facades_with_issues.iter().take(limit).enumerate() {
        let errors = error_count(selected);
        let warnings = warning_count(selected);

        let _ = writeln!(
            markdown,
            "| {} | {} | `{}` | {} | {} | {} | {} | {} |",
            index + 1,
            issue_status(errors, warnings),
            facade.facade.name,
            facade.manifest.manifest_count(),
            selected.len(),
            errors,
            warnings,
            invalid_category_count(selected)
        );
    }

    markdown.push('\n');
}

fn write_facade_inventory(markdown: &mut String, diagnostics: &FleetDiagnostics) {
    markdown.push_str("## Facade Inventory\n\n");
    markdown.push_str(
        "| Overall status | Facade | Version | Git | Cargo.toml | crates/ | Child crates |\n",
    );
    markdown.push_str("|---|---|---:|---:|---:|---:|---:|\n");

    for diagnostics in &diagnostics.facade_diagnostics {
        let facade = &diagnostics.facade;
        let _ = writeln!(
            markdown,
            "| {} | `{}` | `{}` | {} | {} | {} | {} |",
            diagnostics.status(),
            facade.name,
            facade_version(&diagnostics.manifest).unwrap_or("<missing>"),
            yes_no(facade.has_git()),
            yes_no(facade.has_manifest()),
            yes_no(facade.has_crates_dir()),
            diagnostics.manifest.child_crate_count()
        );
    }

    markdown.push('\n');
}

fn manifest_issues<'a>(issues: &[DiagnosticIssueRef<'a>]) -> Vec<DiagnosticIssueRef<'a>> {
    issues
        .iter()
        .copied()
        .filter(|issue| issue.surface == DiagnosticSurface::Manifest)
        .collect()
}

fn issues_for_facade<'a>(
    issues: &[DiagnosticIssueRef<'a>],
    facade_name: &str,
) -> Vec<DiagnosticIssueRef<'a>> {
    issues
        .iter()
        .copied()
        .filter(|issue| issue.facade_name == facade_name)
        .collect()
}

fn error_count(issues: &[DiagnosticIssueRef<'_>]) -> usize {
    issues
        .iter()
        .filter(|issue| issue.severity == FacadeIssueSeverity::Error)
        .count()
}

fn warning_count(issues: &[DiagnosticIssueRef<'_>]) -> usize {
    issues
        .iter()
        .filter(|issue| issue.severity == FacadeIssueSeverity::Warning)
        .count()
}

fn repairable_issue_count(issues: &[DiagnosticIssueRef<'_>]) -> usize {
    issues.iter().filter(|issue| issue.repairable).count()
}

fn invalid_category_count(issues: &[DiagnosticIssueRef<'_>]) -> usize {
    issues
        .iter()
        .filter(|issue| issue.code == FacadeIssueCode::InvalidCategorySlug)
        .count()
}

fn issue_status(errors: usize, warnings: usize) -> &'static str {
    if errors > 0 {
        "error"
    } else if warnings > 0 {
        "warning"
    } else {
        "ok"
    }
}

fn write_notes(markdown: &mut String) {
    markdown.push_str("## Notes\n\n");
    markdown.push_str("- This report is generated from the local filesystem.\n");
    markdown.push_str("- Filters restrict status to selected findings. Overall fleet status includes all findings and repository inventory checks.\n");
    markdown.push_str("- `use-*` directories are treated as facade candidates in the fleet.\n");
    markdown.push_str(
        "- Every facade is inspected with the same canonical diagnostics used by an individual facade report.\n",
    );
    markdown.push_str(
        "- Full fleet issue totals include manifest, repository, tooling, CI/CD, release, documentation, and non-standard-path findings.\n",
    );
    markdown.push_str(
        "- Cargo manifest totals are retained as a separate subset for manifest migration planning.\n",
    );
    markdown
        .push_str("- Automatic counts include only edits that pass planning and preflight for `dev fix --all`.\n");
    markdown.push_str(
        "- Manual review includes migrations, skipped edits and replacement of existing managed files.\n",
    );
    markdown.push_str("- A facade needs a `.git` directory or a Git worktree file pointing to an existing directory.\n");
    markdown.push_str(
        "- `crates/` child counts exclude legacy same-named facade packages but manifest inspection still analyzes those packages for collisions.\n",
    );
    markdown.push_str(
        "- Manifest errors are treated as publish blockers because crates.io rejects invalid category slugs and other invalid Cargo metadata.\n",
    );
}
