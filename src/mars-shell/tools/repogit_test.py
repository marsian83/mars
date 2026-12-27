import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import repogit

ALICE = ("-c", "user.name=Alice", "-c", "user.email=alice@example.org")


def started(folder):
    folder.mkdir()
    (folder / folder.name).write_text("text\n")
    repogit.git(folder, "init", "-q")
    repogit.git(folder, "add", ".")
    repogit.git(folder, *ALICE, "commit", "-q", "-m", "first")


class Git(unittest.TestCase):
    def setUp(self):
        made = tempfile.TemporaryDirectory(prefix="mars-repogit-")
        self.addCleanup(made.cleanup)
        self.folder = Path(made.name)
        no_settings = mock.patch.dict(os.environ, HOME=made.name, XDG_CONFIG_HOME=made.name)
        no_settings.start()
        self.addCleanup(no_settings.stop)

    def test_works_on_its_folder_when_the_environment_names_another_repository(self):
        named, own = self.folder / "named", self.folder / "own"
        started(named)
        index = (named / ".git/index").read_bytes()
        hook = {"GIT_DIR": f"{named}/.git", "GIT_WORK_TREE": str(named), "GIT_INDEX_FILE": f"{named}/.git/index"}
        for names in (hook, {"GIT_INDEX_FILE": hook["GIT_INDEX_FILE"]}):
            with self.subTest(names=list(names)), mock.patch.dict(os.environ, names):
                started(own)
                self.assertEqual(repogit.git(own, "ls-tree", "--name-only", "HEAD"), b"own\n")
                self.assertEqual((named / ".git/index").read_bytes(), index)
                self.assertEqual(repogit.git(named, "rev-list", "--count", "--all"), b"1\n")
            own.rename(self.folder / f"done-{len(names)}")

    def test_a_failure_carries_what_git_said(self):
        with self.assertRaises(subprocess.CalledProcessError) as failed:
            repogit.git(self.folder / "missing", "status")
        self.assertIn("missing", failed.exception.__notes__[0])


if __name__ == "__main__":
    unittest.main()
