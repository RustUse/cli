//! Cargo manifest analysis for one RustUse facade repository.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use super::model::FacadeInfo;

use crate::rustuse::adapter::crates_io::category_slugs::{
    MAX_CRATES_IO_CATEGORIES, is_valid_category_slug,
};

use crate::rustuse::adapter::cargo::manifest::{
    has_string_or_workspace_true, read_manifest_with_diagnostics,
    workspace_true as is_workspace_true,
};
use crate::rustuse::facade::codes::FacadeIssueCode;
use crate::rustuse::facade::issue::ManifestMutation;

const EXPECTED_WORKSPACE_MEMBERS: &[&str] = &["crates/*"];
const EXPECTED_WORKSPACE_DEFAULT_MEMBERS: &[&str] = &["."];
const RUSTUSE_GITHUB_ORG: &str = "https://github.com/RustUse";

const REQUIRED_WORKSPACE_PACKAGE_FIELDS: &[&str] = &[
    "authors",
    "edition",
    "license",
    "repository",
    "rust-version",
];

const EXPECTED_WORKSPACE_INHERITED_PACKAGE_FIELDS: &[&str] =
    &["edition", "license", "repository", "rust-version"];

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct FacadeManifestReport {
    pub(crate) facade_name: String,
    pub(crate) standalone: bool,
    pub(crate) manifests: Vec<ManifestFileReport>,
}

impl FacadeManifestReport {
    pub(crate) fn manifest_count(&self) -> usize {
        self.manifests.iter().filter(|m| m.present).count()
    }

    /// A legacy nested facade is still inspected, but isn't a focused child.
    pub(crate) fn child_crate_count(&self) -> usize {
        self.manifests
            .iter()
            .filter(|m| m.is_child_of(&self.facade_name))
            .count()
    }

    pub(crate) fn issue_count(&self) -> usize {
        self.manifests
            .iter()
            .map(ManifestFileReport::issue_count)
            .sum()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ManifestFileReport {
    pub(crate) path: PathBuf,
    pub(crate) kind: ManifestKind,
    pub(crate) present: bool,
    pub(crate) has_package: bool,
    pub(crate) original: Option<String>,
    pub(crate) package_name: Option<String>,
    pub(crate) package_version: Option<String>,
    pub(crate) issues: Vec<ManifestIssue>,
}

impl ManifestFileReport {
    fn is_child_of(&self, facade: &str) -> bool {
        self.kind == ManifestKind::ChildPackage
            && self.present
            && self
                .package_name
                .as_deref()
                .is_some_and(|name| !name.trim().is_empty() && name != facade)
            && self.directory_name() != Some(facade)
    }

    fn directory_name(&self) -> Option<&str> {
        self.path.parent()?.file_name()?.to_str()
    }

    pub(crate) fn status(&self) -> &'static str {
        if self.error_count() > 0 {
            "error"
        } else if self.warning_count() > 0 {
            "warning"
        } else {
            "ok"
        }
    }

    pub(crate) fn issue_count(&self) -> usize {
        self.issues.len()
    }

    pub(crate) fn error_count(&self) -> usize {
        self.issues
            .iter()
            .filter(|issue| issue.severity == ManifestIssueSeverity::Error)
            .count()
    }

    pub(crate) fn warning_count(&self) -> usize {
        self.issues
            .iter()
            .filter(|issue| issue.severity == ManifestIssueSeverity::Warning)
            .count()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ManifestKind {
    WorkspaceRoot,
    FacadePackage,
    ChildPackage,
}

impl ManifestKind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::WorkspaceRoot => "workspace-root",
            Self::FacadePackage => "facade-package",
            Self::ChildPackage => "child-package",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ManifestIssue {
    pub(crate) severity: ManifestIssueSeverity,
    pub(crate) code: FacadeIssueCode,
    pub(crate) message: String,
    pub(crate) repair: Option<ManifestMutation>,
}

impl ManifestIssue {
    pub(crate) fn error(code: FacadeIssueCode, message: impl Into<String>) -> Self {
        Self {
            severity: ManifestIssueSeverity::Error,
            code,
            message: message.into(),
            repair: manifest_issue_mutation(code),
        }
    }

    pub(crate) fn warning(code: FacadeIssueCode, message: impl Into<String>) -> Self {
        Self {
            severity: ManifestIssueSeverity::Warning,
            code,
            message: message.into(),
            repair: manifest_issue_mutation(code),
        }
    }

    fn with_repair(mut self, mutation: ManifestMutation) -> Self {
        self.repair = Some(mutation);
        self
    }
}

// Only unambiguous, fixed-key edits belong here. Validators attach dynamic
// keys directly. Findings without a safe repair remain visible for review.
const fn manifest_issue_mutation(code: FacadeIssueCode) -> Option<ManifestMutation> {
    use FacadeIssueCode as Code;
    use ManifestMutation as Edit;
    Some(match code {
        Code::MissingWorkspace => Edit::Workspace,
        Code::MissingStandardWorkspaceMember | Code::MissingWorkspaceMembers => Edit::Members,
        Code::MissingWorkspaceDefaultMembers => Edit::DefaultMembers,
        Code::MissingWorkspaceResolver | Code::InvalidWorkspaceResolver => Edit::Resolver,
        Code::MissingWorkspacePackage => Edit::WorkspacePackage,
        Code::MissingWorkspaceUnsafeCodePolicy | Code::InvalidWorkspaceUnsafeCodePolicy => {
            Edit::UnsafeCode
        },
        Code::MissingWorkspaceClippyLints => Edit::Clippy,
        Code::MissingWorkspaceDependencies => Edit::WorkspaceDependencies,
        Code::MissingFacadeDependencies => Edit::FacadeDependencies,
        Code::MissingFacadeFeatures => Edit::Features,
        Code::MissingFacadeDefaultFeatures => Edit::DefaultFeatures,
        Code::MissingFacadeFullFeature => Edit::FullFeature,
        Code::MissingPackagePublish => Edit::Publish,
        Code::MissingPackageCategories => Edit::InheritField("categories"),
        Code::InvalidPackageHomepage => Edit::Homepage,
        Code::InvalidPackageDocumentation => Edit::Documentation,
        Code::MissingPackageReadmeFile => Edit::Readme,
        Code::MissingDocsRsAllFeatures | Code::InvalidDocsRsAllFeatures => Edit::DocsRs,
        Code::MissingLintsWorkspace | Code::InvalidLintsWorkspace => Edit::Lints,
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ManifestIssueSeverity {
    Error,
    Warning,
}

/// Read each discovered manifest once. The inventory, validators and repair
/// planner all use the same package identities and source bytes.
pub(crate) fn analyze_facade_repository_manifests(facade: &FacadeInfo) -> FacadeManifestReport {
    let (mut root, value) = inspect_manifest(
        facade,
        &facade.manifest_path,
        ManifestKind::WorkspaceRoot,
        None,
    );
    let workspace_version = value.as_ref().and_then(workspace_package_version);
    let children = facade
        .crate_manifest_paths
        .iter()
        .map(|path| inspect_manifest(facade, path, ManifestKind::ChildPackage, workspace_version))
        .collect::<Vec<_>>();
    let mut crate_infos = BTreeMap::new();
    let mut ambiguous = BTreeSet::new();
    for (child, _) in &children {
        if child.is_child_of(&facade.name)
            && let (Some(name), Some(dir_name)) = (&child.package_name, child.directory_name())
        {
            let info = CrateManifestInfo {
                dir_name: dir_name.to_owned(),
                version: child.package_version.clone(),
            };
            if crate_infos.insert(name.clone(), info).is_some() {
                ambiguous.insert(name.clone());
            }
        }
    }
    // Do not recommend wiring one arbitrary directory for a duplicate package.
    for name in &ambiguous {
        crate_infos.remove(name);
    }
    let names = crate_infos.keys().cloned().collect();
    let standalone = root.package_name.as_deref() == Some(facade.name.as_str())
        && facade.name.starts_with("use-")
        && value
            .as_ref()
            .and_then(|m| m.get("workspace"))
            .and_then(|w| w.get("members"))
            .and_then(toml::Value::as_array)
            .is_some_and(Vec::is_empty)
        && facade.has_no_child_entries();
    let mut categories = None;
    if let Some(manifest) = &value {
        categories =
            analyze_workspace_table(manifest, standalone, &facade.name, &crate_infos, &mut root);
        if let Some(dependencies) = manifest
            .get("workspace")
            .and_then(|w| w.get("dependencies"))
            .and_then(toml::Value::as_table)
        {
            validate_orphan_workspace_dependency_paths(
                dependencies,
                &crate_infos,
                facade,
                &mut root,
            );
        }
        analyze_package_table(
            manifest,
            &facade.manifest_path,
            ManifestKind::FacadePackage,
            &facade.name,
            &names,
            categories.as_deref(),
            &mut root,
        );
    }
    let mut manifests = vec![root];
    for (mut child, value) in children {
        if let Some(name) = &child.package_name
            && ambiguous.contains(name)
        {
            child.issues.push(ManifestIssue::error(
                FacadeIssueCode::InvalidManifest,
                format!("multiple child manifests declare package `{name}`"),
            ));
        }
        if let Some(manifest) = value {
            let path = child.path.clone();
            analyze_package_table(
                &manifest,
                &path,
                ManifestKind::ChildPackage,
                &facade.name,
                &names,
                categories.as_deref(),
                &mut child,
            );
        }
        manifests.push(child);
    }
    FacadeManifestReport {
        facade_name: facade.name.clone(),
        standalone,
        manifests,
    }
}

fn workspace_package_version(manifest: &toml::Value) -> Option<&str> {
    manifest
        .get("workspace")?
        .get("package")?
        .get("version")?
        .as_str()
}

fn inspect_manifest(
    facade: &FacadeInfo,
    path: &Path,
    kind: ManifestKind,
    workspace_version: Option<&str>,
) -> (ManifestFileReport, Option<toml::Value>) {
    let mut report = ManifestFileReport {
        path: facade.relative_path(path).to_owned(),
        kind,
        present: path.is_file(),
        has_package: false,
        original: None,
        package_name: None,
        package_version: None,
        issues: Vec::new(),
    };
    if kind == ManifestKind::WorkspaceRoot && !report.present {
        report.issues.push(ManifestIssue::error(
            FacadeIssueCode::MissingRootManifest,
            "add the facade root `Cargo.toml`",
        ));
        return (report, None);
    }
    let value = read_manifest(path, &mut report);
    if let Some(manifest) = &value
        && let Some(package) = manifest.get("package").and_then(toml::Value::as_table)
    {
        report.has_package = true;
        report.package_name = package
            .get("name")
            .and_then(toml::Value::as_str)
            .map(str::to_owned);
        let version = package.get("version");
        let inherited = if kind == ManifestKind::WorkspaceRoot {
            workspace_package_version(manifest)
        } else {
            workspace_version
        };
        report.package_version = if version.is_some_and(is_workspace_true) {
            inherited
        } else {
            version.and_then(toml::Value::as_str)
        }
        .filter(|v| !v.trim().is_empty())
        .map(str::to_owned);
    }
    (report, value)
}

fn analyze_workspace_table(
    manifest: &toml::Value,
    standalone: bool,
    facade_name: &str,
    crate_infos: &BTreeMap<String, CrateManifestInfo>,
    report: &mut ManifestFileReport,
) -> Option<Vec<String>> {
    let Some(workspace) = manifest.get("workspace").and_then(toml::Value::as_table) else {
        report.issues.push(ManifestIssue::error(
            FacadeIssueCode::MissingWorkspace,
            "workspace root manifest is missing [workspace]",
        ));
        return None;
    };

    match workspace.get("resolver") {
        Some(resolver) if resolver.as_str() == Some("3") => {},
        Some(resolver) => report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::InvalidWorkspaceResolver,
            format!("expected [workspace].resolver = \"3\", found `{resolver}`"),
        )),
        None => report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::MissingWorkspaceResolver,
            "missing [workspace].resolver",
        )),
    }

    match workspace.get("members") {
        Some(value) if value.as_array().is_some() => {},
        Some(value) => {
            let mut issue = ManifestIssue::warning(
                FacadeIssueCode::InvalidWorkspaceMembers,
                "expected [workspace].members to be an array",
            );
            if value.as_str() == Some("crates/*") {
                issue = issue.with_repair(ManifestMutation::Members);
            }
            report.issues.push(issue);
        },
        None => report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::MissingWorkspaceMembers,
            "missing [workspace].members",
        )),
    }

    if !standalone {
        validate_workspace_members(workspace, report);
    }

    if manifest
        .get("package")
        .and_then(toml::Value::as_table)
        .is_some()
    {
        validate_workspace_default_members(workspace, report);
    }

    if !standalone || workspace.contains_key("dependencies") {
        validate_workspace_dependencies(workspace, crate_infos, report);
    }
    validate_workspace_lints(workspace, report);

    let Some(workspace_package) = workspace.get("package").and_then(toml::Value::as_table) else {
        report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::MissingWorkspacePackage,
            "missing [workspace.package]",
        ));
        return None;
    };

    validate_workspace_repository(workspace_package, facade_name, report);

    for field in REQUIRED_WORKSPACE_PACKAGE_FIELDS {
        if !workspace_package.contains_key(*field) {
            report.issues.push(
                ManifestIssue::warning(
                    FacadeIssueCode::MissingWorkspacePackageField,
                    format!("missing [workspace.package].{field}"),
                )
                .with_repair(ManifestMutation::WorkspaceField(field)),
            );
        }
    }

    let Some(categories_value) = workspace_package.get("categories") else {
        report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::MissingWorkspaceCategories,
            "missing [workspace.package].categories",
        ));
        return None;
    };

    let categories =
        collect_category_strings(categories_value, "[workspace.package].categories", report);

    if let Some(categories) = categories.as_ref() {
        validate_categories(categories, "[workspace.package].categories", report);
    }

    categories
}

fn analyze_package_table(
    manifest: &toml::Value,
    manifest_path: &Path,
    kind: ManifestKind,
    facade_name: &str,
    child_crate_names: &BTreeSet<String>,
    workspace_categories: Option<&[String]>,
    report: &mut ManifestFileReport,
) {
    let Some(package) = manifest.get("package").and_then(toml::Value::as_table) else {
        report.issues.push(ManifestIssue::error(
            FacadeIssueCode::MissingPackage,
            "crate manifest is missing [package]",
        ));
        return;
    };

    validate_facade_child_name_collision(manifest_path, package, kind, facade_name, report);

    validate_package_name(package, kind, facade_name, report);
    validate_package_version(package, report);
    validate_package_publish(package, report);
    validate_package_homepage_and_documentation(package, report);
    validate_package_readme(package, report);
    validate_workspace_inherited_package_fields(manifest, package, report);
    validate_docs_rs_configuration(manifest, report);
    if kind == ManifestKind::ChildPackage {
        validate_package_directory_name(manifest_path, package, report);
    }
    analyze_package_categories(package, workspace_categories, report);

    if kind == ManifestKind::FacadePackage {
        validate_facade_dependency_and_feature_wiring(manifest, child_crate_names, report);
    }
}

fn validate_facade_child_name_collision(
    manifest_path: &Path,
    package: &toml::Table,
    kind: ManifestKind,
    facade_name: &str,
    report: &mut ManifestFileReport,
) {
    if kind != ManifestKind::ChildPackage {
        return;
    }

    let directory_name = manifest_path
        .parent()
        .and_then(Path::file_name)
        .and_then(|name| name.to_str());
    let package_name = package.get("name").and_then(toml::Value::as_str);

    if directory_name != Some(facade_name) && package_name != Some(facade_name) {
        return;
    }

    if package_name != Some(facade_name) {
        report.issues.push(ManifestIssue::error(
            FacadeIssueCode::FacadeChildNameCollision,
            format!("Child directory `crates/{facade_name}` is reserved for the facade name. Rename the directory to match its child package."),
        ));
        return;
    }
    report.issues.push(ManifestIssue::error(
        FacadeIssueCode::FacadeChildNameCollision,
        format!(
            "Child crate `{facade_name}` has the same name as the facade. Move the facade package to the repository root and remove the same-named child package."
        ),
    ));
}

fn validate_docs_rs_configuration(manifest: &toml::Value, report: &mut ManifestFileReport) {
    let docs_rs = manifest
        .get("package")
        .and_then(|package| package.get("metadata"))
        .and_then(|metadata| metadata.get("docs"))
        .and_then(|docs| docs.get("rs"))
        .and_then(toml::Value::as_table);

    let Some(docs_rs) = docs_rs else {
        report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::MissingDocsRsAllFeatures,
            "missing [package.metadata.docs.rs].all-features = true",
        ));
        return;
    };

    match docs_rs.get("all-features") {
        Some(value) if value.as_bool() == Some(true) => {},
        Some(_) => report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::InvalidDocsRsAllFeatures,
            "expected [package.metadata.docs.rs].all-features = true",
        )),
        None => report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::MissingDocsRsAllFeatures,
            "missing [package.metadata.docs.rs].all-features = true",
        )),
    }
}

fn validate_package_directory_name(
    manifest_path: &Path,
    package: &toml::Table,
    report: &mut ManifestFileReport,
) {
    let Some(package_name) = package.get("name").and_then(toml::Value::as_str) else {
        return;
    };
    let Some(expected_name) = manifest_path
        .parent()
        .and_then(Path::file_name)
        .and_then(|name| name.to_str())
    else {
        return;
    };

    if package_name != expected_name {
        report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::PackageNameDirectoryMismatch,
            format!(
                "package name `{package_name}` does not match its expected directory name `{expected_name}`"
            ),
        ));
    }
}

fn validate_package_name(
    package: &toml::Table,
    kind: ManifestKind,
    facade_name: &str,
    report: &mut ManifestFileReport,
) {
    let Some(name) = package
        .get("name")
        .and_then(toml::Value::as_str)
        .filter(|n| !n.trim().is_empty())
    else {
        report.issues.push(ManifestIssue::error(
            FacadeIssueCode::InvalidPackageName,
            "expected [package].name to be a non-empty string",
        ));
        return;
    };

    match kind {
        ManifestKind::WorkspaceRoot => {},
        ManifestKind::FacadePackage => {
            if name != facade_name {
                report.issues.push(ManifestIssue::warning(
                    FacadeIssueCode::InvalidFacadePackageName,
                    format!("expected facade package name `{facade_name}`, found `{name}`"),
                ));
            }
        },
        ManifestKind::ChildPackage => {
            if !name.starts_with("use-") {
                report.issues.push(ManifestIssue::warning(
                    FacadeIssueCode::InvalidChildPackageName,
                    format!("expected child package name to start with `use-`, found `{name}`"),
                ));
            }
        },
    }
}

fn validate_package_version(package: &toml::Table, report: &mut ManifestFileReport) {
    if !package.contains_key("version") {
        report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::MissingPackageField,
            "missing [package].version",
        ));
    } else if !has_string_or_workspace_true(package, "version") || report.package_version.is_none()
    {
        report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::InvalidPackageVersion,
            "expected a non-empty [package].version or a resolvable version.workspace = true",
        ));
    }
}

fn validate_package_publish(package: &toml::Table, report: &mut ManifestFileReport) {
    match package.get("publish") {
        Some(toml::Value::Boolean(true)) => {},
        Some(_) => report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::InvalidPackagePublish,
            "expected [package].publish = true for publishable RustUse crates",
        )),
        None => report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::MissingPackagePublish,
            "missing [package].publish",
        )),
    }
}

fn validate_package_homepage_and_documentation(
    package: &toml::Table,
    report: &mut ManifestFileReport,
) {
    if !has_string_or_workspace_true(package, "homepage") {
        report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::InvalidPackageHomepage,
            "expected [package].homepage to be a string or use homepage.workspace = true",
        ));
    }

    if !has_string_or_workspace_true(package, "documentation") {
        report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::InvalidPackageDocumentation,
            "expected [package].documentation to be a string or use documentation.workspace = true",
        ));
    }
}

fn validate_package_readme(package: &toml::Table, report: &mut ManifestFileReport) {
    if !has_string_or_workspace_true(package, "readme") {
        report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::MissingPackageReadmeFile,
            "expected [package].readme to be set or inherited from workspace",
        ));
    }
}

fn validate_lints_workspace(manifest: &toml::Value, report: &mut ManifestFileReport) {
    let Some(lints) = manifest.get("lints") else {
        report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::MissingLintsWorkspace,
            "missing `[lints] workspace = true`",
        ));
        return;
    };

    let Some(lints) = lints.as_table() else {
        report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::InvalidLintsWorkspace,
            "expected `[lints]` to be a table with `workspace = true`",
        ));
        return;
    };

    match lints.get("workspace") {
        Some(value) if value.as_bool() == Some(true) => {},
        Some(_) => report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::InvalidLintsWorkspace,
            "expected `[lints] workspace = true`",
        )),
        None => report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::MissingLintsWorkspace,
            "missing `[lints] workspace = true`",
        )),
    }
}

fn validate_workspace_inherited_package_fields(
    manifest: &toml::Value,
    package: &toml::Table,
    report: &mut ManifestFileReport,
) {
    for field in EXPECTED_WORKSPACE_INHERITED_PACKAGE_FIELDS {
        check_workspace_inherited_package_field(package, field, report);
    }

    validate_lints_workspace(manifest, report);
}

fn analyze_package_categories(
    package: &toml::Table,
    workspace_categories: Option<&[String]>,
    report: &mut ManifestFileReport,
) {
    let Some(categories_value) = package.get("categories") else {
        report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::MissingPackageCategories,
            "missing [package].categories or categories.workspace = true",
        ));
        return;
    };

    if is_workspace_true(categories_value) {
        if workspace_categories.is_none() {
            report.issues.push(ManifestIssue::error(
                FacadeIssueCode::MissingInheritedCategories,
                "package uses categories.workspace = true, but [workspace.package].categories is missing",
            ));
        }

        return;
    }

    let Some(categories) =
        collect_category_strings(categories_value, "[package].categories", report)
    else {
        return;
    };

    validate_categories(&categories, "[package].categories", report);
}

fn check_workspace_inherited_package_field(
    package: &toml::Table,
    field: &'static str,
    report: &mut ManifestFileReport,
) {
    let Some(value) = package.get(field) else {
        report.issues.push(
            ManifestIssue::warning(
                FacadeIssueCode::MissingPackageInheritedField,
                format!("missing [package].{field}.workspace = true"),
            )
            .with_repair(ManifestMutation::InheritField(field)),
        );
        return;
    };

    if is_workspace_true(value) {
        return;
    }

    report.issues.push(
        ManifestIssue::warning(
            FacadeIssueCode::PackageFieldNotInherited,
            format!("expected [package].{field}.workspace = true"),
        )
        .with_repair(ManifestMutation::InheritField(field)),
    );
}

fn collect_category_strings(
    value: &toml::Value,
    field_name: &'static str,
    report: &mut ManifestFileReport,
) -> Option<Vec<String>> {
    let Some(array) = value.as_array() else {
        report.issues.push(ManifestIssue::error(
            FacadeIssueCode::InvalidCategoriesShape,
            format!("expected {field_name} to be an array of strings"),
        ));
        return None;
    };

    let mut categories = Vec::new();

    for (index, item) in array.iter().enumerate() {
        let Some(category) = item.as_str() else {
            report.issues.push(ManifestIssue::error(
                FacadeIssueCode::InvalidCategoryValue,
                format!("expected {field_name}[{index}] to be a string"),
            ));
            continue;
        };

        categories.push(category.to_owned());
    }

    Some(categories)
}

fn validate_categories(
    categories: &[String],
    field_name: &'static str,
    report: &mut ManifestFileReport,
) {
    if categories.len() > MAX_CRATES_IO_CATEGORIES {
        report.issues.push(ManifestIssue::error(
            FacadeIssueCode::TooManyCategories,
            format!(
                "{field_name} has {} categories; crates.io allows at most {}",
                categories.len(),
                MAX_CRATES_IO_CATEGORIES
            ),
        ));
    }

    let mut seen = BTreeSet::new();

    for category in categories {
        if !seen.insert(category.as_str()) {
            report.issues.push(ManifestIssue::warning(
                FacadeIssueCode::DuplicateCategory,
                format!("{field_name} contains duplicate category `{category}`"),
            ));
        }

        if !is_valid_category_slug(category) {
            report.issues.push(ManifestIssue::error(
                FacadeIssueCode::InvalidCategorySlug,
                format!("`{category}` is not a valid crates.io category slug"),
            ));
        }
    }
}

fn validate_workspace_members(workspace: &toml::Table, report: &mut ManifestFileReport) {
    let Some(members) = workspace.get("members").and_then(toml::Value::as_array) else {
        return;
    };

    let entries = members.len();
    let members = members
        .iter()
        .filter_map(toml::Value::as_str)
        .collect::<BTreeSet<_>>();

    for expected in EXPECTED_WORKSPACE_MEMBERS {
        if !members.contains(expected) {
            report.issues.push(ManifestIssue::warning(
                FacadeIssueCode::MissingStandardWorkspaceMember,
                format!("expected [workspace].members to include `{expected}`"),
            ));
        }
    }

    if entries != members.len()
        || members
            .iter()
            .any(|member| !EXPECTED_WORKSPACE_MEMBERS.contains(member))
    {
        report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::NonStandardWorkspaceMembers,
            "expected [workspace].members to be exactly [\"crates/*\"]",
        ));
    }
}

fn validate_workspace_default_members(workspace: &toml::Table, report: &mut ManifestFileReport) {
    let Some(default_members) = workspace.get("default-members") else {
        report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::MissingWorkspaceDefaultMembers,
            "missing [workspace].default-members = [\".\"]",
        ));
        return;
    };

    let is_expected = default_members.as_array().is_some_and(|members| {
        members.len() == EXPECTED_WORKSPACE_DEFAULT_MEMBERS.len()
            && members
                .iter()
                .zip(EXPECTED_WORKSPACE_DEFAULT_MEMBERS)
                .all(|(member, expected)| member.as_str() == Some(expected))
    });

    if !is_expected {
        let mut issue = ManifestIssue::warning(
            FacadeIssueCode::InvalidWorkspaceDefaultMembers,
            "expected [workspace].default-members to be exactly [\".\"]",
        );
        if default_members.as_str() == Some(".")
            || default_members.as_array().is_some_and(Vec::is_empty)
        {
            issue = issue.with_repair(ManifestMutation::DefaultMembers);
        }
        report.issues.push(issue);
    }
}

fn validate_workspace_repository(
    workspace_package: &toml::Table,
    facade_name: &str,
    report: &mut ManifestFileReport,
) {
    let expected = format!("{RUSTUSE_GITHUB_ORG}/{facade_name}");

    if let Some(actual) = workspace_package.get("repository")
        && actual.as_str() != Some(&expected)
    {
        let mut issue = ManifestIssue::warning(
            FacadeIssueCode::InvalidWorkspaceRepository,
            format!("expected [workspace.package].repository = `{expected}`, found `{actual}`"),
        );
        if actual.is_str() {
            issue = issue.with_repair(ManifestMutation::WorkspaceField("repository"));
        }
        report.issues.push(issue);
    }
}

fn validate_workspace_dependencies(
    workspace: &toml::Table,
    crate_infos: &BTreeMap<String, CrateManifestInfo>,
    report: &mut ManifestFileReport,
) {
    let Some(dependencies) = workspace
        .get("dependencies")
        .and_then(toml::Value::as_table)
    else {
        report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::MissingWorkspaceDependencies,
            "missing [workspace.dependencies]",
        ));
        return;
    };

    validate_all_workspace_dependency_versions(dependencies, crate_infos, report);
    validate_crate_workspace_dependencies(dependencies, crate_infos, report);
}

fn validate_all_workspace_dependency_versions(
    dependencies: &toml::Table,
    crate_infos: &BTreeMap<String, CrateManifestInfo>,
    report: &mut ManifestFileReport,
) {
    for (dependency_name, dependency) in dependencies {
        let Some(dependency_table) = dependency.as_table() else {
            let mut issue = ManifestIssue::warning(
                FacadeIssueCode::InvalidWorkspaceDependencyShape,
                format!(
                    "RustUse expects [workspace.dependencies].{dependency_name} to be a table with a version"
                ),
            );
            if crate_infos.contains_key(dependency_name) && dependency.is_str() {
                issue =
                    issue.with_repair(ManifestMutation::DependencyShape(dependency_name.clone()));
            }
            report.issues.push(issue);
            continue;
        };

        match dependency_table.get("version") {
            Some(version) if version.as_str().is_some_and(|value| !value.trim().is_empty()) => {},
            Some(_) => report.issues.push(ManifestIssue::warning(
                FacadeIssueCode::InvalidWorkspaceDependencyVersion,
                format!(
                    "expected [workspace.dependencies].{dependency_name}.version to be a non-empty string"
                ),
            )),
            None => {
                let mut issue = ManifestIssue::warning(
                    FacadeIssueCode::MissingWorkspaceDependencyVersion,
                    format!("missing [workspace.dependencies].{dependency_name}.version"),
                );
                if crate_infos.contains_key(dependency_name) {
                    issue = issue.with_repair(ManifestMutation::DependencyVersion(dependency_name.clone()));
                }
                report.issues.push(issue);
            },
        }
    }
}

fn validate_crate_workspace_dependencies(
    dependencies: &toml::Table,
    crate_infos: &BTreeMap<String, CrateManifestInfo>,
    report: &mut ManifestFileReport,
) {
    for (dependency_name, crate_info) in crate_infos {
        let Some(dependency) = dependencies.get(dependency_name) else {
            report.issues.push(
                ManifestIssue::warning(
                    FacadeIssueCode::MissingWorkspaceDependency,
                    format!("missing [workspace.dependencies].{dependency_name}"),
                )
                .with_repair(ManifestMutation::AddDependency(dependency_name.to_owned())),
            );
            continue;
        };

        let Some(dependency_table) = dependency.as_table() else {
            // Already reported by validate_all_workspace_dependency_versions.
            continue;
        };

        let expected_path = format!("crates/{}", crate_info.dir_name);

        match dependency_table.get("path") {
            Some(actual_path) if actual_path.as_str() == Some(&expected_path) => {},
            Some(actual_path) => report.issues.push(ManifestIssue::warning(
                FacadeIssueCode::InvalidWorkspaceDependencyPath,
                format!(
                    "expected [workspace.dependencies].{dependency_name}.path = `{expected_path}`, found `{actual_path}`"
                ),
            ).with_repair(ManifestMutation::DependencyPath(dependency_name.to_owned()))),
            None => report.issues.push(ManifestIssue::warning(
                FacadeIssueCode::MissingWorkspaceDependencyPath,
                format!("missing [workspace.dependencies].{dependency_name}.path"),
            ).with_repair(ManifestMutation::DependencyPath(dependency_name.to_owned()))),
        }

        let actual_version = dependency_table
            .get("version")
            .and_then(toml::Value::as_str);

        if let (Some(expected_version), Some(actual_version)) =
            (crate_info.version.as_deref(), actual_version)
            && !actual_version.trim().is_empty()
            && actual_version != expected_version
        {
            report.issues.push(ManifestIssue::warning(
                FacadeIssueCode::MismatchedWorkspaceDependencyVersion,
                format!(
                    "expected [workspace.dependencies].{dependency_name}.version = `{expected_version}`, found `{actual_version}`"
                ),
            ));
        }
    }
}

fn validate_orphan_workspace_dependency_paths(
    dependencies: &toml::Table,
    crate_infos: &BTreeMap<String, CrateManifestInfo>,
    facade: &FacadeInfo,
    report: &mut ManifestFileReport,
) {
    let valid_paths = facade
        .crate_manifest_paths
        .iter()
        .filter_map(|path| facade.relative_path(path).parent())
        .collect::<BTreeSet<_>>();

    for (dependency_name, dependency) in dependencies {
        // A known child already has a precise expected-path finding for
        // this key. Orphans have no unambiguous child to repair it from.
        if crate_infos.contains_key(dependency_name) {
            continue;
        }
        let Some(dependency_table) = dependency.as_table() else {
            continue;
        };

        let Some(path) = dependency_table.get("path").and_then(toml::Value::as_str) else {
            continue;
        };

        let path = Path::new(path);
        let path = path.strip_prefix(".").unwrap_or(path);
        if path.starts_with("crates") && !valid_paths.contains(path) {
            report.issues.push(ManifestIssue::warning(
                FacadeIssueCode::OrphanWorkspaceDependencyPath,
                format!(
                    "[workspace.dependencies].{dependency_name}.path points to `{}`, but no matching crate manifest was found", path.display()
                ),
            ));
        }
    }
}

fn validate_workspace_lints(workspace: &toml::Table, report: &mut ManifestFileReport) {
    let unsafe_code = workspace
        .get("lints")
        .and_then(|lints| lints.get("rust"))
        .and_then(|rust| rust.get("unsafe_code"))
        .and_then(toml::Value::as_str);

    match unsafe_code {
        Some("forbid") => {},
        Some(actual) => report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::InvalidWorkspaceUnsafeCodePolicy,
            format!("expected [workspace.lints.rust].unsafe_code = \"forbid\", found `{actual}`"),
        )),
        None => report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::MissingWorkspaceUnsafeCodePolicy,
            "missing [workspace.lints.rust].unsafe_code = \"forbid\"",
        )),
    }

    let clippy = workspace
        .get("lints")
        .and_then(|lints| lints.get("clippy"))
        .and_then(toml::Value::as_table);

    if clippy.is_none() {
        report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::MissingWorkspaceClippyLints,
            "missing [workspace.lints.clippy]",
        ));
    }
}

fn validate_facade_dependency_and_feature_wiring(
    manifest: &toml::Value,
    child_crate_names: &BTreeSet<String>,
    report: &mut ManifestFileReport,
) {
    validate_facade_child_dependencies(manifest, child_crate_names, report);
    validate_facade_features(manifest, child_crate_names, report);
}

fn validate_facade_child_dependencies(
    manifest: &toml::Value,
    child_crate_names: &BTreeSet<String>,
    report: &mut ManifestFileReport,
) {
    if child_crate_names.is_empty() {
        return;
    }

    let Some(dependencies) = manifest.get("dependencies").and_then(toml::Value::as_table) else {
        report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::MissingFacadeDependencies,
            "facade crate has child crates but no [dependencies]",
        ));
        return;
    };

    for child_crate in child_crate_names {
        let Some(dependency) = dependencies.get(child_crate) else {
            report.issues.push(
                ManifestIssue::warning(
                    FacadeIssueCode::MissingFacadeChildDependency,
                    format!("missing [dependencies].{child_crate}"),
                )
                .with_repair(ManifestMutation::AddFacadeDependency(child_crate.clone())),
            );
            continue;
        };

        let Some(dependency_table) = dependency.as_table() else {
            report.issues.push(ManifestIssue::warning(
                FacadeIssueCode::InvalidFacadeChildDependency,
                format!("expected [dependencies].{child_crate} to be an inline table"),
            ));
            continue;
        };

        if !is_workspace_true(dependency) {
            report.issues.push(
                ManifestIssue::warning(
                    FacadeIssueCode::InvalidFacadeChildDependency,
                    format!("expected [dependencies].{child_crate}.workspace = true"),
                )
                .with_repair(ManifestMutation::InheritDependency(child_crate.clone())),
            );
        }

        match dependency_table
            .get("optional")
            .and_then(toml::Value::as_bool)
        {
            Some(true) => {},
            Some(false) => report.issues.push(
                ManifestIssue::warning(
                    FacadeIssueCode::InvalidFacadeChildDependency,
                    format!("expected [dependencies].{child_crate}.optional = true"),
                )
                .with_repair(ManifestMutation::Optional(child_crate.clone())),
            ),
            None => report.issues.push(
                ManifestIssue::warning(
                    FacadeIssueCode::MissingFacadeChildDependencyOptional,
                    format!("missing [dependencies].{child_crate}.optional = true"),
                )
                .with_repair(ManifestMutation::Optional(child_crate.clone())),
            ),
        }
    }
}

fn validate_facade_features(
    manifest: &toml::Value,
    child_crate_names: &BTreeSet<String>,
    report: &mut ManifestFileReport,
) {
    if child_crate_names.is_empty() {
        return;
    }

    let Some(features) = manifest.get("features").and_then(toml::Value::as_table) else {
        report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::MissingFacadeFeatures,
            "facade crate has child crates but no [features]",
        ));
        return;
    };

    match features.get("default") {
        Some(default_features) if default_features.as_array().is_some_and(Vec::is_empty) => {},
        Some(_) => report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::InvalidFacadeDefaultFeatures,
            "expected [features].default = []",
        )),
        None => report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::MissingFacadeDefaultFeatures,
            "missing [features].default = []",
        )),
    }

    let full_features = features
        .get("full")
        .and_then(toml::Value::as_array)
        .map(|values| array_string_set(values));

    if full_features.is_none() {
        report.issues.push(ManifestIssue::warning(
            FacadeIssueCode::MissingFacadeFullFeature,
            "missing [features].full",
        ));
    }

    for child_crate in child_crate_names {
        let feature_name = feature_name_for_child_crate(child_crate);

        if let Some(full_features) = &full_features
            && !full_features.contains(feature_name.as_str())
        {
            report.issues.push(
                ManifestIssue::warning(
                    FacadeIssueCode::MissingFullFeatureMember,
                    format!("expected [features].full to include `{feature_name}`"),
                )
                .with_repair(ManifestMutation::FullMember(child_crate.clone())),
            );
        }

        let Some(feature_values) = features
            .get(feature_name.as_str())
            .and_then(toml::Value::as_array)
        else {
            report.issues.push(
                ManifestIssue::warning(
                    FacadeIssueCode::MissingFacadeChildFeature,
                    format!("missing [features].{feature_name}"),
                )
                .with_repair(ManifestMutation::ChildFeature(child_crate.clone())),
            );
            continue;
        };

        let feature_values = array_string_set(feature_values);
        let expected_dep = format!("dep:{child_crate}");

        if !feature_values.contains(expected_dep.as_str()) {
            report.issues.push(
                ManifestIssue::warning(
                    FacadeIssueCode::InvalidFacadeChildFeature,
                    format!("expected [features].{feature_name} to include `{expected_dep}`"),
                )
                .with_repair(ManifestMutation::ChildFeature(child_crate.clone())),
            );
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct CrateManifestInfo {
    dir_name: String,
    version: Option<String>,
}

fn feature_name_for_child_crate(crate_name: &str) -> String {
    crate_name
        .strip_prefix("use-")
        .unwrap_or(crate_name)
        .to_owned()
}

fn array_string_set(array: &[toml::Value]) -> BTreeSet<String> {
    array
        .iter()
        .filter_map(toml::Value::as_str)
        .map(ToOwned::to_owned)
        .collect()
}

fn manifest_diagnostic_code(code: &str) -> FacadeIssueCode {
    match code {
        "read-manifest" => FacadeIssueCode::ReadManifest,
        "parse-manifest" => FacadeIssueCode::ParseManifest,
        _ => FacadeIssueCode::InvalidManifest,
    }
}

fn read_manifest(path: &Path, report: &mut ManifestFileReport) -> Option<toml::Value> {
    let read = read_manifest_with_diagnostics(path);
    report.original = read.raw().map(ToOwned::to_owned);

    if let Some(diagnostic) = read.diagnostic() {
        report.issues.push(ManifestIssue::error(
            manifest_diagnostic_code(diagnostic.code),
            diagnostic.message.clone(),
        ));
    }

    read.into_value()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace_report() -> ManifestFileReport {
        ManifestFileReport {
            path: PathBuf::from("Cargo.toml"),
            kind: ManifestKind::WorkspaceRoot,
            present: true,
            has_package: true,
            original: None,
            package_name: None,
            package_version: None,
            issues: Vec::new(),
        }
    }

    fn default_members_issues(workspace_source: &str) -> Vec<FacadeIssueCode> {
        let manifest = toml::from_str::<toml::Value>(workspace_source)
            .expect("workspace fixture should be valid TOML");
        let workspace = manifest
            .get("workspace")
            .and_then(toml::Value::as_table)
            .expect("workspace fixture should contain [workspace]");
        let mut report = workspace_report();

        validate_workspace_default_members(workspace, &mut report);

        report.issues.into_iter().map(|issue| issue.code).collect()
    }

    fn lints_workspace_issues(source: &str) -> Vec<ManifestIssue> {
        let manifest =
            toml::from_str::<toml::Value>(source).expect("lints fixture should be valid TOML");
        let mut report = workspace_report();

        validate_lints_workspace(&manifest, &mut report);

        report.issues
    }

    #[test]
    fn canonical_workspace_default_members_are_valid() {
        assert!(default_members_issues("[workspace]\ndefault-members = [\".\"]").is_empty());
    }

    #[test]
    fn missing_workspace_default_members_has_one_diagnostic() {
        assert_eq!(
            default_members_issues("[workspace]"),
            vec![FacadeIssueCode::MissingWorkspaceDefaultMembers]
        );
    }

    #[test]
    fn invalid_workspace_default_members_has_one_diagnostic() {
        for source in [
            "[workspace]\ndefault-members = \".\"",
            "[workspace]\ndefault-members = []",
            "[workspace]\ndefault-members = [\"crates/use-demo\"]",
            "[workspace]\ndefault-members = [\".\", \".\"]",
            "[workspace]\ndefault-members = [\".\", \"crates/use-demo\"]",
            "[workspace]\ndefault-members = [1]",
        ] {
            assert_eq!(
                default_members_issues(source),
                vec![FacadeIssueCode::InvalidWorkspaceDefaultMembers],
                "unexpected diagnostics for {source:?}"
            );
        }
    }

    #[test]
    fn canonical_lints_workspace_is_valid() {
        assert!(lints_workspace_issues("[lints]\nworkspace = true").is_empty());
    }

    #[test]
    fn missing_lints_workspace_has_one_diagnostic() {
        for source in ["", "[lints]"] {
            let issues = lints_workspace_issues(source);

            assert_eq!(issues.len(), 1, "unexpected diagnostics for {source:?}");
            assert_eq!(issues[0].code, FacadeIssueCode::MissingLintsWorkspace);
            assert_eq!(issues[0].repair, Some(ManifestMutation::Lints));
        }
    }

    #[test]
    fn invalid_lints_workspace_has_one_diagnostic() {
        for source in [
            "[lints]\nworkspace = false",
            "[lints]\nworkspace = \"true\"",
            "lints = \"invalid\"",
        ] {
            let issues = lints_workspace_issues(source);

            assert_eq!(issues.len(), 1, "unexpected diagnostics for {source:?}");
            assert_eq!(issues[0].code, FacadeIssueCode::InvalidLintsWorkspace);
            assert_eq!(issues[0].repair, Some(ManifestMutation::Lints));
        }
    }

    #[test]
    fn canonical_use_quant_fixture_has_no_manifest_issues() {
        // Cargo excludes nested packages from .crate archives. Materialize
        // the fixture manifests only inside this test's temporary workspace.
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/facade-manifest/canonical-use-quant");
        let project = tempfile::tempdir().unwrap();
        let root = project.path().join("use-quant");
        for path in ["", "crates/use-math"] {
            let dir = root.join(path);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::copy(
                source.join(path).join("Cargo.toml.fixture"),
                dir.join("Cargo.toml"),
            )
            .unwrap();
        }
        let facade = crate::rustuse::facade::discover::discover_facade(root).unwrap();
        let report = analyze_facade_repository_manifests(&facade);

        assert_eq!(report.manifest_count(), 2);
        assert!(
            report
                .manifests
                .iter()
                .all(|manifest| manifest.issues.is_empty()),
            "canonical fixture should have no manifest issues: {:?}",
            report.manifests
        );
    }
}
