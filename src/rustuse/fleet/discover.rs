//! Discovery helpers for a local `RustUse` fleet.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

const FLEET_REPOS: &[&str] = &[
    ".github",
    ".github-private",
    "cli",
    "docs",
    "infra",
    "mcp",
    "rustuse",
];

const GIT_DIR_NAME: &str = ".git";
const CARGO_MANIFEST_FILE_NAME: &str = "Cargo.toml";
const CRATES_DIR_NAME: &str = "crates";

#[derive(Debug, Clone)]
pub(crate) struct FleetRepoEntry {
    pub(crate) name: &'static str,
    pub(crate) present: bool,
    pub(crate) has_git: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct FleetFacadeEntry {
    pub(crate) name: String,
    pub(crate) version: Option<String>,
    pub(crate) has_git: bool,
    pub(crate) has_cargo_toml: bool,
    pub(crate) has_crates_dir: bool,
    pub(crate) child_crate_count: usize,
}

impl FleetFacadeEntry {
    pub(crate) fn status(&self) -> &'static str {
        if self.has_git && self.has_cargo_toml && self.has_crates_dir && self.version.is_some() {
            "ok"
        } else {
            "warning"
        }
    }
}

pub(crate) fn discover_fleet_repos(fleet: &Path) -> Vec<FleetRepoEntry> {
    FLEET_REPOS
        .iter()
        .map(|name| discover_fleet_repo(fleet, name))
        .collect()
}

fn discover_fleet_repo(fleet: &Path, name: &'static str) -> FleetRepoEntry {
    let path = fleet.join(name);

    FleetRepoEntry {
        name,
        present: path.is_dir(),
        has_git: path.join(GIT_DIR_NAME).is_dir(),
    }
}

pub(crate) fn discover_facades(fleet: &Path) -> Result<Vec<FleetFacadeEntry>> {
    let mut facades = Vec::new();

    for entry in fs::read_dir(fleet)
        .with_context(|| format!("failed to read fleet directory `{}`", fleet.display()))?
    {
        let entry = entry?;
        let path = entry.path();

        if !path.is_dir() {
            continue;
        }

        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };

        if !name.starts_with("use-") {
            continue;
        }

        facades.push(discover_facade_entry(&path, name)?);
    }

    facades.sort_by(|left, right| left.name.cmp(&right.name));

    Ok(facades)
}

fn discover_facade_entry(path: &Path, name: &str) -> Result<FleetFacadeEntry> {
    let root_manifest_path = path.join(CARGO_MANIFEST_FILE_NAME);
    let crates_dir = path.join(CRATES_DIR_NAME);

    Ok(FleetFacadeEntry {
        name: name.to_owned(),
        version: read_facade_version(path, name)?,
        has_git: path.join(GIT_DIR_NAME).is_dir(),
        has_cargo_toml: root_manifest_path.is_file(),
        has_crates_dir: crates_dir.is_dir(),
        child_crate_count: count_child_crates(&crates_dir, name)?,
    })
}

pub(crate) fn display_version(version: &Option<String>) -> &str {
    version.as_deref().unwrap_or("<missing>")
}

pub(crate) fn resolve_existing_path(path: &Path) -> PathBuf {
    if let Ok(canonical) = fs::canonicalize(path) {
        return canonical;
    }

    if path.is_absolute() {
        return path.to_path_buf();
    }

    std::env::current_dir()
        .map(|current_dir| current_dir.join(path))
        .unwrap_or_else(|_| path.to_path_buf())
}

fn read_facade_version(facade_root: &Path, facade_name: &str) -> Result<Option<String>> {
    let root_manifest_path = facade_root.join(CARGO_MANIFEST_FILE_NAME);
    let root_manifest = read_optional_toml_value(&root_manifest_path)?;

    if let Some(manifest) = root_manifest.as_ref()
        && package_name(manifest) == Some(facade_name)
        && let Some(version) = package_version(manifest, Some(manifest))
    {
        return Ok(Some(version));
    }

    let legacy_manifest_path = facade_root
        .join(CRATES_DIR_NAME)
        .join(facade_name)
        .join(CARGO_MANIFEST_FILE_NAME);

    let Some(legacy_manifest) = read_optional_toml_value(&legacy_manifest_path)? else {
        return Ok(None);
    };

    if package_name(&legacy_manifest) != Some(facade_name) {
        return Ok(None);
    }

    Ok(package_version(&legacy_manifest, root_manifest.as_ref()))
}

fn package_name(manifest: &toml::Value) -> Option<&str> {
    manifest
        .get("package")
        .and_then(|package| package.get("name"))
        .and_then(toml::Value::as_str)
}

fn package_version(
    package_manifest: &toml::Value,
    workspace_manifest: Option<&toml::Value>,
) -> Option<String> {
    let version = package_manifest
        .get("package")
        .and_then(|package| package.get("version"))?;

    if let Some(version) = version.as_str() {
        return Some(version.to_owned());
    }

    let uses_workspace_version = version
        .get("workspace")
        .and_then(toml::Value::as_bool)
        .unwrap_or(false);

    if !uses_workspace_version {
        return None;
    }

    workspace_manifest
        .and_then(|manifest| manifest.get("workspace"))
        .and_then(|workspace| workspace.get("package"))
        .and_then(|package| package.get("version"))
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
}

fn read_optional_toml_value(path: &Path) -> Result<Option<toml::Value>> {
    if !path.is_file() {
        return Ok(None);
    }

    read_toml_value(path).map(Some)
}

fn read_toml_value(path: &Path) -> Result<toml::Value> {
    let raw =
        fs::read_to_string(path).with_context(|| format!("failed to read `{}`", path.display()))?;

    toml::from_str(&raw).with_context(|| format!("failed to parse `{}`", path.display()))
}

fn count_child_crates(crates_dir: &Path, facade_name: &str) -> Result<usize> {
    if !crates_dir.is_dir() {
        return Ok(0);
    }

    let mut count = 0usize;

    for entry in fs::read_dir(crates_dir)
        .with_context(|| format!("failed to read `{}`", crates_dir.display()))?
    {
        let entry = entry?;
        let path = entry.path();

        if !path.is_dir() || !path.join(CARGO_MANIFEST_FILE_NAME).is_file() {
            continue;
        }

        let is_same_named_facade = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name == facade_name);

        if !is_same_named_facade {
            count += 1;
        }
    }

    Ok(count)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::{count_child_crates, read_facade_version};

    #[test]
    fn reads_version_from_canonical_root_package() {
        let temp = TempDir::new().expect("temporary directory should be created");

        fs::write(
            temp.path().join("Cargo.toml"),
            r#"
[package]
name = "use-example"
version = "0.2.0-beta.1"

[workspace]
members = ["crates/*"]
"#,
        )
        .expect("root manifest should be written");

        let version =
            read_facade_version(temp.path(), "use-example").expect("version should be inspected");

        assert_eq!(version.as_deref(), Some("0.2.0-beta.1"));
    }

    #[test]
    fn reads_workspace_inherited_root_package_version() {
        let temp = TempDir::new().expect("temporary directory should be created");

        fs::write(
            temp.path().join("Cargo.toml"),
            r#"
[package]
name = "use-example"
version.workspace = true

[workspace]
members = ["crates/*"]

[workspace.package]
version = "0.2.0"
"#,
        )
        .expect("root manifest should be written");

        let version =
            read_facade_version(temp.path(), "use-example").expect("version should be inspected");

        assert_eq!(version.as_deref(), Some("0.2.0"));
    }

    #[test]
    fn falls_back_to_legacy_nested_facade_version() {
        let temp = TempDir::new().expect("temporary directory should be created");
        let facade_dir = temp.path().join("crates").join("use-example");

        fs::create_dir_all(&facade_dir).expect("legacy facade directory should be created");
        fs::write(
            temp.path().join("Cargo.toml"),
            r#"
[workspace]
members = ["crates/*"]
"#,
        )
        .expect("root manifest should be written");
        fs::write(
            facade_dir.join("Cargo.toml"),
            r#"
[package]
name = "use-example"
version = "0.1.0"
"#,
        )
        .expect("legacy facade manifest should be written");

        let version =
            read_facade_version(temp.path(), "use-example").expect("version should be inspected");

        assert_eq!(version.as_deref(), Some("0.1.0"));
    }

    #[test]
    fn excludes_same_named_facade_from_child_crate_count() {
        let temp = TempDir::new().expect("temporary directory should be created");
        let crates_dir = temp.path().join("crates");

        for name in ["use-example", "use-one", "use-two"] {
            let crate_dir = crates_dir.join(name);

            fs::create_dir_all(&crate_dir).expect("crate directory should be created");
            fs::write(
                crate_dir.join("Cargo.toml"),
                format!(
                    r#"
[package]
name = "{name}"
version = "0.1.0"
"#
                ),
            )
            .expect("crate manifest should be written");
        }

        let count =
            count_child_crates(&crates_dir, "use-example").expect("child crates should be counted");

        assert_eq!(count, 2);
    }
}
