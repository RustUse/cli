"""Build the publishable crate and run its tests outside the source tree."""

import json
import os
from pathlib import Path
import subprocess
import tarfile
from tempfile import TemporaryDirectory
import tomllib


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def metadata():
    data = json.loads(subprocess.check_output([
        "cargo", "metadata", "--no-deps", "--locked", "--format-version", "1"
    ]))
    package, = data["packages"]
    require(package["name"] == "rustuse-cli", "Unexpected package")
    require(package["publish"] == ["crates-io"], "Expected crates.io only")
    require(package["license"] == "MIT OR Apache-2.0", "Unexpected license")
    toolchain = Path("rust-toolchain.toml").read_text(encoding="utf-8-sig")
    require(package["rust_version"] == tomllib.loads(toolchain)["toolchain"]["channel"],
            "The minimum Rust version and tested toolchain differ")
    binaries = {t["name"] for t in package["targets"] if "bin" in t["kind"]}
    require(binaries == {"rustuse", "cargo-rustuse"}, "Unexpected binary targets")
    return package, Path(data["target_directory"])


def verify_archive(archive, prefix, destination):
    # Only these assets are embedded by the repair catalog. In particular, do
    # not distribute the repository scaffolding, workflows or local tooling.
    expected = {"Cargo.toml", "Cargo.toml.orig", "Cargo.lock", ".cargo_vcs_info.json",
                "README.md", "LICENSE", "LICENSE-MIT", "LICENSE-APACHE"}
    expected.update(f"src/templates/facade/{name}" for name in (
        ".clippy.toml", ".editorconfig", ".gitattributes", ".gitleaks.toml",
        ".markdownlintignore", ".rustfmt.toml", ".taplo.toml", ".trivyignore",
        "deny.toml", "rust-toolchain.toml",
    ))
    tracked = subprocess.check_output(["git", "ls-files", "-z", "src", "tests"]).decode()
    expected.update(path for path in tracked.split("\0") if path.endswith(".rs"))
    fixtures = "tests/fixtures/facade-manifest/canonical-use-quant"
    expected.update({f"{fixtures}/Cargo.toml.fixture", f"{fixtures}/crates/use-math/Cargo.toml.fixture"})

    with tarfile.open(archive, "r:gz") as package:
        for member in package:
            path = member.name.removeprefix(prefix + "/")
            require(member.isfile() and path != member.name and path in expected,
                    f"Unexpected or duplicate package entry: {member.name}")
            expected.remove(path)
            output = destination / path
            output.parent.mkdir(parents=True, exist_ok=True)
            output.write_bytes(package.extractfile(member).read())
    require(not expected, f"Missing package files: {sorted(expected)}")
    vcs = json.loads((destination / ".cargo_vcs_info.json").read_bytes())["git"]
    head = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
    require(vcs["sha1"] == head and not vcs.get("dirty"), "Package source is not clean HEAD")
    for src, dest in [("Cargo.toml", "Cargo.toml.orig"), ("Cargo.lock", "Cargo.lock")]:
        require(Path(src).read_bytes() == (destination / dest).read_bytes(), f"{src} drift")


def main():
    package, target = metadata()
    prefix = f"{package['name']}-{package['version']}"
    subprocess.run(["cargo", "package", "--locked"], check=True)
    with TemporaryDirectory() as tmp:
        verify_archive(target / "package" / f"{prefix}.crate", prefix, Path(tmp))
        # Build from the archive without reusing or replacing checkout binaries.
        subprocess.run(
            ["cargo", "test", "--all-targets", "--all-features", "--locked"],
            cwd=tmp, env={**os.environ, "CARGO_TARGET_DIR": str(Path(tmp) / "target"),
                          "RUSTUP_TOOLCHAIN": package["rust_version"]}, check=True,
        )


if __name__ == "__main__":
    main()
