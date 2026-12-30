//! Workspace sources, optional facade dependencies and feature edges are
//! separate edits. Never infer a package name from a directory or a message.

use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use toml_edit::{Array, DocumentMut, InlineTable, Item};

use super::{Edit, Inputs, append, get, insert, set, table};
use crate::rustuse::facade::manifest::{ManifestFileReport, ManifestKind};

const WORKSPACE_DEPS: &[&str] = &["workspace", "dependencies"];
const ALTERNATE_SOURCES: &[&str] = &[
    "git",
    "branch",
    "tag",
    "rev",
    "registry",
    "registry-index",
    "package",
];

impl Inputs<'_> {
    pub(super) fn wiring(&self, doc: &mut DocumentMut, edit: &Edit) -> Result<()> {
        match edit {
            Edit::WorkspaceDependencies
            | Edit::FacadeDependencies
            | Edit::Features
            | Edit::FullFeature => {
                match edit {
                    Edit::WorkspaceDependencies => {
                        table(doc, WORKSPACE_DEPS)?;
                    },
                    Edit::FacadeDependencies => {
                        table(doc, &["dependencies"])?;
                    },
                    Edit::Features => self.apply(doc, &Edit::DefaultFeatures)?,
                    _ => {},
                }
                if matches!(edit, Edit::Features | Edit::FullFeature) {
                    insert(doc, &["features"], "full", Array::new())?;
                }
                for report in self
                    .reports
                    .iter()
                    .filter(|m| m.kind == ManifestKind::ChildPackage)
                {
                    let name = report
                        .package_name
                        .as_ref()
                        .context("unidentified child package")?;
                    if name == self.facade || directory(report)? == self.facade {
                        continue;
                    }
                    let part = match edit {
                        Edit::WorkspaceDependencies => Edit::AddDependency(name.clone()),
                        Edit::FacadeDependencies => Edit::AddFacadeDependency(name.clone()),
                        _ => {
                            if *edit == Edit::Features {
                                self.wiring(doc, &Edit::ChildFeature(name.clone()))?;
                            }
                            Edit::FullMember(name.clone())
                        },
                    };
                    self.wiring(doc, &part)?;
                }
                Ok(())
            },
            Edit::DefaultFeatures => insert(doc, &["features"], "default", Array::new()),
            Edit::AddDependency(name)
            | Edit::DependencyShape(name)
            | Edit::DependencyPath(name)
            | Edit::DependencyVersion(name) => self.workspace_dependency(doc, name, edit),
            Edit::AddFacadeDependency(name) | Edit::InheritDependency(name) => {
                let child = self.child(name)?;
                let expected = format!("crates/{}", directory(child)?);
                let source = get(doc, &["workspace", "dependencies", name])
                    .with_context(|| format!("missing workspace dependency {name}"))?;
                local_source(source, name)?;
                ensure!(
                    source.get("path").and_then(Item::as_str) == Some(&expected),
                    "verify workspace source for {name} before inheritance"
                );
                if matches!(edit, Edit::AddFacadeDependency(_)) {
                    let mut dep = InlineTable::new();
                    dep.insert("workspace", true.into());
                    dep.insert("optional", true.into());
                    insert(doc, &["dependencies"], name, dep)
                } else {
                    let dep = get(doc, &["dependencies", name]).context("missing dependency")?;
                    ensure!(
                        dep.is_table_like()
                            && !ALTERNATE_SOURCES
                                .iter()
                                .chain(&["version", "path"])
                                .any(|key| dep.get(*key).is_some()),
                        "preserved explicit source of {name}"
                    );
                    set(doc, &["dependencies", name], "workspace", true)
                }
            },
            Edit::Optional(name) => {
                self.child(name)?;
                set(doc, &["dependencies", name], "optional", true)
            },
            Edit::ChildFeature(name) | Edit::FullMember(name) => {
                self.child(name)?;
                let feature = name.strip_prefix("use-").unwrap_or(name);
                ensure!(
                    !matches!(feature, "" | "full" | "default"),
                    "reserved feature name for {name}"
                );
                if matches!(edit, Edit::ChildFeature(_)) {
                    ensure!(
                        get(doc, &["dependencies", name, "optional"]).and_then(Item::as_bool)
                            == Some(true),
                        "missing optional dependency {name}"
                    );
                    append(doc, &["features"], feature, &format!("dep:{name}"))
                } else {
                    ensure!(
                        get(doc, &["features", feature]).is_some_and(Item::is_array),
                        "missing feature {feature}"
                    );
                    append(doc, &["features"], "full", feature)
                }
            },
            _ => bail!("expected a dependency or feature edit"),
        }
    }

    fn child(&self, name: &str) -> Result<&ManifestFileReport> {
        let mut matches = self.reports.iter().filter(|report| {
            report.kind == ManifestKind::ChildPackage
                && report.package_name.as_deref() == Some(name)
        });
        let child = matches
            .next()
            .with_context(|| format!("unknown child {name}"))?;
        ensure!(
            matches.next().is_none()
                && name != self.facade
                && directory(child)? != self.facade
                && !name.is_empty(),
            "ambiguous child {name}"
        );
        Ok(child)
    }

    fn workspace_dependency(&self, doc: &mut DocumentMut, name: &str, edit: &Edit) -> Result<()> {
        let child = self.child(name)?;
        let path = format!("crates/{}", directory(child)?);
        let keys = ["workspace", "dependencies", name];
        let current = get(doc, &keys);
        match edit {
            Edit::AddDependency(_) | Edit::DependencyShape(_) => {
                let version = if let Some(old) = current {
                    old.as_str().context("expected a version string")?
                } else {
                    version(doc, child)?
                };
                let mut dependency = InlineTable::new();
                dependency.insert("version", version.into());
                if matches!(edit, Edit::AddDependency(_)) || self.include_dependencies {
                    dependency.insert("path", path.into());
                }
                set(doc, WORKSPACE_DEPS, name, dependency)
            },
            Edit::DependencyPath(_) => {
                let dep = current.context("missing dependency")?;
                local_source(dep, name)?;
                if let Some(old) = dep.get("path") {
                    let existing = old.as_str().map(Path::new);
                    ensure!(
                        existing.is_some_and(|p| {
                            let p = p.strip_prefix(".").unwrap_or(p);
                            p.parent() == Some(Path::new("crates")) && p.file_name().is_some()
                        }),
                        "preserved custom path for {name}"
                    );
                }
                set(doc, &keys, "path", path)
            },
            Edit::DependencyVersion(_) => {
                local_source(current.context("missing dependency")?, name)?;
                let v = version(doc, child)?.to_owned();
                insert(doc, &keys, "version", v)
            },
            _ => bail!("expected a workspace dependency edit"),
        }
    }
}

fn directory(child: &ManifestFileReport) -> Result<&str> {
    child
        .path
        .parent()
        .and_then(Path::file_name)
        .and_then(|s| s.to_str())
        .context("invalid child crate directory")
}

fn local_source(dependency: &Item, name: &str) -> Result<()> {
    ensure!(
        dependency.is_table_like()
            && dependency.get("workspace").is_none()
            && !ALTERNATE_SOURCES
                .iter()
                .any(|key| dependency.get(*key).is_some()),
        "preserved alternate source or alias for {name}"
    );
    Ok(())
}

fn version<'a>(doc: &'a DocumentMut, child: &'a ManifestFileReport) -> Result<&'a str> {
    if let Some(version) = child
        .package_version
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        return Ok(version);
    }
    let original = child
        .original
        .as_deref()
        .context("missing child manifest")?;
    let manifest = toml::from_str::<toml::Table>(original)?;
    let inherited = manifest
        .get("package")
        .and_then(|p| p.get("version"))
        .and_then(|v| v.get("workspace"))
        .and_then(toml::Value::as_bool);
    ensure!(
        inherited == Some(true),
        "missing package version in {}",
        child.path.display()
    );
    get(doc, &["workspace", "package", "version"])
        .and_then(Item::as_str)
        .filter(|s| !s.trim().is_empty())
        .context("missing inherited workspace version")
}
