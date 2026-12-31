//! Prepare every replacement on its destination filesystem. Each publication
//! is atomic. A failed batch rolls back in reverse order, checking for edits.

use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail, ensure};
use cap_std::fs::{Dir, OpenOptions, Permissions};

use super::{FixMode, PlannedFileChange, guard, verify};

use super::super::identity::{Identity, details, directory, inspect, object};

#[derive(Default, serde::Serialize)]
pub(crate) struct Progress {
    pub published: usize,
    pub created: usize,
    pub reverted: usize,
    pub reverted_creations: usize,
    pub recovery: Vec<PathBuf>,
}

pub(crate) struct Batch<'a> {
    dir: &'a Dir,
    files: Vec<Prepared<'a>>,
    created_dirs: Vec<(PathBuf, Identity)>,
}

impl<'a> Batch<'a> {
    pub(crate) fn stage(dir: &'a Dir, changes: &'a [PlannedFileChange]) -> Result<Self> {
        Self::stage_checked(dir, changes, &mut Progress::default(), |_, _| Ok(()))
    }

    pub(crate) fn stage_checked(
        dir: &'a Dir,
        changes: &'a [PlannedFileChange],
        progress: &mut Progress,
        check: impl Fn(&Path, Option<(Identity, u64)>) -> Result<()>,
    ) -> Result<Self> {
        let mut batch = Self {
            dir,
            files: Vec::new(),
            created_dirs: Vec::new(),
        };
        for change in changes {
            if let Err(error) = batch
                .prepare(change, progress)
                .and_then(|_| {
                    let item = batch.files.last().context("missing staged change")?;
                    check(&change.path, item.original_id)
                })
                .with_context(|| format!("failed to stage repair for `{}`", change.path.display()))
            {
                batch.cleanup(progress);
                return Err(error);
            }
        }
        Ok(batch)
    }

    fn prepare(&mut self, change: &'a PlannedFileChange, progress: &mut Progress) -> Result<()> {
        let dir = self.dir;
        let permissions = verify(
            dir,
            &change.path,
            change.original_contents.as_deref(),
            FixMode::Write,
        )?;
        let parent = change.path.parent().context("missing repair parent")?;
        let mut path = PathBuf::new();
        for component in parent.components() {
            path.push(component);
            if guard::metadata(dir, &path)?.is_none() {
                dir.create_dir(&path)?;
                match dir
                    .open_dir(&path)
                    .map_err(anyhow::Error::from)
                    .and_then(|folder| directory(&folder))
                {
                    Ok(id) => self.created_dirs.push((path.clone(), id)),
                    Err(error) => {
                        progress.recovery.push(path);
                        return Err(error);
                    },
                }
            }
        }

        let replacement = Temporary::write(
            dir,
            parent,
            &change.contents,
            permissions.as_ref(),
            progress,
        )?;
        // Register the replacement before any further fallible operation.
        self.files.push(Prepared {
            original_id: None,
            change,
            replacement,
            backup: None,
            permissions,
        });
        let item = self.files.last_mut().context("missing replacement")?;
        ensure!(
            object(dir, &item.replacement.path, 1)? == item.replacement.id,
            "staged replacement changed"
        );
        if !change.created {
            let path = temporary_path(parent)?;
            let (id, links) = details(dir, &change.path)?;
            dir.hard_link(&change.path, dir, &path)?;
            item.backup = Some(Temporary {
                dir,
                path: path.clone(),
                id,
                cleanup: true,
            });
            let original = details(dir, &path)?;
            ensure!(
                original == (id, links.saturating_add(1)),
                "backup changed during staging"
            );
            item.original_id = Some(original);
        }
        Ok(())
    }

    /// Keep pre-publication failures on the same recovery path as staging errors.
    pub(crate) fn validate(
        mut self,
        progress: &mut Progress,
        check: impl FnOnce() -> Result<()>,
    ) -> Result<Self> {
        if let Err(error) = check() {
            self.cleanup(progress);
            return Err(error);
        }
        Ok(self)
    }

    pub(super) fn commit(self) -> Result<()> {
        self.finish(&mut Progress::default(), || Ok(()))
    }

    pub(crate) fn finish(
        mut self,
        progress: &mut Progress,
        verify: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let result: Result<()> = (|| {
            for file in &mut self.files {
                file.publish().with_context(|| {
                    format!("repair failed at `{}`", file.change.path.display())
                })?;
                progress.published += 1;
                progress.created += usize::from(file.change.created);
            }
            for file in &self.files {
                file.verify_published()?;
            }
            verify()?;
            for file in &self.files {
                file.verify_published()?;
            }
            Ok(())
        })();
        if let Err(error) = result {
            let rollback = self.rollback(progress);
            self.cleanup(progress);
            if let Err(rollback) = rollback {
                bail!("{error:#}. Rollback incomplete: {rollback:#}");
            }
            return Err(error);
        }
        self.created_dirs.clear();
        self.cleanup(progress);
        ensure!(progress.recovery.is_empty(), "temporary cleanup failed");
        Ok(())
    }

    fn cleanup(&mut self, progress: &mut Progress) {
        for file in &mut self.files {
            file.replacement.cleanup(progress);
            if let Some(backup) = &mut file.backup {
                backup.cleanup(progress);
            }
        }
        // Only remove our own empty directories, innermost first.
        for (path, id) in self.created_dirs.drain(..).rev() {
            let same = guard::metadata(self.dir, &path)
                .is_ok_and(|meta| meta.is_some_and(|m| m.is_dir()))
                && self
                    .dir
                    .open_dir(&path)
                    .ok()
                    .and_then(|dir| directory(&dir).ok())
                    == Some(id);
            if !same || self.dir.remove_dir(&path).is_err() {
                progress.recovery.push(path);
            }
        }
    }

    fn rollback(&mut self, progress: &mut Progress) -> Result<()> {
        let mut failures = Vec::new();
        for file in self.files[..progress.published].iter_mut().rev() {
            if let Err(reason) = file.rollback() {
                progress.recovery.push(file.change.path.clone());
                let mut message = format!("`{}`: {reason:#}", file.change.path.display());
                if let Some(backup) = &mut file.backup {
                    backup.cleanup = false;
                    progress.recovery.push(backup.path.clone());
                    message.push_str(&format!(
                        " (backup retained at `{}`)",
                        backup.path.display()
                    ));
                }
                failures.push(message);
            } else {
                progress.reverted += 1;
                progress.reverted_creations += usize::from(file.change.created);
            }
        }
        ensure!(failures.is_empty(), "{}", failures.join(", "));
        Ok(())
    }
}

impl Drop for Batch<'_> {
    fn drop(&mut self) {
        self.cleanup(&mut Progress::default());
    }
}

struct Prepared<'a> {
    original_id: Option<(Identity, u64)>,
    change: &'a PlannedFileChange,
    replacement: Temporary<'a>,
    backup: Option<Temporary<'a>>,
    permissions: Option<Permissions>,
}

impl Prepared<'_> {
    fn publish(&mut self) -> Result<()> {
        let dir = self.replacement.dir;
        let change = self.change;
        verify(
            dir,
            &self.replacement.path,
            Some(&change.contents),
            FixMode::Write,
        )?;
        let permissions = verify(
            dir,
            &change.path,
            change.original_contents.as_deref(),
            FixMode::Write,
        )?;
        ensure!(
            permissions == self.permissions,
            "repair permissions changed after staging"
        );
        ensure!(
            object(dir, &self.replacement.path, 1)? == self.replacement.id,
            "replacement identity changed"
        );
        if let Some(id) = self.original_id {
            ensure!(details(dir, &change.path)? == id, "destination changed");
        }
        if change.created {
            // Linking an already complete file is an atomic create-if-absent.
            dir.hard_link(&self.replacement.path, dir, &change.path)?;
        } else {
            self.replacement.replace(&change.path)?;
        }
        Ok(())
    }

    fn verify_published(&self) -> Result<()> {
        let dir = self.replacement.dir;
        let path = &self.change.path;
        let permissions = verify(dir, path, Some(&self.change.contents), FixMode::Write)?;
        let links = if self.change.created { 2 } else { 1 };
        ensure!(
            object(dir, path, links)? == self.replacement.id,
            "published file identity changed"
        );
        if self.permissions.is_some() {
            ensure!(permissions == self.permissions, "permissions changed");
        }
        if let Some(backup) = &self.backup {
            let permissions = verify(
                dir,
                &backup.path,
                self.change.original_contents.as_deref(),
                FixMode::Write,
            )?;
            ensure!(
                permissions == self.permissions,
                "backup permissions changed"
            );
            ensure!(
                Some(details(dir, &backup.path)?)
                    == self
                        .original_id
                        .map(|(id, count)| (id, count.saturating_sub(1))),
                "backup identity changed"
            );
        }
        Ok(())
    }

    fn rollback(&mut self) -> Result<()> {
        let dir = self.replacement.dir;
        let path = &self.change.path;
        self.verify_published()?;
        if let Some(backup) = &mut self.backup {
            backup.replace(path)?;
        } else {
            dir.remove_file(path)?;
        }
        Ok(())
    }
}

fn temporary_path(parent: &Path) -> Result<PathBuf> {
    let id =
        getrandom::u64().map_err(|error| anyhow!("cannot generate repair filename: {error}"))?;
    Ok(parent.join(format!(".rustuse-{id:016x}.tmp")))
}

/// Own a temporary name only after exclusive creation succeeds.
struct Temporary<'a> {
    dir: &'a Dir,
    path: PathBuf,
    id: Identity,
    cleanup: bool,
}

impl<'a> Temporary<'a> {
    fn write(
        dir: &'a Dir,
        parent: &Path,
        contents: &str,
        permissions: Option<&Permissions>,
        progress: &mut Progress,
    ) -> Result<Self> {
        let path = temporary_path(parent)?;
        let mut options = OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        if permissions.is_some() {
            use cap_std::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = dir.open_with(&path, &options)?;
        // Bind ownership to the newly created handle, never a later path lookup.
        let (id, _) = file
            .try_clone()
            .map_err(anyhow::Error::from)
            .and_then(|handle| inspect(handle.into_std()))
            .inspect_err(|_| progress.recovery.push(path.clone()))?;
        let mut temp = Self {
            dir,
            path,
            id,
            cleanup: true,
        };
        let result = (|| {
            file.write_all(contents.as_bytes())?;
            if let Some(permissions) = permissions {
                file.set_permissions(permissions.clone())?;
            }
            file.sync_all()
        })();
        drop(file);
        if let Err(error) = result {
            temp.cleanup(progress);
            return Err(error.into());
        }
        Ok(temp)
    }

    fn cleanup(&mut self, progress: &mut Progress) {
        if !self.cleanup {
            return;
        }
        // Never retry an uncertain removal from Drop.
        self.cleanup = false;
        let same = guard::file_metadata(self.dir, &self.path).is_ok_and(|m| m.is_some())
            && details(self.dir, &self.path).is_ok_and(|(id, _)| id == self.id);
        if !same || self.dir.remove_file(&self.path).is_err() {
            progress.recovery.push(self.path.clone());
        }
    }

    fn replace(&mut self, target: &Path) -> Result<()> {
        self.dir.rename(&self.path, self.dir, target)?;
        self.cleanup = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn replacement() -> PlannedFileChange {
        PlannedFileChange {
            path: "manifest".into(),
            contents: "new".into(),
            original_contents: Some("old".into()),
            created: false,
        }
    }

    #[test]
    fn stale_validation_cleans_staging_without_publishing() -> Result<()> {
        let root = tempfile::tempdir()?;
        let dir = Dir::open_ambient_dir(root.path(), cap_std::ambient_authority())?;
        dir.write("manifest", "old")?;
        let changes = [replacement()];
        let batch = Batch::stage(&dir, &changes)?;
        dir.write("manifest", "local edit")?;
        let mut progress = Progress::default();
        let result = batch.validate(&mut progress, || bail!("stale manifest"));
        assert!(result.is_err());
        assert_eq!(progress.published, 0);
        assert!(progress.recovery.is_empty());
        assert_eq!(dir.read_to_string("manifest")?, "local edit");
        assert_eq!(std::fs::read_dir(root.path())?.count(), 1);
        Ok(())
    }

    #[test]
    fn validation_failure_reports_substituted_temporary_files() -> Result<()> {
        let root = tempfile::tempdir()?;
        let dir = Dir::open_ambient_dir(root.path(), cap_std::ambient_authority())?;
        dir.write("manifest", "old")?;
        let changes = [replacement()];
        let batch = Batch::stage(&dir, &changes)?;
        let file = &batch.files[0];
        let staged = file.replacement.path.clone();
        let backup = file.backup.as_ref().context("missing backup")?.path.clone();
        dir.rename(&staged, &dir, "moved")?;
        dir.remove_file(&backup)?;
        dir.write(&staged, "new")?;
        dir.write(&backup, "old")?;
        let mut progress = Progress::default();
        let result = batch.validate(&mut progress, || bail!("stale manifest"));
        assert!(result.is_err());
        assert_eq!(progress.published, 0);
        assert_eq!(progress.recovery, [staged.clone(), backup.clone()]);
        assert_eq!(dir.read_to_string(staged)?, "new");
        assert_eq!(dir.read_to_string(backup)?, "old");
        assert_eq!(dir.read_to_string("manifest")?, "old");
        Ok(())
    }

    #[test]
    fn dropping_unfinished_batch_preserves_replaced_entry() -> Result<()> {
        let root = tempfile::tempdir()?;
        let dir = Dir::open_ambient_dir(root.path(), cap_std::ambient_authority())?;
        dir.write("manifest", "old")?;
        let changes = [replacement()];
        let batch = Batch::stage(&dir, &changes)?;
        let staged = batch.files[0].replacement.path.clone();
        dir.rename(&staged, &dir, "moved")?;
        dir.write(&staged, "user file")?;
        drop(batch);
        assert_eq!(dir.read_to_string(staged)?, "user file");
        assert_eq!(std::fs::read_dir(root.path())?.count(), 3);
        Ok(())
    }

    #[test]
    fn failed_directory_cleanup_reports_nonempty_parent() -> Result<()> {
        let root = tempfile::tempdir()?;
        let dir = Dir::open_ambient_dir(root.path(), cap_std::ambient_authority())?;
        let changes = [PlannedFileChange {
            path: "nested/file".into(),
            contents: "new".into(),
            original_contents: None,
            created: true,
        }];
        let batch = Batch::stage(&dir, &changes)?;
        dir.write("nested/user", "keep")?;
        let mut progress = Progress::default();
        let result = batch.validate(&mut progress, || bail!("stale manifest"));
        assert!(result.is_err());
        assert_eq!(progress.recovery, [PathBuf::from("nested")]);
        assert_eq!(dir.read_to_string("nested/user")?, "keep");
        assert_eq!(dir.read_dir("nested")?.count(), 1);
        Ok(())
    }

    #[test]
    fn concurrent_edit_through_original_inode_keeps_recovery_copy() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let dir = Dir::open_ambient_dir(directory.path(), cap_std::ambient_authority())?;
        dir.write("manifest", "old")?;
        let changes = [PlannedFileChange {
            path: "manifest".into(),
            contents: "new".into(),
            original_contents: Some("old".into()),
            created: false,
        }];
        let batch = Batch::stage(&dir, &changes)?;
        let backup = batch.files[0].backup.as_ref().unwrap().path.clone();
        let mut progress = Progress::default();
        let result = batch.finish(&mut progress, || {
            dir.write(&backup, "user edit")?;
            Ok(())
        });
        assert!(result.is_err());
        assert!(progress.recovery.contains(&backup));
        assert_eq!(dir.read_to_string(&backup)?, "user edit");
        Ok(())
    }

    #[test]
    fn rollback_preserves_intervening_edits_and_reports_the_recovery_path() {
        let directory = tempfile::tempdir().unwrap();
        let dir = Dir::open_ambient_dir(directory.path(), cap_std::ambient_authority()).unwrap();
        let changes = ["first", "second"].map(|name| PlannedFileChange {
            path: name.into(),
            contents: "updated".into(),
            original_contents: Some("old".into()),
            created: false,
        });
        dir.write("first", "old").unwrap();
        dir.write("second", "old").unwrap();
        let mut batch = Batch::stage(&dir, &changes).unwrap();
        for file in &mut batch.files {
            file.publish().unwrap();
        }
        let backup = batch.files[1].backup.as_ref().unwrap().path.clone();
        dir.write("second", "new user content").unwrap();
        let error = batch
            .rollback(&mut Progress {
                published: 2,
                ..Progress::default()
            })
            .unwrap_err();
        drop(batch);
        assert!(error.to_string().contains(&backup.display().to_string()));
        assert_eq!(dir.read_to_string("first").unwrap(), "old");
        assert_eq!(dir.read_to_string("second").unwrap(), "new user content");
        assert_eq!(dir.read_to_string(backup).unwrap(), "old");
    }
}
