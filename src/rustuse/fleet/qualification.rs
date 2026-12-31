//! Optional, read-only observations of the selected preview and its Git worktrees.
use super::{execution::Scope, model::Response};
use crate::output::Output;
use crate::rustuse::adapter::git::worktree::report::{Status, observe};
use crate::rustuse::facade::fix::FacadeFixTarget;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};

const SCHEMA: &str = "rustuse.qualification/v1";

#[derive(Deserialize, Serialize)]
pub(super) struct Report {
    schema: String,
    root: PathBuf,
    selectors: BTreeSet<String>,
    repositories: BTreeMap<String, Snapshot>,
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    comparison: Option<BTreeMap<String, Delta>>,
}

#[derive(Deserialize, Serialize)]
struct Snapshot {
    readiness: String,
    git: Option<Status>,
    git_error: Option<String>,
    destinations: BTreeMap<String, String>,
    findings: Vec<Finding>,
    planned: Vec<Finding>,
}

#[derive(Clone, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
struct Finding {
    severity: String,
    code: String,
    path: Option<PathBuf>,
    message: String,
}

#[derive(Serialize)]
struct Delta {
    added: Vec<Finding>,
    removed: Vec<Finding>,
    head_changed: Option<bool>,
    branch_changed: Option<bool>,
    unexpected_paths: BTreeSet<String>,
    missing_paths: BTreeSet<String>,
    selected_converged: bool,
    matches_expected_status: bool,
}

fn difference(first: &[Finding], second: &[Finding]) -> Vec<Finding> {
    let mut counts = BTreeMap::new();
    for item in second {
        *counts.entry(item).or_insert(0_usize) += 1;
    }
    let mut result = Vec::new();
    for item in first {
        let count = counts.entry(item).or_default();
        if *count == 0 {
            result.push(item.clone());
        } else {
            *count -= 1;
        }
    }
    result
}

impl Snapshot {
    fn compare(&self, before: &Self) -> Delta {
        let added = difference(&self.findings, &before.findings);
        let removed = difference(&before.findings, &self.findings);
        let selected_converged = self.readiness == "unchanged"
            && self.planned.is_empty()
            && self.destinations.is_empty();
        let mut unexpected_paths = BTreeSet::new();
        let mut missing_paths = BTreeSet::new();
        let pair = before.git.as_ref().zip(self.git.as_ref());
        let head_changed = pair.map(|(a, b)| a.head != b.head);
        let branch_changed = pair.map(|(a, b)| a.branch != b.branch);
        if let Some((old, new)) = pair {
            let mut expected = old.changes.clone();
            for (path, action) in &before.destinations {
                let xy = if action == "create" { "??" } else { ".M" };
                expected.insert(path.clone(), vec![xy.to_owned()]);
            }
            for (path, xy) in &expected {
                if new.changes.get(path) != Some(xy) {
                    missing_paths.insert(path.clone());
                }
            }
            for (path, xy) in &new.changes {
                if expected.get(path) != Some(xy) {
                    unexpected_paths.insert(path.clone());
                }
            }
        }
        let matches_expected_status = before.readiness == "eligible"
            && !before.destinations.is_empty()
            && !before.planned.is_empty()
            && selected_converged
            && head_changed == Some(false)
            && branch_changed == Some(false)
            && pair.is_some_and(|(a, _)| a.head.is_some() && a.changes.is_empty())
            && unexpected_paths.is_empty()
            && missing_paths.is_empty()
            && added.is_empty()
            && difference(&before.planned, &removed).is_empty();
        Delta {
            added,
            removed,
            head_changed,
            branch_changed,
            unexpected_paths,
            missing_paths,
            selected_converged,
            matches_expected_status,
        }
    }
}

#[derive(Deserialize)]
struct Envelope {
    qualification: Report,
    complete: bool,
    mode: String,
}

fn baseline(path: &Path) -> Result<Report> {
    const LIMIT: u64 = 64 * 1024 * 1024;
    let meta = std::fs::symlink_metadata(path)?;
    ensure!(
        meta.is_file() && !super::discover::linked(&meta) && meta.len() <= LIMIT,
        "expected a regular baseline file up to 64 MiB"
    );
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= LIMIT, "oversized baseline");
    let input = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    let saved: Envelope = serde_json::from_slice(input).context("invalid qualification JSON")?;
    ensure!(
        saved.complete && saved.mode == "dry-run" && saved.qualification.schema == SCHEMA,
        "expected a complete v1 qualification preview"
    );
    Ok(saved.qualification)
}

impl Report {
    pub(super) fn build(scope: &Scope<'_>, response: &Response<'_>) -> Result<Self> {
        let mut selectors = BTreeSet::new();
        for target in &scope.request.options.targets {
            selectors.insert(match target {
                FacadeFixTarget::Issue(code) => format!("code:{}", code.as_str()),
                FacadeFixTarget::Group(group) => format!("group:{group}"),
                FacadeFixTarget::ReplaceManaged(_) => anyhow::bail!("invalid fleet selector"),
            });
        }
        if selectors.is_empty() {
            selectors.insert("all".to_owned());
        }
        let execution = response.execution.as_ref().context("missing preview")?;
        let mut repositories = BTreeMap::new();
        for (row, preview) in response.results.iter().zip(scope.plans) {
            let outcome = execution
                .repositories
                .iter()
                .find(|item| item.name == row.name)
                .context("missing readiness")?;
            let (git, git_error) = match observe(row.root) {
                Ok(status) => (Some(status), None),
                Err(error) => (None, Some(error.to_string())),
            };
            let mut destinations = BTreeMap::new();
            if let Some(result) = &preview.result {
                for change in &result.plan.changes {
                    let path = change.path.to_str().context("invalid destination")?;
                    let action = if change.created { "create" } else { "modify" };
                    destinations.insert(path.replace('\\', "/"), action.to_owned());
                }
            }
            let mut findings = Vec::new();
            let mut planned = Vec::new();
            for issue in &row.issues {
                let item = Finding {
                    severity: issue.severity.into(),
                    code: issue.code.into(),
                    path: issue.path.map(Path::to_owned),
                    message: issue.message.into(),
                };
                if issue.planned == Some(true) {
                    planned.push(item.clone());
                }
                findings.push(item);
            }
            repositories.insert(
                row.name.to_owned(),
                Snapshot {
                    readiness: outcome.status.to_owned(),
                    git,
                    git_error,
                    destinations,
                    findings,
                    planned,
                },
            );
        }
        let mut report = Self {
            schema: SCHEMA.to_owned(),
            root: response.root.to_owned(),
            selectors,
            repositories,
            comparison: None,
        };
        if let Some(path) = scope.request.baseline {
            let old = baseline(path)?;
            ensure!(
                response.complete
                    && old.root == report.root
                    && old.selectors == report.selectors
                    && old.repositories.keys().eq(report.repositories.keys()),
                "qualification scope or selectors differ"
            );
            let mut changes = BTreeMap::new();
            for (name, current) in &report.repositories {
                changes.insert(name.clone(), current.compare(&old.repositories[name]));
            }
            report.comparison = Some(changes);
        }
        Ok(report)
    }

    pub(super) fn render(&self, output: Output) -> Result<()> {
        for (name, row) in &self.repositories {
            output.line(format!("qualification {name:?} | {}", row.readiness))?;
            if let Some(g) = &row.git {
                output.line(format!(
                    "  branch {:?} HEAD {:?} upstream {:?} ahead {:?} behind {:?}",
                    g.branch, g.head, g.upstream, g.ahead, g.behind
                ))?;
                output.line(format!(
                    "  staged {} unstaged {} untracked {} conflicted {}",
                    g.staged, g.unstaged, g.untracked, g.conflicted
                ))?;
                for (path, xy) in &g.changes {
                    output.line(format!("  {} {path:?}", xy.join(",")))?;
                }
            } else {
                output.line(format!("  Git unavailable: {:?}", row.git_error))?;
            }
            for (path, action) in &row.destinations {
                output.line(format!("  {action} {path:?}"))?;
            }
            if let Some(delta) = self.comparison.as_ref().and_then(|rows| rows.get(name)) {
                output.line(format!(
                    "  findings +{} -{} | converged {} | matches expected status {}",
                    delta.added.len(),
                    delta.removed.len(),
                    delta.selected_converged,
                    delta.matches_expected_status
                ))?;
                output.line(format!(
                    "  unexpected {:?} missing {:?}",
                    delta.unexpected_paths, delta.missing_paths
                ))?;
            }
        }
        Ok(())
    }
}
