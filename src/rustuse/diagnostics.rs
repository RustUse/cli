use std::collections::BTreeSet;
use std::path::Path;

use crate::rustuse::facade::codes::{FacadeIssueBucket, FacadeIssueCode};
use crate::rustuse::facade::diagnostics::FacadeDiagnostics;
use crate::rustuse::facade::fix::repairable_issues;
use crate::rustuse::facade::issue::{FacadeIssue, FacadeIssueSeverity, FacadeIssueSurface};
use crate::rustuse::fleet::diagnostics::FleetDiagnostics;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct IssueFilter {
    pub(crate) codes: BTreeSet<FacadeIssueCode>,
    pub(crate) buckets: BTreeSet<FacadeIssueBucket>,
    pub(crate) minimum_severity: Option<FacadeIssueSeverity>,
    pub(crate) fixable_only: bool,
}

impl IssueFilter {
    pub(crate) fn is_active(&self) -> bool {
        !self.codes.is_empty()
            || !self.buckets.is_empty()
            || self.minimum_severity.is_some()
            || self.fixable_only
    }

    fn matches(
        &self,
        code: FacadeIssueCode,
        severity: FacadeIssueSeverity,
        repairable: bool,
    ) -> bool {
        (self.codes.is_empty() || self.codes.contains(&code))
            && (self.buckets.is_empty() || self.buckets.contains(&code.bucket()))
            && self
                .minimum_severity
                .is_none_or(|minimum| severity.is_at_least(minimum))
            && (!self.fixable_only || repairable)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DiagnosticSurface {
    Facade,
    Manifest,
    ManagedFile,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct DiagnosticIssueRef<'a> {
    pub(crate) index: usize,
    pub(crate) code: FacadeIssueCode,
    pub(crate) severity: FacadeIssueSeverity,
    pub(crate) message: &'a str,
    pub(crate) path: Option<&'a Path>,
    pub(crate) facade_name: &'a str,
    pub(crate) surface: DiagnosticSurface,
    pub(crate) repairable: bool,
}

impl<'a> DiagnosticIssueRef<'a> {
    fn from_facade(
        index: usize,
        facade_name: &'a str,
        issue: &'a FacadeIssue,
        repairable: bool,
    ) -> Self {
        Self {
            index,
            code: issue.code,
            severity: issue.severity,
            message: &issue.message,
            path: issue.path.as_deref(),
            facade_name,
            surface: match issue.surface {
                FacadeIssueSurface::Facade => DiagnosticSurface::Facade,
                FacadeIssueSurface::Manifest => DiagnosticSurface::Manifest,
                FacadeIssueSurface::ManagedFile => DiagnosticSurface::ManagedFile,
            },
            repairable,
        }
    }

    pub(crate) const fn bucket(self) -> FacadeIssueBucket {
        self.code.bucket()
    }
}

#[derive(Debug)]
pub(crate) struct FilteredDiagnostics<'a> {
    pub(crate) issues: Vec<DiagnosticIssueRef<'a>>,
    pub(crate) total_issue_count: usize,
}

impl<'a> FilteredDiagnostics<'a> {
    pub(crate) fn from_facade(diagnostics: &'a FacadeDiagnostics, filter: &IssueFilter) -> Self {
        Self::select(std::iter::once(diagnostics), filter, repairable_issues)
    }

    pub(crate) fn from_fleet(diagnostics: &'a FleetDiagnostics, filter: &IssueFilter) -> Self {
        Self::select(&diagnostics.facade_diagnostics, filter, repairable_issues)
    }

    pub(crate) fn select(
        facades: impl IntoIterator<Item = &'a FacadeDiagnostics>,
        filter: &IssueFilter,
        mut eligible: impl FnMut(&FacadeDiagnostics) -> BTreeSet<usize>,
    ) -> Self {
        let mut issues = Vec::new();
        let mut total_issue_count = 0;
        for facade in facades {
            total_issue_count += facade.issues.len();
            let planned = eligible(facade);
            for (index, issue) in facade.issues.iter().enumerate() {
                let repairable = planned.contains(&index);
                if filter.matches(issue.code, issue.severity, repairable) {
                    issues.push(DiagnosticIssueRef::from_facade(
                        index,
                        &facade.facade.name,
                        issue,
                        repairable,
                    ));
                }
            }
        }
        Self {
            issues,
            total_issue_count,
        }
    }

    pub(crate) fn fixable_count(&self) -> usize {
        self.issues.iter().filter(|issue| issue.repairable).count()
    }

    pub(crate) fn manual_review_count(&self) -> usize {
        self.selected_issue_count() - self.fixable_count()
    }

    pub(crate) fn manifest_issue_count(&self) -> usize {
        self.issues
            .iter()
            .filter(|issue| issue.surface == DiagnosticSurface::Manifest)
            .count()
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

    pub(crate) fn status(&self) -> &'static str {
        if self.error_count() > 0 {
            "error"
        } else if self.warning_count() > 0 {
            "warning"
        } else {
            "ok"
        }
    }

    pub(crate) fn selected_issue_count(&self) -> usize {
        self.issues.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn severity_filter_uses_explicit_minimum_semantics() {
        let warning_filter = IssueFilter {
            minimum_severity: Some(FacadeIssueSeverity::Warning),
            ..IssueFilter::default()
        };

        assert!(warning_filter.matches(
            FacadeIssueCode::MissingWorkspaceDefaultMembers,
            FacadeIssueSeverity::Error,
            false
        ));
        assert!(warning_filter.matches(
            FacadeIssueCode::MissingWorkspaceDefaultMembers,
            FacadeIssueSeverity::Warning,
            false
        ));

        let error_filter = IssueFilter {
            minimum_severity: Some(FacadeIssueSeverity::Error),
            ..IssueFilter::default()
        };

        assert!(error_filter.matches(
            FacadeIssueCode::MissingWorkspaceDefaultMembers,
            FacadeIssueSeverity::Error,
            false
        ));
        assert!(!error_filter.matches(
            FacadeIssueCode::MissingWorkspaceDefaultMembers,
            FacadeIssueSeverity::Warning,
            false
        ));
    }
}
