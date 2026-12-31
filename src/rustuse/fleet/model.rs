//! One ordered response shared by terminal and JSON renderers.
use super::{
    diagnostics::FleetDiagnostics,
    discover::FleetRepoEntry,
    fix::Preview,
    inspect::Failure,
    manifest::{Architecture, architecture},
};
use crate::rustuse::diagnostics::{DiagnosticIssueRef, FilteredDiagnostics};
use crate::rustuse::facade::fix::FacadeFixResponse;
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Serialize)]
pub(super) struct Issue<'a> {
    pub severity: &'static str,
    pub code: &'static str,
    pub bucket: &'static str,
    pub path: Option<&'a Path>,
    pub message: &'a str,
    pub fixable: bool,
    pub supported: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub planned: Option<bool>,
}

#[derive(Serialize)]
pub(super) struct Counts {
    pub selected_issues: usize,
    pub total_issues: usize,
    pub manifest_issues: usize,
    pub total_manifest_issues: usize,
    pub errors: usize,
    pub warnings: usize,
    pub fixable_issues: usize,
    pub manual_review_issues: usize,
    pub selected_status: &'static str,
    pub overall_status: &'static str,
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

impl Counts {
    pub(super) fn new(
        selection: &FilteredDiagnostics<'_>,
        total_manifest_issues: usize,
        overall_status: &'static str,
    ) -> Self {
        Self {
            selected_issues: selection.selected_issue_count(),
            total_issues: selection.total_issue_count,
            manifest_issues: selection.manifest_issue_count(),
            total_manifest_issues,
            errors: selection.error_count(),
            warnings: selection.warning_count(),
            fixable_issues: selection.fixable_count(),
            manual_review_issues: selection.manual_review_count(),
            selected_status: selection.status(),
            overall_status,
        }
    }
}

#[derive(Serialize)]
pub(super) struct Row<'a> {
    pub name: &'a str,
    pub root: &'a Path,
    pub has_git: bool,
    pub architecture: Architecture,
    pub child_crates: usize,
    pub manifests: usize,
    #[serde(flatten)]
    pub counts: Counts,
    pub issues: Vec<Issue<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<FacadeFixResponse<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked: Option<&'a str>,
    pub planning_failure: bool,
}

#[derive(Serialize)]
pub(super) struct Totals {
    pub mode: &'static str,
    pub files_changed: usize,
    pub new_files: usize,
    pub files_modified: usize,
    pub files_written: usize,
    pub files_created: usize,
    pub planned_issues: usize,
    pub blocked_facades: usize,
    pub unchanged_facades: usize,
    pub unsupported_issues: usize,
}

#[derive(Serialize)]
pub(super) struct Response<'a> {
    pub command: &'static str,
    pub subject: &'static str,
    pub root: &'a Path,
    pub fleet: &'a Path,
    pub fleet_name: &'a str,
    pub status: &'static str,
    pub complete: bool,
    pub failures: &'a [Failure],
    pub skipped_links: &'a [PathBuf],
    pub repositories: usize,
    pub present_repositories: usize,
    pub supporting_repositories: &'a [FleetRepoEntry],
    pub missing_repositories: usize,
    pub facades: usize,
    pub facades_with_git: usize,
    pub facades_missing_git: usize,
    pub migration_candidates: usize,
    pub child_crates: usize,
    pub manifests: usize,
    #[serde(flatten)]
    pub counts: Counts,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub passed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deny_warnings: Option<bool>,
    #[serde(flatten)]
    pub repairs: Option<Totals>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub execution: Option<super::execution::Execution>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub qualification: Option<super::qualification::Report>,
    pub results: Vec<Row<'a>>,
}

impl<'a> Response<'a> {
    pub fn new(
        command: &'static str,
        f: &'a FleetDiagnostics,
        selected: &FilteredDiagnostics<'a>,
        filtered: bool,
        deny_warnings: Option<bool>,
        plans: Option<&'a [Preview]>,
    ) -> Self {
        let mut results = Vec::new();
        let mut issues = selected.issues.iter().peekable();
        for (index, d) in f.facade_diagnostics.iter().enumerate() {
            let name = &d.facade.name;
            let preview = plans.map(|p| &p[index]);
            // Filtering preserves facade and issue order, including duplicate codes.
            let mut local = FilteredDiagnostics {
                issues: Vec::new(),
                total_issue_count: d.issues.len(),
            };
            let mut findings = Vec::new();
            for (i, source) in d.issues.iter().enumerate() {
                let Some(issue) =
                    issues.next_if(|issue| issue.facade_name == name && issue.index == i)
                else {
                    continue;
                };
                local.issues.push(*issue);
                findings.push(Issue::new(
                    *issue,
                    source.repair.is_some(),
                    preview.map(|p| p.planned.contains(&i)),
                ));
            }
            results.push(Row {
                name,
                root: &d.facade.root,
                has_git: d.facade.has_git(),
                architecture: architecture(&d.manifest),
                child_crates: d.manifest.child_crate_count(),
                manifests: d.manifest.manifest_count(),
                counts: Counts::new(&local, d.manifest.issue_count(), d.status()),
                issues: findings,
                plan: preview
                    .and_then(|p| p.result.as_ref())
                    .map(|r| r.response(command)),
                blocked: preview.and_then(|p| p.blocked.as_deref()),
                planning_failure: preview.is_some_and(|p| p.operational),
            });
        }
        let complete = f.failures.is_empty() && !results.iter().any(|r| r.planning_failure);
        let counts = Counts::new(selected, f.manifest_issue_count(), f.status());
        let passed = deny_warnings.map(|deny| {
            complete && !results.is_empty() && counts.errors == 0 && (!deny || counts.warnings == 0)
        });
        let repairs = plans.map(|plans| {
            let files_changed = results
                .iter()
                .filter_map(|r| r.plan.as_ref())
                .map(|p| p.files_changed)
                .sum();
            let new_files = results
                .iter()
                .filter_map(|r| r.plan.as_ref())
                .map(|p| p.new_files)
                .sum();
            Totals {
                mode: "dry-run",
                files_changed,
                new_files,
                files_modified: files_changed - new_files,
                files_written: 0,
                files_created: 0,
                planned_issues: plans.iter().map(|p| p.planned.len()).sum(),
                blocked_facades: results.iter().filter(|r| r.blocked.is_some()).count(),
                unchanged_facades: results
                    .iter()
                    .filter(|r| r.plan.as_ref().is_some_and(|p| p.files_changed == 0))
                    .count(),
                unsupported_issues: results
                    .iter()
                    .flat_map(|r| &r.issues)
                    .filter(|i| !i.supported)
                    .count(),
            }
        });
        Self {
            command,
            subject: "fleet",
            root: &f.fleet,
            fleet: &f.fleet,
            fleet_name: &f.name,
            status: if complete {
                report_status(f, selected, filtered)
            } else {
                "error"
            },
            complete,
            failures: &f.failures,
            skipped_links: &f.skipped_links,
            repositories: f.repos.len(),
            present_repositories: f.present_repositories(),
            supporting_repositories: &f.repos,
            missing_repositories: f.missing_fleet_repo_count(),
            facades: f.facade_count(),
            facades_with_git: f.facade_git_count(),
            facades_missing_git: f.missing_facade_git_count(),
            migration_candidates: results
                .iter()
                .filter(|r| r.architecture == Architecture::LegacyVirtual)
                .count(),
            child_crates: f.child_crate_count(),
            manifests: f.manifest_count(),
            counts,
            passed,
            deny_warnings,
            repairs,
            execution: None,
            qualification: None,
            results,
        }
    }
}

impl<'a> Issue<'a> {
    fn new(issue: DiagnosticIssueRef<'a>, supported: bool, planned: Option<bool>) -> Self {
        Self {
            severity: issue.severity.as_str(),
            code: issue.code.as_str(),
            bucket: issue.bucket().as_str(),
            path: issue.path,
            message: issue.message,
            fixable: issue.repairable,
            supported,
            planned,
        }
    }
}
