use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::Result;

use super::managed_files;
use crate::rustuse::adapter::github::workflows::{GitHubWorkflowReport, inspect_github_workflows};
use crate::rustuse::adapter::gitlab::{GitLabReport, inspect_gitlab};
use crate::rustuse::facade::codes::FacadeIssueCode;
use crate::rustuse::facade::discover::{FacadeInfo, discover_facade};
use crate::rustuse::facade::inspect::{FacadeRepositoryReport, inspect_facade_repository};
use crate::rustuse::facade::issue::{
    FacadeIssue, FacadeIssueSeverity, FacadeIssueSurface, FacadeRepairDescriptor,
};
use crate::rustuse::facade::layout::{CARGO_MANIFEST, CRATES_DIR, MAKEFILE};
use crate::rustuse::facade::manifest::{
    FacadeManifestReport, ManifestFileReport, ManifestIssueSeverity,
    analyze_facade_repository_manifests,
};
use crate::rustuse::facade::model::{FacadeCrateInfo, FacadeCrateKind, FacadeStatus};
use crate::rustuse::facade::non_standard::{
    NonStandardPathKind, NonStandardPathReport, NonStandardPathRule, inspect_non_standard_paths,
};
use crate::rustuse::facade::release::{ReleaseSurfaceReport, inspect_release_surface};
use crate::rustuse::template::{TemplateScope, facade_template, facade_templates};
use crate::rustuse::utils::tooling::{ToolingSurfaceReport, inspect_tooling_surface};

const FACADE_NON_STANDARD_PATHS: &[NonStandardPathRule] = &[
    NonStandardPathRule {
        path: "docs/",
        kind: NonStandardPathKind::Directory,
        recommendation: "Move facade documentation to the central docs repository.",
    },
    NonStandardPathRule {
        path: MAKEFILE,
        kind: NonStandardPathKind::File,
        recommendation: "Remove the Makefile; use Cargo commands or repository scripts instead.",
    },
];

fn is_managed_repair_path(path: &Path) -> bool {
    facade_template(path, TemplateScope::Repair).is_some()
}

#[derive(Debug)]
pub(crate) struct FacadeDiagnostics {
    // Retain the caller's path for the same link checks as a repair preview.
    pub(super) input_root: PathBuf,
    pub(crate) facade: FacadeInfo,
    pub(crate) manifest: FacadeManifestReport,
    pub(crate) repository: FacadeRepositoryReport,
    pub(crate) github_workflows: GitHubWorkflowReport,
    pub(crate) gitlab: GitLabReport,
    pub(crate) release: ReleaseSurfaceReport,
    pub(crate) tooling: ToolingSurfaceReport,
    pub(crate) non_standard_paths: NonStandardPathReport,
    pub(crate) issues: Vec<FacadeIssue>,
}

#[derive(Clone, Debug)]
pub(crate) struct FacadeChildCrateRow {
    pub(crate) kind: FacadeCrateKind,
    pub(crate) crate_name: String,
    pub(crate) manifest_path: PathBuf,
    pub(crate) readme_present: bool,
    pub(crate) lib_present: bool,
    pub(crate) prelude_present: bool,
    pub(crate) documentation_status: FacadeStatus,
    pub(crate) documentation_notes: String,
    pub(crate) manifest_status: &'static str,
    pub(crate) manifest_issue_count: usize,
}

impl FacadeDiagnostics {
    pub(crate) fn inspect(root: &Path) -> Result<Self> {
        let facade = discover_facade(root)?;
        let manifest = analyze_facade_repository_manifests(&facade);
        let repository = inspect_facade_repository(&facade);
        let github_workflows = inspect_github_workflows(&facade.root);
        let gitlab = inspect_gitlab(&facade.root);
        let release = inspect_release_surface(&facade.root);
        let tooling = inspect_tooling_surface(&facade.root);
        let non_standard_paths =
            inspect_non_standard_paths(&facade.root, FACADE_NON_STANDARD_PATHS);

        let mut diagnostics = Self {
            input_root: root.to_path_buf(),
            facade,
            manifest,
            repository,
            github_workflows,
            gitlab,
            release,
            tooling,
            non_standard_paths,
            issues: Vec::new(),
        };

        diagnostics.collect_issues()?;

        Ok(diagnostics)
    }

    pub(crate) fn status(&self) -> &'static str {
        self.facade_status().as_str()
    }

    pub(crate) fn facade_status(&self) -> FacadeStatus {
        self.facade
            .facade_status(self.manifest.standalone)
            .combine(FacadeStatus::from_error_warning_counts(
                self.error_count(),
                self.warning_count(),
            ))
    }

    pub(crate) fn error_count(&self) -> usize {
        self.issues
            .iter()
            .filter(|issue| issue.severity == FacadeIssueSeverity::Error)
            .count()
    }

    pub(crate) fn warning_count(&self) -> usize {
        self.issues
            .iter()
            .filter(|issue| issue.severity == FacadeIssueSeverity::Warning)
            .count()
    }

    pub(crate) fn child_crate_rows(&self) -> Vec<FacadeChildCrateRow> {
        self.facade
            .crate_manifest_paths
            .iter()
            .map(|manifest_path| {
                let crate_info = FacadeCrateInfo::from_manifest(&self.facade, manifest_path);

                let relative_manifest_path = self
                    .facade
                    .relative_path(&crate_info.manifest_path)
                    .to_path_buf();

                let manifest_report = self
                    .manifest
                    .manifests
                    .iter()
                    .find(|manifest| manifest.path == relative_manifest_path);

                FacadeChildCrateRow {
                    kind: crate_info.kind,
                    crate_name: manifest_report
                        .and_then(|r| r.package_name.clone())
                        .unwrap_or(crate_info.name.clone()),
                    manifest_path: relative_manifest_path,
                    readme_present: crate_info.readme_present(),
                    lib_present: crate_info.lib_present(),
                    prelude_present: crate_info.prelude_present(),
                    documentation_status: crate_info.documentation_status(),
                    documentation_notes: crate_info.documentation_notes(),
                    manifest_status: manifest_report.map_or("unknown", ManifestFileReport::status),
                    manifest_issue_count: manifest_report
                        .map_or(0, ManifestFileReport::issue_count),
                }
            })
            .collect()
    }

    fn collect_managed_file_issues(&mut self) -> Result<()> {
        let issues = managed_files::inspect_managed_files(&self.facade.root)?;

        for issue in issues {
            self.push_issue(issue);
        }

        Ok(())
    }

    fn collect_issues(&mut self) -> Result<()> {
        self.collect_facade_shape_issues();
        self.collect_repository_surface_issues();
        self.collect_manifest_issues();
        self.collect_crate_documentation_issues();
        self.collect_managed_file_issues()?;
        self.collect_tooling_issues();
        self.collect_ci_cd_issues();
        self.collect_release_issues();
        self.collect_non_standard_path_issues();

        Ok(())
    }

    fn collect_facade_shape_issues(&mut self) {
        if !self.facade.has_git() {
            self.push_warning(
                FacadeIssueCode::MissingGitRepository,
                Some(self.facade.root.join(".git")),
                "Initialize or restore the facade `.git` repository.",
                None,
            );
        }

        if self.manifest.standalone {
            return;
        }

        if !self.facade.has_crates_dir() {
            self.push_warning(
                FacadeIssueCode::MissingCratesDirectory,
                Some(self.facade.root.join("crates")),
                "Add the facade `crates/` directory.",
                None,
            );
        }

        if self.facade.has_crates_dir() && !self.facade.has_child_crates() {
            self.push_warning(
                FacadeIssueCode::MissingChildCrates,
                Some(self.facade.root.join("crates")),
                "Add child crates under `crates/`, each with its own `Cargo.toml`.",
                None,
            );
        }
    }

    fn collect_repository_surface_issues(&mut self) {
        let specialized_paths = self.specialized_surface_paths();

        let missing_files = self
            .repository
            .missing_required_files()
            .into_iter()
            .filter(|check| !specialized_paths.contains(Path::new(check.path)))
            .map(|check| {
                (
                    self.facade.root.join(check.path),
                    format!(
                        "Restore missing required standard file `{}` ({})",
                        check.path, check.label
                    ),
                )
            })
            .collect::<Vec<_>>();

        for (path, message) in missing_files {
            self.push_warning(
                FacadeIssueCode::MissingRequiredFile,
                Some(path),
                message,
                None,
            );
        }

        let missing_directories = self
            .repository
            .missing_required_directories()
            .into_iter()
            .filter(|check| !specialized_paths.contains(Path::new(check.path)))
            .map(|check| {
                (
                    self.facade.root.join(check.path),
                    format!(
                        "Restore missing required standard directory `{}` ({})",
                        check.path, check.label
                    ),
                )
            })
            .collect::<Vec<_>>();

        for (path, message) in missing_directories {
            self.push_warning(
                FacadeIssueCode::MissingRequiredDirectory,
                Some(path),
                message,
                None,
            );
        }
    }

    fn specialized_surface_paths(&self) -> BTreeSet<PathBuf> {
        self.tooling
            .surface
            .iter()
            .map(|check| PathBuf::from(check.path.as_str()))
            .chain([PathBuf::from(CARGO_MANIFEST), PathBuf::from(CRATES_DIR)])
            .chain(
                self.release
                    .surface
                    .iter()
                    .map(|check| PathBuf::from(check.path.as_str())),
            )
            .chain(
                self.release
                    .ci_surface
                    .iter()
                    .map(|check| PathBuf::from(check.path.as_str())),
            )
            .chain(
                self.github_workflows
                    .required_surface
                    .iter()
                    .chain(self.github_workflows.required_workflows.iter())
                    .map(|check| PathBuf::from(check.path.as_str())),
            )
            .chain(
                facade_templates(TemplateScope::Repair)
                    .map(|template| PathBuf::from(template.destination)),
            )
            .collect()
    }

    fn collect_manifest_issues(&mut self) {
        let manifest_issues = self
            .manifest
            .manifests
            .iter()
            .flat_map(|manifest| {
                manifest.issues.iter().map(|issue| {
                    let repair = issue.repair.clone().map(|mutation| {
                        FacadeRepairDescriptor::manifest(manifest.path.clone(), mutation)
                    });

                    (
                        manifest.path.clone(),
                        facade_severity(issue.severity),
                        issue.code,
                        issue.message.clone(),
                        repair,
                    )
                })
            })
            .collect::<Vec<_>>();

        for (path, severity, code, message, repair) in manifest_issues {
            let issue = FacadeIssue::new(severity, code, Some(path), message)
                .with_surface(FacadeIssueSurface::Manifest);

            self.push_issue_with_repair(issue, repair);
        }
    }

    fn collect_crate_documentation_issues(&mut self) {
        let documentation_issues = self
            .manifest
            .manifests
            .iter()
            .filter(|report| report.has_package)
            .flat_map(|report| {
                let path = self.facade.root.join(&report.path);
                let crate_info = FacadeCrateInfo::from_manifest(&self.facade, &path);
                let name = report.package_name.as_deref().unwrap_or(&crate_info.name);

                let mut issues = Vec::new();

                // The repository surface already owns the root README.
                if crate_info.kind == FacadeCrateKind::Child && !crate_info.readme_present() {
                    issues.push((
                        FacadeIssueCode::MissingPackageReadmeFile,
                        crate_info.readme_path.clone(),
                        format!("Add `README.md` for crate `{name}`."),
                        None,
                    ));
                }

                if !crate_info.lib_present() {
                    issues.push((
                        FacadeIssueCode::MissingCrateLib,
                        crate_info.lib_path.clone(),
                        format!("Add `src/lib.rs` for crate `{name}`."),
                        None,
                    ));
                }

                if crate_info.requires_prelude() && !crate_info.prelude_present() {
                    issues.push((
                        FacadeIssueCode::MissingFacadePrelude,
                        crate_info.prelude_path,
                        "Add facade `src/prelude.rs`.".to_owned(),
                        None,
                    ));
                }

                issues
            })
            .collect::<Vec<_>>();

        for (code, path, message, fix) in documentation_issues {
            self.push_warning(code, Some(path), message, fix);
        }
    }

    fn collect_tooling_issues(&mut self) {
        let missing = self
            .tooling
            .surface
            .iter()
            .filter(|check| !check.present)
            .filter(|check| !is_managed_repair_path(Path::new(check.path.as_str())))
            .map(|check| {
                (
                    self.facade.root.join(check.path.as_str()),
                    format!("Restore missing tooling surface `{}`.", check.path),
                )
            })
            .collect::<Vec<_>>();

        for (path, message) in missing {
            self.push_warning(
                FacadeIssueCode::MissingToolingSurface,
                Some(path),
                message,
                None,
            );
        }
    }

    fn collect_ci_cd_issues(&mut self) {
        let missing_github_paths = self
            .github_workflows
            .missing_required_paths()
            .into_iter()
            .map(|path| {
                (
                    self.facade.root.join(path),
                    format!("Restore missing required GitHub CI/CD file `{path}`."),
                )
            })
            .collect::<Vec<_>>();

        for (path, message) in missing_github_paths {
            self.push_warning(
                FacadeIssueCode::MissingGithubCiCdSurface,
                Some(path),
                message,
                None,
            );
        }
    }

    fn collect_release_issues(&mut self) {
        let missing_release_surface = self
            .release
            .surface
            .iter()
            .filter(|check| !check.present)
            .map(|check| {
                (
                    self.facade.root.join(check.path.as_str()),
                    format!("Restore missing release surface file `{}`.", check.path),
                )
            })
            .collect::<Vec<_>>();

        for (path, message) in missing_release_surface {
            self.push_warning(
                FacadeIssueCode::MissingReleaseSurface,
                Some(path),
                message,
                None,
            );
        }

        let missing_release_ci_surface = self
            .release
            .ci_surface
            .iter()
            .filter(|check| {
                !check.present
                    && !self
                        .release
                        .surface
                        .iter()
                        .any(|item| item.path == check.path)
            })
            .map(|check| {
                (
                    self.facade.root.join(check.path.as_str()),
                    format!(
                        "Restore missing release CI/CD surface file `{}`.",
                        check.path
                    ),
                )
            })
            .collect::<Vec<_>>();

        for (path, message) in missing_release_ci_surface {
            self.push_warning(
                FacadeIssueCode::MissingReleaseCiSurface,
                Some(path),
                message,
                None,
            );
        }
    }

    fn collect_non_standard_path_issues(&mut self) {
        let present_non_standard_paths = self
            .non_standard_paths
            .present_checks()
            .into_iter()
            .map(|check| {
                (
                    self.facade.root.join(check.path),
                    check.recommendation.to_owned(),
                )
            })
            .collect::<Vec<_>>();

        for (path, message) in present_non_standard_paths {
            self.push_warning(FacadeIssueCode::NonStandardPath, Some(path), message, None);
        }
    }

    fn push_warning(
        &mut self,
        code: FacadeIssueCode,
        path: Option<PathBuf>,
        message: impl Into<String>,
        repair: Option<FacadeRepairDescriptor>,
    ) {
        let issue = FacadeIssue::warning(code, path, message);
        self.push_issue_with_repair(issue, repair);
    }

    fn push_issue_with_repair(
        &mut self,
        issue: FacadeIssue,
        repair: Option<FacadeRepairDescriptor>,
    ) {
        let issue = match repair {
            Some(repair) => issue.with_repair(repair),
            None => issue,
        };

        self.push_issue(issue);
    }

    fn push_issue(&mut self, mut issue: FacadeIssue) {
        if let Some(path) = issue.path.take() {
            issue.path = Some(self.relative_issue_path(path));
        }

        self.issues.push(issue);
    }

    fn relative_issue_path(&self, path: PathBuf) -> PathBuf {
        if !path.is_absolute() {
            return path;
        }

        path.strip_prefix(&self.facade.root)
            .unwrap_or(&path)
            .to_path_buf()
    }
}

const fn facade_severity(severity: ManifestIssueSeverity) -> FacadeIssueSeverity {
    match severity {
        ManifestIssueSeverity::Error => FacadeIssueSeverity::Error,
        ManifestIssueSeverity::Warning => FacadeIssueSeverity::Warning,
    }
}
