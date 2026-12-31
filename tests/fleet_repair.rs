mod common;
use common::{ENTRIES, TempProject};

#[test]
fn fleet_plan_is_the_single_facade_plan_for_each_selector() {
    let project = TempProject::root_with_facade("demo");
    let root = project.path();
    project.write("use-demo/.editorconfig", "custom\n");
    for entry in ENTRIES {
        for selection in [
            vec!["--all"],
            vec!["--code", "missing-workspace"],
            vec!["--group", "workspace-shape", "--group", "facade-wiring"],
            vec![
                "--group",
                "managed-files",
                "--code",
                "missing-docs-rs-all-features",
            ],
            vec!["--code", "missing-git-repository"],
        ] {
            for cmd in ["fix", "repair"] {
                let mut args = vec!["dev", cmd];
                args.extend(&selection);
                let single = entry.json(&root.join("use-demo"), &args, 0);
                args.push("--fleet");
                let fleet = entry.json(root, &args, 0);
                assert_eq!(fleet["command"], format!("dev {cmd}"));
                assert_eq!(fleet["results"][0]["plan"], single);
                assert_eq!(fleet["files_changed"], single["files_changed"]);
                assert_eq!(fleet["new_files"], single["new_files"]);
                assert_eq!(fleet["files_written"], 0);
                assert_eq!(fleet["files_created"], 0);
                if selection.contains(&"missing-git-repository") {
                    assert_eq!(fleet["planned_issues"], 0);
                    assert_eq!(single["skipped"][0]["reason"], "manual review required");
                }
            }
        }
    }
}
