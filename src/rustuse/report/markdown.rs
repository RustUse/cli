//! Shared Markdown report output helpers for `RustUse` development commands.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, ensure};

use crate::rustuse::{project, report::destination::PresenceCheck, utils::files};

pub(crate) fn write_presence_table(markdown: &mut String, checks: &[PresenceCheck]) {
    markdown.push_str("| Surface | Present |\n");
    markdown.push_str("|---|---:|\n");

    for check in checks {
        let _ = writeln!(markdown, "| `{}` | {} |", check.path, yes_no(check.present));
    }

    markdown.push('\n');
}

pub(crate) fn write_markdown_report(path: &Path, report: &str) -> Result<()> {
    write_markdown(path, report, true)
}

/// Catalog generation requires an existing parent. Reports can create theirs.
pub(crate) fn write_markdown(path: &Path, contents: &str, create_parents: bool) -> Result<()> {
    let name = path.file_name().context("expected an output file name")?;
    for reserved in [
        project::CARGO_FILE,
        "Cargo.lock",
        project::CONFIG_FILE,
        project::LOCK_FILE,
    ] {
        ensure!(
            !name.eq_ignore_ascii_case(reserved),
            "refusing to replace `{}` with Markdown",
            path.display()
        );
    }
    if create_parents && let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create `{}`", parent.display()))?;
    }
    files::write_text(path, contents, true)
}

#[must_use]
pub(crate) const fn yes_no(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}
