//! Facade diagnostic aggregation for a local `RustUse` fleet.

use std::path::Path;

use anyhow::Result;

use crate::rustuse::facade::diagnostics::FacadeDiagnostics;
use crate::rustuse::fleet::discover::FleetFacadeEntry;

/// Inspect every discovered facade using the canonical facade diagnostic engine.
///
/// Fleet reporting must consume the same complete diagnostics as an individual
/// `rustuse dev report` invocation. This keeps manifest, repository, tooling,
/// CI/CD, release, documentation, and non-standard-path findings consistent.
pub(crate) fn analyze_fleet_facades(
    fleet: &Path,
    facades: &[FleetFacadeEntry],
) -> Result<Vec<FacadeDiagnostics>> {
    facades
        .iter()
        .map(|facade| analyze_fleet_facade(fleet, facade))
        .collect()
}

fn analyze_fleet_facade(fleet: &Path, facade: &FleetFacadeEntry) -> Result<FacadeDiagnostics> {
    FacadeDiagnostics::inspect(&fleet.join(&facade.name))
}
