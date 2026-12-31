use super::model::Response;
use crate::output::Output;
use anyhow::Result;

impl Response<'_> {
    pub fn render(&self, output: Output) -> Result<()> {
        output.detail(format!(
            "{}: {} skipped links, {} operational inspection failures",
            self.command,
            self.skipped_links.len(),
            self.failures.len()
        ))?;
        if output.is_json() {
            return output.json(self);
        }
        let c = &self.counts;
        output.line(format!(
            "RustUse {} - fleet: {}",
            self.command,
            self.root.display()
        ))?;
        output.line(format!(
            "repositories present: {} | facades: {} | child crates: {} | manifests: {}",
            self.present_repositories, self.facades, self.child_crates, self.manifests
        ))?;
        output.line(format!(
            "overall: {} | selected: {} | complete: {}",
            c.overall_status, c.selected_status, self.complete
        ))?;
        output.line(format!(
            "issues: {}/{} selected | errors: {} | warnings: {} | fixable: {} | manual review: {}",
            c.selected_issues,
            c.total_issues,
            c.errors,
            c.warnings,
            c.fixable_issues,
            c.manual_review_issues
        ))?;
        output.line(format!(
            "migration candidates: {} | missing Git: {} | missing supporting repositories: {}",
            self.migration_candidates, self.facades_missing_git, self.missing_repositories
        ))?;
        if let Some(passed) = self.passed {
            output.line(format!("validation passed: {passed}"))?;
        }
        for failure in self.failures {
            output.line(format!(
                "{} failed for {}: {}",
                failure.stage,
                failure.path.display(),
                failure.message
            ))?;
        }
        for row in &self.results {
            output.line(format!(
                "{} ({:?}): {} errors, {} warnings, {} fixable, {} manual",
                row.name,
                row.architecture,
                row.counts.errors,
                row.counts.warnings,
                row.counts.fixable_issues,
                row.counts.manual_review_issues
            ))?;
            for issue in &row.issues {
                let path = issue
                    .path
                    .map_or_else(String::new, |p| format!(" [{}]", p.display()));
                let label = if issue.fixable { "fixable" } else { "manual" };
                output.line(format!(
                    "  {} {} ({label}): {}{path}",
                    issue.severity, issue.code, issue.message
                ))?;
            }
            if let Some(plan) = &row.plan {
                plan.write_text(output)?;
            }
            if let Some(reason) = row.blocked {
                output.line(format!("  blocked: {reason}"))?;
            }
        }
        if let Some(t) = &self.repairs {
            output.line(format!("{}: {} planned findings, {} files to modify, {} new files, {} blocked, {} unchanged, {} written, {} created",t.mode,t.planned_issues,t.files_modified,t.new_files,t.blocked_facades,t.unchanged_facades,t.files_written,t.files_created))?;
        }
        if let Some(report) = &self.qualification {
            report.render(output)?;
        }
        if let Some(e) = &self.execution {
            output.line(format!("execution: {} | {} selected, {} eligible, {} blocked, {} verified, {} failed, {} unattempted",e.status,e.selected,e.eligible,e.blocked,e.verified,e.failed,e.unattempted))?;
            if let Some(reason) = &e.reason {
                output.line(reason)?;
            }
            for row in &e.repositories {
                output.line(format!(
                    "{}: {} | {} published, {} reverted, {} resolved, {} skipped",
                    row.name,
                    row.status,
                    row.progress.published,
                    row.progress.reverted,
                    row.resolved,
                    row.skipped
                ))?;
                if row.unrelated_changes {
                    output.line("  unrelated working tree changes present")?;
                }
                if let Some(reason) = &row.reason {
                    output.line(reason)?;
                }
                for path in &row.progress.recovery {
                    output.line(format!("  inspect {}", path.display()))?;
                }
            }
        }
        Ok(())
    }
}
