//! A separate observation for reporting. Never used to grant write access.
use super::{read, repository};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};

#[derive(Default, Deserialize, Serialize)]
pub(crate) struct Status {
    pub branch: Option<String>,
    pub head: Option<String>,
    pub upstream: Option<String>,
    pub ahead: Option<usize>,
    pub behind: Option<usize>,
    pub staged: usize,
    pub unstaged: usize,
    pub untracked: usize,
    pub conflicted: usize,
    pub clean: bool,
    pub changes: BTreeMap<String, Vec<String>>,
}

pub(crate) fn observe(root: &Path) -> Result<Status> {
    repository(root)?;
    let args = [
        "status",
        "--porcelain=v2",
        "--branch",
        "--ahead-behind",
        "--no-renames",
        "--untracked-files=all",
        "--ignore-submodules=all",
        "-z",
    ];
    parse(&read(root, &args, &[])?)
}

fn parse(bytes: &[u8]) -> Result<Status> {
    let mut status = Status::default();
    let mut oid = None;
    let mut branch = None;
    let text = std::str::from_utf8(bytes).context("non-UTF-8 Git status")?;
    ensure!(text.ends_with('\0'), "truncated Git status");
    for line in text.split_terminator('\0') {
        if let Some(header) = line.strip_prefix("# ") {
            let (field, value) = header.split_once(' ').context("invalid Git header")?;
            match field {
                "branch.oid" => oid = Some(value),
                "branch.head" => branch = Some(value),
                "branch.upstream" => status.upstream = Some(value.to_owned()),
                "branch.ab" => {
                    let (a, b) = value.split_once(' ').context("invalid Git counts")?;
                    status.ahead = Some(a.strip_prefix('+').context("invalid ahead")?.parse()?);
                    status.behind = Some(b.strip_prefix('-').context("invalid behind")?.parse()?);
                },
                _ => {},
            }
            continue;
        }
        // Limit splitting to the fixed fields. Paths may contain spaces, tabs or newlines.
        let (xy, path) = if let Some(path) = line.strip_prefix("? ") {
            status.untracked += 1;
            ("??", path)
        } else {
            let (kind, rest) = line.split_once(' ').context("invalid Git record")?;
            let (xy, fields) = rest.split_once(' ').context("missing Git status")?;
            ensure!(xy.is_ascii() && xy.len() == 2, "invalid Git status");
            let count = match kind {
                "1" => {
                    status.staged += usize::from(!xy.starts_with('.'));
                    status.unstaged += usize::from(!xy.ends_with('.'));
                    7
                },
                "u" => {
                    status.conflicted += 1;
                    9
                },
                _ => bail!("unexpected Git record"),
            };
            let path = fields
                .splitn(count, ' ')
                .nth(count - 1)
                .context("missing Git path")?;
            (xy, path)
        };
        ensure!(!path.is_empty(), "empty Git path");
        // A staged deletion can coexist with an untracked file at the same path.
        status
            .changes
            .entry(path.to_owned())
            .or_default()
            .push(xy.to_owned());
    }
    let oid = oid.context("missing Git HEAD")?;
    let branch = branch.context("missing Git branch")?;
    if oid != "(initial)" {
        status.head = Some(oid.to_owned());
    }
    if branch != "(detached)" {
        status.branch = Some(branch.to_owned());
    }
    status.clean = status.changes.is_empty();
    Ok(status)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracking_and_mixed_paths() -> Result<()> {
        let s = parse(b"# branch.oid abc\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +2 -3\x001 MM N... 1 2 3 a b a b\0? x\ny\0u UU N... 1 2 3 4 a b c conflict\0")?;
        assert_eq!((s.ahead, s.behind), (Some(2), Some(3)));
        assert_eq!(s.upstream.as_deref(), Some("origin/main"));
        assert_eq!(
            (s.staged, s.unstaged, s.untracked, s.conflicted),
            (1, 1, 1, 1)
        );
        assert_eq!(s.changes["a b"], ["MM"]);
        assert_eq!(s.changes["x\ny"], ["??"]);
        assert_eq!(s.changes["conflict"], ["UU"]);
        Ok(())
    }

    #[test]
    fn staged_deletion_with_untracked_replacement() -> Result<()> {
        let s = parse(b"# branch.oid abc\0# branch.head main\x001 D. N... 1 2 3 a b x\0? x\0")?;
        assert_eq!(s.changes["x"], ["D.", "??"]);
        assert_eq!((s.staged, s.untracked), (1, 1));
        assert!(!s.clean);
        Ok(())
    }

    #[test]
    fn invalid_status_is_never_clean() {
        assert!(parse(b"").is_err());
        assert!(parse(b"# branch.head main\0# branch.oid abc\0? \xff\0").is_err());
        assert!(parse(b"# branch.head main\0# branch.oid abc\0? truncated").is_err());
    }
}
