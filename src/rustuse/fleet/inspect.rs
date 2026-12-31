//! Preserve partial results when one repository cannot be inspected.
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use serde::Serialize;

use super::discover::{discover_facades, metadata};
use crate::rustuse::facade::diagnostics::FacadeDiagnostics;
use crate::rustuse::template::{TemplateScope, facade_templates};

#[derive(Debug, Serialize)]
pub(crate) struct Failure {
    pub path: PathBuf,
    pub stage: &'static str,
    pub message: String,
}

#[derive(Debug, Default)]
pub(crate) struct Inspection {
    pub facades: Vec<FacadeDiagnostics>,
    pub failures: Vec<Failure>,
    pub skipped_links: Vec<PathBuf>,
}

// Do not read manifests or template contents through links. Missing files
// remain diagnostic findings. In particular, do not require a valid root.
pub(super) fn check_inputs(root: &Path) -> Result<()> {
    let check = |path: &Path| -> Result<()> {
        if let Some(meta) = metadata(path)? {
            ensure!(
                !super::discover::linked(&meta),
                "linked input {}",
                path.display()
            );
            ensure!(
                meta.is_file() || meta.is_dir(),
                "special file {}",
                path.display()
            );
        }
        Ok(())
    };
    check(&root.join("Cargo.toml"))?;
    for template in facade_templates(TemplateScope::Repair) {
        check(&root.join(template.destination))?;
    }
    let crates = root.join("crates");
    check(&crates)?;
    if crates.is_dir() {
        for item in std::fs::read_dir(&crates)? {
            let child = item?.path();
            ensure!(child.to_str().is_some(), "non-UTF-8 crate entry");
            check(&child)?;
            if child.is_dir() {
                check(&child.join("Cargo.toml"))?;
            }
        }
    }
    Ok(())
}

pub(crate) fn inspect_facades(root: &Path) -> Result<Inspection> {
    let mut result = Inspection::default();
    for path in discover_facades(root, &mut result)? {
        let inspected = check_inputs(&path)
            .context("checking facade inputs")
            .and_then(|()| FacadeDiagnostics::inspect(&path));
        match inspected {
            Ok(snapshot) => result.facades.push(snapshot),
            Err(error) => result.failures.push(Failure {
                path,
                stage: "inspection",
                message: format!("{error:#}"),
            }),
        }
    }
    result
        .failures
        .sort_by(|a, b| (&a.path, &a.message).cmp(&(&b.path, &b.message)));

    Ok(result)
}

pub(crate) fn display_name(path: &Path) -> &str {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("<unknown>")
}
