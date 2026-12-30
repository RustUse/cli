//! Prepare every replacement on its destination filesystem. Each publication
//! is atomic. A failed batch rolls back in reverse order, checking for edits.

use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail, ensure};
use cap_std::fs::{Dir, OpenOptions, Permissions};

use super::{FixMode, PlannedFileChange, guard, verify};

pub(super) struct Batch<'a> {
    dir: &'a Dir,
    files: Vec<Prepared<'a>>,
    created_dirs: Vec<PathBuf>,
}

impl<'a> Batch<'a> {
    pub(super) fn stage(dir: &'a Dir, changes: &'a [PlannedFileChange]) -> Result<Self> {
        let mut batch = Self {
            dir,
            files: Vec::new(),
            created_dirs: Vec::new(),
        };
        for change in changes {
            batch.prepare(change).with_context(|| {
                format!("failed to stage repair for `{}`", change.path.display())
            })?;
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
        self.files.push(Prepared {
            change,
            replacement,
            backup,
            permissions,
        });
        Ok(())
    }

    pub(super) fn commit(mut self) -> Result<()> {
        for index in 0..self.files.len() {
            if let Err(error) = self.files[index].publish() {
                let path = self.files[index].change.path.clone();
                let error = error.context(format!("repair failed at `{}`", path.display()));
                if let Err(rollback) = self.rollback(index) {
                    bail!("{error:#}. Rollback incomplete: {rollback:#}");
                }
                return Err(error);
            }
        }
        self.created_dirs.clear();
        Ok(())
    }

    fn rollback(&mut self, published: usize) -> Result<()> {
        let mut failures = Vec::new();
        for file in self.files[..published].iter_mut().rev() {
            if let Err(reason) = file.rollback() {
                let mut message = format!("`{}`: {reason:#}", file.change.path.display());
                if let Some(backup) = &mut file.backup {
                    backup.cleanup = false;
                    message.push_str(&format!(
                        " (backup retained at `{}`)",
                        backup.path.display()
                    ));
                }
                failures.push(message);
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
        if change.created {
            // Linking an already complete file is an atomic create-if-absent.
            dir.hard_link(&self.replacement.path, dir, &change.path)?;
        } else {
            self.replacement.replace(&change.path)?;
        }
        Ok(())
    }

    fn rollback(&mut self) -> Result<()> {
        let dir = self.replacement.dir;
        let path = &self.change.path;
        verify(dir, path, Some(&self.change.contents), FixMode::Write)?;
        if let Some(backup) = &mut self.backup {
            verify(
                dir,
                &backup.path,
                self.change.original_contents.as_deref(),
                FixMode::Write,
            )?;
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
        let error = batch.rollback(2).unwrap_err();
        drop(batch);
        assert!(error.to_string().contains(&backup.display().to_string()));
        assert_eq!(dir.read_to_string("first").unwrap(), "old");
        assert_eq!(dir.read_to_string("second").unwrap(), "new user content");
        assert_eq!(dir.read_to_string(backup).unwrap(), "old");
    }
}
