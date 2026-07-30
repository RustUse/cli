//! Applies a previously generated facade repair plan.
//!
//! This module performs filesystem mutations only. Planning, manifest
//! transformation, and terminal output belong to other fix submodules.

use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};

use super::model::{FacadeFixChange, FacadeFixPlan, FacadeFixSummary, FixMode, PlannedFileChange};

/// Applies a facade repair plan or evaluates it as a dry run.
///
/// The plan stores paths relative to the facade root. Every planned path is
/// validated before use so that repairs cannot write outside the facade
/// repository.
pub(crate) fn apply_plan(plan: &FacadeFixPlan, mode: FixMode) -> Result<FacadeFixSummary> {
    validate_plan(plan)?;

    let mut summary = FacadeFixSummary {
        files_inspected: plan.files_inspected,
        files_changed: plan.changes.len(),
        files_unchanged: plan.files_unchanged,
        files_created: plan.changes.iter().filter(|change| change.created).count(),
        changes: Vec::with_capacity(plan.changes.len()),
    };

    for change in &plan.changes {
        let path = resolve_change_path(&plan.root, &change.path)?;

        let wrote = if mode.writes_files() {
            apply_file_change(&path, change)?;
            true
        } else {
            false
        };

        summary.changes.push(FacadeFixChange {
            path: change.path.clone(),
            created: change.created,
            wrote,
        });
    }

    Ok(summary)
}

fn apply_file_change(destination: &Path, change: &PlannedFileChange) -> Result<()> {
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).with_context(|| {
            format!(
                "failed to create repair destination directory `{}`",
                parent.display()
            )
        })?;
    }

    fs::write(destination, &change.contents)
        .with_context(|| format!("failed to write repaired file `{}`", destination.display()))
}

fn validate_plan(plan: &FacadeFixPlan) -> Result<()> {
    if !plan.root.is_dir() {
        bail!(
            "facade repair root `{}` is not a directory",
            plan.root.display()
        );
    }

    for change in &plan.changes {
        validate_relative_path(&change.path)?;

        if change.created != change.original_contents.is_none() {
            bail!(
                "planned repair for `{}` has inconsistent creation state",
                change.path.display()
            );
        }

        validate_original_contents(plan, change)?;
    }

    Ok(())
}

fn validate_original_contents(plan: &FacadeFixPlan, change: &PlannedFileChange) -> Result<()> {
    let path = resolve_change_path(&plan.root, &change.path)?;

    match (&change.original_contents, fs::read_to_string(&path)) {
        (Some(expected), Ok(actual)) if actual == *expected => Ok(()),

        (Some(_), Ok(_)) => bail!(
            "facade repair plan is stale because `{}` changed after planning",
            change.path.display()
        ),

        (Some(_), Err(error)) if error.kind() == ErrorKind::NotFound => {
            bail!(
                "facade repair plan is stale because `{}` changed after planning",
                change.path.display()
            )
        },

        (Some(_), Err(error)) => Err(error)
            .with_context(|| format!("failed to verify planned file `{}`", path.display())),

        (None, Ok(_)) => bail!(
            "facade repair plan is stale because `{}` changed after planning",
            change.path.display()
        ),

        (None, Err(error)) if error.kind() == ErrorKind::NotFound => Ok(()),

        (None, Err(error)) => Err(error)
            .with_context(|| format!("failed to verify planned file `{}`", path.display())),
    }
}

fn resolve_change_path(root: &Path, relative_path: &Path) -> Result<PathBuf> {
    validate_relative_path(relative_path)?;

    Ok(root.join(relative_path))
}

fn validate_relative_path(path: &Path) -> Result<()> {
    if path.as_os_str().is_empty() {
        bail!("planned repair contains an empty path");
    }

    if path.is_absolute() {
        bail!(
            "planned repair path `{}` must be relative to the facade root",
            path.display()
        );
    }

    for component in path.components() {
        match component {
            Component::Normal(_) | Component::CurDir => {},
            Component::ParentDir => {
                bail!(
                    "planned repair path `{}` cannot contain `..`",
                    path.display()
                );
            },
            Component::RootDir | Component::Prefix(_) => {
                bail!(
                    "planned repair path `{}` must be relative to the facade root",
                    path.display()
                );
            },
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use tempfile::tempdir;

    use super::*;

    fn plan_with_change(root: PathBuf, change: PlannedFileChange) -> FacadeFixPlan {
        FacadeFixPlan {
            root,
            files_inspected: 1,
            files_unchanged: 0,
            source_issues: Vec::new(),
            changes: vec![change],
        }
    }

    #[test]
    fn apply_creates_missing_file() {
        let directory = tempdir().expect("temporary directory");

        let plan = plan_with_change(
            directory.path().to_path_buf(),
            PlannedFileChange {
                path: PathBuf::from(".clippy.toml"),
                contents: "canonical\n".to_owned(),
                original_contents: None,
                created: true,
            },
        );

        let summary = apply_plan(&plan, FixMode::Write).expect("apply plan");

        assert_eq!(
            fs::read_to_string(directory.path().join(".clippy.toml")).expect("read created file"),
            "canonical\n"
        );
        assert_eq!(summary.files_written(), 1);
        assert_eq!(summary.files_created, 1);
    }

    #[test]
    fn dry_run_does_not_create_file() {
        let directory = tempdir().expect("temporary directory");

        let plan = plan_with_change(
            directory.path().to_path_buf(),
            PlannedFileChange {
                path: PathBuf::from(".clippy.toml"),
                contents: "canonical\n".to_owned(),
                original_contents: None,
                created: true,
            },
        );

        let summary = apply_plan(&plan, FixMode::DryRun).expect("preview plan");

        assert!(!directory.path().join(".clippy.toml").exists());
        assert_eq!(summary.files_written(), 0);
    }

    #[test]
    fn apply_replaces_unchanged_original_file() {
        let directory = tempdir().expect("temporary directory");
        let path = directory.path().join(".clippy.toml");

        fs::write(&path, "old\n").expect("write original file");

        let plan = plan_with_change(
            directory.path().to_path_buf(),
            PlannedFileChange {
                path: PathBuf::from(".clippy.toml"),
                contents: "canonical\n".to_owned(),
                original_contents: Some("old\n".to_owned()),
                created: false,
            },
        );

        apply_plan(&plan, FixMode::Write).expect("apply plan");

        assert_eq!(
            fs::read_to_string(path).expect("read repaired file"),
            "canonical\n"
        );
    }

    #[test]
    fn apply_rejects_file_modified_after_planning() {
        let directory = tempdir().expect("temporary directory");
        let path = directory.path().join(".clippy.toml");

        fs::write(&path, "old\n").expect("write original file");

        let plan = plan_with_change(
            directory.path().to_path_buf(),
            PlannedFileChange {
                path: PathBuf::from(".clippy.toml"),
                contents: "canonical\n".to_owned(),
                original_contents: Some("old\n".to_owned()),
                created: false,
            },
        );

        fs::write(&path, "new user change\n").expect("modify file after planning");

        let error = apply_plan(&plan, FixMode::Write).expect_err("stale plan should fail");

        assert!(error.to_string().contains("stale"));
        assert_eq!(
            fs::read_to_string(path).expect("read preserved file"),
            "new user change\n"
        );
    }

    #[test]
    fn apply_creates_nested_parent_directories() {
        let directory = tempdir().expect("temporary directory");

        let plan = plan_with_change(
            directory.path().to_path_buf(),
            PlannedFileChange {
                path: PathBuf::from(".github/workflows/ci.yml"),
                contents: "name: CI\n".to_owned(),
                original_contents: None,
                created: true,
            },
        );

        apply_plan(&plan, FixMode::Write).expect("apply plan");

        assert!(directory.path().join(".github/workflows/ci.yml").is_file());
    }
}
