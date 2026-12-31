use super::*;
use crate::rustuse::{
    diagnostics::{FilteredDiagnostics, IssueFilter},
    facade::fix::{FacadeFixGroup, FacadeFixTarget, FixMode},
};
use std::{fs, process::Command};

fn fixtures(root: &Path) -> Result<()> {
    for name in ["use-a", "use-b", "use-c"] {
        let path = root.join(name);
        fs::create_dir(&path)?;
        fs::write(
            path.join("Cargo.toml"),
            format!("[package]\nname='{name}'\nversion='0.1.0'\n[workspace]\nresolver='3'\n"),
        )?;
        for args in [
            &["init", "-q"][..],
            &["add", "Cargo.toml"],
            &["commit", "-qm", "fixture"],
        ] {
            let result = Command::new("git")
                .current_dir(&path)
                .args([
                    "-c",
                    "user.name=Fixture",
                    "-c",
                    "user.email=fixture@example.invalid",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args)
                .output()?;
            ensure!(result.status.success(), "Git fixture failed");
        }
    }
    Ok(())
}

fn simulate(
    root: &Path,
    confirm: impl FnOnce() -> bool,
    verify: impl Fn(usize) -> Result<()>,
) -> Result<Execution> {
    let fleet = FleetDiagnostics::inspect(root)?;
    let options = FacadeFixOptions::new(FixMode::Write)
        .with_target(FacadeFixTarget::Group(FacadeFixGroup::ManagedFiles));
    let plans = fleet
        .facade_diagnostics
        .iter()
        .map(|d| Preview::evaluate(d, &options.targets))
        .collect::<Vec<_>>();
    let scope = Scope {
        input: root,
        root: selection::root(root)?,
        inventory: 3,
        fleet: &fleet,
        plans: &plans,
        request: Request {
            names: &[],
            options: &options,
            yes: false,
            qualify: false,
            baseline: None,
        },
    };
    let selected = FilteredDiagnostics::from_fleet(&fleet, &IssueFilter::default());
    let mut response = Response::new("dev fix", &fleet, &selected, false, None, Some(&plans));
    ensure!(
        !scope.run_with(
            &mut response,
            Output::new(false, true, false),
            confirm,
            verify
        )?,
        "unexpected success"
    );
    response.execution.context("missing outcome")
}

#[test]
fn declining_and_stale_authorization_leave_all_repositories_untouched() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?;
    fixtures(&root)?;
    let cancelled = simulate(&root, || false, |_| Ok(()))?;
    assert_eq!(cancelled.status, "cancelled");
    let stale = simulate(
        &root,
        || {
            fs::write(root.join("use-c/deny.toml"), "mine").unwrap();
            true
        },
        |_| Ok(()),
    )?;
    assert_eq!(stale.status, "blocked");
    assert_eq!(stale.attempted, 0);
    assert!(!root.join("use-a/deny.toml").exists());
    assert_eq!(fs::read_to_string(root.join("use-c/deny.toml"))?, "mine");
    Ok(())
}

#[test]
fn verification_failure_rolls_back_only_the_current_batch() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?;
    fixtures(&root)?;
    let result = simulate(
        &root,
        || true,
        |i| {
            ensure!(i != 1, "injected verification failure");
            Ok(())
        },
    )?;
    assert_eq!(result.status, "partial");
    assert_eq!(
        (result.verified, result.rolled_back, result.unattempted),
        (1, 1, 1)
    );
    assert!(result.reverted > 0);
    assert!(root.join("use-a/deny.toml").exists());
    for repo in ["use-b", "use-c"] {
        assert_eq!(fs::read_dir(root.join(repo))?.count(), 2);
    }
    Ok(())
}

#[test]
fn recovery_preserves_concurrent_user_edits() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?;
    fixtures(&root)?;
    let path = root.join("use-a/deny.toml");
    let result = simulate(
        &root,
        || true,
        |_| {
            fs::write(&path, "mine")?;
            anyhow::bail!("injected failure")
        },
    )?;
    assert_eq!(result.status, "recovery-required");
    assert_eq!(result.unattempted, 2);
    assert_eq!(fs::read_to_string(path)?, "mine");
    assert!(
        result.repositories[0]
            .progress
            .recovery
            .contains(&"deny.toml".into())
    );
    Ok(())
}
