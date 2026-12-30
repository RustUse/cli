use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};

use crate::rustuse::utils::files;

pub const CONFIG_FILE: &str = "rustuse.toml";
pub const CARGO_FILE: &str = "Cargo.toml";
pub const LOCK_FILE: &str = "rustuse.lock";
pub const STATE_DIR: &str = ".rustuse";
pub const CACHE_DIR: &str = ".rustuse/cache";
pub const SNAPSHOTS_DIR: &str = ".rustuse/snapshots";

#[must_use]
pub fn lock_path(root: impl AsRef<Path>) -> PathBuf {
    root.as_ref().join(LOCK_FILE)
}

/* #[must_use]
pub fn lock_exists(root: impl AsRef<Path>) -> bool {
    lock_path(root).is_file()
} */

/// Snapshot of the RustUse-related files and directories in a project.
///
/// The presence flags are independent filesystem observations rather than
/// mutually exclusive states, so representing them as booleans is intentional.
#[allow(
    clippy::struct_excessive_bools,
    reason = "the fields independently describe filesystem presence"
)]
#[derive(Clone, Debug)]
pub struct ProjectState {
    pub cargo_toml_path: PathBuf,
    pub config_path: PathBuf,
    pub lock_path: PathBuf,
    pub state_dir_path: PathBuf,
    pub cache_dir_path: PathBuf,
    pub snapshots_dir_path: PathBuf,
    pub has_cargo_toml: bool,
    pub has_config: bool,
    pub has_lock: bool,
    pub has_state_dir: bool,
    pub has_cache_dir: bool,
    pub has_snapshots_dir: bool,
}

/// Detects RustUse-related files and directories beneath a project root.
#[must_use]
pub fn detect(root: impl AsRef<Path>) -> ProjectState {
    let root = root.as_ref();
    let cargo_toml_path = root.join(CARGO_FILE);
    let config_path = config_path(root);
    let lock_path = lock_path(root);
    let state_dir_path = root.join(STATE_DIR);
    let cache_dir_path = root.join(CACHE_DIR);
    let snapshots_dir_path = root.join(SNAPSHOTS_DIR);

    ProjectState {
        has_cargo_toml: cargo_toml_path.is_file(),
        has_config: config_path.is_file(),
        has_lock: lock_path.is_file(),
        has_state_dir: state_dir_path.is_dir(),
        has_cache_dir: cache_dir_path.is_dir(),
        has_snapshots_dir: snapshots_dir_path.is_dir(),
        cargo_toml_path,
        config_path,
        lock_path,
        state_dir_path,
        cache_dir_path,
        snapshots_dir_path,
    }
}

#[must_use]
pub fn config_path(root: impl AsRef<Path>) -> PathBuf {
    root.as_ref().join(CONFIG_FILE)
}

/// Check the complete layout before creating anything. Publish the config
/// last so a blocked tracking directory cannot destroy a previous config.
pub(crate) fn initialize(
    state: &ProjectState,
    contents: &str,
    force: bool,
    dry_run: bool,
) -> Result<()> {
    files::output_permissions(&state.config_path)?;
    let mut missing = Vec::new();
    for path in [
        &state.state_dir_path,
        &state.cache_dir_path,
        &state.snapshots_dir_path,
    ] {
        if let Some(entry) = files::unlinked_metadata(path)? {
            ensure!(
                entry.is_dir(),
                "expected a tracking directory at `{}`",
                path.display()
            );
        } else {
            missing.push(path);
        }
    }
    if dry_run {
        return Ok(());
    }

    let mut created = Vec::new();
    let result = (|| {
        for path in missing {
            fs::create_dir(path)
                .with_context(|| format!("failed to create `{}`", path.display()))?;
            created.push(path);
        }
        files::write_text(&state.config_path, contents, force && state.has_config)
    })();
    if result.is_err() {
        // Remove only our own empty directories, never user files.
        for path in created.into_iter().rev() {
            let _ = fs::remove_dir(path);
        }
    }
    result
}
