//! Read-only Git checks. Avoid refreshing the index or following ambient repository overrides.
use crate::rustuse::facade::fix::model::FacadeFixPlan;
use anyhow::{Context, Result, ensure};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct State {
    git_dir: PathBuf,
    head: Vec<u8>,
    index: Vec<u8>,
    pub unrelated_changes: bool,
}

fn read(root: &Path, args: &[&str], paths: &[PathBuf]) -> Result<Vec<u8>> {
    let mut git = Command::new("git");
    for (name, _) in std::env::vars_os() {
        if name
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("GIT_")
        {
            git.env_remove(name);
        }
    }
    let result = git
        .current_dir(root)
        .stdin(Stdio::null())
        .args([
            "--no-optional-locks",
            "--literal-pathspecs",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.untrackedCache=false",
        ])
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .args(args)
        .args((!paths.is_empty()).then_some("--"))
        .args(paths)
        .output()
        .context("Git unavailable")?;
    ensure!(result.status.success(), "Git could not verify worktree");
    Ok(result.stdout)
}

fn location(root: &Path, arg: &str) -> Result<PathBuf> {
    let bytes = read(root, &["rev-parse", arg], &[])?;
    let path = std::str::from_utf8(&bytes)?.trim_end_matches(['\r', '\n']);
    Ok(Path::new(path).canonicalize()?)
}

pub(crate) mod report;

fn repository(root: &Path) -> Result<PathBuf> {
    let marker = std::fs::symlink_metadata(root.join(".git")).context("missing Git metadata")?;
    ensure!(
        !crate::rustuse::fleet::discover::linked(&marker),
        "linked Git marker"
    );
    ensure!(
        location(root, "--show-toplevel")? == *root,
        "wrong Git worktree"
    );
    ensure!(
        read(
            root,
            &["rev-parse", "--show-superproject-working-tree"],
            &[]
        )?
        .is_empty(),
        "submodule worktree"
    );
    let git_dir = location(root, "--absolute-git-dir")?;
    if marker.is_file() {
        let backlink = std::fs::read_to_string(git_dir.join("gitdir"))
            .context("unverified linked worktree")?;
        ensure!(
            Path::new(backlink.trim_end()).canonicalize()? == root.join(".git").canonicalize()?,
            "worktree backlink mismatch"
        );
    } else {
        ensure!(
            git_dir == root.join(".git").canonicalize()?,
            "unexpected Git directory"
        );
    }
    Ok(git_dir)
}

pub(crate) fn inspect(plan: &FacadeFixPlan) -> Result<State> {
    let root = &plan.root;
    let git_dir = repository(root)?;
    let head = read(root, &["rev-parse", "--verify", "HEAD"], &[])?;
    ensure!(
        read(root, &["ls-files", "-u", "-z"], &[])?.is_empty(),
        "unmerged index"
    );
    let mut paths = Vec::new();
    for change in &plan.changes {
        for parent in change
            .path
            .ancestors()
            .skip(1)
            .filter(|p| !p.as_os_str().is_empty())
        {
            ensure!(
                !root.join(parent).join(".git").try_exists()?,
                "nested Git worktree"
            );
        }
        paths.push(change.path.clone());
    }
    let status = [
        "status",
        "--porcelain=v1",
        "-z",
        "--untracked-files=all",
        "--ignore-submodules=all",
    ];
    let unrelated_changes = !read(root, &status, &[])?.is_empty();
    let mut index = Vec::new();
    if !paths.is_empty() {
        ensure!(
            read(root, &status, &paths)?.is_empty(),
            "staged, modified or untracked destination"
        );
        let tracked = read(root, &["ls-files", "--stage", "-z"], &[])?;
        for record in tracked
            .split(|b| *b == 0)
            .filter(|r| r.starts_with(b"160000 "))
        {
            let sub = std::str::from_utf8(record)?
                .split_once('\t')
                .context("invalid Git link")?
                .1;
            ensure!(
                !paths.iter().any(|p| p.starts_with(sub)),
                "destination inside submodule"
            );
        }
        let mut args = status.to_vec();
        args.push("--ignored");
        ensure!(read(root, &args, &paths)?.is_empty(), "ignored destination");
        index = read(root, &["ls-files", "-v", "-z", "--stage"], &paths)?;
        for change in &plan.changes {
            let path = change
                .path
                .to_str()
                .context("invalid Git path")?
                .replace('\\', "/");
            let record = index
                .split(|b| *b == 0)
                .find(|line| line.splitn(2, |b| *b == b'\t').nth(1) == Some(path.as_bytes()));
            if change.created {
                ensure!(record.is_none(), "tracked destination is missing");
            } else {
                ensure!(
                    record.is_some_and(|r| r.starts_with(b"H 100")),
                    "destination must be an ordinary tracked file"
                );
                let blob = read(root, &["cat-file", "blob", &format!(":{path}")], &[])?;
                let original = change
                    .original_contents
                    .as_deref()
                    .context("missing original")?;
                ensure!(
                    blob == original.as_bytes()
                        || blob == original.replace("\r\n", "\n").as_bytes(),
                    "destination differs from Git index"
                );
            }
        }
    }
    Ok(State {
        git_dir,
        head,
        index,
        unrelated_changes,
    })
}
