use std::path::Path;

use anyhow::{Context, Result};

use super::discover::discover_facades;
use crate::rustuse::facade::diagnostics::FacadeDiagnostics;

/// Manifest errors are findings on the responsible facade, not discovery errors.
pub(crate) fn inspect_facades(root: &Path) -> Result<Vec<FacadeDiagnostics>> {
    discover_facades(root)?
        .into_iter()
        .map(|path| {
            FacadeDiagnostics::inspect(&path)
                .with_context(|| format!("failed to inspect facade `{}`", path.display()))
        })
        .collect()
}

pub(crate) fn display_name(path: &Path) -> &str {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("<unknown>")
}
