//! catalog subcommand surface.

mod common;

use common::{CliBinary, TempProject, run_success};

#[test]
fn catalog_info_returns_entry_details() {
    let bin = CliBinary::rustuse();
    let stdout = run_success(&bin, &["catalog", "info", "use-geometry"]);

    assert!(
        stdout.contains("use-geometry"),
        "catalog info output missing entry name:\n{stdout}"
    );
    assert!(
        stdout.contains("docs:"),
        "catalog info output missing docs field:\n{stdout}"
    );
}

#[test]
fn catalog_search_returns_matches() {
    let bin = CliBinary::rustuse();
    let stdout = run_success(&bin, &["catalog", "search", "geometry", "--limit", "1"]);

    assert!(
        stdout.contains("Found 1 RustUse entry"),
        "catalog search output missing summary:\n{stdout}"
    );
}

#[test]
fn catalog_discover_lists_local_use_packages() {
    let project = TempProject::new();
    project.write(
        "use-local/Cargo.toml",
        "[package]\nname = \"use-local\"\nversion = \"0.1.0\"\n",
    );
    let bin = CliBinary::rustuse();
    let stdout = run_success(
        &bin,
        &["catalog", "discover", project.path().to_str().unwrap()],
    );

    assert!(
        stdout.contains("use-local"),
        "catalog discover output missing local package:\n{stdout}"
    );
}

#[test]
fn local_check_and_generation_use_package_order_independent_of_directory_order() {
    let project = TempProject::new();
    let names = ["a", "b", "c", "d"];
    for dir in names {
        project.create_dir(dir);
    }
    let directories = std::fs::read_dir(project.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect::<Vec<_>>();
    for (directory, name) in directories.iter().zip(names.iter().rev()) {
        project.write(
            &format!("{directory}/Cargo.toml"),
            &format!("[package]\nname = 'use-{name}'\n"),
        );
    }
    let entry = common::Entry::Rustuse;
    let checked = entry.json(project.path(), &["catalog", "check"], 0);
    assert_eq!(checked["checked"], 4);
    let generated = entry.json(
        project.path(),
        &["catalog", "generate", "--output", "catalog.md"],
        0,
    );
    let discovered = entry.json(project.path(), &["catalog", "discover"], 0);
    assert_eq!(generated["entries"], discovered["entries"]);
    assert_eq!(
        std::fs::read_to_string(project.path().join("catalog.md")).unwrap(),
        "- use-a\n- use-b\n- use-c\n- use-d\n"
    );
}

#[test]
fn catalog_check_reports_duplicate_packages_and_invalid_manifests() {
    let project = TempProject::new();
    for dir in ["one", "two"] {
        project.write(
            &format!("{dir}/Cargo.toml"),
            "[package]\nname = 'use-demo'\n",
        );
    }
    let entry = common::Entry::Cargo;
    for expected in ["use-demo", "failed to parse"] {
        let response = entry.json(project.path(), &["catalog", "check"], 1);
        assert_eq!(response["command"], "catalog check");
        assert_eq!(response["status"], "error");
        assert!(response["message"].as_str().unwrap().contains(expected));
        project.write("two/Cargo.toml", "[package");
    }
}

#[test]
fn catalog_generation_requires_a_file_and_never_rewrites_the_index() {
    let project = TempProject::new();
    project.write("use-example/Cargo.toml", "[package]\nname='use-example'\n");
    let entry = common::Entry::Rustuse;
    let root = project.path();
    let before = entry.json(root, &["list", "--all"], 0);
    let error = entry.json(root, &["catalog", "generate", "--output", "use-example"], 1);
    assert_eq!(error["command"], "catalog generate");
    assert_eq!(error["status"], "error");
    let generated = entry.json(root, &["catalog", "generate", "--output", "catalog.md"], 0);
    assert_eq!(generated["status"], "written");
    assert_eq!(entry.json(root, &["list", "--all"], 0), before);
    assert_eq!(
        std::fs::read_dir(root.join("use-example")).unwrap().count(),
        1
    );
}
