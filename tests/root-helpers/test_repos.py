import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import support

repos = support.load("repos")

STOCK = """\
[options]
HoldPkg     = pacman glibc
Architecture = auto
#Color
ParallelDownloads = 5
IgnorePkg   = libcamera libcamera-ipa
CheckSpace
ParallelDownloads = 5
DownloadUser = alpm
SigLevel    = Required DatabaseOptional
LocalFileSigLevel = Optional

#[core-testing]
#Include = /etc/pacman.d/mirrorlist

[core]
Include = /etc/pacman.d/mirrorlist

[extra]
Include = /etc/pacman.d/mirrorlist

#[multilib]
#Include = /etc/pacman.d/mirrorlist

[custom]
SigLevel = Optional TrustAll
Server = file:///home/custompkgs
"""


class Repos(unittest.TestCase):
    def setUp(self):
        self.root = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.root)
        (self.root / "pacman.d").mkdir()
        self.conf = self.root / "pacman.conf"
        self.local = self.root / "pacman.d/local.conf"
        self.multilib = self.root / "pacman.d/multilib.conf"
        self.held = self.root / "pacman.d/mars-undo-held.conf"
        self.backup = self.root / "pacman.conf.before-mars"
        self.snapshot = self.root / "pacman.d/mars-snapshot"
        self.mars_mirrorlist = self.root / "pacman.d/mars-mirrorlist"
        for name, path in (("CONF", self.conf), ("LOCAL", self.local), ("HELD", self.held),
                           ("MULTILIB", self.multilib), ("BACKUP", self.backup),
                           ("SNAPSHOT", self.snapshot), ("MARS_MIRRORLIST", self.mars_mirrorlist)):
            patcher = mock.patch.object(repos, name, path)
            patcher.start()
            self.addCleanup(patcher.stop)

    def installed(self, names, multilib_repo=()):
        def pacman(*args):
            if args[0] == "-Slq":
                return None if multilib_repo is None else list(multilib_repo)
            return list(names)
        patcher = mock.patch.object(repos, "pacman", pacman)
        patcher.start()
        self.addCleanup(patcher.stop)
        on = mock.patch.object(repos, "multilib_on",
                               lambda: self.multilib.read_text() == repos.multilib_conf())
        on.start()
        self.addCleanup(on.stop)

    def pacman_conf(self, *args):
        text = self.conf.read_text().replace("/etc/pacman.d/multilib.conf", str(self.multilib))
        text = text.replace("/etc/pacman.d/local.conf", str(self.local))
        text = text.replace("/etc/pacman.d/mars-undo-held.conf", str(self.held))
        moved = self.root / "moved.conf"
        moved.write_text(text)
        done = subprocess.run(["pacman-conf", "--config", str(moved), *args],
                              capture_output=True, text=True, check=True)
        self.assertEqual(done.stderr, "")
        return done.stdout.split("\n")[:-1]

    def test_a_machine_keeps_its_own_lines_in_local_conf(self):
        self.conf.write_text(STOCK)
        with mock.patch("sys.stderr") as stderr:
            repos.apply()
        stderr.write.assert_not_called()
        self.assertEqual(self.conf.read_text(), repos.mars_conf())
        self.assertEqual(self.backup.read_text(), STOCK)
        local = self.local.read_text()
        self.assertIn("[options]\nIgnorePkg = libcamera libcamera-ipa\n", local)
        self.assertIn("[custom]\nSigLevel = Optional TrustAll\nServer = file:///home/custompkgs\n", local)
        self.assertNotIn("ParallelDownloads", local)
        self.assertNotIn("[core]", local)
        self.assertEqual(self.pacman_conf("--repo-list"), ["core", "extra", "multilib", "custom"])
        self.assertEqual(self.pacman_conf("IgnorePkg"), ["libcamera", "libcamera-ipa"])
        self.assertEqual(repos.pending(), [])

    def test_a_fresh_machine_gets_multilib_and_an_empty_local_conf(self):
        repos.apply()
        self.assertEqual(self.local.read_text(), repos.LOCAL_HEAD + "\n[options]\n")
        self.assertEqual(self.pacman_conf("--repo-list"), ["core", "extra", "multilib"])
        self.assertFalse(self.backup.exists())

    def test_an_option_changed_by_hand_overrides_mars(self):
        self.conf.write_text(STOCK.replace("ParallelDownloads = 5", "ParallelDownloads = 10"))
        repos.apply()
        self.assertEqual(self.pacman_conf("ParallelDownloads"), ["10"])

    def test_local_conf_keeps_what_it_has_and_only_grows(self):
        self.local.write_text("[options]\nColor\n")
        self.conf.write_text(STOCK)
        repos.apply()
        self.assertTrue(self.local.read_text().startswith("[options]\nColor\n\n"))
        self.assertEqual(self.pacman_conf("--repo-list"), ["core", "extra", "multilib", "custom"])
        self.assertEqual(self.pacman_conf("Color"), ["Color"])

    def test_a_later_hand_edit_moves_to_local_conf(self):
        self.conf.write_text(STOCK)
        repos.apply()
        local = self.local.read_text()
        edited = repos.mars_conf().replace("[options]\n", "[options]\nColor\nIgnorePkg = libcamera libcamera-ipa\n")
        self.conf.write_text(edited + "\n[mine]\nServer = file:///x\n\n[custom]\nServer = file:///y\n")
        self.assertEqual(len(repos.pending()), 2)
        with mock.patch("sys.stderr"):
            repos.apply()
        self.assertEqual(self.conf.read_text(), repos.mars_conf())
        self.assertEqual(self.local.read_text(), local + "\n[options]\nColor\n\n[mine]\nServer = file:///x\n")
        self.assertEqual(self.backup.read_text(), STOCK)
        self.assertEqual(self.pacman_conf("--repo-list"), ["core", "extra", "multilib", "custom", "mine"])
        self.assertEqual(self.pacman_conf("--repo", "custom")[-1], "Server = file:///home/custompkgs")
        self.assertEqual(repos.pending(), [])

    def test_what_cant_move_as_it_was_is_said(self):
        old = ("[options]\nArchitecture = auto\n\n[core-testing]\nInclude = /etc/pacman.d/mirrorlist\n\n"
               "[core]\nServer = http://cache.lan/$repo\nInclude = /etc/pacman.d/mirrorlist\n\n"
               "[extra]\nInclude = /etc/pacman.d/mirrorlist\n")
        said = repos.notes(old, None)
        self.assertIn("[core-testing] now comes after Arch's repositories, not before core", said)
        self.assertIn("DownloadUser = alpm is on again (Mars's default)", said)
        self.assertIn("[core] Server = http://cache.lan/$repo is gone (Arch's mirrors serve core)", said)
        self.assertNotIn("Architecture = auto is on again (Mars's default)", said)
        self.assertEqual(repos.notes(STOCK, None), [])

    def test_a_hand_edit_of_marss_file_gets_no_false_notes(self):
        edited = repos.mars_conf().replace("[options]\n", "[options]\nColor\n")
        self.assertEqual(repos.notes(edited, None), [])

    def test_a_repo_local_conf_already_has_is_said_not_moved(self):
        self.local.write_text("[options]\n\n[custom]\nServer = file:///old\n")
        self.conf.write_text(repos.mars_conf() + "\n[custom]\nServer = file:///new\n")
        self.assertEqual(repos.notes(self.conf.read_text(), self.local.read_text()),
                         ["[custom] stays as local.conf has it: change it there"])
        with mock.patch("sys.stderr"):
            repos.apply()
        self.assertEqual(self.pacman_conf("--repo", "custom")[-1], "Server = file:///old")

    def test_an_option_set_back_to_an_earlier_value_takes_effect(self):
        self.local.write_text("[options]\nParallelDownloads = 10\n\n[options]\nParallelDownloads = 20\n")
        self.conf.write_text(repos.mars_conf().replace("ParallelDownloads = 5", "ParallelDownloads = 10"))
        repos.apply()
        self.assertEqual(self.pacman_conf("ParallelDownloads"), ["10"])

    def test_off_is_refused_while_pacman_cant_read_its_settings(self):
        repos.apply()
        self.installed(["lib32-glibc"])
        with mock.patch.object(repos, "multilib_on", lambda: None), mock.patch("sys.stderr"):
            self.assertEqual(repos.multilib("off"), 1)
        self.assertEqual(self.multilib.read_text(), repos.multilib_conf())

    def test_off_stays_off_through_updates(self):
        repos.apply()
        self.installed([])
        with mock.patch("sys.stdout"):
            self.assertEqual(repos.multilib("off"), 0)
        repos.apply()
        self.assertEqual(self.multilib.read_text(), repos.MULTILIB_OFF)
        self.assertEqual(repos.pending(), [])
        self.assertEqual(self.pacman_conf("--repo-list"), ["core", "extra"])

    def test_off_is_refused_while_something_from_multilib_is_installed(self):
        repos.apply()
        self.installed(["glibc", "lib32-glibc", "steam"], multilib_repo=["steam", "lib32-glibc"])
        with mock.patch("sys.stderr"):
            self.assertEqual(repos.multilib("off"), 1)
        self.assertEqual(self.multilib.read_text(), repos.multilib_conf())

    def test_a_lib32_package_holds_it_on_without_a_synced_list(self):
        repos.apply()
        self.installed(["lib32-mesa"])
        with mock.patch("sys.stderr"):
            self.assertEqual(repos.multilib("off"), 1)

    def test_off_is_refused_while_its_package_list_cant_be_read(self):
        repos.apply()
        self.installed(["steam"], multilib_repo=None)
        with mock.patch("sys.stderr"):
            self.assertEqual(repos.multilib("off"), 1)
        self.assertEqual(self.multilib.read_text(), repos.multilib_conf())

    def test_on_again_also_puts_marss_pacman_conf_back(self):
        self.multilib.write_text(repos.MULTILIB_OFF)
        self.conf.write_text(STOCK)
        self.installed([])
        with mock.patch("sys.stdout"):
            repos.multilib("on")
        self.assertEqual(self.multilib.read_text(), repos.multilib_conf())
        self.assertEqual(self.pacman_conf("--repo-list"), ["core", "extra", "multilib", "custom"])

    def test_the_held_file_is_made_when_missing_and_never_overwritten(self):
        repos.apply()
        self.assertEqual(self.held.read_text(), repos.HELD_NONE)
        self.assertEqual(self.pacman_conf("IgnorePkg"), [])
        self.held.write_text("[options]\nIgnorePkg = alice bob\n")
        self.assertEqual(repos.pending(), [])
        repos.apply()
        self.assertEqual(self.held.read_text(), "[options]\nIgnorePkg = alice bob\n")
        self.assertEqual(self.pacman_conf("IgnorePkg"), ["alice", "bob"])

    def test_the_held_file_is_pending_before_pacman_conf_includes_it(self):
        self.conf.write_text(repos.mars_conf())
        self.multilib.write_text(repos.multilib_conf())
        self.local.write_text(repos.LOCAL_HEAD + "\n[options]\n")
        self.assertEqual([str(path) for path, _, _ in repos.changes()], [str(self.held)])

    def packaged(self, mirrorlist=True):
        self.snapshot.write_text("Server = https://archive.archlinux.org/repos/2026/12/01/$repo/os/$arch\n")
        if mirrorlist:
            self.mars_mirrorlist.write_text(
                "Server = https://github.com/marsian83/mars-packages/releases/download/$repo\n")

    def test_a_checkout_machine_reads_arch_mirrors_and_has_no_mars_repo(self):
        self.conf.write_text(STOCK)
        repos.apply()
        conf = self.conf.read_text()
        self.assertNotIn("[mars]", conf)
        self.assertEqual(conf.count("Include = /etc/pacman.d/mirrorlist\n"), 2)
        self.assertNotIn("mars-snapshot", conf)
        self.assertEqual(self.multilib.read_text(), "[multilib]\nInclude = /etc/pacman.d/mirrorlist\n")
        self.assertEqual(self.pacman_conf("--repo-list"), ["core", "extra", "multilib", "custom"])

    def test_the_snapshot_serves_core_extra_and_multilib(self):
        self.packaged(mirrorlist=False)
        self.conf.write_text(STOCK)
        repos.apply()
        self.assertNotIn("[mars]", self.conf.read_text())
        self.assertNotIn("/etc/pacman.d/mirrorlist", self.conf.read_text())
        self.assertEqual(self.pacman_conf("--repo-list"), ["core", "extra", "multilib", "custom"])
        for repo, arch in (("core", "core"), ("extra", "extra"), ("multilib", "multilib")):
            self.assertIn(f"Server = https://archive.archlinux.org/repos/2026/12/01/{arch}/os/x86_64",
                          self.pacman_conf("--repo", repo))
        self.assertEqual(repos.pending(), [])

    def test_the_mars_repo_comes_before_core(self):
        self.packaged()
        repos.apply()
        self.assertEqual(self.pacman_conf("--repo-list"), ["mars", "core", "extra", "multilib"])
        self.assertIn("Server = https://github.com/marsian83/mars-packages/releases/download/mars",
                      self.pacman_conf("--repo", "mars"))
        self.assertEqual(repos.notes(self.conf.read_text(), None), [])
        self.assertEqual(repos.pending(), [])

    def test_a_mars_multilib_file_follows_the_snapshot_and_off_stays_off(self):
        repos.apply()
        self.assertEqual(self.multilib.read_text(), repos.multilib_conf(False))
        self.packaged()
        self.assertEqual(len(repos.pending()), 2)
        with mock.patch("sys.stderr") as stderr:
            repos.apply()
        stderr.write.assert_not_called()
        self.assertFalse(self.backup.exists())
        self.assertEqual(self.multilib.read_text(), repos.multilib_conf(True))
        self.installed([])
        with mock.patch("sys.stdout"):
            self.assertEqual(repos.multilib("off"), 0)
        self.snapshot.unlink()
        repos.apply()
        self.assertEqual(self.multilib.read_text(), repos.MULTILIB_OFF)
        self.assertEqual(self.pacman_conf("--repo-list"), ["mars", "core", "extra"])

    def test_an_old_mars_repo_is_not_moved_to_local_conf(self):
        self.packaged()
        old = STOCK.replace("#[core-testing]", "[mars]\nServer = https://example.com/$repo\n\n#[core-testing]")
        self.conf.write_text(old)
        said = repos.notes(old, None)
        self.assertIn("[mars] Server = https://example.com/$repo is gone (Mars's mirrors serve mars)", said)
        self.assertFalse(any("now comes after" in note for note in said))
        with mock.patch("sys.stderr"):
            repos.apply()
        self.assertNotIn("[mars]", self.local.read_text())
        self.assertNotIn("example.com", self.local.read_text())
        self.assertEqual(self.conf.read_text(), repos.mars_conf())
        self.assertEqual(self.pacman_conf("--repo-list"), ["mars", "core", "extra", "multilib", "custom"])
        self.assertEqual(self.pacman_conf("--repo", "mars")[-1],
                         "Server = https://github.com/marsian83/mars-packages/releases/download/mars")

    def test_a_stale_multilib_file_is_replaced(self):
        self.multilib.write_text("[multilib]\nServer = http://old/\n")
        repos.apply()
        self.assertEqual(self.multilib.read_text(), repos.multilib_conf())


if __name__ == "__main__":
    unittest.main()
