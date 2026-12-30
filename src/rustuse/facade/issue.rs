use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;

use super::codes::FacadeIssueCode;

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum FacadeIssueSeverity {
    Error,
    Warning,
}

impl FacadeIssueSeverity {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
        }
    }

    pub(crate) const fn sort_rank(self) -> u8 {
        match self {
            Self::Error => 0,
            Self::Warning => 1,
        }
    }

    pub(crate) const fn is_at_least(self, minimum: Self) -> bool {
        matches!(
            (self, minimum),
            (Self::Error, _) | (Self::Warning, Self::Warning)
        )
    }
}

impl fmt::Display for FacadeIssueSeverity {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for FacadeIssueSeverity {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "error" => Ok(Self::Error),
            "warning" => Ok(Self::Warning),
            _ => Err(format!("unknown facade issue severity: {value}")),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct FacadeIssue {
    pub(crate) severity: FacadeIssueSeverity,
    pub(crate) code: FacadeIssueCode,
    pub(crate) surface: FacadeIssueSurface,
    pub(crate) path: Option<PathBuf>,
    pub(crate) message: String,
    pub(crate) repair: Option<FacadeRepairDescriptor>,
}

impl FacadeIssue {
    pub(crate) fn new(
        severity: FacadeIssueSeverity,
        code: FacadeIssueCode,
        path: Option<PathBuf>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            severity,
            code,
            surface: FacadeIssueSurface::Facade,
            path,
            message: message.into(),
            repair: None,
        }
    }

    pub(crate) fn warning(
        code: FacadeIssueCode,
        path: Option<PathBuf>,
        message: impl Into<String>,
    ) -> Self {
        Self::new(FacadeIssueSeverity::Warning, code, path, message)
    }

    #[must_use]
    pub(crate) const fn with_surface(mut self, surface: FacadeIssueSurface) -> Self {
        self.surface = surface;
        self
    }

    #[must_use]
    pub(crate) fn with_repair(mut self, repair: FacadeRepairDescriptor) -> Self {
        self.repair = Some(repair);
        self
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum FacadeIssueSurface {
    Facade,
    Manifest,
    ManagedFile,
}

/// One operation selected by a diagnostic. Workspace providers must be
/// planned before their consumers. No edit is inferred from diagnostic text.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum ManifestMutation {
    Workspace,
    Members,
    DefaultMembers,
    Resolver,
    WorkspacePackage,
    WorkspaceField(&'static str),
    UnsafeCode,
    Clippy,
    WorkspaceDependencies,
    AddDependency(String),
    DependencyShape(String),
    DependencyPath(String),
    DependencyVersion(String),
    FacadeDependencies,
    AddFacadeDependency(String),
    InheritDependency(String),
    Optional(String),
    Features,
    DefaultFeatures,
    ChildFeature(String),
    FullFeature,
    FullMember(String),
    InheritField(&'static str),
    Publish,
    Homepage,
    Documentation,
    Readme,
    DocsRs,
    Lints,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum FacadeRepairDescriptor {
    Manifest {
        path: PathBuf,
        mutation: ManifestMutation,
    },
    ManagedFile {
        path: PathBuf,
        original: Option<String>,
    },
}

impl FacadeRepairDescriptor {
    pub(crate) fn manifest(path: impl Into<PathBuf>, mutation: ManifestMutation) -> Self {
        Self::Manifest {
            path: path.into(),
            mutation,
        }
    }

    pub(crate) fn managed_file(path: impl Into<PathBuf>, original: Option<String>) -> Self {
        Self::ManagedFile {
            path: path.into(),
            original,
        }
    }
}
