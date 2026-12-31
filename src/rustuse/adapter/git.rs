//! Read-only Git repository markers for checkouts and linked worktrees.

use std::fs;
use std::path::Path;

pub(crate) fn has_git_metadata(root: &Path) -> bool {
    let marker = root.join(".git");
    if marker.is_dir() {
        return true;
    }
    if !marker.is_file() {
        return false;
    }
    // A gitfile resolves relative to its own directory. A stale pointer
    // must not hide a missing repository.
    fs::read_to_string(marker).is_ok_and(|text| {
        text.trim_end()
            .strip_prefix("gitdir: ")
            .is_some_and(|path| !path.is_empty() && root.join(path).is_dir())
    })
}
pub(crate) mod worktree;
