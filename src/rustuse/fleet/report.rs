//! Markdown report generation for a local `RustUse` fleet.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::Serialize;

use crate::output::Output;
use crate::rustuse::diagnostics::{DiagnosticIssueRef, FilteredDiagnostics, IssueFilter};
use crate::rustuse::facade::codes::FacadeIssueBucket;
use crate::rustuse::facade::issue::FacadeIssueSeverity;
use crate::rustuse::fleet::diagnostics::FleetDiagnostics;
use crate::rustuse::fleet::discover::{FleetFacadeEntry, display_version};
use crate::rustuse::report::markdown::{write_markdown_report, yes_no};

const FLEET_REPORT_FILE_NAME: &str = "rustuse-fleet-report.md";
const TOP_MANIFEST_OFFENDER_LIMIT: usize = 15;

#[derive(Debug, Serialize)]
struct FleetReportResponse {
    command: &'static str,
    status: String,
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
    manifest_issues: usize,
    total_manifest_issues: usize,
    errors: usize,
    warnings: usize,
    invalid_categories: usize,
}

pub(crate) fn generate_markdown_report(
    diagnostics: &FleetDiagnostics,
    filter: &IssueFilter,
    output: Output,
) -> Result<()> {
    let selected = FilteredDiagnostics::from_fleet(diagnostics, filter);
    let report = build_report(diagnostics, &selected, filter.is_active());
    let output_path = default_fleet_report_path(&diagnostics.fleet);

    write_markdown_report(&output_path, &report)?;

    let response = FleetReportResponse {
        command: "fleet report",
        status: diagnostics.status().to_owned(),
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
        manifest_issues: selected.selected_issue_count(),
        total_manifest_issues: selected.total_issue_count,
        errors: selected.error_count(),
        warnings: selected.warning_count(),
        invalid_categories: selected
            .issues
            .iter()
            .filter(|issue| {
                issue.code == crate::rustuse::facade::codes::FacadeIssueCode::InvalidCategorySlug
            })
            .count(),
    };

    render(output, &response)
}

fn render(output: Output, response: &FleetReportResponse) -> Result<()> {
    if output.is_json() {
        return output.json(response);
    }

    output.line(format!(
        "RustUse fleet report - fleet: {}",
        response.fleet.display()
    ))?;
    output.line(format!("status: {}", response.status))?;
    output.line(format!("facades: {}", response.facades))?;
    output.line(format!("child crates: {}", response.child_crates))?;
    output.line(format!("manifests: {}", response.manifests))?;
    output.line(format!("errors: {}", response.errors))?;
    output.line(format!("warnings: {}", response.warnings))?;
    output.line(format!(
        "manifest issues: {}/{} selected",
        response.manifest_issues, response.total_manifest_issues
    ))?;
    output.line(format!("wrote: {}", response.output.display()))
}

fn default_fleet_report_path(fleet: &Path) -> PathBuf {
    fleet.join(FLEET_REPORT_FILE_NAME)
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
        "- Cargo manifest issues: `{}` (`{}` error(s), `{}` warning(s))",
        selected.selected_issue_count(),
        selected.error_count(),
        selected.warning_count()
    );
    if filter_active {
        let _ = writeln!(
            markdown,
            "- Total Cargo manifest issues: `{}`",
            selected.total_issue_count
        );
    }
    let _ = writeln!(
        markdown,
        "- Invalid crates.io category slugs: `{}`",
        selected
            .issues
            .iter()
            .filter(|issue| {
                issue.code == crate::rustuse::facade::codes::FacadeIssueCode::InvalidCategorySlug
            })
            .count()
    );
    let _ = writeln!(markdown, "- Status: **{}**", diagnostics.status());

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

fn write_manifest_health(
    markdown: &mut String,
    diagnostics: &FleetDiagnostics,
    selected: &FilteredDiagnostics<'_>,
) {
    markdown.push_str("## Cargo Manifest Health\n\n");

    let _ = writeln!(
        markdown,
        "- Facades inspected: `{}`",
        diagnostics.manifests.len()
    );
    let _ = writeln!(
        markdown,
        "- Manifests inspected: `{}`",
        diagnostics.manifest_count()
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
        "- Invalid crates.io category slugs: `{}`",
        selected
            .issues
            .iter()
            .filter(|issue| {
                issue.code == crate::rustuse::facade::codes::FacadeIssueCode::InvalidCategorySlug
            })
            .count()
    );

    markdown.push('\n');

    write_manifest_issue_summary(markdown, &selected.issues);
    write_manifest_shape_summary(markdown, &selected.issues);
    write_manifest_summary_by_facade(markdown, diagnostics, &selected.issues);
    write_manifest_top_offenders(
        markdown,
        diagnostics,
        &selected.issues,
        TOP_MANIFEST_OFFENDER_LIMIT,
    );
}

fn write_manifest_issue_summary(markdown: &mut String, issues: &[DiagnosticIssueRef<'_>]) {
    let mut summary =
        BTreeMap::<(&'static str, crate::rustuse::facade::codes::FacadeIssueCode), usize>::new();

    for issue in issues {
        let key = (issue.severity.as_str(), issue.code);
        *summary.entry(key).or_default() += 1;
    }

    if summary.is_empty() {
        return;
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

    markdown.push_str("### Manifest Issue Summary\n\n");
    markdown.push_str("| Severity | Code | Count |\n");
    markdown.push_str("|---|---|---:|\n");

    for (severity, code, count) in rows {
        let _ = writeln!(markdown, "| `{severity}` | `{}` | {count} |", code.as_str());
    }

    markdown.push('\n');
}

fn write_manifest_shape_summary(markdown: &mut String, issues: &[DiagnosticIssueRef<'_>]) {
    let mut buckets = BTreeMap::<FacadeIssueBucket, usize>::new();

    for issue in issues {
        *buckets.entry(issue.bucket()).or_default() += 1;
    }

    if buckets.is_empty() {
        return;
    }

    let mut rows = buckets.into_iter().collect::<Vec<_>>();

    rows.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));

    markdown.push_str("### Manifest Shape Summary\n\n");
    markdown.push_str("| Shape Area | Issues |\n");
    markdown.push_str("|---|---:|\n");

    for (bucket, count) in rows {
        let _ = writeln!(markdown, "| {} | {count} |", bucket.as_str());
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

    for report in &diagnostics.manifests {
        let selected = issues
            .iter()
            .filter(|issue| issue.facade_name == report.facade_name)
            .collect::<Vec<_>>();
        let errors = selected
            .iter()
            .filter(|issue| issue.severity == FacadeIssueSeverity::Error)
            .count();
        let warnings = selected.len().saturating_sub(errors);
        let status = if errors > 0 {
            "error"
        } else if warnings > 0 {
            "warning"
        } else {
            "ok"
        };
        let _ = writeln!(
            markdown,
            "| {} | `{}` | {} | {} | {} | {} |",
            status,
            report.facade_name,
            report.manifest_count(),
            errors,
            warnings,
            selected
                .iter()
                .filter(|issue| issue.code
                    == crate::rustuse::facade::codes::FacadeIssueCode::InvalidCategorySlug)
                .count()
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
    let mut reports_with_issues = diagnostics
        .manifests
        .iter()
        .filter_map(|report| {
            let selected = issues
                .iter()
                .filter(|issue| issue.facade_name == report.facade_name)
                .collect::<Vec<_>>();
            (!selected.is_empty()).then_some((report, selected))
        })
        .collect::<Vec<_>>();

    if reports_with_issues.is_empty() {
        return;
    }

    reports_with_issues.sort_by(|left, right| {
        right
            .1
            .len()
            .cmp(&left.1.len())
            .then_with(|| left.0.facade_name.cmp(&right.0.facade_name))
    });

    markdown.push_str("### Top Manifest Offenders\n\n");

    let _ = writeln!(
        markdown,
        "Showing the top {} facade(s) by manifest issue count.",
        limit.min(reports_with_issues.len())
    );

    markdown.push('\n');
    markdown.push_str(
        "| Rank | Status | Facade | Manifests | Issues | Errors | Warnings | Invalid Categories |\n",
    );
    markdown.push_str("|---:|---|---|---:|---:|---:|---:|---:|\n");

    for (index, (report, selected)) in reports_with_issues.iter().take(limit).enumerate() {
        let errors = selected
            .iter()
            .filter(|issue| issue.severity == FacadeIssueSeverity::Error)
            .count();
        let warnings = selected.len().saturating_sub(errors);
        let status = if errors > 0 { "error" } else { "warning" };
        let _ = writeln!(
            markdown,
            "| {} | {} | `{}` | {} | {} | {} | {} | {} |",
            index + 1,
            status,
            report.facade_name,
            report.manifest_count(),
            selected.len(),
            errors,
            warnings,
            selected
                .iter()
                .filter(|issue| issue.code
                    == crate::rustuse::facade::codes::FacadeIssueCode::InvalidCategorySlug)
                .count()
        );
    }

    markdown.push('\n');
}

fn write_facade_inventory(markdown: &mut String, diagnostics: &FleetDiagnostics) {
    markdown.push_str("## Facade Inventory\n\n");
    markdown
        .push_str("| Status | Facade | Version | Git | Cargo.toml | crates/ | Child crates |\n");
    markdown.push_str("|---|---|---:|---:|---:|---:|---:|\n");

    for facade in &diagnostics.facades {
        let _ = writeln!(
            markdown,
            "| {} | `{}` | {} | {} | {} | {} | {} |",
            facade.status(),
            facade.name,
            display_markdown_version(facade),
            yes_no(facade.has_git),
            yes_no(facade.has_cargo_toml),
            yes_no(facade.has_crates_dir),
            facade.child_crate_count
        );
    }

    markdown.push('\n');
}

fn display_markdown_version(facade: &FleetFacadeEntry) -> String {
    format!("`{}`", display_version(&facade.version))
}

fn write_notes(markdown: &mut String) {
    markdown.push_str("## Notes\n\n");
    markdown.push_str("- This report is generated from the local filesystem.\n");
    markdown.push_str("- `use-*` directories are treated as facade candidates in the Fleet.\n");
    markdown.push_str("- A facade repository is expected to contain its own `.git` directory.\n");
    markdown.push_str(
        "- `crates/` child counts only include direct child directories with `Cargo.toml`.\n",
    );
    markdown.push_str(
        "- Manifest errors are treated as publish blockers because crates.io rejects invalid category slugs and other invalid Cargo metadata.\n",
    );
}
