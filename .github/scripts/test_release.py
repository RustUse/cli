"""Exercise release gates offline. No remote writes, real tags or credentials."""

from contextlib import chdir
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
from unittest import TestCase
from unittest.mock import patch
import zipfile

import release


class TagTests(TestCase):
    version = "0.2.0-beta.2"
    tag = "v" + version
    sha = "a" * 40

    def setUp(self):
        root = self.enterContext(TemporaryDirectory())
        self.enterContext(chdir(root))
        self.notes = Path(".github/release-notes") / f"{self.tag}.md"
        self.notes.parent.mkdir(parents=True)
        self.heading = f"# RustUse CLI {self.version}"
        self.notes.write_text(f"{self.heading}\n\nReviewed changes.\n", encoding="utf-8")

    def metadata(self, publish):
        return json.dumps({"packages": [{
            "name": "rustuse-cli", "version": self.version, "publish": publish,
        }]})

    def test_wrong_tag_or_publication_policy_stops_before_git(self):
        for tag, policy in [(self.tag + "0", ["crates-io"]), (self.tag, []),
                            (self.tag, None), (self.tag, ["private"])]:
            with self.subTest(tag=tag, policy=policy), patch.object(
                release, "output", return_value=self.metadata(policy)
            ) as output:
                with self.assertRaises(SystemExit):
                    release.verify_tag(tag, self.sha)
                output.assert_called_once()

    def test_missing_notes_stop_before_git_even_if_another_version_exists(self):
        self.notes.rename(self.notes.with_name("v0.2.0-beta.1.md"))
        with patch.object(release, "output", return_value=self.metadata(["crates-io"])) as output:
            with self.assertRaisesRegex(SystemExit, "regular release notes file"):
                release.verify_tag(self.tag, self.sha)
            output.assert_called_once()

    def test_smoke_rejects_a_version_bump_without_matching_notes(self):
        with patch.object(sys, "argv", ["release.py", "smoke"]), patch.object(
            release, "package_version", return_value="v0.2.0-beta.3"
        ), self.assertRaisesRegex(SystemExit, "regular release notes file"):
            release.main()

    def test_empty_or_mismatched_notes_are_rejected(self):
        for text in ["", "   \n", self.heading, self.heading + "\n\n  \t\n",
                     "# RustUse CLI 0.2.0-beta.1\n\nOlder release.\n"]:
            with self.subTest(text=text):
                self.notes.write_text(text, encoding="utf-8")
                with self.assertRaises(SystemExit):
                    release.verify_notes(self.tag)

    def test_invalid_utf8_is_rejected(self):
        self.notes.write_bytes(self.heading.encode() + b"\n\n\xff")
        with self.assertRaisesRegex(SystemExit, "Cannot read release notes"):
            release.verify_notes(self.tag)

    def test_symlinks_in_notes_path_are_rejected(self):
        for path in [self.notes, self.notes.parent, self.notes.parent.parent]:
            with self.subTest(path=path):
                target = path.rename(Path.cwd() / "original")
                try:
                    path.symlink_to(target, target_is_directory=target.is_dir())
                except PermissionError as error:
                    self.skipTest(f"Cannot create test symlinks: {error}")
                with self.assertRaisesRegex(SystemExit, "without symlinks"):
                    release.verify_notes(self.tag)
                path.unlink()
                target.rename(path)

    def test_lightweight_and_annotated_tags_must_resolve_to_the_push_on_main(self):
        ref = f"refs/tags/{self.tag}"
        for annotated in [True, False]:
            remote = f"{self.sha}\t{ref}"
            if annotated:
                remote = f"{'b' * 40}\t{ref}\n{remote}^{{}}"
            responses = [self.metadata(["crates-io"]), self.sha, remote]
            with patch.object(release, "output", side_effect=responses), patch.object(
                subprocess, "run"
            ) as run:
                release.verify_tag(self.tag, self.sha)
                run.assert_called_once_with(
                    ["git", "merge-base", "--is-ancestor", self.sha, "refs/remotes/origin/main"],
                    check=True,
                )

    def test_moved_tag_or_wrong_checkout_is_rejected(self):
        for checkout, oid in [(self.sha, "b" * 40), ("b" * 40, self.sha)]:
            responses = [self.metadata(["crates-io"]), checkout, f"{oid}\trefs/tags/{self.tag}"]
            with patch.object(release, "output", side_effect=responses), self.assertRaises(SystemExit):
                release.verify_tag(self.tag, self.sha)


class AssetTests(TestCase):
    tag = "v0.2.0-beta.2"

    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.incoming = self.root / "incoming"
        self.dist = self.root / "dist"
        self.paths = {}
        with patch.object(release, "output", return_value=f"rustuse {self.tag[1:]}"):
            for target in release.TARGETS:
                for binary in release.executables(target):
                    path = self.root / binary
                    path.write_bytes(b"fixture")
                    path.chmod(0o755)
                folder = self.incoming / f"rustuse-{target}"
                release.build_archive(self.tag, target, self.root, folder)
                self.paths[target] = folder / release.archive_name(self.tag, target)

    def test_exactly_four_archives_with_checksums(self):
        release.collect(self.tag, self.incoming, self.dist)
        sums = (self.dist / "SHA256SUMS").read_text().splitlines()
        self.assertEqual(len(sums), 4)
        for src in self.paths.values():
            digest = sha256((self.dist / src.name).read_bytes()).hexdigest()
            self.assertIn(f"{digest}  {src.name}", sums)

    def test_missing_target_is_rejected(self):
        path = next(iter(self.paths.values()))
        path.unlink()
        path.parent.rmdir()
        with self.assertRaises(SystemExit):
            release.collect(self.tag, self.incoming, self.dist)

    def test_extra_asset_is_rejected(self):
        (next(iter(self.paths.values())).parent / "extra").touch()
        with self.assertRaises(SystemExit):
            release.collect(self.tag, self.incoming, self.dist)

    def test_missing_binary_is_rejected(self):
        path = self.paths["x86_64-pc-windows-msvc"]
        with zipfile.ZipFile(path, "w") as archive:
            archive.writestr("rustuse.exe", b"fixture")
        with self.assertRaises(SystemExit):
            release.collect(self.tag, self.incoming, self.dist)

    def test_version_mismatch_stops_packaging(self):
        with patch.object(release, "output", return_value="rustuse 0.2.0-beta.1"), self.assertRaises(SystemExit):
            release.build_archive(self.tag, release.TARGETS[0], self.root, self.dist)
        self.assertFalse(self.dist.exists())
