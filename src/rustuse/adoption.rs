use std::path::Path;

use anyhow::{Result, bail};

use super::{
    adapter::cargo::add::add_cargo_dependency,
    catalog::{self, model::DistributionMode},
};

#[derive(Debug)]
pub(crate) struct AdoptionRequest<'a> {
    pub root: &'a Path,
    pub name: &'a str,
    pub dry_run: bool,
}

#[derive(Debug)]
pub(crate) struct AdoptionResult {
    pub name: String,
    pub dry_run: bool,
}

impl AdoptionResult {
    pub(crate) const fn status(&self) -> &'static str {
        if self.dry_run {
            return "dry-run";
        }

        "added"
    }
}

pub(crate) fn adopt(request: AdoptionRequest<'_>) -> Result<AdoptionResult> {
    let Some(entry) = catalog::find_by_name(request.name) else {
        bail!("No RustUse entry found for `{}`.", request.name);
    };

    if !entry.modes.contains(&DistributionMode::Cargo) {
        bail!(
            "RustUse entry '{}' does not support Cargo adoption.",
            entry.name
        );
    }
    add_cargo_dependency(request.root, &entry.name, request.dry_run)?;

    Ok(AdoptionResult {
        name: entry.name.clone(),
        dry_run: request.dry_run,
    })
}
