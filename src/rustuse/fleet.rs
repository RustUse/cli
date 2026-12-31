//! Fleet orchestration for a local `RustUse` repository collection.

pub(crate) mod diagnostics;
pub(crate) mod discover;
pub(crate) mod fix;
pub(crate) mod inspect;
pub(crate) mod manifest;
pub(crate) mod publish;
pub(crate) mod report;

pub(crate) mod execution;
mod model;
mod qualification;
mod render;
mod selection;

use crate::output::Output;
use crate::rustuse::diagnostics::{FilteredDiagnostics, IssueFilter};

use anyhow::{Result, ensure};
use diagnostics::FleetDiagnostics;
use std::path::Path;

pub(crate) fn run(
    command: &'static str,
    path: &Path,
    filter: &IssueFilter,
    deny_warnings: Option<bool>,
    request: Option<execution::Request<'_>>,
    output: Output,
) -> Result<()> {
    let root = output.result(
        command,
        request.as_ref().map(|_| selection::root(path)).transpose(),
    )?;
    let mut fleet = output.result(command, FleetDiagnostics::inspect(path))?;
    let inventory = fleet.facade_count();
    if let Some(r) = &request {
        output.result(command, selection::select(&mut fleet, r.names))?;
    }
    let targets = request.as_ref().map(|r| r.options.targets.as_slice());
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
    let mut response = model::Response::new(
        command,
        &fleet,
        &selected,
        filter.is_active(),
        deny_warnings,
        targets.map(|_| plans.as_slice()),
    );
    let mut success = true;
    if let (Some(root), Some(request)) = (root, request) {
        let scope = execution::Scope {
            input: path,
            root,
            inventory,
            fleet: &fleet,
            plans: &plans,
            request,
        };
        success = output.result(command, scope.run(&mut response, output))?;
        if scope.request.qualify {
            response.qualification = Some(output.result(
                command,
                qualification::Report::build(&scope, &response),
            )?);
        }
    }
    response.render(output)?;
    ensure!(success, "fleet execution did not complete");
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
