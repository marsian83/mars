import fcntl
import os
import tempfile
import threading
import unittest
from pathlib import Path
from unittest import mock

import support

mars_files = support.shared("mars_files")


class Written(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        self.path = self.folder / "state.json"

    def test_the_data_is_put_whole_with_its_mode_and_nothing_else_is_left(self):
        mars_files.written(self.path, "één\n", 0o640)
        self.assertEqual(self.path.read_text(encoding="utf-8"), "één\n")
        self.assertEqual(self.path.stat().st_mode & 0o777, 0o640)
        mars_files.written(str(self.path), b"two\n", 0o600)
        self.assertEqual(self.path.read_bytes(), b"two\n")
        self.assertEqual(self.path.stat().st_mode & 0o777, 0o600)
        self.assertEqual(sorted(os.listdir(self.folder)), ["state.json"])

    def test_temp_files_a_crash_left_or_links_planted_beside_it_are_never_used(self):
        target = self.folder / "elsewhere"
        target.write_text("secret\n")
        for name in (f".state.json.{os.getpid()}", ".state.json.new", ".state.json.mars-new", "state.tmp"):
            (self.folder / name).symlink_to(target)
        (self.folder / ".state.json.abcd1234.tmp").write_text("left by a crash\n")
        mars_files.written(self.path, "new\n", 0o644)
        self.assertEqual(self.path.read_text(), "new\n")
        self.assertEqual(target.read_text(), "secret\n")
        self.assertFalse(self.path.is_symlink())

    def test_a_link_at_the_path_itself_is_replaced_not_written_through(self):
        target = self.folder / "elsewhere"
        target.write_text("secret\n")
        self.path.symlink_to(target)
        mars_files.written(self.path, "new\n", 0o644)
        self.assertFalse(self.path.is_symlink())
        self.assertEqual(target.read_text(), "secret\n")

    def test_a_write_that_fails_leaves_the_old_file_and_no_temp_file(self):
        mars_files.written(self.path, "old\n", 0o644)
        with mock.patch.object(mars_files.os, "replace", side_effect=OSError(28, "No space left on device")), \
                self.assertRaises(OSError):
            mars_files.written(self.path, "new\n", 0o644)
        self.assertEqual(self.path.read_text(), "old\n")
        self.assertEqual(sorted(os.listdir(self.folder)), ["state.json"])

    def test_the_file_and_its_folder_are_synced(self):
        synced = []
        real = os.fsync
        with mock.patch.object(mars_files.os, "fsync", lambda fd: synced.append(os.readlink(f"/proc/self/fd/{fd}"))
                               or real(fd)):
            mars_files.written(self.path, "x\n", 0o644)
        self.assertEqual(len(synced), 2)
        self.assertTrue(Path(synced[0]).name.startswith(".state.json."))
        self.assertEqual(Path(synced[1]), self.folder)

    def test_an_owner_is_given_to_the_temp_file_before_it_is_renamed(self):
        owned = []
        with mock.patch.object(mars_files.os, "chown", lambda path, uid, gid: owned.append(
                (Path(path).parent, Path(path).name != "state.json", uid, gid))):
            mars_files.written(self.path, "x\n", 0o640, (0, 190))
        self.assertEqual(owned, [(self.folder, True, 0, 190)])


class Locked(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.top = Path(folder.name)

    def test_the_folder_is_made_with_its_mode_and_held_while_the_block_runs(self):
        folder = self.top / "state"
        with mars_files.locked(folder, 0o700):
            self.assertEqual(folder.stat().st_mode & 0o777, 0o700)
            fd = os.open(folder, os.O_RDONLY | os.O_DIRECTORY)
            self.addCleanup(os.close, fd)
            with self.assertRaises(BlockingIOError):
                fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        fcntl.flock(fd, fcntl.LOCK_UN)

    def test_a_second_holder_waits_for_the_first(self):
        folder = self.top / "state"
        order = []
        def second():
            with mars_files.locked(folder):
                order.append("second")

        with mars_files.locked(folder):
            other = threading.Thread(target=second)
            other.start()
            other.join(0.2)
            order.append("first done")
        other.join(5)
        self.assertEqual(order, ["first done", "second"])

    def test_a_link_in_place_of_the_folder_is_refused(self):
        (self.top / "real").mkdir()
        (self.top / "state").symlink_to(self.top / "real")
        with self.assertRaises(OSError):
            with mars_files.locked(self.top / "state"):
                pass


if __name__ == "__main__":
    unittest.main()
