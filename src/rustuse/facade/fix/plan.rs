//! Select exact operations from the inspected snapshot, then plan providers
//! (workspace settings) before consumers (inherited package fields).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};

use super::manifest::{self, Inputs};
use super::model::{
    FacadeFixGroup, FacadeFixOptions, FacadeFixPlan, FacadeFixSourceIssue, FacadeFixTarget,
    PlannedFileChange, SkippedRepair,
};
use crate::rustuse::facade::diagnostics::FacadeDiagnostics;
use crate::rustuse::facade::issue::{FacadeRepairDescriptor, ManifestMutation};
use crate::rustuse::facade::manifest::ManifestKind;
use crate::rustuse::template::{TemplateKind, TemplateScope, facade_template, normalized_contents};

fn group(edit: &ManifestMutation) -> FacadeFixGroup {
    use ManifestMutation::*;
    match edit {
        Workspace | Members | DefaultMembers | Resolver | WorkspacePackage | WorkspaceField(_)
        | UnsafeCode | Clippy => FacadeFixGroup::WorkspaceShape,
        WorkspaceDependencies
        | AddDependency(_)
        | DependencyShape(_)
        | DependencyPath(_)
        | DependencyVersion(_) => FacadeFixGroup::WorkspaceDependencies,
        FacadeDependencies
        | AddFacadeDependency(_)
        | InheritDependency(_)
        | Optional(_)
        | Features
        | DefaultFeatures
        | ChildFeature(_)
        | FullFeature
        | FullMember(_) => FacadeFixGroup::FacadeWiring,
        InheritField(_) | Publish | Homepage | Documentation | Readme | DocsRs | Lints => {
            FacadeFixGroup::PackageMetadata
        },
    }
}

type ManifestEdits<'a> = BTreeMap<&'a Path, BTreeMap<ManifestMutation, usize>>;

pub(crate) fn build_plan(
    diagnostics: &FacadeDiagnostics,
    options: &FacadeFixOptions,
) -> Result<FacadeFixPlan> {
    evaluate(diagnostics, options).map(|(plan, _)| plan)
}

/// Keep the original issue index. A path and code can identify several
/// different dependencies, each with its own eligibility and skip reason.
pub(super) fn evaluate(
    diagnostics: &FacadeDiagnostics,
    options: &FacadeFixOptions,
) -> Result<(FacadeFixPlan, BTreeSet<usize>)> {
    let mut planned = BTreeSet::new();
    let mut plan = FacadeFixPlan {
        root: diagnostics.facade.root.clone(),
        files_inspected: 0,
        files_unchanged: 0,
        source_issues: Vec::new(),
        skipped: Vec::new(),
        changes: Vec::new(),
    };
    let targets = &options.targets;
    let selects = |group| targets.is_empty() || targets.contains(&FacadeFixTarget::Group(group));
    let mut manifests = ManifestEdits::new();

    for (index, issue) in diagnostics.issues.iter().enumerate() {
        let explicit = targets.contains(&FacadeFixTarget::Issue(issue.code));
        let Some(repair) = &issue.repair else {
            if explicit {
                plan.skipped.push(SkippedRepair {
                    path: issue.path.clone().unwrap_or_default(),
                    code: issue.code.as_str(),
                    reason: "manual review required".into(),
                });
            }
            continue;
        };
        match repair {
            FacadeRepairDescriptor::Manifest { path, mutation } => {
                if !explicit && !selects(group(mutation)) {
                    continue;
                }
                ensure!(
                    path == Path::new("Cargo.toml")
                        || group(mutation) == FacadeFixGroup::PackageMetadata,
                    "unexpected workspace edit for child `{}`",
                    path.display()
                );
                manifests
                    .entry(path)
                    .or_default()
                    .insert(mutation.clone(), index);
            },
            FacadeRepairDescriptor::ManagedFile { path, original } => {
                let replace = original.is_some() && targets.iter().any(|target| {
                    matches!(target, FacadeFixTarget::ReplaceManaged(file) if Path::new(file.0) == path)
                });
                if !replace && !explicit && !selects(FacadeFixGroup::ManagedFiles) {
                    continue;
                }
                plan.files_inspected += 1;
                if original.is_some() && !replace {
                    plan.files_unchanged += 1;
                    plan.skipped.push(SkippedRepair {
                        path: path.clone(),
                        code: issue.code.as_str(),
                        reason: format!(
                            "existing file preserved. To replace it, select --replace-managed {}",
                            path.display()
                        ),
                    });
                } else {
                    plan.changes
                        .push(managed_change(path, original.as_deref())?);
                    planned.insert(index);
                }
            },
        }
        plan.source_issues.push(FacadeFixSourceIssue {
            code: issue.code,
            path: issue.path.clone(),
        });
    }

    if !manifests.is_empty() {
        plan_manifests(&mut plan, diagnostics, manifests, selects, &mut planned)?;
    }
    plan.changes.sort_by(|a, b| a.path.cmp(&b.path));
    Ok((plan, planned))
}

fn plan_manifests(
    plan: &mut FacadeFixPlan,
    diagnostics: &FacadeDiagnostics,
    mut manifests: ManifestEdits<'_>,
    selects: impl Fn(FacadeFixGroup) -> bool,
    planned: &mut BTreeSet<usize>,
) -> Result<()> {
    let reports = &diagnostics.manifest.manifests;
    let root = reports
        .iter()
        .find(|report| report.path == Path::new("Cargo.toml"))
        .context("missing root manifest snapshot")?;
    let mut workspace = None;
    for report in std::iter::once(root).chain(
        reports
            .iter()
            .filter(|r| r.kind == ManifestKind::ChildPackage),
    ) {
        let is_root = report.path == root.path;
        let edits = manifests.remove(report.path.as_path());
        if !is_root && edits.is_none() {
            continue;
        }
        let original = report.original.as_deref().with_context(|| {
            format!("missing captured contents for `{}`", report.path.display())
        })?;
        let mut document = manifest::parse(original).with_context(|| {
            format!(
                "cannot edit `{}` without reformatting it",
                report.path.display()
            )
        })?;
        if let Some(edits) = edits {
            let add_members = (edits.contains_key(&ManifestMutation::Members)
                || edits.contains_key(&ManifestMutation::Workspace))
                && can_add_members(diagnostics)?;
            let inputs = Inputs {
                add_members,
                include_shape: selects(FacadeFixGroup::WorkspaceShape),
                facade: &diagnostics.facade.name,
                report,
                reports,
                workspace: workspace.as_ref(),
                has_readme: plan
                    .root
                    .join(&report.path)
                    .with_file_name("README.md")
                    .is_file(),
                include_dependencies: selects(FacadeFixGroup::WorkspaceDependencies),
            };
            for (edit, index) in edits {
                // A skipped operation must leave no partial keys behind.
                let mut candidate = document.clone();
                if let Err(reason) = inputs.apply(&mut candidate, &edit) {
                    plan.skipped.push(SkippedRepair {
                        code: diagnostics.issues[index].code.as_str(),
                        path: report.path.clone(),
                        reason: reason.to_string(),
                    });
                } else {
                    document = candidate;
                    planned.insert(index);
                }
            }
            let contents = manifest::render(&document, original)?;
            plan.files_inspected += 1;
            if contents == original {
                plan.files_unchanged += 1;
            } else {
                plan.changes.push(PlannedFileChange {
                    path: report.path.clone(),
                    contents,
                    original_contents: Some(original.to_owned()),
                    created: false,
                });
            }
        }
        if is_root {
            workspace = Some(document);
        }
    }
    ensure!(
        manifests.is_empty(),
        "repair target missing from manifest inspection"
    );
    Ok(())
}

// Cargo rejects a workspace glob with no matches or a matched directory that
// lacks a manifest. Do not turn a valid package into an unusable workspace.
fn can_add_members(diagnostics: &FacadeDiagnostics) -> Result<bool> {
    let facade = &diagnostics.facade;
    if !facade.has_child_crates() {
        return Ok(false);
    }
    for entry in std::fs::read_dir(&facade.crates_dir)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() && !entry.path().join("Cargo.toml").is_file() {
            return Ok(false);
        }
    }
    Ok(true)
}

fn managed_change(path: &Path, original: Option<&str>) -> Result<PlannedFileChange> {
    let template = facade_template(path, TemplateScope::Repair)
        .with_context(|| format!("unknown managed file `{}`", path.display()))?;
    ensure!(
        template.kind == TemplateKind::Static,
        "expected a static repair template"
    );
    let mut contents = normalized_contents(template.source);
    if original.is_some_and(|s| s.contains("\r\n")) {
        contents = contents.replace('\n', "\r\n");
    }
    Ok(PlannedFileChange {
        path: PathBuf::from(template.destination),
        contents,
        original_contents: original.map(str::to_owned),
        created: original.is_none(),
    })
}
