//! Fleet inventory derived from the same manifest snapshots as diagnostics.

use std::path::Path;

use crate::rustuse::facade::codes::FacadeIssueCode;
use crate::rustuse::facade::manifest::{FacadeManifestReport, ManifestKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Architecture {
    RootPackage,
    LegacyVirtual,
    Incomplete,
    Invalid,
}

pub(super) fn architecture(report: &FacadeManifestReport) -> Architecture {
    use FacadeIssueCode::*;
    let Some(root) = report
        .manifests
        .iter()
        .find(|m| m.kind == ManifestKind::WorkspaceRoot && m.present)
    else {
        return Architecture::Incomplete;
    };
    let name = report.facade_name.as_str();
    if root
        .issues
        .iter()
        .any(|i| matches!(i.code, ReadManifest | ParseManifest | InvalidManifest))
    {
        return Architecture::Invalid;
    }
    if root.has_package {
        return if root.package_name.as_deref() == Some(name)
            && !report
                .manifests
                .iter()
                .flat_map(|m| &m.issues)
                .any(|issue| issue.code == FacadeChildNameCollision)
        {
            Architecture::RootPackage
        } else {
            Architecture::Invalid
        };
    }
    let legacy = Path::new("crates").join(name).join("Cargo.toml");
    if root.issues.iter().any(|i| i.code == MissingPackage)
        && !root.issues.iter().any(|i| i.code == MissingWorkspace)
        && report
            .manifests
            .iter()
            .any(|m| m.path == legacy && m.package_name.as_deref() == Some(name))
    {
        Architecture::LegacyVirtual
    } else {
        Architecture::Incomplete
    }
}

pub(crate) fn facade_version(report: &FacadeManifestReport) -> Option<&str> {
    let root = report
        .manifests
        .iter()
        .find(|m| m.kind == ManifestKind::WorkspaceRoot)?;
    let name = report.facade_name.as_str();
    if root.has_package {
        return root
            .package_version
            .as_deref()
            .filter(|_| root.package_name.as_deref() == Some(name));
    }
    if architecture(report) != Architecture::LegacyVirtual {
        return None;
    }
    let legacy = Path::new("crates").join(name).join("Cargo.toml");
    report
        .manifests
        .iter()
        .find(|m| m.path == legacy)?
        .package_version
        .as_deref()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;
    use crate::rustuse::facade::discover::discover_facade;
    use crate::rustuse::facade::manifest::analyze_facade_repository_manifests;

    fn inspect(temp: &TempDir) -> FacadeManifestReport {
        let mut facade = discover_facade(temp.path()).unwrap();
        facade.name = "use-example".to_owned();
        analyze_facade_repository_manifests(&facade)
    }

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

        assert_eq!(facade_version(&inspect(&temp)), Some("0.2.0-beta.1"));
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

        assert_eq!(facade_version(&inspect(&temp)), Some("0.2.0"));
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

        assert_eq!(facade_version(&inspect(&temp)), Some("0.1.0"));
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

        assert_eq!(inspect(&temp).child_crate_count(), 2);
    }
}
