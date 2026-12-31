//! Renders facade repair results.
//!
//! This module formats repair summaries for terminal and JSON output. It does
//! not inspect repositories, transform manifests, or write files.

use std::path::Path;

use anyhow::Result;
use serde::Serialize;

use crate::output::Output;

use super::RepairResult;
use super::model::{FacadeFixChange, FacadeFixPlan, FacadeFixSummary, SkippedRepair};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum FacadeFixStatus {
    Ok,
    Fixed,
    DryRun,
    Review,
}

impl FacadeFixStatus {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Fixed => "fixed",
            Self::DryRun => "dry-run",
            Self::Review => "review",
        }
    }
}

#[derive(Debug, Serialize)]
pub(crate) struct FacadeFixResponse<'a> {
    command: &'static str,
    status: &'static str,
    root: &'a Path,
    mode: &'static str,
    files_inspected: usize,
    pub(crate) files_changed: usize,
    files_written: usize,
    pub(crate) new_files: usize,
    files_created: usize,
    files_unchanged: usize,
    issues_selected: usize,
    source_issues: Vec<FacadeFixSourceIssueResponse<'a>>,
    changes: &'a [FacadeFixChange],
    skipped: &'a [SkippedRepair],
}

#[derive(Debug, Serialize)]
struct FacadeFixSourceIssueResponse<'a> {
    code: &'static str,
    path: Option<&'a Path>,
}

impl RepairResult {
    pub(crate) fn response(&self, command: &'static str) -> FacadeFixResponse<'_> {
        let plan = &self.plan;
        let summary = &self.summary;
        FacadeFixResponse {
            command,
            status: summary_status(plan, summary).as_str(),
            root: &plan.root,
            mode: self.mode.as_str(),
            files_inspected: summary.files_inspected,
            files_changed: summary.files_changed,
            files_written: summary.files_written(),
            new_files: plan.new_files(),
            files_created: summary.files_created,
            files_unchanged: summary.files_unchanged,
            issues_selected: plan.source_issues.len(),
            source_issues: plan
                .source_issues
                .iter()
                .map(|issue| FacadeFixSourceIssueResponse {
                    code: issue.code.as_str(),
                    path: issue.path.as_deref(),
                })
                .collect(),
            skipped: &plan.skipped,
            changes: &summary.changes,
        }
    }

    pub(crate) fn render(&self, command: &'static str, output: Output) -> Result<()> {
        let response = self.response(command);
        if output.is_json() {
            output.json(&response)
        } else {
            response.write_text(output)
        }
    }
}

impl FacadeFixResponse<'_> {
    pub(crate) fn write_text(&self, output: Output) -> Result<()> {
        output.line(format!(
            "RustUse {} - root: {}",
            self.command,
            self.root.display()
        ))?;
        output.line(format!("mode: {}", self.mode))?;
        output.line(format!("status: {}", self.status))?;
        output.line(format!("issues selected: {}", self.issues_selected))?;
        output.line(format!("files inspected: {}", self.files_inspected))?;
        output.line(format!("files changed: {} (planned)", self.files_changed))?;
        output.line(format!("new files planned: {}", self.new_files))?;
        output.line(format!("files written: {}", self.files_written))?;
        output.line(format!("files created: {}", self.files_created))?;
        output.line(format!("files unchanged: {}", self.files_unchanged))?;

        for skipped in self.skipped {
            output.line(format!(
                "skipped {} ({}): {}",
                skipped.path.display(),
                skipped.code,
                skipped.reason
            ))?;
        }

        if self.changes.is_empty() {
            return Ok(());
        }
        output.line("")?;
        output.line("planned changes:")?;
        for change in self.changes {
            let action = match (change.new_file, change.wrote) {
                (true, true) => "created",
                (true, false) => "would create",
                (false, true) => "wrote",
                (false, false) => "would write",
            };
            output.line(format!("- {action}: {}", change.path.display()))?;
        }
        Ok(())
    }
}

fn summary_status(plan: &FacadeFixPlan, summary: &FacadeFixSummary) -> FacadeFixStatus {
    if !plan.skipped.is_empty() {
        return FacadeFixStatus::Review;
    }
    if !summary.has_changes() {
        return FacadeFixStatus::Ok;
    }

    if summary.files_written() == plan.files_changed() {
        return FacadeFixStatus::Fixed;
    }

    FacadeFixStatus::DryRun
}
