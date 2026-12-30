"""Read-only tag checks and local binary packaging. No publishing credentials."""

import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import tarfile
import tempfile
import zipfile

TARGETS = (
    "x86_64-unknown-linux-gnu",
    "x86_64-pc-windows-msvc",
    "x86_64-apple-darwin",
    "aarch64-apple-darwin",
)
DOCUMENTS = ("README.md", "LICENSE", "LICENSE-MIT", "LICENSE-APACHE")


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def output(*args):
    return subprocess.check_output(args, text=True).strip()


def package_version():
    data = json.loads(output("cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"))
    package, = data["packages"]
    require(package["name"] == "rustuse-cli" and package["publish"] == ["crates-io"],
            "Expected rustuse-cli published to crates.io only")
    return "v" + package["version"]


def verify_notes(tag):
    path = Path(".github/release-notes") / f"{tag}.md"
    require(not any(parent.is_symlink() for parent in reversed(path.parents))
            and not path.is_symlink() and path.is_file(),
            f"Expected a regular release notes file without symlinks: {path}")
    try:
        text = path.read_text(encoding="utf-8")
    except (OSError, UnicodeError) as error:
        raise SystemExit(f"Cannot read release notes {path}: {error}") from error
    heading, _, body = text.partition("\n")
    expected = f"# RustUse CLI {tag[1:]}"
    require(heading == expected, f"Expected {path} to start with '{expected}'")
    require(body.strip(), f"Missing release notes body in {path}")


def verify_tag(tag, sha):
    require(tag == package_version(), "Tag does not match the Cargo version")
    verify_notes(tag)
    require(output("git", "rev-parse", "HEAD") == sha, "Unexpected checkout")
    ref = f"refs/tags/{tag}"
    # Re-read the remote tag immediately before each privileged stage. Prefer
    # the peeled commit for annotated tags, or the ref itself for lightweight tags.
    remote = output("git", "ls-remote", "--exit-code", "origin", ref, ref + "^{}")
    refs = {name: oid for oid, name in (line.split() for line in remote.splitlines())}
    require(refs.get(ref + "^{}", refs.get(ref)) == sha, "Tag moved since the push")
    subprocess.run(["git", "merge-base", "--is-ancestor", sha, "refs/remotes/origin/main"],
                   check=True)


def archive_name(tag, target):
    extension = "zip" if "windows" in target else "tar.gz"
    return f"rustuse-{tag}-{target}.{extension}"


def executables(target):
    ext = ".exe" if "windows" in target else ""
    return ("rustuse" + ext, "cargo-rustuse" + ext)


def build_archive(tag, target, binaries, dist):
    files = [Path(name) for name in DOCUMENTS]
    for exe, args in zip(executables(target), [[], ["rustuse"]]):
        path = binaries / exe
        require(output(str(path), *args, "--version") == f"rustuse {tag[1:]}",
                f"{exe} version does not match {tag}")
        files.append(path)
    dist.mkdir(parents=True, exist_ok=True)
    path = dist / archive_name(tag, target)
    if path.suffix == ".zip":
        with zipfile.ZipFile(path, "x", zipfile.ZIP_DEFLATED) as archive:
            for file in files:
                archive.write(file, file.name)
    else:
        with tarfile.open(path, "x:gz") as archive:
            for file in files:
                archive.add(file, file.name, recursive=False)
    verify_archive(path, target)


def verify_archive(path, target):
    binaries = executables(target)
    expected = sorted((*DOCUMENTS, *binaries))
    if "windows" in target:
        with zipfile.ZipFile(path) as archive:
            require(sorted(archive.namelist()) == expected and archive.testzip() is None,
                    f"Invalid ZIP contents: {path}")
            for member in archive.infolist():
                require(member.file_size > 0 and not stat.S_ISLNK(member.external_attr >> 16),
                        f"Invalid ZIP member: {member.filename}")
    else:
        with tarfile.open(path, "r:gz") as archive:
            require(sorted(archive.getnames()) == expected, f"Invalid tar contents: {path}")
            for member in archive:
                require(member.isfile() and member.size > 0, f"Invalid tar member: {member.name}")
                if member.name in binaries:
                    require(member.mode & 0o111, f"Non-executable binary: {member.name}")


def collect(tag, incoming, dist):
    # Keep downloads separate until every target has exactly its own archive.
    require({p.name for p in incoming.iterdir()} == {f"rustuse-{t}" for t in TARGETS},
            "Missing or unexpected release artifacts")
    dist.mkdir()
    checksums = []
    for target in TARGETS:
        folder = incoming / f"rustuse-{target}"
        path = folder / archive_name(tag, target)
        require(not folder.is_symlink() and list(folder.iterdir()) == [path]
                and path.is_file() and not path.is_symlink(),
                f"Unexpected files for {target}")
        verify_archive(path, target)
        shutil.copyfile(path, dist / path.name)
        checksums.append(f"{sha256(path.read_bytes()).hexdigest()}  {path.name}\n")
    (dist / "SHA256SUMS").write_text("".join(sorted(checksums)), encoding="ascii")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("operation", choices=["smoke", "verify-tag", "archive", "collect"])
    args = parser.parse_args()
    if args.operation == "smoke":
        tag = package_version()
        verify_notes(tag)
        host = next(line.split()[1] for line in output("rustc", "-vV").splitlines()
                    if line.startswith("host:"))
        require(host in TARGETS, f"Unexpected runner: {host}")
        with tempfile.TemporaryDirectory() as tmp:
            build_archive(tag, host, Path("target/release"), Path(tmp))
        return
    tag = os.environ["GITHUB_REF_NAME"]
    if args.operation == "verify-tag":
        verify_tag(tag, os.environ["GITHUB_SHA"])
        return
    require(tag == package_version(), "Tag does not match the Cargo version")
    if args.operation == "archive":
        target = os.environ["TARGET"]
        require(target in TARGETS, "Unsupported release target")
        build_archive(tag, target, Path("target") / target / "release", Path("dist"))
    else:
        collect(tag, Path("incoming"), Path("dist"))


if __name__ == "__main__":
    main()
