import json
import os
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import support

sbctl_home = support.load("sbctl-home")

CONF = support.REPO / "root/etc/sbctl/sbctl.conf"


class SbctlHome(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        root = Path(self.tmp.name)
        self.boot_state = root / "mars-boot"
        self.boot_state.mkdir()
        self.home = self.boot_state / "sbctl"
        self.installed = root / "etc/sbctl/sbctl.conf"
        self.usr_share = root / "usr/share/secureboot"
        self.var_lib = root / "var/lib/sbctl"
        old_places = (sbctl_home.Place(str(self.usr_share), "files.db", "bundles.db"),
                      sbctl_home.Place(str(self.var_lib), "files.json", "bundles.json"))
        for name, value in (("BOOT_STATE", str(self.boot_state)), ("HOME", str(self.home)),
                            ("HOME_PLACE", sbctl_home.Place(str(self.home), "files.json", "bundles.json")),
                            ("SBCTL_CONF", str(self.installed)), ("OWNER", os.getuid()),
                            ("OLD_PLACES", old_places)):
            patcher = mock.patch.object(sbctl_home, name, value)
            patcher.start()
            self.addCleanup(patcher.stop)

    def keys(self, folder: Path, mark: str):
        for name in sbctl_home.KEY_NAMES:
            (folder / "keys" / name).mkdir(parents=True)
            for part in ("key", "pem"):
                key = folder / "keys" / name / f"{name}.{part}"
                key.write_text(f"{mark} {name}.{part}\n")
                key.chmod(0o600 if part == "key" else 0o644)
        (folder / "keys").chmod(0o700)

    def check(self) -> list[str]:
        return sbctl_home.pending(str(CONF))

    def apply(self):
        self.assertEqual(sbctl_home.main(["apply", str(CONF)]), 0)

    def test_check_and_apply_agree_and_a_second_apply_has_nothing_to_do(self):
        self.assertEqual(len(self.check()), 2)
        self.apply()
        self.assertEqual(self.check(), [])
        self.assertEqual(self.home.stat().st_mode & 0o7777, 0o700)
        self.assertEqual(self.installed.read_bytes(), CONF.read_bytes())
        self.assertEqual(self.installed.stat().st_mode & 0o777, 0o644)
        self.home.chmod(0o755)
        self.assertEqual(len(self.check()), 1)
        self.apply()
        self.assertEqual(self.check(), [])

    def test_without_the_boot_state_subvolume_nothing_is_pending_or_done(self):
        self.boot_state.rmdir()
        self.assertEqual(self.check(), [])
        self.apply()
        self.assertFalse(self.boot_state.exists())
        self.assertFalse(self.installed.exists())

    def test_sbctls_state_in_var_lib_is_copied_in_modes_kept_and_left_where_it_was(self):
        self.keys(self.var_lib, "old")
        listed = {"/efi/EFI/mars/mars.efi": {"file": "/efi/EFI/mars/mars.efi",
                                             "output_file": "/efi/EFI/mars/mars.efi"}}
        (self.var_lib / "files.json").write_text(json.dumps(listed))
        (self.var_lib / "bundles.json").write_text("{}")
        (self.var_lib / "GUID").write_text("0f6e3c1a-guid")
        self.apply()
        self.assertEqual((self.home / "keys/db/db.key").read_text(), "old db.key\n")
        self.assertEqual((self.home / "keys/db/db.key").stat().st_mode & 0o777, 0o600)
        self.assertEqual((self.home / "keys").stat().st_mode & 0o777, 0o700)
        self.assertEqual((self.home / "GUID").read_text(), "0f6e3c1a-guid")
        self.assertEqual(json.loads((self.home / "files.json").read_text()), listed)
        self.assertEqual((self.home / "bundles.json").read_text(), "{}")
        self.assertTrue((self.var_lib / "keys/PK/PK.key").exists())
        self.assertEqual([path.name for path in self.home.rglob(f"*{sbctl_home.BESIDE}")], [])

    def test_the_old_folder_sbctl_prefers_names_its_lists_files_db(self):
        self.keys(self.usr_share, "oldest")
        self.keys(self.var_lib, "old")
        (self.usr_share / "files.db").write_text("{}")
        (self.usr_share / "GUID").write_text("guid")
        self.apply()
        self.assertEqual((self.home / "keys/PK/PK.pem").read_text(), "oldest PK.pem\n")
        self.assertEqual((self.home / "files.json").read_text(), "{}")
        self.assertFalse((self.home / "files.db").exists())

    def test_files_db_entries_in_the_old_folder_move_with_it_and_others_stay(self):
        self.keys(self.var_lib, "old")
        inside = f"{self.var_lib}/extra.efi"
        listed = {inside: {"file": inside, "output_file": inside},
                  "/efi/EFI/mars/mars.efi": {"file": "/efi/EFI/mars/mars.efi",
                                             "output_file": "/efi/EFI/mars/mars.efi"}}
        (self.var_lib / "files.json").write_text(json.dumps(listed))
        self.apply()
        moved = f"{self.home}/extra.efi"
        self.assertEqual(json.loads((self.home / "files.json").read_text()),
                         {moved: {"file": moved, "output_file": moved},
                          "/efi/EFI/mars/mars.efi": listed["/efi/EFI/mars/mars.efi"]})
        self.assertEqual(json.loads((self.var_lib / "files.json").read_text()), listed)

    def test_keys_already_in_the_new_home_are_never_overwritten(self):
        self.keys(self.var_lib, "old")
        self.home.mkdir(mode=0o700)
        self.keys(self.home, "new")
        self.apply()
        self.assertEqual((self.home / "keys/PK/PK.pem").read_text(), "new PK.pem\n")

    def test_an_old_folder_without_a_whole_set_of_keys_is_not_copied(self):
        (self.var_lib / "keys/PK").mkdir(parents=True)
        (self.var_lib / "GUID").write_text("guid")
        self.apply()
        self.assertFalse((self.home / "keys").exists())
        self.assertFalse((self.home / "GUID").exists())

    def test_a_copy_cut_off_before_the_keys_is_made_again_at_the_next_apply(self):
        self.keys(self.var_lib, "old")
        (self.var_lib / "GUID").write_text("guid")
        real = sbctl_home.copied_in

        def cut_at_keys(source, target, text=None):
            if target.endswith("/keys"):
                raise OSError(28, "No space left on device")
            return real(source, target, text)
        with mock.patch.object(sbctl_home, "copied_in", cut_at_keys):
            with self.assertRaises(OSError):
                sbctl_home.main(["apply", str(CONF)])
        self.assertFalse(self.installed.exists())
        self.assertEqual(len(self.check()), 1)
        self.apply()
        self.assertTrue(sbctl_home.have_keys(str(self.home)))
        self.assertEqual(self.check(), [])

    def test_apply_runs_it_before_any_pacman_run_and_check_reports_it(self):
        apply = (support.REPO / "root/apply.sh").read_text()
        running = apply.index("/usr/lib/mars/root/sbctl-home apply $sbctl_conf || pkg_failed=1")
        self.assertLess(running, apply.index("/usr/lib/mars/root/repos || pkg_failed=1"))
        self.assertLess(running, apply.index("pacman -Rn --noconfirm"))
        self.assertIn("root/etc/mars/sbctl-home check $sbctl_conf", apply)
        self.assertIn("sbctl_conf=root/etc/sbctl/sbctl.conf\n", apply)


if __name__ == "__main__":
    unittest.main()
