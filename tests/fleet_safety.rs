mod common;
use common::{ENTRIES, TempProject};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

fn inventory(root: &Path) -> std::io::Result<BTreeMap<PathBuf, Option<Vec<u8>>>> {
    let mut entries = BTreeMap::new();
    for entry in fs::read_dir(root)? {
        let path = entry?.path();
        if path.is_dir() {
            entries.extend(inventory(&path)?);
            entries.insert(path, None);
        } else {
            entries.insert(path.clone(), Some(fs::read(path)?));
        }
    }
    Ok(entries)
}

#[test]
fn previews_and_rejections_preserve_every_directory_and_byte() {
    let project = TempProject::root_with_facade("demo");
    project.write("use-demo/.git/HEAD", "test\n");
    project.write("use-demo/.editorconfig", "custom\r\n");
    project.write("use-invalid/Cargo.toml", "[broken");
    project.create_dir("use-empty");
    let root = project.path();
    let before = inventory(root).unwrap();
    for entry in ENTRIES {
        for cmd in ["fix", "repair"] {
            for mode in ["--yes", "--non-interactive", "--quiet"] {
                let error = entry.json(
                    root,
                    &["dev", cmd, "absent", "--fleet", "--all", "--write", mode],
                    1,
                );
                assert_eq!(error["status"], "error");
                if mode != "--yes" {
                    assert!(error["message"].as_str().unwrap().contains("require --yes"));
                }
                entry.json(root, &["dev", cmd, "--fleet", mode], 1);
                entry.json(root, &["dev", cmd, "--fleet", "--all", mode], 0);
            }
            entry.json(
                root,
                &["dev", cmd, "--fleet", "--replace-managed", ".editorconfig"],
                1,
            );
            let conflict = entry.run(
                root,
                &["dev", cmd, "--fleet", "--all", "--group", "managed-files"],
            );
            assert_eq!(conflict.status.code(), Some(2));
        }
        entry.json(root, &["dev", "inspect", "--fleet"], 0);
        entry.json(root, &["dev", "check", "--fleet"], 1);
        assert_eq!(inventory(root).unwrap(), before);
    }
}
