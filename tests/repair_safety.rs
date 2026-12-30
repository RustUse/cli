//! Exercise both maintainer commands against disposable repositories only.

mod common;

use std::fs;
use std::path::Path;
use std::process::Output;

use common::{CliBinary, TempProject, run_raw_in};

fn managed(parent: &Path, command: &str, root: &str, write: bool) -> Output {
    let mut args = vec!["--json", "dev", command, root, "--group", "managed-files"];
    if write {
        args.push("--write");
    }
    run_raw_in(&CliBinary::rustuse(), parent, &args)
}

fn rejected(parent: &Path, root: &str) {
    for command in ["fix", "repair"] {
        for write in [true, false] {
            let result = managed(parent, command, root, write);
            assert!(
                !result.status.success(),
                "{command} accepted {root} (write={write})"
            );
            let error = String::from_utf8_lossy(&result.stderr);
            assert!(
                error.contains("facade") || error.contains("repair"),
                "{error}"
            );
        }
    }
}

#[test]
fn unrelated_projects_and_ambiguous_facade_roots_are_refused() {
    for (dir, manifest) in [
        ("ordinary", Some("[workspace]")),
        ("use-", Some("[workspace]")),
        ("use-missing", None),
        ("use-invalid", Some("[package")),
        (
            "use-mismatch",
            Some("[package]\nname = 'other'\n[workspace]"),
        ),
        ("use-child", Some("[package]\nname = 'use-child'")),
    ] {
        let project = TempProject::new();
        project.create_dir(dir);
        let root = project.path().join(dir);
        if let Some(contents) = manifest {
            fs::write(root.join("Cargo.toml"), contents).unwrap();
        }
        rejected(project.path(), dir);
        assert_eq!(
            fs::read_dir(root).unwrap().count(),
            usize::from(manifest.is_some())
        );
    }
}

#[test]
fn preview_write_and_repeat_are_consistent_for_both_facade_layouts() {
    for command in ["fix", "repair"] {
        for legacy in [false, true] {
            let project = TempProject::root_with_facade("demo");
            let root = project.path().join("use-demo");
            if legacy {
                project.write(
                    "use-demo/Cargo.toml",
                    "[workspace]\nmembers = ['crates/*']\n",
                );
            }
            let manifest = fs::read(root.join("Cargo.toml")).unwrap();
            let run = |write| {
                let result = managed(project.path(), command, "use-demo", write);
                assert!(
                    result.status.success(),
                    "{}",
                    String::from_utf8_lossy(&result.stderr)
                );
                serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap()
            };
            let preview = run(false);
            assert_eq!(preview["files_written"], 0);
            assert!(preview["files_changed"].as_u64().unwrap() > 0);
            assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
            let applied = run(true);
            assert_eq!(applied["files_written"], preview["files_changed"]);
            assert_eq!(run(true)["files_changed"], 0);
            assert_eq!(fs::read(root.join("Cargo.toml")).unwrap(), manifest);
            assert_eq!(
                fs::read_dir(root).unwrap().count() as u64,
                2 + applied["files_written"].as_u64().unwrap()
            );
        }
    }
}

#[test]
fn replacing_a_hard_link_preserves_the_other_name() {
    for command in ["fix", "repair"] {
        let project = TempProject::root_with_facade("demo");
        project.write("sentinel", "keep me");
        let outside = project.path().join("sentinel");
        let target = project.path().join("use-demo/.clippy.toml");
        fs::hard_link(&outside, &target).unwrap();
        let result = run_raw_in(
            &CliBinary::rustuse(),
            project.path(),
            &[
                "dev",
                command,
                "use-demo",
                "--replace-managed",
                ".clippy.toml",
                "--write",
            ],
        );
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(fs::read_to_string(outside).unwrap(), "keep me");
        assert_ne!(fs::read_to_string(target).unwrap(), "keep me");
    }
}

#[cfg(unix)]
#[test]
fn linked_or_dangling_files_are_rejected_before_writing_anything() {
    for file in ["Cargo.toml", "deny.toml"] {
        for dangling in [false, true] {
            let project = TempProject::root_with_facade("demo");
            let root = project.path().join("use-demo");
            let target = root.join(file);
            let outside = project.path().join("sentinel");
            if target.exists() {
                fs::remove_file(&target).unwrap();
            }
            if !dangling {
                fs::write(&outside, "[workspace]").unwrap();
            }
            std::os::unix::fs::symlink(&outside, &target).unwrap();
            rejected(project.path(), "use-demo");
            assert!(target.is_symlink());
            assert_eq!(outside.exists(), !dangling);
            if !dangling {
                assert_eq!(fs::read_to_string(outside).unwrap(), "[workspace]");
            }
            assert!(!root.join(".clippy.toml").exists());
        }
    }
}

#[cfg(any(unix, windows))]
#[test]
fn linked_roots_and_child_directories_are_refused() {
    // mklink treats forward slashes in an argument as command switches.
    let child = Path::new("use-demo").join("crates").join("child");
    for (link, destination, input) in [
        (Path::new("alias"), "use-demo", "alias/."),
        (child.as_path(), "outside", "use-demo"),
    ] {
        let project = TempProject::root_with_facade("demo");
        project.create_dir(destination);
        let target = project.path().join(destination);
        let path = project.path().join(link);
        #[cfg(unix)]
        std::os::unix::fs::symlink(&target, &path).unwrap();
        #[cfg(windows)]
        assert!(
            std::process::Command::new("cmd.exe")
                .args(["/D", "/C", "mklink", "/J"])
                .arg(&path)
                .arg(&target)
                .status()
                .unwrap()
                .success()
        );
        rejected(project.path(), input);
        assert!(!project.path().join("use-demo/.clippy.toml").exists());
        #[cfg(windows)]
        fs::remove_dir(path).unwrap();
    }
}

#[test]
fn non_file_destinations_abort_the_whole_repair() {
    for path in ["use-demo/deny.toml", "use-demo/crates/child/Cargo.toml"] {
        let project = TempProject::root_with_facade("demo");
        project.create_dir(path);
        rejected(project.path(), "use-demo");
        assert!(project.path().join(path).is_dir());
        assert!(!project.path().join("use-demo/.clippy.toml").exists());
    }
}
