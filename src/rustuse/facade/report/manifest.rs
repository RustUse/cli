use std::collections::BTreeMap;

use crate::rustuse::diagnostics::{DiagnosticIssueRef, DiagnosticSurface, FilteredDiagnostics};
use crate::rustuse::facade::codes::FacadeIssueCode;
use crate::rustuse::facade::diagnostics::FacadeDiagnostics;
use crate::rustuse::facade::issue::FacadeIssueSeverity;
use crate::rustuse::facade::manifest::FacadeManifestReport;
use crate::rustuse::report::destination::report_path;

pub(crate) fn write_manifest_health(
    markdown: &mut String,
    diagnostics: &FacadeDiagnostics,
    selected: &FilteredDiagnostics<'_>,
) {
    let report = &diagnostics.manifest;
    let manifest_issues = selected
        .issues
        .iter()
        .filter(|issue| issue.surface == DiagnosticSurface::Manifest)
        .collect::<Vec<_>>();
    let errors = manifest_issues
        .iter()
        .filter(|issue| issue.severity == FacadeIssueSeverity::Error)
        .count();
    let warnings = manifest_issues.len().saturating_sub(errors);
    let status = if errors > 0 {
        "error"
    } else if warnings > 0 {
        "warning"
    } else {
        "ok"
    };

    markdown.push_str("## Cargo Manifest Health\n\n");

    markdown.push_str(&format!("- Status: **{status}**\n"));
    markdown.push_str(&format!(
        "- Manifests inspected: `{}`\n",
        report.manifest_count()
    ));
    markdown.push_str(&format!("- Issues: `{}`\n", manifest_issues.len()));
    markdown.push_str(&format!("- Errors: `{errors}`\n"));
    markdown.push_str(&format!("- Warnings: `{warnings}`\n"));
    markdown.push_str(&format!(
        "- Invalid crates.io category slugs: `{}`\n\n",
        manifest_issues
            .iter()
            .filter(|issue| issue.code == FacadeIssueCode::InvalidCategorySlug)
            .count()
    ));

    write_manifest_issue_summary(markdown, &manifest_issues);
    write_manifest_inventory(markdown, report, &manifest_issues);
    write_manifest_issues(markdown, diagnostics, &manifest_issues);
}

fn write_manifest_issue_summary(markdown: &mut String, issues: &[&DiagnosticIssueRef<'_>]) {
    let mut summary = BTreeMap::<(&'static str, FacadeIssueCode), usize>::new();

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
        markdown.push_str(&format!(
            "| `{severity}` | `{}` | {count} |\n",
            code.as_str()
        ));
    }

    markdown.push('\n');
}

fn write_manifest_inventory(
    markdown: &mut String,
    report: &FacadeManifestReport,
    issues: &[&DiagnosticIssueRef<'_>],
) {
    markdown.push_str("### Manifest Inventory\n\n");
    markdown.push_str("| Kind | Package | Status | Issues | Manifest |\n");
    markdown.push_str("|---|---|---:|---:|---|\n");

    for manifest in report.manifests.iter().filter(|m| m.present) {
        let package = manifest.package_name.as_deref().unwrap_or("<none>");
        let display_path = report_path(&manifest.path);
        let selected = issues
            .iter()
            .filter(|issue| issue.path == Some(manifest.path.as_path()))
            .collect::<Vec<_>>();
        let status = if selected
            .iter()
            .any(|issue| issue.severity == FacadeIssueSeverity::Error)
        {
            "error"
        } else if selected.is_empty() {
            "ok"
        } else {
            "warning"
        };

        markdown.push_str(&format!(
            "| `{}` | `{}` | {} | {} | `{}` |\n",
            manifest.kind.as_str(),
            package,
            status,
            selected.len(),
            display_path
        ));
    }

    markdown.push('\n');
}

fn write_manifest_issues(
    markdown: &mut String,
    diagnostics: &FacadeDiagnostics,
    issues: &[&DiagnosticIssueRef<'_>],
) {
    let report = &diagnostics.manifest;

    if issues.is_empty() {
        if diagnostics.facade.crate_count() == 0 {
            markdown.push_str("- No child crate manifests were discovered.\n\n");
        }

        return;
    }

    markdown.push_str("### Manifest Issues\n\n");

    for manifest in &report.manifests {
        let selected = issues
            .iter()
            .filter(|issue| issue.path == Some(manifest.path.as_path()))
            .collect::<Vec<_>>();

        if selected.is_empty() {
            continue;
        }

        let display_path = report_path(&manifest.path);

        markdown.push_str(&format!("#### `{display_path}`\n\n"));
        markdown.push_str(&format!("- Kind: `{}`\n", manifest.kind.as_str()));
        let status = if selected
            .iter()
            .any(|issue| issue.severity == FacadeIssueSeverity::Error)
        {
            "error"
        } else {
            "warning"
        };
        markdown.push_str(&format!("- Status: **{status}**\n"));

        if let Some(package_name) = &manifest.package_name {
            markdown.push_str(&format!("- Package: `{package_name}`\n"));
        }

        markdown.push_str("- Issues:\n");

        for issue in selected {
            markdown.push_str(&format!(
                "  - **{}** `{}`: {}\n",
                issue.severity.as_str(),
                issue.code.as_str(),
                issue.message
            ));
        }

        markdown.push('\n');
    }

    if diagnostics.facade.crate_count() == 0 {
        markdown.push_str("- No child crate manifests were discovered.\n\n");
    }
}
