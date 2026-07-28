//! Builds a repair plan for one RustUse facade repository.
//!
//! Planning is read-only. This module discovers child crates, combines the
//! selected repair groups, asks the manifest module to produce repaired
//! contents, and records only files whose contents would change.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use super::manifest::{self, FacadeManifestRepairs};
use super::model::{
    FacadeFixGroup, FacadeFixOptions, FacadeFixPlan, FacadeFixSourceIssue, FacadeFixTarget,
    PlannedFileChange,
};
use crate::rustuse::facade::diagnostics::FacadeDiagnostics;
use crate::rustuse::facade::issue::{FacadeRepairDescriptor, ManifestMutation};
use crate::rustuse::facade::manifest::ManifestKind;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct ManifestFixSelection {
    repairs: FacadeManifestRepairs,
    child_manifest_paths: BTreeSet<PathBuf>,
    source_issues: Vec<FacadeFixSourceIssue>,
}

impl ManifestFixSelection {
    fn from_diagnostics(
        diagnostics: &FacadeDiagnostics,
        targets: &[FacadeFixTarget],
    ) -> Result<Self> {
        let mut selection = Self::default();

        for issue in &diagnostics.issues {
            let Some(FacadeRepairDescriptor::Manifest { path, mutation }) = &issue.repair else {
                continue;
            };

            if !target_matches(targets, issue.code, *mutation) {
                continue;
            }

            selection.source_issues.push(FacadeFixSourceIssue {
                code: issue.code,
                path: issue.path.clone(),
            });

            if path == Path::new("Cargo.toml") {
                selection.include_root_mutation(*mutation);
            } else if *mutation == ManifestMutation::PackageMetadata {
                selection.child_manifest_paths.insert(path.clone());
            } else {
                bail!(
                    "manifest mutation {mutation:?} cannot target child manifest `{}`",
                    path.display()
                );
            }
        }

        Ok(selection)
    }

    fn include_root_mutation(&mut self, mutation: ManifestMutation) {
        match mutation {
            ManifestMutation::FacadeWiring => self.repairs.facade_wiring = true,
            ManifestMutation::WorkspaceShape => self.repairs.workspace_shape = true,
            ManifestMutation::WorkspaceDependencies => {
                self.repairs.workspace_dependencies = true;
            },
            ManifestMutation::PackageMetadata => self.repairs.package_metadata = true,
        }
    }
}

fn target_matches(
    targets: &[FacadeFixTarget],
    issue_code: crate::rustuse::facade::codes::FacadeIssueCode,
    mutation: ManifestMutation,
) -> bool {
    targets.is_empty()
        || targets.iter().any(|target| match target {
            FacadeFixTarget::Issue(code) => *code == issue_code,
            FacadeFixTarget::Group(group) => group_matches_mutation(*group, mutation),
        })
}

const fn group_matches_mutation(group: FacadeFixGroup, mutation: ManifestMutation) -> bool {
    matches!(
        (group, mutation),
        (FacadeFixGroup::FacadeWiring, ManifestMutation::FacadeWiring)
            | (
                FacadeFixGroup::WorkspaceShape,
                ManifestMutation::WorkspaceShape
            )
            | (
                FacadeFixGroup::WorkspaceDependencies,
                ManifestMutation::WorkspaceDependencies
            )
            | (
                FacadeFixGroup::PackageMetadata,
                ManifestMutation::PackageMetadata
            )
    )
}

fn child_crates(diagnostics: &FacadeDiagnostics) -> Result<Vec<manifest::CrateInfo>> {
    let mut child_crates = diagnostics
        .manifest
        .manifests
        .iter()
        .filter(|report| report.kind == ManifestKind::ChildPackage)
        .map(|report| {
            let dir_name = report
                .path
                .parent()
                .and_then(Path::file_name)
                .and_then(|name| name.to_str())
                .with_context(|| {
                    format!(
                        "child manifest `{}` does not have a valid UTF-8 directory name",
                        report.path.display()
                    )
                })?
                .to_owned();

            Ok(manifest::CrateInfo {
                package_name: report
                    .package_name
                    .clone()
                    .unwrap_or_else(|| dir_name.clone()),
                version: report.package_version.clone(),
                manifest_path: diagnostics.facade.root.join(&report.path),
                dir_name,
            })
        })
        .collect::<Result<Vec<_>>>()?;

    child_crates.sort_by(|left, right| {
        left.package_name
            .cmp(&right.package_name)
            .then_with(|| left.dir_name.cmp(&right.dir_name))
    });

    Ok(child_crates)
}

fn is_wiring_child(child: &manifest::CrateInfo, facade_name: &str) -> bool {
    child.dir_name != facade_name && child.package_name != facade_name
}

fn manifest_original<'a>(diagnostics: &'a FacadeDiagnostics, path: &Path) -> Result<&'a str> {
    diagnostics
        .manifest
        .manifests
        .iter()
        .find(|report| report.path == path)
        .and_then(|report| report.original.as_deref())
        .with_context(|| format!("missing captured contents for `{}`", path.display()))
}

fn child_by_path<'a>(
    root: &Path,
    child_crates: &'a [manifest::CrateInfo],
    path: &Path,
) -> Result<&'a manifest::CrateInfo> {
    child_crates
        .iter()
        .find(|child| child.manifest_path.strip_prefix(root).ok() == Some(path))
        .with_context(|| format!("missing captured child facts for `{}`", path.display()))
}

/// Builds a read-only repair plan from one canonical facade analysis.
pub(crate) fn build_plan(
    diagnostics: &FacadeDiagnostics,
    options: &FacadeFixOptions,
) -> Result<FacadeFixPlan> {
    let root = diagnostics.facade.root.clone();
    let facade_name = diagnostics.facade.name.clone();
    let selection = ManifestFixSelection::from_diagnostics(diagnostics, &options.targets)?;
    let all_child_crates = child_crates(diagnostics)?;
    let wiring_child_crates = all_child_crates
        .iter()
        .filter(|child| is_wiring_child(child, &facade_name))
        .cloned()
        .collect::<Vec<_>>();

    let mut plan = FacadeFixPlan {
        root: root.clone(),
        files_inspected: 0,
        files_unchanged: 0,
        source_issues: selection.source_issues,
        changes: Vec::new(),
    };

    if !selection.repairs.is_empty() {
        let manifest_path = Path::new("Cargo.toml");
        let original = manifest_original(diagnostics, manifest_path)?;
        plan_facade_manifest(
            &mut plan,
            &root,
            &facade_name,
            &wiring_child_crates,
            selection.repairs,
            original,
        )?;
    }

    for manifest_path in selection.child_manifest_paths {
        let child = child_by_path(&root, &all_child_crates, &manifest_path)?;
        let original = manifest_original(diagnostics, &manifest_path)?;
        plan_child_manifest(&mut plan, &root, &facade_name, child, original)?;
    }

    plan.changes
        .sort_by(|left, right| left.path.cmp(&right.path));

    Ok(plan)
}

fn plan_facade_manifest(
    plan: &mut FacadeFixPlan,
    root: &Path,
    facade_name: &str,
    child_crates: &[manifest::CrateInfo],
    repairs: FacadeManifestRepairs,
    original: &str,
) -> Result<()> {
    let manifest_path = root.join("Cargo.toml");

    plan.files_inspected += 1;

    let rendered = manifest::repair_facade_manifest(
        &manifest_path,
        original,
        facade_name,
        child_crates,
        repairs,
    )?;

    record_file_result(plan, root, &manifest_path, original, rendered)
}

fn plan_child_manifest(
    plan: &mut FacadeFixPlan,
    root: &Path,
    facade_name: &str,
    child: &manifest::CrateInfo,
    original: &str,
) -> Result<()> {
    let manifest_path = &child.manifest_path;

    plan.files_inspected += 1;

    let rendered = manifest::repair_child_manifest(manifest_path, original, facade_name, child)?;

    record_file_result(plan, root, manifest_path, original, rendered)
}

fn record_file_result(
    plan: &mut FacadeFixPlan,
    root: &Path,
    path: &Path,
    original: &str,
    rendered: String,
) -> Result<()> {
    let rendered = ensure_trailing_newline(rendered);

    if rendered == original {
        plan.files_unchanged += 1;
        return Ok(());
    }

    plan.changes.push(PlannedFileChange {
        path: relative_path(root, path)?,
        contents: rendered,
        original_contents: Some(original.to_owned()),
        created: false,
    });

    Ok(())
}

fn ensure_trailing_newline(mut contents: String) -> String {
    while contents.ends_with("\n\n") {
        contents.pop();
    }

    if !contents.ends_with('\n') {
        contents.push('\n');
    }

    contents
}

fn relative_path(root: &Path, path: &Path) -> Result<PathBuf> {
    path.strip_prefix(root)
        .map(Path::to_path_buf)
        .with_context(|| {
            format!(
                "planned path `{}` is outside facade root `{}`",
                path.display(),
                root.display()
            )
        })
}
