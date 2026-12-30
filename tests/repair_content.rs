//! Repair selectors must preserve unrelated bytes and user-owned files.
mod common;

use std::fs;
use std::path::Path;

use common::{CliBinary, TempProject, run_raw_in};
use serde_json::Value;

fn run(root: &Path, command: &str, args: &[&str]) -> Value {
    let mut flags = vec!["--json", "--non-interactive", "dev", command, "."];
    flags.extend_from_slice(args);
    let result = run_raw_in(&CliBinary::rustuse(), root, &flags);
    assert!(
        result.status.success(),
        "{command} {args:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    serde_json::from_slice(&result.stdout)
        .unwrap_or_else(|error| panic!("invalid JSON for {args:?}: {error}"))
}

fn check_edit(
    root: &Path,
    command: &str,
    code: &str,
    original: &str,
    expected: &str,
) -> std::io::Result<()> {
    let path = root.join("Cargo.toml");
    fs::write(&path, original)?;
    let preview = run(root, command, &["--code", code]);
    assert_eq!(preview["files_written"], 0);
    assert_eq!(preview["files_changed"], 1, "{preview}");
    assert_eq!(fs::read_to_string(&path)?, original);
    let write = run(root, command, &["--code", code, "--write"]);
    assert_eq!(write["files_written"], 1, "{write}");
    assert_eq!(fs::read_to_string(&path)?, expected);
    assert_eq!(
        run(root, command, &["--code", code, "--write"])["files_written"],
        0
    );
    assert_eq!(fs::read_to_string(path)?, expected);
    Ok(())
}

#[test]
fn workspace_selector_preserves_comments_order_crlf_and_custom_members() {
    let project = TempProject::root_with_facade("demo");
    let root = project.path().join("use-demo");
    let source = "# header\r\n[package]\r\nname='use-demo'\r\nversion = '0.1.0'\r\n\r\n[workspace]\r\nmembers = ['tools', 'crates/*'] # ours\r\nresolver  =  '2' # pinned\r\n\r\n[profile.dev]\r\nopt-level=1";
    check_edit(
        &root,
        "fix",
        "missing-workspace-default-members",
        source,
        &source.replace("# pinned", "# pinned\r\ndefault-members = [\".\"]"),
    )
    .unwrap();
}

#[test]
fn docs_and_lint_repairs_are_independent_in_root_and_child() {
    let project = TempProject::root_with_facade("demo");
    let root = project.path().join("use-demo");
    let source = r"[package]
name = 'use-demo'
publish = false
license = 'Proprietary'
# keep this assignment
homepage='https://example.dev'

[workspace]
[workspace.lints.rust]
unsafe_code='forbid'

[package.metadata.docs.rs]
all-features  = false # target
rustdoc-args = ['--cfg', 'docsrs']

[lints]
workspace=false # unchanged

";
    let child = source.replace("use-demo", "use-child").replace(
        "[workspace]\n[workspace.lints.rust]\nunsafe_code='forbid'\n",
        "",
    );
    project.write("use-demo/Cargo.toml", source);
    project.write("use-demo/crates/use-child/Cargo.toml", &child);
    let result = run(
        &root,
        "repair",
        &["--code", "invalid-docs-rs-all-features", "--write"],
    );
    assert_eq!(result["files_written"], 2);
    for (path, before) in [
        ("Cargo.toml", source),
        ("crates/use-child/Cargo.toml", child.as_str()),
    ] {
        assert_eq!(
            fs::read_to_string(root.join(path)).unwrap(),
            before.replace("false # target", "true # target")
        );
    }
    let result = run(
        &root,
        "fix",
        &["--code", "invalid-lints-workspace", "--write"],
    );
    assert_eq!(result["files_written"], 2);
    assert_eq!(
        fs::read_to_string(root.join("Cargo.toml")).unwrap(),
        source
            .replace("false # target", "true # target")
            .replace("workspace=false", "workspace=true")
    );
}

#[test]
fn dependency_path_edit_preserves_requirements_flags_and_other_sources() {
    let project = TempProject::root_with_facade("demo");
    project.write(
        "use-demo/crates/use-x/Cargo.toml",
        "[package]\nname='use-x'\nversion='0.2.0'\n",
    );
    let root = project.path().join("use-demo");
    let source = r"[workspace]
members=['crates/*']
[workspace.dependencies]
use-x = { path = 'crates/old', version = '^0.1', default-features = false, features = ['extra'] } # keep
external = { git = 'https://example.org/other', branch = 'main' }
";
    check_edit(
        &root,
        "repair",
        "invalid-workspace-dependency-path",
        source,
        &source.replace("'crates/old'", "\"crates/use-x\""),
    )
    .unwrap();
}

#[test]
fn feature_repair_only_appends_missing_members() {
    let project = TempProject::root_with_facade("demo");
    project.write(
        "use-demo/crates/use-x/Cargo.toml",
        "[package]\nname='use-x'\nversion='0.1.0'\n",
    );
    let root = project.path().join("use-demo");
    let source = r"[package]
name='use-demo'
version='0.1.0'
[workspace]
[dependencies]
use-x = { path = 'crates/use-x', optional = true }
[features]
default=['custom']
custom=[]
full = ['custom'] # keep
x = ['custom', 'dep:use-x']
";
    check_edit(
        &root,
        "fix",
        "missing-full-feature-member",
        source,
        &source.replace("full = ['custom']", "full = ['custom', \"x\"]"),
    )
    .unwrap();
}

#[test]
fn managed_templates_require_per_file_consent_to_replace_user_content() {
    for command in ["fix", "repair"] {
        let project = TempProject::root_with_facade("demo");
        let root = project.path().join("use-demo");
        project.write("use-demo/deny.toml", "# private policy\r\n");
        project.write("use-demo/.editorconfig", "custom\n");
        for selector in [
            &["--group", "managed-files", "--write"][..],
            &["--all", "--write"],
            &["--code", "invalid-managed-file", "--write"],
        ] {
            let result = run(&root, command, selector);
            assert_eq!(
                fs::read(root.join("deny.toml")).unwrap(),
                b"# private policy\r\n"
            );
            assert_eq!(fs::read(root.join(".editorconfig")).unwrap(), b"custom\n");
            assert!(root.join(".clippy.toml").is_file());
            assert_eq!(result["status"], "review");
            let preserved = result["skipped"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|skip| skip["code"] == "invalid-managed-file")
                .map(|skip| skip["path"].as_str().unwrap())
                .collect::<Vec<_>>();
            assert_eq!(preserved, [".editorconfig", "deny.toml"], "{result}");
        }
        let preview = run(&root, command, &["--replace-managed", "deny.toml"]);
        assert_eq!(preview["files_changed"], 1);
        assert_eq!(preview["files_written"], 0);
        assert_eq!(
            fs::read(root.join("deny.toml")).unwrap(),
            b"# private policy\r\n"
        );
        let args = ["--replace-managed", "deny.toml", "--write"];
        assert_eq!(run(&root, command, &args)["files_written"], 1);
        assert_eq!(run(&root, command, &args)["files_changed"], 0);
        assert_eq!(fs::read(root.join(".editorconfig")).unwrap(), b"custom\n");
        assert_eq!(
            fs::read_to_string(root.join("deny.toml"))
                .unwrap()
                .replace("\r\n", "\n"),
            include_str!("../src/templates/facade/deny.toml").replace("\r\n", "\n")
        );
    }
}

#[test]
fn replacement_rejects_unregistered_names_and_never_creates_files() {
    let project = TempProject::root_with_facade("demo");
    let root = project.path().join("use-demo");
    for command in ["fix", "repair"] {
        for bad in [
            "Cargo.toml",
            "../deny.toml",
            "./deny.toml",
            "crates/use-a/deny.toml",
            "DENY.TOML",
        ] {
            let output = run_raw_in(
                &CliBinary::rustuse(),
                &root,
                &["dev", command, "--replace-managed", bad, "--write"],
            );
            assert!(!output.status.success(), "accepted {bad}");
        }
        let result = run(
            &root,
            command,
            &["--replace-managed", "deny.toml", "--write"],
        );
        assert_eq!(result["files_written"], 0);
        assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
    }
}

#[test]
fn skipped_managed_edits_are_visible_in_human_output() {
    let project = TempProject::complete_facade();
    let root = project.path().join("use-quant");
    project.write("use-quant/.editorconfig", "important\n");
    let output = run_raw_in(
        &CliBinary::rustuse(),
        &root,
        &["dev", "repair", "--all", "--write"],
    );
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    for detail in [
        "status: review",
        "files written: 0",
        "--replace-managed .editorconfig",
    ] {
        assert!(stdout.contains(detail), "{stdout}");
    }
    assert_eq!(
        fs::read(root.join(".editorconfig")).unwrap(),
        b"important\n"
    );
}

#[test]
fn blocked_edits_leave_conflicting_values_intact() {
    let project = TempProject::root_with_facade("demo");
    let root = project.path().join("use-demo");
    let original = r"[package]
name='use-demo'
publish=false
metadata='custom'
license='Proprietary'
[workspace]
members=['tools']
[workspace.package]
license='MIT'
[workspace.lints.rust]
unsafe_code='forbid'
[lints.rust]
unused='deny'
";
    project.write("use-demo/Cargo.toml", original);
    for code in [
        "missing-lints-workspace",
        "missing-docs-rs-all-features",
        "invalid-package-publish",
        "package-field-not-inherited",
        "missing-package-categories",
    ] {
        let result = run(&root, "fix", &["--code", code, "--write"]);
        assert_eq!(result["files_written"], 0, "{result}");
        assert_eq!(result["skipped"][0]["code"], code, "{result}");
        assert_eq!(
            fs::read_to_string(root.join("Cargo.toml")).unwrap(),
            original
        );
    }
}

#[test]
fn alternate_dependency_sources_are_manual_and_unrelated_children_are_untouched() {
    let project = TempProject::root_with_facade("demo");
    let root = project.path().join("use-demo");
    for name in ["use-one", "use-two"] {
        project.write(
            &format!("use-demo/crates/{name}/Cargo.toml"),
            &format!("[package]\nname='{name}'\nversion='0.2.0'\n"),
        );
    }
    let original = r"[workspace]
[workspace.dependencies]
use-one = { git = 'https://example.dev/repo', rev = 'abc' }
use-two = { version = '0.1', path = 'crates/use-two', features = ['a'] }
third = '1.0' # external
";
    project.write("use-demo/Cargo.toml", original);
    let result = run(
        &root,
        "repair",
        &["--group", "workspace-dependencies", "--write"],
    );
    assert_eq!(result["files_written"], 0, "{result}");
    assert!(
        result["skipped"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["reason"].as_str().unwrap().contains("use-one"))
    );
    assert_eq!(
        fs::read_to_string(root.join("Cargo.toml")).unwrap(),
        original
    );
}

#[test]
fn child_inheritance_uses_only_available_workspace_values() {
    let project = TempProject::root_with_facade("demo");
    let root = project.path().join("use-demo");
    project.write("use-demo/Cargo.toml", "[workspace]\n[workspace.package]\nedition='2024'\nlicense='MIT'\ncategories=['algorithms']\n");
    project.write(
        "use-demo/crates/use-aux/Cargo.toml",
        "[package]\nname='use-aux'\nlicense='custom'\npublish=false\n",
    );
    let result = run(&root, "repair", &["--group", "package-metadata", "--write"]);
    assert_eq!(result["files_written"], 1, "{result}");
    let contents = fs::read_to_string(root.join("crates/use-aux/Cargo.toml")).unwrap();
    let child: toml::Table = toml::from_str(&contents).unwrap();
    assert_eq!(
        child["package"]["edition"]["workspace"].as_bool(),
        Some(true)
    );
    assert_eq!(
        child["package"]["categories"]["workspace"].as_bool(),
        Some(true)
    );
    assert_eq!(child["package"]["license"].as_str(), Some("custom"));
    assert_eq!(child["package"]["publish"].as_bool(), Some(false));
    for key in ["name='use-aux'", "license='custom'", "publish=false"] {
        assert!(contents.contains(key));
    }
    for key in ["repository", "rust-version", "authors", "readme", "version"] {
        assert!(child["package"].get(key).is_none(), "{contents}");
    }
    assert!(child.get("lints").is_none());
    assert_eq!(
        run(&root, "repair", &["--group", "package-metadata", "--write"])["files_written"],
        0
    );
}

#[test]
fn all_repairs_converge_and_keep_custom_features_and_policy() {
    let project = TempProject::root_with_facade("demo");
    let root = project.path().join("use-demo");
    project.write(
        "use-demo/Cargo.toml",
        r"[package]
name = 'use-demo'
version = '0.2.0-beta.2'
publish = false
[workspace]
members = ['tools'] # keep
[workspace.package]
version = '0.1.0'
[features]
custom = []
default = ['custom']
full = ['custom']
x = ['custom'] # extra
",
    );
    project.write(
        "use-demo/crates/use-x/Cargo.toml",
        "[package]\nname = 'use-x'\nversion.workspace = true\n",
    );
    let args = ["--all", "--write"];
    let first = run(&root, "fix", &args);
    let contents = fs::read_to_string(root.join("Cargo.toml")).unwrap();
    for fragment in [
        "members = ['tools', \"crates/*\"] # keep",
        "default = ['custom']",
        "full = ['custom', \"x\"]",
        "x = ['custom', \"dep:use-x\"] # extra",
        "publish = false",
        "version = '0.2.0-beta.2'",
    ] {
        assert!(
            contents.contains(fragment),
            "{fragment}\n{contents}\n{first}"
        );
    }
    let table: toml::Table = toml::from_str(&contents).unwrap();
    assert_eq!(
        table["workspace"]["dependencies"]["use-x"]["version"].as_str(),
        Some("0.1.0")
    );
    assert_eq!(
        table["dependencies"]["use-x"]["optional"].as_bool(),
        Some(true)
    );
    let second = run(&root, "repair", &args);
    assert_eq!(second["files_written"], 0, "{second}");
    assert_eq!(
        fs::read_to_string(root.join("Cargo.toml")).unwrap(),
        contents
    );
}

#[test]
fn multiline_members_keep_comments_attached_to_the_original_entry() {
    let project = TempProject::root_with_facade("demo");
    project.write(
        "use-demo/crates/use-child/Cargo.toml",
        "[package]\nname='use-child'\nversion='0.1.0'\n",
    );
    let root = project.path().join("use-demo");
    for comma in [",", ""] {
        let before = format!("[workspace]\nmembers = [\n  'tools'{comma} # maintainer tools\n]\n");
        let after = format!(
            "[workspace]\nmembers = [\n  'tools', # maintainer tools\n  \"crates/*\"{comma}\n]\n"
        );
        check_edit(
            &root,
            "fix",
            "missing-standard-workspace-member",
            &before,
            &after,
        )
        .unwrap();
    }
}

#[test]
fn empty_or_incomplete_crates_directory_never_receives_a_broken_glob() {
    for incomplete in [false, true] {
        let project = TempProject::root_with_facade("demo");
        let root = project.path().join("use-demo");
        if incomplete {
            project.write(
                "use-demo/crates/use-child/Cargo.toml",
                "[package]\nname='use-child'\nversion='0.1.0'\n",
            );
            project.create_dir("use-demo/crates/unfinished");
        }
        project.write("use-demo/Cargo.toml", "[workspace]\nmembers = ['tools']\n");
        let result = run(
            &root,
            "repair",
            &["--code", "missing-standard-workspace-member", "--write"],
        );
        assert_eq!(result["files_written"], 0);
        assert_eq!(result["status"], "review");
        assert_eq!(
            fs::read_to_string(root.join("Cargo.toml")).unwrap(),
            "[workspace]\nmembers = ['tools']\n"
        );
    }
}

#[test]
fn dependency_shape_does_not_imply_a_path_or_change_external_dependencies() {
    let project = TempProject::root_with_facade("demo");
    let root = project.path().join("use-demo");
    project.write(
        "use-demo/crates/use-child/Cargo.toml",
        "[package]\nname='use-child'\nversion='0.1.0'\n",
    );
    let source = "[workspace.dependencies]\nuse-child = '^0.1' # keep\nexternal = '1.0'\n";
    check_edit(
        &root,
        "fix",
        "invalid-workspace-dependency-shape",
        source,
        &source.replace("'^0.1'", "{ version = \"^0.1\" }"),
    )
    .unwrap();
}

#[test]
fn lossless_round_trip_is_required_before_any_write() {
    let project = TempProject::root_with_facade("demo");
    let root = project.path().join("use-demo");
    let mixed = "[package]\r\nname='use-demo'\nversion='0.1.0'\r\n[workspace]\n";
    project.write("use-demo/Cargo.toml", mixed);
    let result = run_raw_in(
        &CliBinary::rustuse(),
        &root,
        &["dev", "fix", "--all", "--write"],
    );
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("without reformatting"));
    assert_eq!(fs::read_to_string(root.join("Cargo.toml")).unwrap(), mixed);
    assert_eq!(fs::read_dir(root).unwrap().count(), 2);
}

#[test]
fn missing_docs_key_does_not_rewrite_existing_metadata_or_other_diagnostics() {
    let project = TempProject::root_with_facade("demo");
    let root = project.path().join("use-demo");
    let original = "\u{feff}[package]\nname='use-demo'\nmetadata.docs.rs.rustdoc-args=['--cfg','docsrs'] # keep\n[workspace]\n";
    project.write("use-demo/Cargo.toml", original);
    let child = "[package]\nname='use-child'\n[package.metadata.docs.rs]\nall-features=false\n";
    project.write("use-demo/crates/use-child/Cargo.toml", child);
    check_edit(
        &root,
        "repair",
        "missing-docs-rs-all-features",
        original,
        &original.replace("# keep\n", "# keep\nmetadata.docs.rs.all-features = true\n"),
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(root.join("crates/use-child/Cargo.toml")).unwrap(),
        child
    );
}

#[test]
fn missing_dependency_version_only_uses_the_matching_child_and_preserves_source_options() {
    let project = TempProject::root_with_facade("demo");
    let root = project.path().join("use-demo");
    project.write(
        "use-demo/crates/renamed/Cargo.toml",
        "[package]\nname='use-x'\nversion='0.1.0'\n",
    );
    let original = r"[workspace.dependencies.use-x]
path = 'crates/renamed'
default-features = false # keep

[workspace.dependencies.other]
git = 'https://example.dev/other'
";
    check_edit(
        &root,
        "fix",
        "missing-workspace-dependency-version",
        original,
        &original.replace("# keep\n", "# keep\nversion = \"0.1.0\"\n"),
    )
    .unwrap();
}

#[test]
fn standard_singletons_can_be_wrapped_without_removing_custom_default_members() {
    let project = TempProject::root_with_facade("demo");
    let root = project.path().join("use-demo");
    project.write(
        "use-demo/crates/use-x/Cargo.toml",
        "[package]\nname='use-x'\nversion='0.1.0'\n",
    );
    let source = "[package]\nname='use-demo'\n[workspace]\nmembers='crates/*' # glob\ndefault-members='.' # root\n";
    check_edit(
        &root,
        "fix",
        "invalid-workspace-members",
        source,
        &source.replace("'crates/*'", "[\"crates/*\"]"),
    )
    .unwrap();
    check_edit(
        &root,
        "repair",
        "invalid-workspace-default-members",
        source,
        &source.replace("'.'", "[\".\"]"),
    )
    .unwrap();
    let custom = source.replace("'.'", "['.', 'crates/use-x']");
    project.write("use-demo/Cargo.toml", &custom);
    let result = run(
        &root,
        "fix",
        &["--code", "invalid-workspace-default-members", "--write"],
    );
    assert_eq!(result["status"], "review");
    assert_eq!(result["files_written"], 0);
    assert_eq!(fs::read_to_string(root.join("Cargo.toml")).unwrap(), custom);
}
