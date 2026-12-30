//! `docs` subcommand surface.

mod common;

use common::{CliBinary, run_raw, run_success};

#[test]
fn docs_without_name_returns_root_url() {
    let bin = CliBinary::rustuse();
    let stdout = run_success(&bin, &["docs"]);
    assert!(
        stdout.contains("https://rustuse.org/"),
        "missing root docs URL:\n{stdout}"
    );
}

#[test]
fn docs_with_name_keeps_named_surface() {
    let bin = CliBinary::rustuse();
    let stdout = run_success(&bin, &["docs", "use-geometry"]);

    assert!(
        stdout.contains("https://rustuse.org/use-geometry/"),
        "docs output missing named URL:\n{stdout}"
    );
}

#[test]
fn docs_json_mode_returns_machine_record() {
    let bin = CliBinary::rustuse();
    let output = run_raw(&bin, &["--json", "docs", "use-geometry"]);

    assert!(
        output.status.success(),
        "docs in json mode should succeed, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("\"command\":\"docs\""),
        "json output missing command field:\n{stdout}"
    );
}

#[test]
fn docs_target_flags_require_a_name_and_must_be_exclusive() {
    let bin = CliBinary::rustuse();
    for args in [
        vec!["docs", "--api"],
        vec!["docs", "--workspace"],
        vec!["docs", "use-math", "--api", "--workspace"],
    ] {
        let result = run_raw(&bin, &args);
        assert_eq!(result.status.code(), Some(2), "{args:?}");
        assert!(result.stdout.is_empty());
    }
}

#[test]
fn docs_returns_a_named_target_or_a_structured_failure() {
    let project = common::TempProject::new();
    for entry in common::ENTRIES {
        for kind in ["api", "workspace"] {
            let response = entry.json(
                project.path(),
                &["docs", "use-math", &format!("--{kind}")],
                0,
            );
            assert_eq!(response["kind"], kind);
            assert!(response["url"].as_str().unwrap().contains("/use-math/"));
        }
        let missing = entry.json(project.path(), &["docs", "use-geometry", "--workspace"], 1);
        assert_eq!(missing["command"], "docs");
        assert_eq!(missing["status"], "error");
        assert!(
            missing["message"]
                .as_str()
                .unwrap()
                .contains("no workspace")
        );
    }
}
