//! Repair orchestration for one RustUse facade repository.
//!
//! This module coordinates planning, applying, and reporting facade repairs.
//! File inspection, TOML transformation, filesystem mutation, and output
//! rendering are delegated to focused submodules.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::Result;

use crate::rustuse::facade::diagnostics::FacadeDiagnostics;

pub(crate) mod apply;
pub(crate) mod guard;
pub(crate) mod identity;
mod manifest;
pub(crate) mod model;
mod plan;
mod render;

pub(crate) use model::{
    FacadeFixGroup, FacadeFixOptions, FacadeFixSummary, FacadeFixTarget, FixMode, ManagedFileName,
};

/// Only advertise edits in a viable default batch. Inspection must still
/// report every finding if the root or plan is unsafe for automatic repair.
pub(crate) fn repairable_issues(diagnostics: &FacadeDiagnostics) -> BTreeSet<usize> {
    preview(diagnostics, &[])
        .map(|(_, indices)| indices)
        .unwrap_or_default()
}

/// Recheck the exact snapshot and destinations. Write eligibility checks read
/// permissions and bytes only. This entry point never calls the batch executor.
pub(crate) fn preview(
    diagnostics: &FacadeDiagnostics,
    targets: &[FacadeFixTarget],
) -> Result<(RepairResult, BTreeSet<usize>)> {
    let dir = guard::validate_snapshot(diagnostics)?;
    let options = FacadeFixOptions {
        mode: FixMode::DryRun,
        targets: targets.to_vec(),
    };
    let (plan, planned) = plan::evaluate(diagnostics, &options)?;
    apply::preflight(&dir, &plan, FixMode::Write)?;
    let summary = apply::summarize(&plan, FixMode::DryRun);
    Ok((
        RepairResult {
            mode: FixMode::DryRun,
            plan,
            summary,
        },
        planned,
    ))
}

pub(crate) use render::FacadeFixResponse;

/// The caller chooses how to present the result after planning or application.
pub(crate) struct RepairResult {
    mode: FixMode,
    pub(crate) plan: model::FacadeFixPlan,
    summary: FacadeFixSummary,
}

/// Plans and applies repairs for one RustUse facade repository.
///
/// [`FixMode::DryRun`] calculates and reports changes without writing files.
/// [`FixMode::Write`] applies the planned changes to the repository.
pub(crate) fn run(root: &Path, options: FacadeFixOptions) -> Result<RepairResult> {
    let (dir, diagnostics) = guard::inspect(root)?;
    let fix_plan = plan::build_plan(&diagnostics, &options)?;
    if options.mode.writes_files() && !fix_plan.is_empty() {
        guard::verify_manifests(&dir, &diagnostics)?;
    }
    let summary = apply::apply_plan(&dir, &fix_plan, options.mode)?;

    Ok(RepairResult {
        mode: options.mode,
        plan: fix_plan,
        summary,
    })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;
    use crate::rustuse::facade::codes::FacadeIssueCode;
    use crate::rustuse::facade::diagnostics::FacadeDiagnostics;
    use crate::rustuse::facade::fix::model::FacadeFixTarget;

    struct TestFacade {
        root: PathBuf,
    }

    impl TestFacade {
        fn new(name: &str, manifest: &str) -> Self {
            static COUNTER: AtomicU32 = AtomicU32::new(0);
            let root = std::env::temp_dir().join(format!(
                "use-{name}-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(root.join("crates")).expect("failed to create test facade");
            fs::write(root.join("Cargo.toml"), manifest).expect("failed to write test manifest");
            Self { root }
        }
    }

    impl Drop for TestFacade {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn planner_source_issues_match_selected_repair_descriptors() {
        let facade = TestFacade::new(
            "parity",
            "[package]\nname = \"use-parity\"\nversion = \"0.1.0\"\n\n[workspace]\nmembers = [\"crates/*\"]\nresolver = \"3\"\n",
        );
        let diagnostics = FacadeDiagnostics::inspect(&facade.root).expect("analysis should work");
        let options = FacadeFixOptions::new(FixMode::DryRun).with_target(FacadeFixTarget::Issue(
            FacadeIssueCode::MissingWorkspaceDefaultMembers,
        ));
        let plan = plan::build_plan(&diagnostics, &options).expect("planning should work");
        let selected = diagnostics
            .issues
            .iter()
            .filter(|issue| {
                issue.code == FacadeIssueCode::MissingWorkspaceDefaultMembers
                    && issue.repair.is_some()
            })
            .count();

        assert_eq!(plan.source_issues.len(), selected);
        assert_eq!(plan.source_issues.len(), 1);
    }

    #[test]
    fn apply_rejects_a_manifest_changed_after_planning() {
        let facade = TestFacade::new(
            "stale",
            "[package]\nname = \"use-stale\"\nversion = \"0.1.0\"\n\n[workspace]\nmembers = [\"crates/*\"]\nresolver = \"3\"\n",
        );
        let diagnostics = FacadeDiagnostics::inspect(&facade.root).expect("analysis should work");
        let options = FacadeFixOptions::new(FixMode::Write).with_target(FacadeFixTarget::Issue(
            FacadeIssueCode::MissingWorkspaceDefaultMembers,
        ));
        let plan = plan::build_plan(&diagnostics, &options).expect("planning should work");
        let manifest_path = facade.root.join("Cargo.toml");
        fs::write(
            &manifest_path,
            "[package]\nname = \"use-stale\"\nversion = \"0.1.1\"\n",
        )
        .expect("failed to change manifest after planning");

        let dir =
            cap_std::fs::Dir::open_ambient_dir(&facade.root, cap_std::ambient_authority()).unwrap();
        let error = apply::apply_plan(&dir, &plan, FixMode::Write)
            .expect_err("stale repair plan should be rejected");
        assert!(error.to_string().contains("changed after planning"));
        assert!(
            !fs::read_to_string(manifest_path)
                .expect("failed to read stale manifest")
                .contains("default-members")
        );
    }

    #[test]
    fn managed_file_changes_between_inspection_and_planning_are_preserved() {
        for original in [None, Some("custom")] {
            let facade = TestFacade::new("snapshot", "[workspace]\n");
            let path = facade.root.join("deny.toml");
            if let Some(contents) = original {
                fs::write(&path, contents).unwrap();
            }
            let (dir, diagnostics) = guard::inspect(&facade.root.canonicalize().unwrap()).unwrap();
            fs::write(&path, "concurrent change").unwrap();
            let options = FacadeFixOptions::new(FixMode::Write)
                .with_target(FacadeFixTarget::Group(FacadeFixGroup::ManagedFiles))
                .with_target(FacadeFixTarget::ReplaceManaged(
                    "deny.toml".parse().unwrap(),
                ));
            let plan = plan::build_plan(&diagnostics, &options).unwrap();
            let error = apply::apply_plan(&dir, &plan, options.mode).unwrap_err();
            assert!(error.to_string().contains("stale"));
            assert_eq!(fs::read_to_string(path).unwrap(), "concurrent change");
            assert!(!facade.root.join(".clippy.toml").exists());
        }
    }

    #[test]
    fn stale_child_facts_invalidate_a_root_repair() {
        let facade = TestFacade::new("inventory", "[workspace]\n");
        let child = facade.root.join("crates/child");
        fs::create_dir(&child).unwrap();
        let root = facade.root.canonicalize().unwrap();
        let (dir, initial) = guard::inspect(&root).unwrap();
        let path = child.join("Cargo.toml");
        fs::write(&path, "[package]\nname = 'use-child'\n").unwrap();
        assert!(guard::verify_manifests(&dir, &initial).is_err());
        let (dir, updated) = guard::inspect(&root).unwrap();
        guard::verify_manifests(&dir, &updated).unwrap();
        fs::write(path, "[package]\nname = 'use-renamed'\n").unwrap();
        assert!(guard::verify_manifests(&dir, &updated).is_err());
    }
}
