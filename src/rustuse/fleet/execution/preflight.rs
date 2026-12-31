use crate::rustuse::{
    adapter::git::worktree,
    facade::{
        diagnostics::FacadeDiagnostics,
        fix::{
            FixMode, apply, guard,
            identity::{self, Identity},
            model::FacadeFixPlan,
        },
    },
    fleet::manifest::{Architecture, architecture},
};
use anyhow::{Context, Result, ensure};
use cap_std::fs::{Dir, Permissions};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub(super) struct Ready {
    pub dir: Dir,
    pub id: Identity,
    pub git: worktree::State,
    inputs: Vec<(PathBuf, Identity, Permissions)>,
    children: BTreeSet<PathBuf>,
}

fn versions(text: &str) -> Result<[Option<toml::Value>; 2]> {
    let doc: toml::Table = toml::from_str(text).context("invalid planned manifest")?;
    let field = |item: Option<&toml::Value>| item.and_then(|p| p.get("version")).cloned();
    Ok([
        field(doc.get("package")),
        field(doc.get("workspace").and_then(|w| w.get("package"))),
    ])
}

impl Ready {
    pub fn capture(d: &FacadeDiagnostics, plan: &FacadeFixPlan) -> Result<Self> {
        ensure!(
            matches!(
                architecture(&d.manifest),
                Architecture::RootPackage | Architecture::LegacyVirtual
            ),
            "unsafe facade architecture"
        );
        ensure!(
            !d.manifest
                .manifests
                .iter()
                .any(|m| m.issues.iter().any(|i| {
                    use crate::rustuse::facade::codes::FacadeIssueCode::*;
                    matches!(i.code, ReadManifest | ParseManifest | InvalidManifest)
                })),
            "unverifiable manifest"
        );
        let dir = guard::validate_snapshot(d)?;
        let id = identity::directory(&dir)?;
        apply::preflight(&dir, plan, FixMode::Write)?;
        let mut inputs = Vec::new();
        let mut children = BTreeSet::new();
        if guard::metadata(&dir, Path::new("crates"))?.is_some() {
            for entry in dir.read_dir("crates")? {
                children.insert(Path::new("crates").join(entry?.file_name()));
            }
        }
        for report in &d.manifest.manifests {
            let path = &report.path;
            let meta = guard::file_metadata(&dir, path)?.context("manifest missing")?;
            inputs.push((
                path.clone(),
                identity::object(&dir, path, 1)?,
                meta.permissions(),
            ));
            let readme = path.with_file_name("README.md");
            if guard::metadata(&dir, &readme)?.is_some() {
                children.insert(readme);
            }
        }
        let mut destinations = BTreeSet::new();
        for change in &plan.changes {
            ensure!(
                destinations.insert(change.path.to_string_lossy().to_lowercase()),
                "duplicate destination"
            );
            let parent = change.path.parent().context("missing parent")?;
            let folder = if parent.as_os_str().is_empty() {
                dir.try_clone()?
            } else {
                dir.open_dir(parent)?
            };
            let permissions = folder.dir_metadata()?.permissions();
            ensure!(!permissions.readonly(), "read-only destination directory");
            inputs.push((
                parent.to_owned(),
                identity::directory(&folder)?,
                permissions,
            ));
            if let Some(original) = &change.original_contents {
                ensure!(
                    change.path.ends_with("Cargo.toml")
                        && inputs.iter().any(|(p, _, _)| *p == change.path),
                    "unexpected replacement"
                );
                ensure!(
                    versions(original)? == versions(&change.contents)?,
                    "package version change"
                );
            }
        }
        let git = worktree::inspect(plan)?;
        Ok(Self {
            dir,
            id,
            git,
            inputs,
            children,
        })
    }

    pub fn staged(&self, path: &Path, original: Option<(Identity, u64)>) -> Result<()> {
        if let Some((id, links)) = original {
            ensure!(
                links == 2
                    && self
                        .inputs
                        .iter()
                        .any(|(p, expected, _)| p == path && *expected == id),
                "destination identity changed during staging"
            );
        }
        Ok(())
    }

    pub fn check(&self, d: &FacadeDiagnostics, plan: &FacadeFixPlan) -> Result<()> {
        let current = Self::capture(d, plan)?;
        ensure!(
            self.id == current.id
                && self.inputs == current.inputs
                && self.children == current.children
                && self.git == current.git,
            "repository or Git state changed after preflight"
        );
        guard::verify_manifests(&self.dir, d)?;
        apply::preflight(&self.dir, plan, FixMode::Write)
    }
}
