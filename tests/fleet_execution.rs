//! All writes here target disposable Git repositories.
mod common;
use common::{ENTRIES, Entry, TempProject};
use std::{fs, path::Path, process::Command};

fn git(root: &Path, args: &[&str]) -> Vec<u8> {
    let result = Command::new("git")
        .current_dir(root)
        .args([
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.autocrlf=false",
        ])
        .args(args)
        .output()
        .unwrap_or_else(|error| panic!("fixture setup failed {error}"));
    assert!(result.status.success(), "{args:?}: {result:?}");
    result.stdout
}
fn repo(root: &Path, name: &str) {
    let path = root.join(name);
    fs::create_dir_all(path.join("crates"))
        .unwrap_or_else(|error| panic!("fixture setup failed {error}"));
    fs::write(path.join("Cargo.toml"), format!("[package]\nname = '{name}'\nversion = '0.1.7'\n\n[workspace]\nmembers = []\nresolver = '3'\n")).unwrap_or_else(|error|panic!("fixture setup failed {error}"));
    fs::write(path.join(".editorconfig"), "local\n")
        .unwrap_or_else(|error| panic!("fixture setup failed {error}"));
    git(&path, &["init", "-q"]);
    git(&path, &["add", "."]);
    git(&path, &["commit", "-qm", "fixture"]);
}
const WRITE: &[&str] = &[
    "dev",
    "fix",
    "--fleet",
    "--group",
    "managed-files",
    "--write",
    "--yes",
];
#[test]
fn authorized_aliases_apply_the_preview_and_converge() {
    for (entry, command) in ENTRIES.into_iter().zip(["fix", "repair", "fix"]) {
        let project = TempProject::new();
        let root = project.path();
        repo(root, "use-demo");
        let path = root.join("use-demo");
        fs::write(path.join("notes"), "unrelated").unwrap();
        let mut args = WRITE.to_vec();
        args[1] = command;
        let preview = entry.json(root, &args[..5], 0);
        assert_eq!(preview["execution"]["eligible"], 1, "{preview}");
        assert!(!path.join("deny.toml").exists());
        let result = entry.json(root, &args, 0);
        assert_eq!(result["command"], format!("dev {command}"));
        assert_eq!(result["execution"]["verified"], 1);
        assert_eq!(result["files_created"], preview["new_files"]);
        assert_eq!(result["results"][0]["plan"], preview["results"][0]["plan"]);
        assert!(path.join("deny.toml").is_file());
        assert_eq!(
            fs::read_to_string(path.join(".editorconfig")).unwrap(),
            "local\n"
        );
        assert_eq!(fs::read_to_string(path.join("notes")).unwrap(), "unrelated");
        assert!(git(&path, &["diff", "--cached", "--name-only"]).is_empty());
        assert!(
            !fs::read_dir(path).unwrap().any(|e| e
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".tmp"))
        );
        let again = entry.json(root, &args, 0);
        assert_eq!(again["files_written"], 0);
        assert_eq!(again["execution"]["status"], "unchanged");
    }
}

#[test]
fn blocked_scope_never_stages_and_exact_inclusion_is_ordered() {
    let project = TempProject::new();
    let root = project.path();
    repo(root, "use-b");
    repo(root, "use-a");
    project.create_dir("use-incomplete");
    let entry = Entry::Rustuse;
    let result = entry.json(root, WRITE, 1);
    assert_eq!(result["execution"]["status"], "blocked");
    assert_eq!(result["execution"]["attempted"], 0);
    assert!(!root.join("use-a/deny.toml").exists());
    for name in [
        "use-unknown",
        "use-A",
        "../use-a",
        "use-*",
        "/use-b",
        "use-a/../use-b",
        "",
    ] {
        let mut args = WRITE.to_vec();
        args.extend(["--repo", name]);
        entry.json(root, &args, 1);
        assert!(!root.join("use-a/deny.toml").exists());
    }
    let mut args = WRITE.to_vec();
    args.extend(["--repo", "use-b", "--repo", "use-b"]);
    entry.json(root, &args, 1);
    args.pop();
    args.push("use-a");
    let result = entry.json(root, &args, 0);
    assert_eq!(result["execution"]["verified"], 2);
    assert_eq!(result["results"][0]["name"], "use-a");
    assert_eq!(result["execution"]["inventory_facades"], 3);
    assert_eq!(
        fs::read_dir(root.join("use-incomplete")).unwrap().count(),
        0
    );
}

const MANIFEST: &[&str] = &[
    "dev",
    "repair",
    "--fleet",
    "--code",
    "missing-docs-rs-all-features",
    "--write",
    "--yes",
];
#[test]
fn manifest_repair_preserves_versions_and_unrelated_staged_changes() {
    let project = TempProject::new();
    let root = project.path();
    repo(root, "use-a");
    let path = root.join("use-a");
    fs::write(path.join("notes"), "keep").unwrap();
    git(&path, &["add", "notes"]);
    let index = git(&path, &["ls-files", "--stage"]);
    let result = Entry::Cargo.json(root, MANIFEST, 0);
    assert_eq!(result["files_written"], 1, "{result}");
    let text = fs::read_to_string(path.join("Cargo.toml")).unwrap();
    assert!(text.contains("0.1.7") && text.contains("all-features"));
    assert_eq!(git(&path, &["ls-files", "--stage"]), index);
    assert_eq!(Entry::Cargo.json(root, MANIFEST, 0)["files_written"], 0);
}
#[test]
fn protect_staged_unstaged_untracked_and_hard_linked_manifests() {
    for case in ["staged", "unstaged", "untracked", "hardlink", "assume"] {
        let project = TempProject::new();
        let root = project.path();
        repo(root, "use-a");
        let path = root.join("use-a");
        let manifest = path.join("Cargo.toml");
        if case == "hardlink" {
            fs::hard_link(&manifest, root.join("alias")).unwrap();
        } else {
            let original = fs::read_to_string(&manifest).unwrap();
            fs::write(&manifest, format!("{original}# local\n")).unwrap();
            match case {
                "staged" => {
                    git(&path, &["add", "Cargo.toml"]);
                },
                "untracked" => {
                    git(&path, &["rm", "--cached", "Cargo.toml"]);
                },
                "assume" => {
                    git(&path, &["update-index", "--assume-unchanged", "Cargo.toml"]);
                },
                _ => {},
            }
        }
        let before = fs::read(&manifest).unwrap();
        let result = Entry::Rustuse.json(root, MANIFEST, 1);
        assert_eq!(result["execution"]["blocked"], 1, "{case}");
        assert_eq!(fs::read(&manifest).unwrap(), before);
    }
}

#[test]
fn legacy_repairs_preserve_layout_and_detached_head() {
    let project = TempProject::new();
    let root = project.path();
    repo(root, "use-old");
    let path = root.join("use-old");
    project.write(
        "use-old/Cargo.toml",
        "[workspace]\nmembers=['crates/*']\nresolver='3'\n",
    );
    project.write(
        "use-old/crates/use-old/Cargo.toml",
        "[package]\nname='use-old'\nversion='0.1.0'\n",
    );
    git(&path, &["add", "."]);
    git(&path, &["commit", "-qm", "legacy"]);
    git(&path, &["checkout", "--detach", "-q"]);
    let before = git(&path, &["rev-parse", "HEAD"]);
    let manifest = fs::read(path.join("Cargo.toml")).unwrap();
    let result = Entry::Rustuse.json(root, WRITE, 0);
    assert_eq!(result["execution"]["verified"], 1);
    assert_eq!(result["results"][0]["architecture"], "legacy-virtual");
    assert_eq!(fs::read(path.join("Cargo.toml")).unwrap(), manifest);
    assert_eq!(git(&path, &["rev-parse", "HEAD"]), before);
}

#[test]
fn no_implicit_authorization_or_scope_expansion() {
    let project = TempProject::new();
    let root = project.path();
    let entry = Entry::Rustuse;
    assert_eq!(entry.json(root, WRITE, 1)["execution"]["status"], "blocked");
    repo(root, "use-a");
    for mode in ["--non-interactive", "--quiet", "--verbose"] {
        let result = entry.json(
            root,
            &["dev", "fix", "--fleet", "--all", "--write", mode],
            1,
        );
        assert!(result["message"].as_str().unwrap().contains("unauthorized"));
    }
    let preview = entry.json(root, &["dev", "repair", "--fleet", "--all", "--yes"], 0);
    assert_eq!(preview["files_written"], 0);
    assert!(!root.join("use-a/deny.toml").exists());
    assert_eq!(
        entry
            .run(root, &["dev", "fix", "--repo", "use-a", "--all"])
            .status
            .code(),
        Some(2)
    );
}
