use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::rustuse::facade::diagnostics::FacadeDiagnostics;
use crate::rustuse::fleet::discover::{FleetRepoEntry, discover_fleet_repos};
use crate::rustuse::fleet::inspect::{display_name, inspect_facades};

#[derive(Debug)]
pub(crate) struct FleetDiagnostics {
    pub(crate) fleet: PathBuf,
    pub(crate) name: String,
    pub(crate) failures: Vec<super::inspect::Failure>,
    pub(crate) skipped_links: Vec<PathBuf>,
    pub(crate) repos: Vec<FleetRepoEntry>,
    pub(crate) facade_diagnostics: Vec<FacadeDiagnostics>,
}

impl FleetDiagnostics {
    pub(crate) fn inspect(path: &Path) -> Result<Self> {
        if let Some(meta) = super::discover::metadata(path)? {
            anyhow::ensure!(
                !super::discover::linked(&meta),
                "linked fleet root {}",
                path.display()
            );
        }
        let fleet = std::fs::canonicalize(path)
            .with_context(|| format!("failed to resolve fleet `{}`", path.display()))?;
        let mut result = inspect_facades(&fleet)?;
        let repos = discover_fleet_repos(&fleet, &mut result);
        result.skipped_links.sort();
        Ok(Self {
            failures: result.failures,
            skipped_links: result.skipped_links,
            name: display_name(&fleet).to_owned(),
            repos,
            facade_diagnostics: result.facades,
            fleet,
        })
    }

    pub(crate) fn status(&self) -> &'static str {
        if !self.failures.is_empty() || self.error_count() > 0 {
            "error"
        } else if self.has_warning() {
            "warning"
        } else {
            "ok"
        }
    }

    pub(crate) fn present_repositories(&self) -> usize {
        self.repos.len() - self.missing_fleet_repo_count()
            + self.facade_count()
            + self
                .failures
                .iter()
                .filter(|f| f.stage == "inspection")
                .count()
    }

    pub(crate) fn facade_count(&self) -> usize {
        self.facade_diagnostics.len()
    }

    pub(crate) fn facade_git_count(&self) -> usize {
        self.facade_count() - self.missing_facade_git_count()
    }

    pub(crate) fn missing_facade_git_count(&self) -> usize {
        self.missing_facade_git_names().count()
    }

    pub(crate) fn has_cli(&self) -> bool {
        self.repos.iter().any(|r| r.name == "cli" && r.present)
    }

    pub(crate) fn has_docs(&self) -> bool {
        self.repos.iter().any(|r| r.name == "docs" && r.present)
    }

    pub(crate) fn missing_facade_git_names(&self) -> impl Iterator<Item = &str> {
        self.facade_diagnostics
            .iter()
            .filter(|d| !d.facade.has_git())
            .map(|d| d.facade.name.as_str())
    }

    pub(crate) fn child_crate_count(&self) -> usize {
        self.facade_diagnostics
            .iter()
            .map(|d| d.manifest.child_crate_count())
            .sum()
    }

    pub(crate) fn missing_fleet_repo_count(&self) -> usize {
        self.repos.iter().filter(|repo| !repo.present).count()
    }

    pub(crate) fn manifest_count(&self) -> usize {
        self.facade_diagnostics
            .iter()
            .map(|diagnostics| diagnostics.manifest.manifest_count())
            .sum()
    }

    pub(crate) fn manifest_issue_count(&self) -> usize {
        self.facade_diagnostics
            .iter()
            .map(|diagnostics| diagnostics.manifest.issue_count())
            .sum()
    }

    pub(crate) fn error_count(&self) -> usize {
        self.facade_diagnostics
            .iter()
            .map(FacadeDiagnostics::error_count)
            .sum()
    }

    pub(crate) fn warning_count(&self) -> usize {
        self.facade_diagnostics
            .iter()
            .map(FacadeDiagnostics::warning_count)
            .sum()
    }

    fn has_warning(&self) -> bool {
        !self.has_cli()
            || !self.has_docs()
            || self.missing_fleet_repo_count() > 0
            || self.facade_count() == 0
            || self.missing_facade_git_count() > 0
            || self.warning_count() > 0
    }
}
