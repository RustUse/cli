//! Local catalog commands inspect the manifests one directory below the root.
//! These names are independent of the bundled catalog used for lookups.

use std::{fs, path::Path};

use anyhow::{Context, Result, bail};

pub(crate) fn discover(path: &Path) -> Result<Vec<String>> {
    let mut entries = Vec::new();

    for entry in
        fs::read_dir(path).with_context(|| format!("failed to read `{}`", path.display()))?
    {
        let entry = entry.with_context(|| format!("failed to inspect `{}`", path.display()))?;
        let child = entry.path();
        let manifest_path = child.join("Cargo.toml");

        if !child.is_dir() || !manifest_path.is_file() {
            continue;
        }

        let raw = fs::read_to_string(&manifest_path)
            .with_context(|| format!("failed to read `{}`", manifest_path.display()))?;

        let manifest: toml::Value = toml::from_str(&raw)
            .with_context(|| format!("failed to parse `{}`", manifest_path.display()))?;

        let Some(name) = manifest
            .get("package")
            .and_then(toml::Value::as_table)
            .and_then(|package| package.get("name"))
            .and_then(toml::Value::as_str)
        else {
            continue;
        };

        if name.starts_with("use-") {
            entries.push(name.to_owned());
        }
    }

    entries.sort();
    Ok(entries)
}

pub(crate) fn check(path: &Path) -> Result<usize> {
    let entries = discover(path)?;
    if let Some(pair) = entries.windows(2).find(|pair| pair[0] == pair[1]) {
        bail!("duplicate local catalog package '{}'", pair[0]);
    }
    Ok(entries.len())
}
