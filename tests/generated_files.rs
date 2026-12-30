//! Generated files must not truncate another name for the same file.
mod common;

use std::fs;

use common::{Entry, TempProject};

const OUTPUTS: &[(&str, &[&str])] = &[
    ("rustuse-report.md", &["dev", "report"]),
    ("rustuse-fleet-report.md", &["dev", "report", "--fleet"]),
    (
        "catalog.md",
        &["catalog", "generate", "--output", "catalog.md"],
    ),
    ("rustuse.toml", &["init", "--force"]),
];

#[test]
fn generated_files_replace_only_the_requested_hard_link() {
    for &(file, args) in OUTPUTS {
        let project = TempProject::root_with_facade("demo");
        let root = project.path().join("use-demo");
        let manifest = root.join("Cargo.toml");
        let original = fs::read(&manifest).unwrap();
        let output = root.join(file);
        fs::hard_link(&manifest, &output).unwrap();
        for _ in 0..2 {
            Entry::Cargo.json(&root, args, 0);
            assert_eq!(fs::read(&manifest).unwrap(), original, "{file}");
            assert_ne!(fs::read(&output).unwrap(), original);
        }
    }
}

#[cfg(unix)]
#[test]
fn generated_files_refuse_live_and_dangling_symbolic_links() {
    for &(file, args) in OUTPUTS {
        for present in [true, false] {
            let project = TempProject::root_with_facade("demo");
            let root = project.path().join("use-demo");
            let outside = project.path().join("sentinel");
            if present {
                fs::write(&outside, "keep").unwrap();
            }
            std::os::unix::fs::symlink(&outside, root.join(file)).unwrap();
            let result = Entry::Rustuse.json(&root, args, 1);
            assert_eq!(result["status"], "error");
            assert!(root.join(file).is_symlink());
            assert_eq!(fs::read(&outside).ok(), present.then(|| b"keep".to_vec()));
            assert!(!root.join(".rustuse").exists());
        }
    }
}

#[test]
fn markdown_output_cannot_overwrite_project_metadata() {
    for name in ["Cargo.toml", "Cargo.lock", "rustuse.toml", "rustuse.lock"] {
        let project = TempProject::root_with_facade("demo");
        project.write(name, "# user content\n");
        for command in [["dev", "report"], ["catalog", "generate"]] {
            let result = Entry::Rustuse.json(
                project.path(),
                &[command[0], command[1], "--output", name],
                1,
            );
            assert!(result["message"].as_str().unwrap().contains(name));
            assert_eq!(
                fs::read(project.path().join(name)).unwrap(),
                b"# user content\n"
            );
        }
    }
}

#[test]
fn blocked_tracking_paths_leave_configuration_and_siblings_intact() {
    for blocker in [".rustuse", ".rustuse/cache", ".rustuse/snapshots"] {
        for existing in [true, false] {
            let project = TempProject::new();
            project.write(blocker, "keep");
            if existing {
                project.write("rustuse.toml", "# original");
            }
            for flags in [&["--dry-run"][..], &[]] {
                let mut args = vec!["init"];
                if existing {
                    args.push("--force");
                }
                args.extend_from_slice(flags);
                let result = Entry::Rustuse.json(project.path(), &args, 1);
                assert_eq!(result["status"], "error");
                assert_eq!(
                    fs::read(project.path().join("rustuse.toml")).ok(),
                    existing.then(|| b"# original".to_vec())
                );
                assert_eq!(fs::read(project.path().join(blocker)).unwrap(), b"keep");
                assert!(!project.path().join(".rustuse/cache").is_dir());
                assert!(!project.path().join(".rustuse/snapshots").is_dir());
            }
        }
    }
}

#[cfg(any(unix, windows))]
#[test]
fn init_rejects_linked_tracking_directories() {
    let project = TempProject::new();
    project.create_dir("outside");
    let outside = project.path().join("outside");
    let link = project.path().join(".rustuse");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    #[cfg(windows)]
    assert!(
        std::process::Command::new("cmd.exe")
            .args(["/D", "/C", "mklink", "/J"])
            .arg(&link)
            .arg(&outside)
            .status()
            .unwrap()
            .success()
    );
    let result = Entry::Rustuse.json(project.path(), &["init"], 1);
    assert_eq!(result["status"], "error");
    assert_eq!(fs::read_dir(outside).unwrap().count(), 0);
    assert!(!project.path().join("rustuse.toml").exists());
    #[cfg(windows)]
    fs::remove_dir(link).unwrap();
}

#[test]
fn read_only_files_are_never_replaced_or_left_with_staged_outputs() {
    for &(file, args) in OUTPUTS {
        let project = TempProject::new();
        project.write(file, "# original\n");
        let target = project.path().join(file);
        let original = fs::metadata(&target).unwrap().permissions();
        let mut locked = original.clone();
        locked.set_readonly(true);
        fs::set_permissions(&target, locked).unwrap();
        let result = Entry::Plugin.json(project.path(), args, 1);
        assert_eq!(result["status"], "error");
        assert_eq!(fs::read(&target).unwrap(), b"# original\n");
        assert_eq!(fs::read_dir(project.path()).unwrap().count(), 1);
        fs::set_permissions(target, original).unwrap();
    }
}
