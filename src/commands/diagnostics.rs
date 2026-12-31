//! Read-only facade commands share inspection, filtering and presentation.
//! Only validation commands turn selected findings into unsuccessful exits.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use clap::{Args, ValueEnum};
use serde::Serialize;

use super::DiagnosticFilterArgs;
use crate::output::Output;
use crate::rustuse::diagnostics::FilteredDiagnostics;
use crate::rustuse::facade::diagnostics::FacadeDiagnostics;

#[derive(Debug, Args)]
pub(crate) struct InspectArgs {
    #[arg(from_global)]
    fleet: bool,
    /// Path to one facade or a fleet root with --fleet.
    #[arg(default_value = ".", value_name = "PATH")]
    pub path: PathBuf,

    #[command(flatten)]
    filter: DiagnosticFilterArgs,
}

impl InspectArgs {
    pub(super) fn new(path: PathBuf) -> Self {
        Self {
            path,
            fleet: false,
            filter: DiagnosticFilterArgs::default(),
        }
    }
}

#[derive(Debug, Args)]
pub(crate) struct CheckArgs {
    #[command(flatten)]
    pub target: InspectArgs,

    /// Check target kind. Auto currently inspects a single facade.
    #[arg(long, value_enum, default_value_t = CheckKind::Auto)]
    pub kind: CheckKind,

    /// Also fail on selected warnings.
    #[arg(long)]
    pub deny_warnings: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum CheckKind {
    Auto,
    Facade,
}

#[derive(Serialize)]
struct Validation {
    kind: CheckKind,
    deny_warnings: bool,
    passed: bool,
}

#[derive(Serialize)]
struct Response<'a> {
    command: &'static str,
    status: &'static str,
    overall_status: &'static str,
    message: String,
    #[serde(flatten)]
    validation: Option<Validation>,
    root: &'a Path,
    // Preserve the CI schema for existing automation.
    facade: &'a Path,
    errors: usize,
    warnings: usize,
    total_issues: usize,
    selected_issues: usize,
    manifest_issues: usize,
    total_manifest_issues: usize,
    fixable_issues: usize,
    manual_review_issues: usize,
    issues: Vec<Issue<'a>>,
}

#[derive(Serialize)]
struct Issue<'a> {
    severity: &'static str,
    fixable: bool,
    code: &'static str,
    message: &'a str,
    path: Option<&'a Path>,
}

pub(super) fn check(command: &'static str, args: CheckArgs, output: Output) -> Result<()> {
    run(
        command,
        args.target,
        Some((args.kind, args.deny_warnings)),
        output,
    )
}

pub(super) fn inspect(command: &'static str, args: InspectArgs, output: Output) -> Result<()> {
    run(command, args, None, output)
}

fn run(
    command: &'static str,
    target: InspectArgs,
    check: Option<(CheckKind, bool)>,
    output: Output,
) -> Result<()> {
    if target.fleet {
        if matches!(check, Some((CheckKind::Facade, _))) {
            return output.result(
                command,
                Err(anyhow::anyhow!("--kind facade conflicts with --fleet")),
            );
        }
        return crate::rustuse::fleet::run(
            command,
            &target.path,
            &target.filter.issue_filter(),
            check.map(|(_, deny)| deny),
            None,
            output,
        );
    }
    let diagnostics = output.result(command, FacadeDiagnostics::inspect(&target.path))?;
    let selected = FilteredDiagnostics::from_facade(&diagnostics, &target.filter.issue_filter());
    let errors = selected.error_count();
    let warnings = selected.warning_count();
    let root = &diagnostics.facade.root;
    let label = match command {
        "ci check" => "CI check",
        "dev check" => "facade check",
        _ => "facade inspect",
    };
    let response = Response {
        command,
        status: selected.status(),
        overall_status: diagnostics.status(),
        message: format!(
            "RustUse {label} - root: {}; errors: {errors}; warnings: {warnings}",
            root.display()
        ),
        validation: check.map(|(kind, deny_warnings)| Validation {
            kind,
            deny_warnings,
            passed: errors == 0 && (!deny_warnings || warnings == 0),
        }),
        root,
        facade: root,
        errors,
        warnings,
        total_issues: selected.total_issue_count,
        selected_issues: selected.selected_issue_count(),
        manifest_issues: selected.manifest_issue_count(),
        total_manifest_issues: diagnostics.manifest.issue_count(),
        fixable_issues: selected.fixable_count(),
        manual_review_issues: selected.manual_review_count(),
        issues: selected
            .issues
            .iter()
            .map(|issue| Issue {
                severity: issue.severity.as_str(),
                fixable: issue.repairable,
                code: issue.code.as_str(),
                message: issue.message,
                path: issue.path,
            })
            .collect(),
    };
    render(output, &response)?;
    if let Some(validation) = response.validation
        && !validation.passed
    {
        bail!(
            "{command} failed with {errors} error(s) and {warnings} warning(s){}",
            if validation.deny_warnings {
                " (--deny-warnings enabled)"
            } else {
                ""
            }
        );
    }
    Ok(())
}

fn render(output: Output, response: &Response<'_>) -> Result<()> {
    if output.is_json() {
        return output.json(response);
    }
    output.line(&response.message)?;
    output.line(format!("status: {}", response.status))?;
    output.line(format!(
        "overall facade status: {}",
        response.overall_status
    ))?;
    output.line(format!(
        "issues: {}/{} selected",
        response.selected_issues, response.total_issues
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
    for issue in &response.issues {
        let path = issue
            .path
            .map_or_else(String::new, |path| format!(" [{}]", path.display()));
        output.line(format!(
            "{} {}: {}{}",
            issue.severity, issue.code, issue.message, path
        ))?;
    }
    Ok(())
}
