//! Discovery helpers for a local `RustUse` fleet.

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

#[derive(Debug, Clone)]
pub(crate) struct FleetRepoEntry {
    pub(crate) name: &'static str,
    pub(crate) present: bool,
    pub(crate) has_git: bool,
}

pub(crate) fn discover_fleet_repos(fleet: &Path) -> Vec<FleetRepoEntry> {
    FLEET_REPOS
        .iter()
        .map(|name| discover_fleet_repo(fleet, name))
        .collect()
}

fn discover_fleet_repo(fleet: &Path, name: &'static str) -> FleetRepoEntry {
    let path = fleet.join(name);

    FleetRepoEntry {
        name,
        present: path.is_dir(),
        has_git: has_git_metadata(&path),
    }
}

/// Only inspect direct repositories. A linked alias would duplicate an
/// inventory row or bring a repository outside the fleet into the totals.
pub(crate) fn discover_facades(fleet: &Path) -> Result<Vec<PathBuf>> {
    let mut facades = Vec::new();
    for entry in fs::read_dir(fleet)
        .with_context(|| format!("failed to read fleet directory `{}`", fleet.display()))?
    {
        let entry = entry?;
        let name = entry.file_name();
        if name
            .to_str()
            .and_then(|n| n.strip_prefix("use-"))
            .is_none_or(str::is_empty)
            || !entry.file_type()?.is_dir()
        {
            continue;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if entry.metadata()?.file_attributes() & 0x400 != 0 {
                continue;
            }
        }
        facades.push(entry.path());
    }
    facades.sort();
    Ok(facades)
}
