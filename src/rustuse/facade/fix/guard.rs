//! Bound repairs to a single facade, including during preview. Reporting and
//! inspection must still be able to diagnose incomplete repositories.

use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, ensure};
use cap_std::ambient_authority;
use cap_std::fs::{Dir, Metadata};

use crate::rustuse::facade::codes::FacadeIssueCode;
use crate::rustuse::facade::diagnostics::FacadeDiagnostics;
use crate::rustuse::template::{TemplateScope, facade_templates};

/// Keep the same directory handle from inspection through the last mutation.
pub(super) fn inspect(input: &Path) -> Result<(Dir, FacadeDiagnostics)> {
    let (dir, root, has_crates) = open_root(input)?;
    let diagnostics = FacadeDiagnostics::inspect(&root)?;
    validate_identity(&diagnostics, &root, has_crates)?;
    Ok((dir, diagnostics))
}

/// Reuse the repair boundary without inspecting the repository a second time.
pub(super) fn validate_snapshot(diagnostics: &FacadeDiagnostics) -> Result<Dir> {
    let (dir, root, has_crates) = open_root(&diagnostics.input_root)?;
    validate_identity(diagnostics, &root, has_crates)?;
    verify_manifests(&dir, diagnostics)?;
    Ok(dir)
}

fn open_root(input: &Path) -> Result<(Dir, PathBuf, bool)> {
    let mut path = PathBuf::new();
    for component in input.components() {
        path.push(component);
        if let Component::Normal(_) = component {
            let entry = fs::symlink_metadata(&path)
                .with_context(|| format!("cannot inspect facade path `{}`", path.display()))?;
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                reject_reparse_point(&path, entry.file_attributes())?;
            }
            ensure!(
                !entry.is_symlink(),
                "linked facade path `{}`",
                path.display()
            );
        }
    }
    let root = fs::canonicalize(input).context("cannot resolve facade repair root")?;
    let name = root
        .file_name()
        .and_then(|name| name.to_str())
        .context("expected a named facade repair root")?;
    ensure!(
        name.strip_prefix("use-")
            .is_some_and(|suffix| !suffix.is_empty()),
        "facade repair requires a use-* repository, got `{}`",
        root.display()
    );

    let dir = Dir::open_ambient_dir(&root, ambient_authority())
        .context("cannot open facade repair root")?;
    ensure!(
        file_metadata(&dir, Path::new("Cargo.toml"))?.is_some(),
        "facade repair requires a root Cargo.toml"
    );
    let has_crates = child_manifest_count(&dir)?.is_some();
    for template in facade_templates(TemplateScope::Repair) {
        file_metadata(&dir, Path::new(template.destination))?;
    }

    Ok((dir, root, has_crates))
}

fn validate_identity(diagnostics: &FacadeDiagnostics, root: &Path, has_crates: bool) -> Result<()> {
    ensure!(
        diagnostics.facade.root == root,
        "facade path changed during inspection"
    );
    // Inspection retains unreadable managed files as manual findings so one
    // bad file cannot abort fleet reporting. Repairs still fail closed.
    if let Some(issue) = diagnostics
        .issues
        .iter()
        .find(|issue| issue.code == FacadeIssueCode::ReadManagedFile)
    {
        anyhow::bail!("{}", issue.message);
    }
    let name = diagnostics.facade.name.as_str();
    let original = diagnostics
        .manifest
        .manifests
        .iter()
        .find(|m| m.path == Path::new("Cargo.toml"))
        .and_then(|m| m.original.as_deref())
        .context("facade repair requires a readable root Cargo.toml")?;
    let manifest: toml::Table = toml::from_str(original).context("invalid facade Cargo.toml")?;
    let workspace = manifest.get("workspace").is_some_and(toml::Value::is_table);
    // A legacy virtual workspace can lack [package]. A leaf use-* crate
    // alone is insufficient evidence that this is a facade.
    if let Some(package) = manifest.get("package") {
        ensure!(
            package.get("name").and_then(toml::Value::as_str) == Some(name),
            "facade package name must match `{name}`"
        );
        ensure!(
            workspace || has_crates,
            "expected a facade workspace or crates/ directory"
        );
    } else {
        ensure!(workspace, "expected a facade package or virtual workspace");
    }
    Ok(())
}

/// A root repair can depend on child manifests that are not write targets.
pub(super) fn verify_manifests(dir: &Dir, diagnostics: &FacadeDiagnostics) -> Result<()> {
    let reports = &diagnostics.manifest.manifests;
    ensure!(
        child_manifest_count(dir)?.unwrap_or(0) + 1 == reports.len(),
        "facade manifest inventory changed after inspection"
    );
    for report in reports {
        let original = report.original.as_deref().with_context(|| {
            format!("cannot verify facade manifest `{}`", report.path.display())
        })?;
        ensure!(
            file_metadata(dir, &report.path)?.is_some()
                && dir.read(&report.path)? == original.as_bytes(),
            "facade manifest `{}` changed after inspection",
            report.path.display()
        );
    }
    Ok(())
}

fn child_manifest_count(dir: &Dir) -> Result<Option<usize>> {
    let crates = Path::new("crates");
    if metadata(dir, crates)?.is_none() {
        return Ok(None);
    }
    let mut count = 0;
    for entry in dir
        .read_dir(crates)
        .context("cannot inspect facade crates directory")?
    {
        let child = crates.join(entry?.file_name());
        if metadata(dir, &child)?.is_some_and(|meta| meta.is_dir())
            && file_metadata(dir, &child.join("Cargo.toml"))?.is_some()
        {
            count += 1;
        }
    }
    Ok(Some(count))
}

#[cfg(windows)]
fn reject_reparse_point(path: &Path, attributes: u32) -> Result<()> {
    // Junctions and other reparse points need not be symbolic links.
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    ensure!(
        attributes & FILE_ATTRIBUTE_REPARSE_POINT == 0,
        "refusing reparse point in facade repair path `{}`",
        path.display()
    );
    Ok(())
}

/// Check the entire path syntax even when an early component is missing.
/// Only NotFound means a destination can be created.
pub(super) fn metadata(dir: &Dir, path: &Path) -> Result<Option<Metadata>> {
    ensure!(
        !path.as_os_str().is_empty()
            && path.components().all(|c| matches!(c, Component::Normal(_))),
        "invalid relative facade repair path `{}`",
        path.display()
    );
    let mut current = PathBuf::new();
    for component in path.components() {
        current.push(component);
        let meta = match dir.symlink_metadata(&current) {
            Ok(meta) => meta,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return Err(error).with_context(|| {
                    format!("cannot inspect repair path `{}`", current.display())
                });
            },
        };
        #[cfg(windows)]
        {
            use cap_std::fs::MetadataExt;
            reject_reparse_point(&current, meta.file_attributes())?;
        }
        ensure!(
            !meta.file_type().is_symlink(),
            "refusing linked repair path `{}`",
            current.display()
        );
        if current == path {
            return Ok(Some(meta));
        }
        ensure!(
            meta.is_dir(),
            "repair parent `{}` is not a directory",
            current.display()
        );
    }
    unreachable!("nonempty relative path")
}

pub(super) fn file_metadata(dir: &Dir, path: &Path) -> Result<Option<Metadata>> {
    let meta = metadata(dir, path)?;
    ensure!(
        meta.as_ref().is_none_or(Metadata::is_file),
        "repair path `{}` is not a regular file",
        path.display()
    );
    Ok(meta)
}
