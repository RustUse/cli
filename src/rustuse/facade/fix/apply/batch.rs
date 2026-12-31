//! Prepare every replacement on its destination filesystem. Each publication
//! is atomic. A failed batch rolls back in reverse order, checking for edits.

use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail, ensure};
use cap_std::fs::{Dir, OpenOptions, Permissions};

use super::{FixMode, PlannedFileChange, guard, verify};

use super::super::identity::{Identity, details, object};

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
    created_dirs: Vec<PathBuf>,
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
                .prepare(change)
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

    fn prepare(&mut self, change: &'a PlannedFileChange) -> Result<()> {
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
                self.created_dirs.push(path.clone());
            }
        }

        let replacement = Temporary::write(dir, parent, &change.contents, permissions.as_ref())?;
        // Save the original inode (including its metadata) without moving it
        // away from the user's path or opening it for writing.
        let replacement_id = object(dir, &replacement.path, 1)?;
        let backup = if change.created {
            None
        } else {
            let path = temporary_path(parent)?;

            dir.hard_link(&change.path, dir, &path)?;
            Some(Temporary {
                dir,
                path,
                cleanup: true,
            })
        };
        let original_id = backup.as_ref().map(|b| details(dir, &b.path)).transpose()?;
        self.files.push(Prepared {
            original_id,
            replacement_id,
            change,
            replacement,
            backup,
            permissions,
        });
        Ok(())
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
            let backup_id = file.original_id.map(|pair| pair.0);
            for (temp, expected) in
                std::iter::once((&mut file.replacement, Some(file.replacement_id)))
                    .chain(file.backup.iter_mut().map(|backup| (backup, backup_id)))
            {
                if temp.cleanup {
                    temp.cleanup = false;
                    let same = guard::file_metadata(temp.dir, &temp.path)
                        .is_ok_and(|m| m.is_some())
                        && details(temp.dir, &temp.path).ok().map(|pair| pair.0) == expected;
                    if !same || temp.dir.remove_file(&temp.path).is_err() {
                        progress.recovery.push(temp.path.clone());
                    }
                }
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
        self.files.clear();
        // Never recursively remove a directory. A concurrent user file wins.
        for path in self.created_dirs.iter().rev() {
            let _ = self.dir.remove_dir(path);
        }
    }
}

struct Prepared<'a> {
    original_id: Option<(Identity, u64)>,
    replacement_id: Identity,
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
            object(dir, &self.replacement.path, 1)? == self.replacement_id,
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
            object(dir, path, links)? == self.replacement_id,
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
    cleanup: bool,
}

impl<'a> Temporary<'a> {
    fn write(
        dir: &'a Dir,
        parent: &Path,
        contents: &str,
        permissions: Option<&Permissions>,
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
        let temp = Self {
            dir,
            path,
            cleanup: true,
        };
        file.write_all(contents.as_bytes())?;
        if let Some(permissions) = permissions {
            file.set_permissions(permissions.clone())?;
        }
        file.sync_all()?;
        Ok(temp)
    }

    fn replace(&mut self, target: &Path) -> Result<()> {
        self.dir.rename(&self.path, self.dir, target)?;
        self.cleanup = false;
        Ok(())
    }
}

impl Drop for Temporary<'_> {
    fn drop(&mut self) {
        if self.cleanup {
            let _ = self.dir.remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
