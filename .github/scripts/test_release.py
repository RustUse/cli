"""Exercise release gates offline. No remote writes, real tags or credentials."""

from hashlib import sha256
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from unittest import TestCase
from unittest.mock import patch
import zipfile

import release


class TagTests(TestCase):
    version = "0.2.0-beta.2"
    tag = "v" + version
    sha = "a" * 40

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
