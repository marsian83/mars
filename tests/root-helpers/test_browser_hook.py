import json
import re
import shutil
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import support

hook = support.load("browser-hook")
ALL_BROWSERS = list(hook.BROWSERS)
ALL_CHROMIUM = hook.CHROMIUM

PACMAN_HOOK = support.REPO / "root/etc/pacman.d/hooks/mars-browsers.hook"


class BrowserHook(unittest.TestCase):
    def setUp(self):
        self.root = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.root)
        self.firefox = self.root / "usr/lib/firefox"
        self.zen = self.root / "opt/zen-browser-bin"
        for browser in (self.firefox, self.zen):
            (browser / "defaults/pref").mkdir(parents=True)
            (browser / "application.ini").write_text("[App]\n")
            (browser / "defaults/pref/channel-prefs.js").write_text("")
        self.gone = self.root / "usr/lib/librewolf"
        browsers = [self.firefox, self.zen, self.gone]
        patcher = mock.patch.object(hook, "BROWSERS", browsers)
        patcher.start()
        self.addCleanup(patcher.stop)
        self.chromium = self.root / "usr/lib/chromium"
        self.initial = self.chromium / "initial_preferences"
        patcher = mock.patch.object(hook, "CHROMIUM", self.chromium)
        patcher.start()
        self.addCleanup(patcher.stop)

    def install_chromium(self):
        self.chromium.mkdir(parents=True)
        (self.chromium / "chromium").write_text("")
        for path, text in hook.changes():
            path.write_text(text)

    def test_an_installed_browser_gets_both_files(self):
        self.assertEqual(len(hook.pending()), 4)
        hook.apply()
        for browser in (self.firefox, self.zen):
            self.assertEqual((browser / "mars.cfg").read_text(), hook.CFG_JS)
            self.assertEqual((browser / "defaults/pref/mars.js").read_text(), hook.PREFS_JS)
        self.assertEqual(hook.pending(), [])

    def test_a_changed_file_is_written_again(self):
        hook.apply()
        (self.zen / "mars.cfg").write_text("// old\n")
        self.assertEqual(hook.pending(), [f"{self.zen / 'mars.cfg'} (the browser follows Mars's theme)"])
        hook.apply()
        self.assertEqual((self.zen / "mars.cfg").read_text(), hook.CFG_JS)

    def test_a_removed_browser_leaves_nothing_of_ours(self):
        (self.gone / "defaults/pref").mkdir(parents=True)
        (self.gone / "mars.cfg").write_text(hook.CFG_JS)
        (self.gone / "defaults/pref/mars.js").write_text(hook.PREFS_JS)
        self.assertIn(f"remove {self.gone / 'mars.cfg'} (its browser is gone)", hook.pending())
        hook.apply()
        self.assertFalse(self.gone.exists())

    def test_a_removed_browser_keeps_what_isnt_ours(self):
        (self.gone / "defaults/pref").mkdir(parents=True)
        (self.gone / "mars.cfg").write_text(hook.CFG_JS)
        (self.gone / "profile-leftover").write_text("")
        hook.apply()
        self.assertFalse((self.gone / "mars.cfg").exists())
        self.assertFalse((self.gone / "defaults").exists())
        self.assertTrue((self.gone / "profile-leftover").exists())

    def test_the_browser_folder_comes_from_the_prefix_then_usr_then_home(self):
        # a package install has no ~/.local/share/mars/browser, so that folder is only the last try
        cfg = hook.CFG_JS
        order = [cfg.index('env.get("MARS_PREFIX")'), cfg.index('"/usr"]'),
                 cfg.index('[".local", "share", "mars", "browser"]'),
                 cfg.index("folders.find(candidate => candidate.exists())")]
        self.assertEqual(order, sorted(order))
        self.assertIn("/share/mars/browser`", cfg)

    def test_the_pacman_hook_watches_every_browser(self):
        targets = re.findall(r"^Target = (.+)$", PACMAN_HOOK.read_text(), re.MULTILINE)
        self.assertEqual(sorted(targets),
                         sorted([f"{str(browser)[1:]}/application.ini" for browser in ALL_BROWSERS]
                                + [f"{str(ALL_CHROMIUM)[1:]}/chromium"]))

    def test_chromium_starts_on_the_gtk_theme(self):
        self.install_chromium()
        self.assertEqual(hook.pending(),
                         [f"{self.initial} (new Chromium profiles follow Mars's theme)"])
        hook.apply()
        self.assertEqual(json.loads(self.initial.read_text()),
                         {"extensions": {"theme": {"system_theme": 1}}})
        self.assertEqual(self.initial.stat().st_mode & 0o777, 0o644)
        self.assertEqual(hook.pending(), [])

    def test_no_chromium_no_file(self):
        hook.apply()
        self.assertFalse(self.chromium.exists())

    def test_chromium_keeps_an_initial_preferences_that_isnt_ours(self):
        self.install_chromium()
        for theirs in (b'{"homepage": "https://example.org"}', b"\xff\xfe", b""):
            self.initial.write_bytes(theirs)
            self.assertEqual(hook.pending(), [])
            hook.apply()
            self.assertEqual(self.initial.read_bytes(), theirs)

    def test_a_link_at_chromiums_file_is_not_followed(self):
        self.install_chromium()
        self.initial.symlink_to(self.root / "elsewhere")
        hook.apply()
        self.assertFalse((self.root / "elsewhere").exists())

    def test_ours_makes_way_for_a_master_preferences(self):
        self.install_chromium()
        hook.apply()
        (self.chromium / "master_preferences").write_text("{}")
        hook.apply()
        self.assertFalse(self.initial.exists())
        self.assertEqual(hook.pending(), [])

    def test_a_removed_chromium_leaves_nothing_of_ours(self):
        self.install_chromium()
        hook.apply()
        (self.chromium / "chromium").unlink()
        hook.apply()
        self.assertFalse(self.chromium.exists())

    def test_a_removed_chromium_keeps_a_file_that_isnt_ours(self):
        self.chromium.mkdir(parents=True)
        self.initial.write_text("{}")
        hook.apply()
        self.assertEqual(self.initial.read_text(), "{}")


if __name__ == "__main__":
    unittest.main()
