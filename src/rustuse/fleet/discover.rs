//! Discovery helpers for a local `RustUse` fleet.

use super::inspect::{Failure, Inspection};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::rustuse::adapter::git::has_git_metadata;

const FLEET_REPOS: &[&str] = &[
    ".github",
    ".github-private",
    "cli",
    "docs",
    "infra",
    "mcp",
    "rustuse",
];

#[derive(Debug, Clone, serde::Serialize)]
pub(crate) struct FleetRepoEntry {
    pub(crate) name: &'static str,
    pub(crate) present: bool,
    pub(crate) has_git: bool,
}

pub(super) fn discover_fleet_repos(fleet: &Path, result: &mut Inspection) -> Vec<FleetRepoEntry> {
    FLEET_REPOS
        .iter()
        .map(|name| {
            let path = fleet.join(name);
            let present = match metadata(&path) {
                Ok(Some(m)) if linked(&m) => {
                    result.skipped_links.push(path.clone());
                    false
                },
                Ok(meta) => meta.is_some_and(|m| m.is_dir()),
                Err(error) => {
                    result.failures.push(Failure {
                        path: path.clone(),
                        stage: "inventory",
                        message: format!("{error:#}"),
                    });
                    false
                },
            };
            FleetRepoEntry {
                name,
                present,
                has_git: present && has_git_metadata(&path),
            }
        })
        .collect()
}

pub(super) fn linked(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    meta.is_symlink()
}

pub(super) fn metadata(path: &Path) -> Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(m) => Ok(Some(m)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("cannot inspect {}", path.display())),
    }
}

/// A direct, non-linked directory has only one name in this inventory.
pub(super) fn discover_facades(fleet: &Path, result: &mut Inspection) -> Result<Vec<PathBuf>> {
    let mut paths = std::collections::BTreeSet::new();
    for entry in fs::read_dir(fleet)
        .with_context(|| format!("failed to read fleet directory {}", fleet.display()))?
    {
        let mut path = fleet.to_owned();
        let visit = || -> Result<()> {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_str().context("non-UTF-8 fleet entry")?;
            if name.strip_prefix("use-").is_none_or(str::is_empty) {
                return Ok(());
            }
            path = entry.path();
            let meta = entry.metadata()?;
            if linked(&meta) {
                result.skipped_links.push(path.clone());
            } else if meta.is_dir() {
                paths.insert(path.clone());
            }
            Ok(())
        };
        if let Err(error) = visit() {
            result.failures.push(Failure {
                path,
                stage: "discovery",
                message: format!("{error:#}"),
            });
        }
    }
    Ok(paths.into_iter().collect())
}
