//! Shared helpers for `rustuse` / `cargo-rustuse` integration tests.
//!
//! These helpers wrap the compiled CLI binaries and provide throwaway
//! temporary project fixtures. Not every test binary uses every helper, so
//! dead-code is allowed within this shared module only.
#![allow(dead_code)]
#![allow(clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

/// The three argument shapes accepted by the installed binaries.
#[derive(Clone, Copy, Debug)]
pub enum Entry {
    Rustuse,
    Plugin,
    Cargo,
}

pub const ENTRIES: [Entry; 3] = [Entry::Rustuse, Entry::Plugin, Entry::Cargo];

impl Entry {
    pub fn run(self, root: &Path, args: &[&str]) -> Output {
        let mut args = args.to_vec();
        let bin = match self {
            Self::Rustuse => CliBinary::rustuse(),
            Self::Plugin => CliBinary::cargo_rustuse(),
            Self::Cargo => {
                args.insert(0, "rustuse");
                CliBinary::cargo_rustuse()
            },
        };
        run_raw_in(&bin, root, &args)
    }

    pub fn json(self, root: &Path, args: &[&str], exit: i32) -> Value {
        let mut args = args.to_vec();
        args.push("--json");
        let output = self.run(root, &args);
        assert_eq!(
            output.status.code(),
            Some(exit),
            "{self:?} {args:?}: {output:?}"
        );
        // Reject prompts, duplicate error objects and trailing human output.
        serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|error| panic!("{self:?} {args:?}: {error}, {output:?}"))
    }
}

/// A CLI binary under test (`rustuse` or `cargo-rustuse`).
pub struct CliBinary {
    path: PathBuf,
}

impl CliBinary {
    /// The `rustuse` binary built by Cargo for this test run.
    pub fn rustuse() -> Self {
        Self {
            path: PathBuf::from(env!("CARGO_BIN_EXE_rustuse")),
        }
    }

    /// The `cargo-rustuse` binary built by Cargo for this test run.
    pub fn cargo_rustuse() -> Self {
        Self {
            path: PathBuf::from(env!("CARGO_BIN_EXE_cargo-rustuse")),
        }
    }

    /// A fresh [`Command`] for this binary.
    pub fn command(&self) -> Command {
        Command::new(&self.path)
    }
}

/// Runs the binary with `args` and returns the raw process output.
pub fn run_raw(bin: &CliBinary, args: &[&str]) -> Output {
    bin.command()
        .args(args)
        .output()
        .expect("failed to run CLI binary")
}

/// Runs the binary with `args` from `dir` and returns the raw process output.
pub fn run_raw_in(bin: &CliBinary, dir: &Path, args: &[&str]) -> Output {
    bin.command()
        .current_dir(dir)
        .args(args)
        .output()
        .expect("failed to run CLI binary")
}

/// Runs the binary, asserts success, and returns stdout as a `String`.
pub fn run_success(bin: &CliBinary, args: &[&str]) -> String {
    let output = run_raw(bin, args);

    assert!(
        output.status.success(),
        "expected success for args {args:?}, got {:?}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );

    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Runs `<args> --help`, asserts success, and returns stdout as a `String`.
pub fn run_help(bin: &CliBinary, args: &[&str]) -> String {
    let mut full = args.to_vec();
    full.push("--help");

    let output = run_raw(bin, &full);

    assert!(
        output.status.success(),
        "expected `--help` success for args {args:?}, got {:?}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );

    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// A throwaway temporary directory used as a CLI working tree.
///
/// The directory and everything inside it are removed on drop.
pub struct TempProject {
    root: PathBuf,
}

impl TempProject {
    /// Creates an empty temporary project directory.
    pub fn new() -> Self {
        static COUNTER: AtomicU32 = AtomicU32::new(0);

        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();

        let unique = format!(
            "rustuse_it_{}_{}_{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed),
            nanos
        );

        let root = std::env::temp_dir().join(unique);
        std::fs::create_dir_all(&root).expect("failed to create temp project dir");

        Self { root }
    }

    /// Creates a temporary facade repository fixture whose root is the facade.
    ///
    /// The manifest package name uses the `use-` prefix so facade detection
    /// works regardless of the randomized directory name.
    pub fn facade(name: &str) -> Self {
        let project = Self::new();

        project.create_dir("crates");
        project.write(
            "Cargo.toml",
            &format!("[package]\nname = \"use-{name}\"\nversion = \"0.1.0\"\n"),
        );

        project
    }

    /// Creates a temporary RustUse root containing one `use-<name>` facade.
    pub fn root_with_facade(name: &str) -> Self {
        let project = Self::new();
        let facade = format!("use-{name}");

        project.create_dir(&format!("{facade}/crates"));
        project.write(
            &format!("{facade}/Cargo.toml"),
            &format!("[package]\nname = \"{facade}\"\nversion = \"0.1.0\"\n"),
        );

        project
    }

    /// Creates a complete canonical `use-quant` facade repository.
    pub fn complete_facade() -> Self {
        const MANAGED_ROOT_FILES: &[(&str, &str)] = &[
            (
                ".clippy.toml",
                include_str!("../../src/templates/facade/.clippy.toml"),
            ),
            (
                ".editorconfig",
                include_str!("../../src/templates/facade/.editorconfig"),
            ),
            (
                ".gitattributes",
                include_str!("../../src/templates/facade/.gitattributes"),
            ),
            (
                ".gitleaks.toml",
                include_str!("../../src/templates/facade/.gitleaks.toml"),
            ),
            (
                ".markdownlintignore",
                include_str!("../../src/templates/facade/.markdownlintignore"),
            ),
            (
                ".rustfmt.toml",
                include_str!("../../src/templates/facade/.rustfmt.toml"),
            ),
            (
                ".taplo.toml",
                include_str!("../../src/templates/facade/.taplo.toml"),
            ),
            (
                ".trivyignore",
                include_str!("../../src/templates/facade/.trivyignore"),
            ),
            (
                "deny.toml",
                include_str!("../../src/templates/facade/deny.toml"),
            ),
            (
                "rust-toolchain.toml",
                include_str!("../../src/templates/facade/rust-toolchain.toml"),
            ),
        ];

        const REQUIRED_ROOT_FILES: &[&str] = &[
            ".gitignore",
            "Cargo.lock",
            "CHANGELOG.md",
            "CONTRIBUTING.md",
            "GOVERNANCE.md",
            "LICENSE",
            "LICENSE-APACHE",
            "LICENSE-MIT",
            "MAINTAINERS.md",
            "README.md",
            "release-plz.toml",
            "RELEASE.md",
            "RELEASING.md",
        ];

        const REQUIRED_WORKFLOWS: &[&str] = &[
            "advisory-rust-quality.yml",
            "cargo-audit.yml",
            "cargo-deny.yml",
            "ci.yml",
            "codeql.yml",
            "facade-publish-readiness.yml",
            "mirror.yml",
            "publish-readiness.yml",
            "pull-request.yml",
            "release-plz-pr.yml",
            "release-plz-release.yml",
            "sbom.yml",
            "secrets.yml",
            "trivy.yml",
        ];

        let project = Self::root_with_facade("quant");

        let root_manifest =
            include_str!("../fixtures/facade-manifest/canonical-use-quant/Cargo.toml.fixture");
        let child_manifest = include_str!(
            "../fixtures/facade-manifest/canonical-use-quant/crates/use-math/Cargo.toml.fixture"
        );

        project.write("use-quant/Cargo.toml", root_manifest);
        project.write("use-quant/crates/use-math/Cargo.toml", child_manifest);

        project.create_dir("use-quant/.git");
        project.create_dir("use-quant/.cargo");

        for (file, contents) in MANAGED_ROOT_FILES {
            project.write(&format!("use-quant/{file}"), contents);
        }

        for file in REQUIRED_ROOT_FILES {
            project.write(&format!("use-quant/{file}"), "fixture\n");
        }

        project.write("use-quant/.github/dependabot.yml", "version: 2\n");

        for workflow in REQUIRED_WORKFLOWS {
            project.write(
                &format!("use-quant/.github/workflows/{workflow}"),
                "name: fixture\n",
            );
        }

        project.write(
            "use-quant/src/lib.rs",
            "#![forbid(unsafe_code)]\npub mod prelude;\n",
        );
        project.write("use-quant/src/prelude.rs", "pub use use_math::*;\n");

        project.write("use-quant/crates/use-math/README.md", "# use-math\n");
        project.write(
            "use-quant/crates/use-math/src/lib.rs",
            "#![forbid(unsafe_code)]\n",
        );

        project
    }

    /// The absolute path of this temporary project.
    pub fn path(&self) -> &Path {
        &self.root
    }

    /// Writes `contents` to `relative` inside the project, creating parents.
    pub fn write(&self, relative: &str, contents: &str) {
        let path = self.root.join(relative);

        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("failed to create parent dir");
        }

        std::fs::write(path, contents).expect("failed to write fixture file");
    }

    /// Creates a directory and its parents at `relative` inside the project.
    pub fn create_dir(&self, relative: &str) {
        std::fs::create_dir_all(self.root.join(relative)).expect("failed to create fixture dir");
    }
}

impl Default for TempProject {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for TempProject {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
