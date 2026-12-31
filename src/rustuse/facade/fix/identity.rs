//! Compare open objects, including equal-byte replacements.
use std::fs::File;
use std::path::Path;

use anyhow::{Result, ensure};
use cap_std::fs::Dir;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Identity(u64, u64);

#[cfg(unix)]
pub(super) fn inspect(file: File) -> Result<(Identity, u64)> {
    use std::os::unix::fs::MetadataExt;
    let meta = file.metadata()?;
    Ok((Identity(meta.dev(), meta.ino()), meta.nlink()))
}

#[cfg(windows)]
pub(super) fn inspect(file: File) -> Result<(Identity, u64)> {
    let info = winapi_util::file::information(&file)?;
    let id = Identity(info.volume_serial_number(), info.file_index());
    ensure!(id.1 != 0, "file identity unavailable");
    Ok((id, info.number_of_links()))
}

pub(crate) fn directory(dir: &Dir) -> Result<Identity> {
    Ok(inspect(dir.try_clone()?.into_std_file())?.0)
}

pub(crate) fn details(dir: &Dir, path: &Path) -> Result<(Identity, u64)> {
    inspect(dir.open(path)?.into_std())
}

pub(crate) fn object(dir: &Dir, path: &Path, links: u64) -> Result<Identity> {
    let (id, count) = details(dir, path)?;
    ensure!(
        count == links,
        "unexpected hard links at {}",
        path.display()
    );
    Ok(id)
}
