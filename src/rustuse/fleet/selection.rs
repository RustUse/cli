//! Selection is an intersection with discovery. Never join arbitrary user input.
use super::{diagnostics::FleetDiagnostics, discover, inspect};
use crate::rustuse::facade::fix::identity::{Identity, directory};
use anyhow::{Result, ensure};
use cap_std::fs::Dir;
use std::collections::BTreeSet;
use std::path::{Component, Path};

pub(super) fn root(input: &Path) -> Result<Identity> {
    let mut path = std::path::PathBuf::new();
    for component in input.components() {
        path.push(component);
        if matches!(component, Component::Normal(_)) {
            ensure!(
                !discover::linked(&std::fs::symlink_metadata(&path)?),
                "linked fleet path"
            );
        }
    }
    directory(&Dir::open_ambient_dir(input, cap_std::ambient_authority())?)
}

pub(super) fn select(fleet: &mut FleetDiagnostics, names: &[String]) -> Result<()> {
    if names.is_empty() {
        return Ok(());
    }
    let mut requested = BTreeSet::new();
    for name in names {
        ensure!(
            name.starts_with("use-")
                && name.len() > 4
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')),
            "invalid --repo name"
        );
        ensure!(requested.insert(name.as_str()), "duplicate --repo {name}");
        ensure!(
            fleet
                .facade_diagnostics
                .iter()
                .any(|d| d.facade.name == *name)
                || fleet
                    .failures
                    .iter()
                    .any(|f| f.stage == "inspection" && inspect::display_name(&f.path) == name),
            "unknown or linked --repo {name}"
        );
    }
    fleet
        .facade_diagnostics
        .retain(|d| requested.contains(d.facade.name.as_str()));
    fleet
        .failures
        .retain(|f| f.stage != "inspection" || requested.contains(inspect::display_name(&f.path)));
    Ok(())
}

pub(super) fn validate(fleet: &FleetDiagnostics, explicit: bool) -> Result<()> {
    ensure!(
        fleet.failures.is_empty() && !fleet.facade_diagnostics.is_empty(),
        "empty or incomplete scope"
    );
    let mut inspection = inspect::Inspection::default();
    let names = discover::discover_facades(&fleet.fleet, &mut inspection)?;
    ensure!(inspection.failures.is_empty(), "discovery failed");
    if !explicit {
        ensure!(
            inspection.skipped_links.is_empty() && names.len() == fleet.facade_count(),
            "ambiguous or changed fleet"
        );
    }
    for d in &fleet.facade_diagnostics {
        ensure!(
            names.contains(&d.facade.root) && d.facade.root.parent() == Some(fleet.fleet.as_path()),
            "repository moved or renamed"
        );
    }
    Ok(())
}
