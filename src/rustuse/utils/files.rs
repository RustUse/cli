//! Safe publication of individual CLI-generated text files.

use std::fs::{self, Metadata, Permissions};
use std::io::{ErrorKind, Write};
use std::path::Path;

use anyhow::{Context, Result, ensure};
use tempfile::Builder;

/// Missing entries may be created. Links, including Windows junctions,
/// must never be treated as a file or directory owned by the project.
pub(crate) fn unlinked_metadata(path: &Path) -> Result<Option<Metadata>> {
    let entry = match fs::symlink_metadata(path) {
        Ok(entry) => entry,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e).with_context(|| format!("cannot inspect `{}`", path.display())),
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        ensure!(
            entry.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
            "refusing reparse point `{}`",
            path.display()
        );
    }
    ensure!(
        !entry.is_symlink(),
        "refusing linked path `{}`",
        path.display()
    );
    Ok(Some(entry))
}

pub(crate) fn output_permissions(path: &Path) -> Result<Option<Permissions>> {
    let Some(entry) = unlinked_metadata(path)? else {
        return Ok(None);
    };
    ensure!(
        entry.is_file() && !entry.permissions().readonly(),
        "expected a writable regular file at `{}`",
        path.display()
    );
    Ok(Some(entry.permissions()))
}

/// Stage beside the destination, then replace just this directory entry.
/// In-place truncation would also change every other hard link to the file.
pub(crate) fn write_text(path: &Path, contents: &str, replace: bool) -> Result<()> {
    let previous = output_permissions(path)?;
    ensure!(
        replace || previous.is_none(),
        "`{}` already exists",
        path.display()
    );
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut builder = Builder::new();
    builder.prefix(".rustuse-");
    #[cfg(unix)]
    if previous.is_none() {
        use std::os::unix::fs::PermissionsExt;
        // Match File::create for new files, including the process umask.
        builder.permissions(Permissions::from_mode(0o666));
    }
    let mut staged = builder
        .tempfile_in(parent)
        .with_context(|| format!("failed to stage `{}`", path.display()))?;
    staged
        .write_all(contents.as_bytes())
        .with_context(|| format!("failed to write `{}`", path.display()))?;
    if let Some(permissions) = previous {
        staged.as_file().set_permissions(permissions)?;
        staged.persist(path)
    } else {
        staged.persist_noclobber(path)
    }
    .with_context(|| format!("failed to publish `{}`", path.display()))?;
    Ok(())
}
