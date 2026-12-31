//! One in-memory plan per repository. The batch retains backups through verification.
mod model;
mod preflight;
mod verify;

use super::{diagnostics::FleetDiagnostics, fix::Preview, model::Response, selection};
use crate::{
    output::Output,
    rustuse::facade::fix::{FacadeFixOptions, apply::batch::Batch, identity::Identity},
};
use anyhow::{Context, Result, ensure};
use dialoguer::Confirm;
pub(super) use model::Execution;
use model::Outcome;
use preflight::Ready;
use std::{collections::BTreeSet, path::Path};

pub(crate) struct Request<'a> {
    pub names: &'a [String],
    pub options: &'a FacadeFixOptions,
    pub yes: bool,
    pub qualify: bool,
    pub baseline: Option<&'a Path>,
}

pub(super) struct Scope<'a> {
    pub input: &'a Path,
    pub root: Identity,
    pub inventory: usize,
    pub fleet: &'a FleetDiagnostics,
    pub plans: &'a [Preview],
    pub request: Request<'a>,
}

impl Scope<'_> {
    fn boundary(&self) -> Result<()> {
        ensure!(
            selection::root(self.input)? == self.root
                && selection::root(&self.fleet.fleet)? == self.root,
            "fleet identity changed"
        );
        selection::validate(self.fleet, !self.request.names.is_empty())
    }

    fn check(&self, ready: &[Option<Ready>], i: usize) -> Result<()> {
        let state = ready[i].as_ref().context("missing preflight")?;
        let plan = &self.plans[i].result.as_ref().context("missing plan")?.plan;
        state.check(&self.fleet.facade_diagnostics[i], plan)
    }

    pub fn run(&self, response: &mut Response<'_>, output: Output) -> Result<bool> {
        self.run_with(
            response,
            output,
            || {
                Confirm::new()
                    .with_prompt("Apply these fleet repairs?")
                    .default(false)
                    .interact()
                    .unwrap_or(false)
            },
            |_| Ok(()),
        )
    }

    fn run_with(
        &self,
        response: &mut Response<'_>,
        output: Output,
        confirm: impl FnOnce() -> bool,
        verify_hook: impl Fn(usize) -> Result<()>,
    ) -> Result<bool> {
        let write = self.request.options.mode.writes_files();
        let mut execution = Execution {
            inventory_facades: self.inventory,
            selected: self.plans.len()
                + self
                    .fleet
                    .failures
                    .iter()
                    .filter(|f| f.stage == "inspection")
                    .count(),
            status: "preview",
            ..Execution::default()
        };
        let mut ids = BTreeSet::new();
        let mut ready = Vec::new();
        for (d, p) in self.fleet.facade_diagnostics.iter().zip(self.plans) {
            let mut row = Outcome {
                name: d.facade.name.clone(),
                planned: p.planned.len(),
                remaining: Some(d.issues.len()),
                ..Outcome::default()
            };
            let result = (|| {
                let plan = &p.result.as_ref().context("repair planning blocked")?.plan;
                row.skipped = plan.skipped.len();
                let state = Ready::capture(d, plan)?;
                ensure!(ids.insert(state.id), "aliased repository");
                row.unrelated_changes = state.git.unrelated_changes;
                row.status = if plan.is_empty() {
                    "unchanged"
                } else {
                    "eligible"
                };
                Ok::<_, anyhow::Error>(state)
            })();
            if let Err(e) = &result {
                row.status = "blocked";
                row.reason = Some(e.to_string());
            }
            ready.push(result.ok());
            execution.repositories.push(row);
        }
        for failure in self
            .fleet
            .failures
            .iter()
            .filter(|f| f.stage == "inspection")
        {
            execution.repositories.push(Outcome {
                name: super::inspect::display_name(&failure.path).to_owned(),
                status: "blocked",
                reason: Some("inspection failed".into()),
                ..Outcome::default()
            });
        }
        execution.summarize();
        if let Err(error) = self.boundary() {
            execution.reason = Some(error.to_string());
        }
        let blocked = execution.reason.is_some() || execution.blocked > 0;
        if write {
            for row in &mut execution.repositories {
                if row.status == "eligible" {
                    row.status = "unattempted";
                }
            }
            execution.status = if blocked {
                "blocked"
            } else if execution.eligible == execution.unchanged {
                "unchanged"
            } else {
                "awaiting-confirmation"
            };
            execution.summarize();
            if execution.status == "awaiting-confirmation" {
                if !self.request.yes {
                    response.execution = Some(execution);
                    response.render(output)?;
                    output.line("Earlier verified repositories remain changed if a later repair fails. Recovery is best effort.")?;
                    execution = response.execution.take().context("missing execution")?;
                    if !confirm() {
                        execution.status = "cancelled";
                    }
                }
                if execution.status != "cancelled" {
                    self.execute(&ready, &mut execution, verify_hook);
                }
            }
            if let Some(t) = &mut response.repairs {
                t.mode = "write";
                for row in &execution.repositories {
                    t.files_written += row.progress.published - row.progress.reverted;
                    t.files_created += row.progress.created - row.progress.reverted_creations;
                }
            }
        }
        execution.summarize();
        execution.repositories.sort_by(|a, b| a.name.cmp(&b.name));
        let success = !write || matches!(execution.status, "verified" | "unchanged");
        response.execution = Some(execution);
        Ok(success)
    }

    fn execute(
        &self,
        ready: &[Option<Ready>],
        execution: &mut Execution,
        verify_hook: impl Fn(usize) -> Result<()>,
    ) {
        if let Err(error) = self.boundary() {
            execution.reason = Some(error.to_string());
            execution.status = "blocked";
            return;
        }
        for i in 0..ready.len() {
            if let Err(error) = self.check(ready, i) {
                let row = &mut execution.repositories[i];
                row.status = "blocked";
                row.reason = Some(error.to_string());
                execution.status = "blocked";
                return;
            }
        }
        let mut completed = false;
        for (i, row) in execution.repositories.iter_mut().enumerate() {
            if row.status == "unchanged" {
                continue;
            }
            let result = (|| {
                self.boundary()?;
                self.check(ready, i)?;
                let d = &self.fleet.facade_diagnostics[i];
                let preview = &self.plans[i];
                let plan = &preview.result.as_ref().context("missing plan")?.plan;
                let state = ready[i].as_ref().context("missing preflight")?;
                let batch = Batch::stage_checked(
                    &state.dir,
                    &plan.changes,
                    &mut row.progress,
                    |path, id| state.staged(path, id),
                )
                .context("staging failed")?
                .validate(&mut row.progress, || {
                    crate::rustuse::facade::fix::guard::verify_manifests(&state.dir, d)
                })?;
                batch.finish(&mut row.progress, || {
                    verify_hook(i)?;
                    self.boundary()?;
                    ensure!(
                        selection::root(&plan.root)? == state.id,
                        "repository replaced"
                    );
                    row.remaining = Some(verify::after(d, preview, &self.request.options.targets)?);
                    Ok(())
                })?;
                Ok::<_, anyhow::Error>(())
            })();
            if let Err(error) = result {
                row.reason = Some(error.to_string());
                row.remaining = None;
                row.status = if !row.progress.recovery.is_empty() {
                    "recovery-required"
                } else if row.progress.reverted > 0 {
                    "rolled-back"
                } else {
                    "failed"
                };
                execution.status = if completed { "partial" } else { row.status };
                return;
            }
            row.status = "verified";
            row.resolved = row.planned;
            completed = true;
        }
        execution.status = "verified";
    }
}

#[cfg(test)]
mod tests;
