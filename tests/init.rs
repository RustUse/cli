//! `init --dry-run` must not create files.

mod common;

use common::{CliBinary, TempProject, run_raw_in};

#[test]
fn init_dry_run_creates_no_files() {
    let project = TempProject::new();
    let bin = CliBinary::rustuse();

    let output = run_raw_in(&bin, project.path(), &["init", "--dry-run"]);

    assert!(output.status.success(), "init --dry-run should succeed");
    assert!(
        !project.path().join("rustuse.toml").exists(),
        "init --dry-run must not write rustuse.toml"
    );
    assert!(
        !project.path().join(".rustuse").exists(),
        "init --dry-run must not create tracking directories"
    );
}

#[test]
fn existing_config_preserves_dry_run_status_and_contents() {
    let project = TempProject::new();
    project.write("rustuse.toml", "# user settings\n");
    for entry in common::ENTRIES {
        let mut args = vec!["init", "--cargo-first", "--dry-run"];
        for status in ["exists", "planned"] {
            let preview = entry.json(project.path(), &args, 0);
            assert_eq!(preview["status"], status);
            assert_eq!(preview["dry_run"], true);
            assert_eq!(preview["project"]["default_adoption"], "cargo");
            assert_eq!(
                std::fs::read(project.path().join("rustuse.toml")).unwrap(),
                b"# user settings\n"
            );
            assert!(!project.path().join(".rustuse").exists());
            args.push("--force");
        }
    }
}
