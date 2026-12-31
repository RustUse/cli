use crate::rustuse::{
    facade::{
        diagnostics::FacadeDiagnostics,
        fix::{self, FacadeFixTarget},
        issue::FacadeIssueSeverity,
    },
    fleet::{fix::Preview, inspect, manifest::architecture},
};
use anyhow::{Result, ensure};

pub(super) fn after(
    before: &FacadeDiagnostics,
    preview: &Preview,
    targets: &[FacadeFixTarget],
) -> Result<usize> {
    let root = &before.facade.root;
    inspect::check_inputs(root)?;
    let after = FacadeDiagnostics::inspect(root)?;
    ensure!(
        architecture(&before.manifest) == architecture(&after.manifest),
        "architecture changed"
    );
    let (next, _) = fix::preview(&after, targets)?;
    ensure!(next.plan.is_empty(), "selected repairs did not converge");
    let mut errors = before
        .issues
        .iter()
        .filter(|i| i.severity == FacadeIssueSeverity::Error)
        .collect::<Vec<_>>();
    for issue in &after.issues {
        if issue.severity == FacadeIssueSeverity::Error {
            let Some(position) = errors.iter().position(|old| *old == issue) else {
                anyhow::bail!("new diagnostic error: {}", issue.code.as_str())
            };
            errors.swap_remove(position);
        }
        ensure!(
            !preview.planned.iter().any(|idx| {
                let old = &before.issues[*idx];
                old.code == issue.code && old.path == issue.path && old.repair == issue.repair
            }),
            "planned finding remains: {}",
            issue.code.as_str()
        );
    }
    Ok(after.issues.len())
}
