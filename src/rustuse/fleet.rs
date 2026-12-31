//! Fleet orchestration for a local `RustUse` repository collection.

pub(crate) mod diagnostics;
pub(crate) mod discover;
pub(crate) mod fix;
pub(crate) mod inspect;
pub(crate) mod manifest;
pub(crate) mod publish;
pub(crate) mod report;

mod model;
mod render;

use crate::output::Output;
use crate::rustuse::diagnostics::{FilteredDiagnostics, IssueFilter};
use crate::rustuse::facade::fix::FacadeFixTarget;
use anyhow::{Result, ensure};
use diagnostics::FleetDiagnostics;
use std::path::Path;

pub(crate) fn run(
    command: &'static str,
    path: &Path,
    filter: &IssueFilter,
    deny_warnings: Option<bool>,
    targets: Option<&[FacadeFixTarget]>,
    output: Output,
) -> Result<()> {
    let fleet = output.result(command, FleetDiagnostics::inspect(path))?;
    let mut plans = Vec::new();
    let selected = if let Some(targets) = targets {
        FilteredDiagnostics::select(&fleet.facade_diagnostics, filter, |snapshot| {
            let default = fix::Preview::evaluate(snapshot, &[]);
            let eligible = default.planned.clone();
            plans.push(if targets.is_empty() {
                default
            } else {
                fix::Preview::evaluate(snapshot, targets)
            });
            eligible
        })
    } else {
        FilteredDiagnostics::from_fleet(&fleet, filter)
    };
    let response = model::Response::new(
        command,
        &fleet,
        &selected,
        filter.is_active(),
        deny_warnings,
        targets.map(|_| plans.as_slice()),
    );
    response.render(output)?;
    ensure!(
        response.complete,
        "{command} incomplete. See operational failures"
    );
    ensure!(
        response.passed != Some(false),
        "{command} failed validation"
    );
    Ok(())
}
