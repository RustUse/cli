//! Preflight an entire repair before staging or publishing any changes.

use std::collections::HashSet;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use cap_std::fs::{Dir, Permissions};

use super::guard;
use super::model::{FacadeFixChange, FacadeFixPlan, FacadeFixSummary, FixMode, PlannedFileChange};

pub(crate) mod batch;

pub(super) fn apply_plan(
    dir: &Dir,
    plan: &FacadeFixPlan,
    mode: FixMode,
) -> Result<FacadeFixSummary> {
    preflight(dir, plan, mode)?;
    if mode.writes_files() {
        batch::Batch::stage(dir, &plan.changes)?.commit()?;
    }

    Ok(summarize(plan, mode))
}

pub(super) fn summarize(plan: &FacadeFixPlan, mode: FixMode) -> FacadeFixSummary {
    FacadeFixSummary {
        files_inspected: plan.files_inspected,
        files_changed: plan.files_changed(),
        files_unchanged: plan.files_unchanged,
        files_created: if mode.writes_files() {
            plan.new_files()
        } else {
            0
        },
        changes: plan
            .changes
            .iter()
            .map(|change| FacadeFixChange {
                path: change.path.clone(),
                new_file: change.created,
                created: mode.writes_files() && change.created,
                wrote: mode.writes_files(),
            })
            .collect(),
    }
}

/// This check only reads metadata and contents, even for write eligibility.
pub(crate) fn preflight(dir: &Dir, plan: &FacadeFixPlan, mode: FixMode) -> Result<()> {
    let mut paths = HashSet::new();
    for change in &plan.changes {
        ensure!(
            paths.insert(&change.path),
            "duplicate repair path `{}`",
            change.path.display()
        );
        ensure!(
            change.created == change.original_contents.is_none(),
            "planned repair for `{}` has inconsistent creation state",
            change.path.display()
        );
        verify(dir, &change.path, change.original_contents.as_deref(), mode)?;
    }

    Ok(())
}

/// Verify both presence and exact bytes. In particular a dangling symlink
/// must never be mistaken for a missing file.
fn verify(
    dir: &Dir,
    path: &Path,
    expected: Option<&str>,
    mode: FixMode,
) -> Result<Option<Permissions>> {
    let meta = guard::file_metadata(dir, path)?;
    let matches = match (&meta, expected) {
        (None, None) => true,
        (Some(_), Some(original)) => {
            dir.read(path)
                .with_context(|| format!("failed to verify repair file `{}`", path.display()))?
                == original.as_bytes()
        },
        _ => false,
    };
    ensure!(
        matches,
        "facade repair plan is stale because `{}` changed after planning",
        path.display()
    );
    let permissions = meta.map(|meta| meta.permissions());
    if mode.writes_files() {
        ensure!(
            !permissions.as_ref().is_some_and(Permissions::readonly),
            "refusing to replace read-only repair file `{}`",
            path.display()
        );
    }
    Ok(permissions)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use tempfile::tempdir;

    use super::*;

    fn open(root: &Path) -> Dir {
        Dir::open_ambient_dir(root, cap_std::ambient_authority()).unwrap()
    }

    fn plan_with_change(root: PathBuf, change: PlannedFileChange) -> FacadeFixPlan {
        FacadeFixPlan {
            root,
            files_inspected: 1,
            files_unchanged: 0,
            source_issues: Vec::new(),
            skipped: Vec::new(),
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

        let summary = apply_plan(&open(&plan.root), &plan, FixMode::Write).expect("apply plan");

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

        let summary = apply_plan(&open(&plan.root), &plan, FixMode::DryRun).expect("preview plan");

        assert!(!directory.path().join(".clippy.toml").exists());
        assert_eq!(summary.files_written(), 0);
        assert_eq!(summary.files_created, 0);
        assert!(summary.changes[0].new_file);
        assert!(!summary.changes[0].created);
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

        apply_plan(&open(&plan.root), &plan, FixMode::Write).expect("apply plan");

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

        let error = apply_plan(&open(&plan.root), &plan, FixMode::Write)
            .expect_err("stale plan should fail");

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

        apply_plan(&open(&plan.root), &plan, FixMode::Write).expect("apply plan");

        assert!(directory.path().join(".github/workflows/ci.yml").is_file());
    }

    fn change(path: &str, original: Option<&str>) -> PlannedFileChange {
        PlannedFileChange {
            path: path.into(),
            contents: "updated".into(),
            original_contents: original.map(String::from),
            created: original.is_none(),
        }
    }

    #[test]
    fn preflight_rejects_invalid_or_conflicting_changes_before_staging() {
        let directory = tempdir().unwrap();
        let dir = open(directory.path());
        let mut absolute = change("absolute", None);
        absolute.path = directory.path().join("absolute");
        let mut inconsistent = change("bad", None);
        inconsistent.created = false;
        for invalid in [
            change("", None),
            change("missing/../escape", None),
            change("new/file", None),
            change("gone", Some("original")),
            absolute,
            inconsistent,
        ] {
            let mut plan = plan_with_change(directory.path().into(), change("new/file", None));
            plan.changes.push(invalid);
            for mode in [FixMode::DryRun, FixMode::Write] {
                assert!(apply_plan(&dir, &plan, mode).is_err());
                assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0);
            }
        }
    }

    #[test]
    fn read_only_target_blocks_the_entire_write_but_allows_preview() {
        let directory = tempdir().unwrap();
        let dir = open(directory.path());
        let path = directory.path().join("readonly");
        fs::write(&path, "keep").unwrap();
        let original = fs::metadata(&path).unwrap().permissions();
        let mut readonly = original.clone();
        readonly.set_readonly(true);
        fs::set_permissions(&path, readonly).unwrap();
        let mut plan = plan_with_change(directory.path().into(), change("new/file", None));
        plan.changes.push(change("readonly", Some("keep")));
        let preview = apply_plan(&dir, &plan, FixMode::DryRun).unwrap();
        assert_eq!(preview.files_written(), 0);
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
        let error = apply_plan(&dir, &plan, FixMode::Write).unwrap_err();
        fs::set_permissions(&path, original).unwrap();
        assert!(error.to_string().contains("read-only"));
        assert_eq!(fs::read_to_string(path).unwrap(), "keep");
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
    }

    #[test]
    fn failed_staging_cleans_up_earlier_files_and_new_directories() {
        let directory = tempdir().unwrap();
        let dir = open(directory.path());
        dir.write("existing", "old").unwrap();
        let changes = [
            change("existing", Some("old")),
            change("nested/path/file", None),
            change("existing/invalid", None),
        ];
        assert!(batch::Batch::stage(&dir, &changes).is_err());
        assert_eq!(dir.read_to_string("existing").unwrap(), "old");
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
    }

    #[test]
    fn late_conflict_restores_replacements_and_removes_creations() {
        for original in [None, Some("old")] {
            let directory = tempdir().unwrap();
            let dir = open(directory.path());
            dir.write("existing", "old").unwrap();
            if let Some(contents) = original {
                dir.write("last", contents).unwrap();
            }
            let changes = [
                change("existing", Some("old")),
                change("nested/file", None),
                change("last", original),
            ];
            let batch = batch::Batch::stage(&dir, &changes).unwrap();
            assert_eq!(dir.read_to_string("existing").unwrap(), "old");
            assert!(!dir.exists("nested/file"));
            dir.write("last", "concurrent change").unwrap();
            let error = batch.commit().unwrap_err();
            assert!(format!("{error:#}").contains("stale"));
            assert_eq!(dir.read_to_string("existing").unwrap(), "old");
            assert_eq!(dir.read_to_string("last").unwrap(), "concurrent change");
            assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
        }
    }

    #[cfg(unix)]
    #[test]
    fn replacement_preserves_unix_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let directory = tempdir().unwrap();
        let dir = open(directory.path());
        let path = directory.path().join("existing");
        fs::write(&path, "old").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
        let plan = plan_with_change(directory.path().into(), change("existing", Some("old")));
        apply_plan(&dir, &plan, FixMode::Write).unwrap();
        assert_eq!(
            fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o640
        );
    }

    #[cfg(unix)]
    #[test]
    fn parent_link_introduced_after_planning_cannot_redirect_a_nested_repair() {
        let directory = tempdir().unwrap();
        let outside = tempdir().unwrap();
        let dir = open(directory.path());
        let plan = plan_with_change(
            directory.path().into(),
            change("crates/child/Cargo.toml", None),
        );
        apply_plan(&dir, &plan, FixMode::DryRun).unwrap();
        assert!(!dir.exists("crates"));
        std::os::unix::fs::symlink(outside.path(), directory.path().join("crates")).unwrap();
        assert!(apply_plan(&dir, &plan, FixMode::Write).is_err());
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    }
}
