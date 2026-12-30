//! Reserved command names are recognized so callers get an actionable error.
//! There is deliberately no filesystem or Cargo access in this module.

use std::path::PathBuf;

use anyhow::{Result, bail};
use clap::Args;
use serde::Serialize;

use crate::output::Output;

#[derive(Debug, Args)]
pub(crate) struct ReservedArgs {
    /// Optional path. No files are read or written.
    #[arg(value_name = "PATH")]
    _path: Option<PathBuf>,
}

pub(super) const CHECK: &str = "Project checks are not implemented. \
    Use `rustuse doctor` for project files or `rustuse dev check` for a facade.";
pub(super) const DIFF: &str = "Project diffs are not implemented. \
    Use `rustuse dev fix --all` to preview repairs in a facade.";
pub(super) const OUTDATED: &str = "Dependency version checks are not implemented.";
pub(super) const REMOVE: &str =
    "Dependency removal is not implemented. See `cargo remove --help` for Cargo dependencies.";
pub(super) const UPDATE: &str = "Project dependency updates are not implemented. \
    See `cargo update --help` for lockfile updates.";
pub(super) const NEW: &str =
    "Facade creation is not implemented. Use `rustuse dev inspect` to inspect an existing facade.";
pub(super) const SETUP: &str = "Maintainer workspace setup is not implemented.";
pub(super) const OWN: &str =
    "Source adoption with `--mode own` is not implemented. Use `--mode cargo` to add a dependency.";

#[derive(Serialize)]
struct Unavailable<'a> {
    command: &'static str,
    status: &'static str,
    code: &'static str,
    message: &'a str,
}

pub(super) fn reject(command: &'static str, reason: &str, output: Output) -> Result<()> {
    let message = format!("`rustuse {command}` is unavailable. {reason}");
    if output.is_json() {
        output.json(&Unavailable {
            command,
            status: "error",
            code: "not-implemented",
            message: &message,
        })?;
    }
    bail!("{message}")
}
