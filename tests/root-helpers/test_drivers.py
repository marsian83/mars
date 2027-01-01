import contextlib
import io
import os
import sys
import tempfile
import unittest
from pathlib import Path

import support
from fakes_store_vpn import Completed, Proxy, os_proxy, text_stdin

MASK = ("blacklist nvidia\nblacklist nvidia_drm\nblacklist nvidia_modeset\nblacklist nvidia_uvm\n"
        "install nvidia /bin/false\ninstall nvidia_drm /bin/false\ninstall nvidia_modeset /bin/false\n"
        "install nvidia_uvm /bin/false\n")

PACKAGED = ("# Blacklist nouveau and nova\nblacklist nouveau\nblacklist nova_core\nblacklist nova_drm\n\n"
            "softdep nvidia post: nvidia-uvm nvidia-drm\n")


def effective(path):
    return "".join(line for line in path.read_text().splitlines(True) if not line.startswith("#"))


class Machine:
    def __init__(self, root: Path):
        self.root = root
        self.provider = True
        self.packages = ["linux-zen", "nvidia-open-dkms", "nvidia-utils"]
        self.unowned = set()
        self.without_module = set()
        self.module_no_package_provides = False
        self.calls = []

    def run(self, argv):
        self.calls.append(argv)
        if argv[:2] == ["pacman", "-T"]:
            return Completed(returncode=0 if self.provider else 127)
        if argv == ["pacman", "-Qq"]:
            return Completed("".join(f"{name}\n" for name in self.packages))
        if argv[:2] == ["pacman", "-Qqo"]:
            kernel = Path(argv[2]).parent.name
            return Completed("linux\n", 1 if kernel in self.unowned else 0)
        if argv[0] == "modinfo":
            built = (self.provider or self.module_no_package_provides) and argv[2] not in self.without_module
            return Completed(returncode=0 if built else 1)
        if argv[:2] == ["systemctl", "reboot"]:
            return Completed()
        raise AssertionError(f"unexpected command {argv}")


class Drivers(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.base = Path(tmp.name)
        self.state = self.base / "var/lib/mars-drivers"
        self.modprobe = self.base / "run/modprobe.d"
        self.package_modprobe = self.base / "usr/lib/modprobe.d"
        self.modules = self.base / "usr/lib/modules"
        self.helper = support.load("drivers")
        self.helper.STATE = str(self.state)
        self.helper.MODPROBE = str(self.modprobe)
        self.helper.PACKAGE_MODPROBE = str(self.package_modprobe)
        self.helper.MODULES = str(self.modules)
        self.helper.SYSROOT = str(self.base)
        self.helper.os = os_proxy(geteuid=lambda: 0)
        self.machine = Machine(self.base)
        self.helper.run = self.machine.run
        self.kernel("7.3.6-zen1-1-zen", "linux-zen")
        self.pci("0000:00:02.0", "0x8086", "0x030000", "i915")
        self.pci("0000:01:00.0", "0x10de", "0x030200", "nouveau")
        self.pci("0000:01:00.1", "0x10de", "0x040300", "snd_hda_intel")

    def kernel(self, name, pkgbase):
        folder = self.modules / name
        folder.mkdir(parents=True)
        (folder / "pkgbase").write_text(f"{pkgbase}\n")
        (folder / "vmlinuz").write_text("")

    def pci(self, address, vendor, klass, driver=None):
        folder = self.base / "sys/bus/pci/devices" / address
        folder.mkdir(parents=True)
        (folder / "vendor").write_text(f"{vendor}\n")
        (folder / "class").write_text(f"{klass}\n")
        if driver:
            target = self.base / "sys/bus/pci/drivers" / driver
            target.mkdir(parents=True, exist_ok=True)
            (folder / "driver").symlink_to(target)

    def bind(self, address, driver):
        link = self.base / "sys/bus/pci/devices" / address / "driver"
        target = self.base / "sys/bus/pci/drivers" / driver
        target.mkdir(parents=True, exist_ok=True)
        link.unlink()
        link.symlink_to(target)

    def nvidia_utils(self, name="nvidia-utils.conf"):
        self.package_modprobe.mkdir(parents=True, exist_ok=True)
        (self.package_modprobe / name).write_text(PACKAGED)

    def nouveau_allowed(self, name="nvidia-utils.conf"):
        path = self.modprobe / name
        return path.exists() and "nouveau" not in effective(path)

    def main(self, *argv, stdin=""):
        out = io.StringIO()
        self.helper.sys = Proxy(sys, stdin=text_stdin(stdin.encode()))
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(io.StringIO()):
            code = self.helper.main(list(argv))
        return code, out.getvalue()

    def read(self, name):
        path = self.state / name
        if not path.exists():
            return None
        return dict(line.split("=", 1) for line in path.read_text().splitlines())

    def masked(self):
        return (self.modprobe / "mars-drivers-off.conf").exists()

    def install(self, targets="nvidia-open-dkms\nnvidia-utils\nlinux-zen-headers\n"):
        return self.main("hook", "--installed", stdin=targets)

    def test_installing_nvidias_driver_starts_a_trial_for_the_nvidia_display_function(self):
        self.assertEqual(self.install()[0], 0)
        trial = self.read("trial")
        self.assertEqual(trial["device"], "0000:01:00.0")
        self.assertEqual((trial["to"], trial["from"], trial["boots"]), ("nvidia", "nouveau", "0"))
        self.assertEqual(trial["packages"], "nvidia-open-dkms nvidia-utils linux-zen-headers")
        self.assertGreater(int(trial["started"]), 0)
        self.assertEqual(oct((self.state / "trial").stat().st_mode & 0o777), "0o644")
        self.assertFalse(self.masked())
        self.assertEqual([p.name for p in self.state.iterdir()], ["trial"])

    def test_installing_headers_or_utils_alone_starts_no_trial(self):
        self.install("linux-zen-headers\nnvidia-utils\n")
        self.assertIsNone(self.read("trial"))

    def test_switching_providers_while_nvidias_driver_drives_the_card_starts_no_trial(self):
        self.bind("0000:01:00.0", "nvidia")
        self.install()
        self.assertIsNone(self.read("trial"))
        self.assertFalse(self.masked())

    def test_an_upgrade_starts_no_trial(self):
        self.main("hook")
        self.assertIsNone(self.read("trial"))

    def test_no_nvidia_display_starts_no_trial(self):
        os.unlink(self.base / "sys/bus/pci/devices/0000:01:00.0/class")
        self.install()
        self.assertIsNone(self.read("trial"))

    def test_a_kernel_without_the_module_masks_instead_of_a_trial(self):
        self.kernel("7.3.6-arch1-1", "linux")
        self.machine.without_module.add("7.3.6-arch1-1")
        code, out = self.install()
        self.assertEqual(code, 0)
        self.assertIsNone(self.read("trial"))
        self.assertEqual(self.read("off")["why"], "no_module")
        self.assertEqual(self.read("off")["kernel"], "7.3.6-arch1-1")
        self.assertEqual((self.modprobe / "mars-drivers-off.conf").read_text(), MASK)
        self.assertFalse((self.modprobe / "nvidia-utils.conf").exists())
        self.assertIn("7.3.6-arch1-1", out)

    def test_a_modules_folder_no_package_owns_is_not_a_kernel(self):
        self.kernel("7.3.5-zen1-1-zen", "linux-zen")
        self.machine.unowned.add("7.3.5-zen1-1-zen")
        self.machine.without_module.add("7.3.5-zen1-1-zen")
        self.install()
        self.assertIsNotNone(self.read("trial"))
        self.assertFalse(self.masked())

    def test_the_hooks_own_mask_goes_once_every_kernel_has_the_module(self):
        self.machine.without_module.add("7.3.6-zen1-1-zen")
        self.main("hook")
        self.assertTrue(self.masked())
        self.machine.without_module.clear()
        self.main("hook")
        self.assertFalse(self.masked())
        self.assertFalse((self.modprobe / "nvidia-utils.conf").exists())
        self.assertIsNone(self.read("off"))

    def test_a_mask_for_another_reason_stays_when_the_modules_are_there(self):
        for why in ("unkept", "session_failed", "by_hand"):
            self.helper.mask_on(why)
            self.main("hook")
            self.assertEqual(self.read("off")["why"], why)
            self.assertTrue(self.masked())

    def test_a_missing_module_keeps_the_reason_of_a_mask_already_there(self):
        self.helper.mask_on("by_hand")
        self.machine.without_module.add("7.3.6-zen1-1-zen")
        self.main("hook")
        self.assertEqual(self.read("off")["why"], "by_hand")

    def test_removing_the_last_provider_clears_trial_off_and_mask(self):
        self.install()
        self.helper.mask_on("unkept")
        self.install()
        self.machine.provider = False
        self.main("hook")
        self.assertEqual(list(self.state.iterdir()), [])
        self.assertEqual(list(self.modprobe.iterdir()), [])

    def test_the_mask_lives_in_run_and_nothing_in_etc_is_touched(self):
        self.assertEqual(support.load("drivers").MODPROBE, "/run/modprobe.d")
        etc = self.base / "etc/modprobe.d"
        etc.mkdir(parents=True)
        (etc / "nvidia-utils.conf").write_text("options nvidia_drm modeset=1\n")
        self.nvidia_utils()
        self.install()
        for argv in (["boot"], ["boot"], ["on"], ["off"]):
            self.main(*argv)
        self.machine.provider = False
        self.main("hook")
        self.assertEqual([p.name for p in etc.iterdir()], ["nvidia-utils.conf"])
        self.assertEqual((etc / "nvidia-utils.conf").read_text(), "options nvidia_drm modeset=1\n")

    def test_the_mask_and_nouveau_comes_back_from_state_on_every_boot(self):
        self.nvidia_utils()
        self.helper.mask_on("by_hand")
        for name in os.listdir(self.modprobe):
            os.unlink(self.modprobe / name)
        self.main("boot")
        self.assertEqual((self.modprobe / "mars-drivers-off.conf").read_text(), MASK)
        self.assertTrue(self.nouveau_allowed())
        self.assertEqual(self.read("off")["why"], "by_hand")

    def test_a_boot_without_a_mask_writes_none(self):
        self.nvidia_utils()
        self.modprobe.mkdir(parents=True)
        (self.modprobe / "mars-drivers-off.conf").write_text(MASK)
        self.main("boot")
        self.assertEqual(list(self.modprobe.iterdir()), [])

    def test_going_back_with_nvidia_utils_kept_still_lets_nouveau_drive_the_card(self):
        self.nvidia_utils()
        self.install()
        self.assertFalse(self.nouveau_allowed())
        self.main("boot")
        self.main("boot")
        self.assertTrue(self.nouveau_allowed())
        self.machine.provider = False
        self.main("hook")
        self.assertIsNone(self.read("off"))
        self.assertFalse(self.masked())
        self.assertTrue(self.nouveau_allowed())
        for name in os.listdir(self.modprobe):
            os.unlink(self.modprobe / name)
        self.main("boot")
        self.assertTrue(self.nouveau_allowed())
        os.unlink(self.package_modprobe / "nvidia-utils.conf")
        self.main("hook")
        self.assertEqual(list(self.modprobe.iterdir()), [])

    def test_every_packages_own_nouveau_blacklist_goes_while_its_driver_is_off(self):
        names = ("nvidia-utils.conf", "nvidia-580xx-utils.conf", "nvidia-470xx-utils.conf")
        for name in names:
            self.nvidia_utils(name)
        self.machine.without_module.add("7.3.6-zen1-1-zen")
        self.main("hook")
        for name in names:
            self.assertTrue(self.nouveau_allowed(name), name)
        self.machine.without_module.clear()
        self.main("hook")
        self.assertEqual(list(self.modprobe.iterdir()), [])

    def test_only_the_lines_that_block_nouveau_are_left_out(self):
        self.package_modprobe.mkdir(parents=True)
        (self.package_modprobe / "nvidia-580xx-utils.conf").write_text(
            PACKAGED + "  install\tnouveau /bin/false\noptions nvidia NVreg_X=1\n")
        self.helper.mask_on("by_hand")
        self.assertEqual(effective(self.modprobe / "nvidia-580xx-utils.conf"),
                         "blacklist nova_core\nblacklist nova_drm\n\n"
                         "softdep nvidia post: nvidia-uvm nvidia-drm\noptions nvidia NVreg_X=1\n")

    def test_a_nouveau_blacklist_of_another_kind_of_package_stays(self):
        self.nvidia_utils("bumblebee.conf")
        self.nvidia_utils()
        self.main("off")
        self.assertTrue(self.nouveau_allowed())
        self.assertFalse((self.modprobe / "bumblebee.conf").exists())

    def test_a_driver_no_package_says_it_provides_keeps_its_nouveau_blacklist_and_is_not_turned_off(self):
        self.nvidia_utils("nvidia-340xx.conf")
        self.machine.provider = False
        self.machine.module_no_package_provides = True
        self.main("hook")
        self.main("boot")
        self.assertEqual(self.main("off")[0], 1)
        self.assertIsNone(self.read("off"))
        self.assertFalse(self.modprobe.exists())

    def test_another_programs_modprobe_files_in_run_stay(self):
        self.modprobe.mkdir(parents=True)
        (self.modprobe / "other.conf").write_text("blacklist nouveau\n")
        self.nvidia_utils()
        self.main("off")
        self.main("on")
        self.assertEqual([p.name for p in self.modprobe.iterdir()], ["other.conf"])

    def test_a_modprobe_file_that_can_not_be_read_as_text_stops_nothing(self):
        self.package_modprobe.mkdir(parents=True)
        (self.package_modprobe / "nvidia-folder.conf").mkdir()
        (self.package_modprobe / "nvidia-gone.conf").symlink_to(self.base / "nowhere")
        (self.package_modprobe / "nvidia-x.conf").write_bytes(b"# \xff\nblacklist nouveau\n")
        self.assertEqual(self.main("off")[0], 0)
        self.assertEqual([p.name for p in sorted(self.modprobe.iterdir())],
                         ["mars-drivers-off.conf", "nvidia-x.conf"])

    def test_the_boot_unit_runs_for_the_files_the_helper_copies(self):
        unit = support.REPO / "root/etc/systemd/system/mars-drivers-boot.service"
        condition = "ConditionPathExistsGlob=|"
        globs = [line.removeprefix(condition) for line in unit.read_text().splitlines() if line.startswith(condition)]
        helper = support.load("drivers")
        self.assertEqual(globs, [f"{helper.PACKAGE_MODPROBE}/{helper.DRIVER_FILES}"])

    def test_without_nvidias_driver_the_hook_only_asks_pacman(self):
        self.machine.provider = False
        self.main("hook")
        self.assertEqual(self.machine.calls, [["pacman", "-T", "NVIDIA-MODULE"]])
        self.assertFalse(self.state.exists())

    def test_a_new_install_after_a_trial_that_went_back_starts_over(self):
        self.helper.mask_on("unkept")
        self.install()
        self.assertIsNone(self.read("off"))
        self.assertFalse(self.masked())
        self.assertEqual(self.read("trial")["boots"], "0")

    def test_the_first_boot_is_the_trial_and_the_second_goes_back(self):
        self.install()
        self.main("boot")
        self.assertEqual(self.read("trial")["boots"], "1")
        self.assertFalse(self.masked())
        self.main("boot")
        self.assertIsNone(self.read("trial"))
        self.assertEqual(self.read("off")["why"], "unkept")
        self.assertTrue(self.masked())

    def test_boot_keeps_the_trials_other_keys(self):
        self.install()
        before = self.read("trial")
        self.main("boot")
        after = self.read("trial")
        self.assertEqual({k: v for k, v in after.items() if k != "boots"},
                         {k: v for k, v in before.items() if k != "boots"})

    def test_a_kept_trial_counts_no_boots(self):
        self.install()
        self.main("boot")
        self.bind("0000:01:00.0", "nvidia")
        self.assertEqual(self.main("keep")[0], 0)
        self.main("boot")
        self.main("boot")
        self.assertIsNone(self.read("trial"))
        self.assertIsNone(self.read("off"))
        self.assertFalse(self.masked())

    def test_a_driver_that_has_not_driven_the_card_can_not_be_kept(self):
        self.install()
        self.bind("0000:01:00.0", "nvidia")
        self.assertEqual(self.main("keep")[0], 1)
        self.bind("0000:01:00.0", "nouveau")
        self.main("boot")
        self.assertEqual(self.main("keep")[0], 1)
        self.assertIsNotNone(self.read("trial"))
        self.main("boot")
        self.assertEqual(self.read("off")["why"], "unkept")

    def test_a_driver_that_failed_can_not_be_brought_back_for_good_without_running(self):
        self.helper.mask_on("session_failed")
        self.main("again")
        self.assertEqual(self.main("keep")[0], 1)
        self.main("boot")
        self.main("boot")
        self.assertEqual(self.read("off")["why"], "unkept")
        self.assertTrue(self.masked())

    def test_keeping_with_no_trial_changes_nothing(self):
        self.assertEqual(self.main("keep")[0], 0)
        self.assertFalse(self.state.exists())

    def test_a_trial_a_kernel_without_the_module_ended_starts_again_with_the_module(self):
        self.install()
        self.machine.without_module.add("7.3.6-zen1-1-zen")
        self.main("hook")
        self.main("hook")
        self.assertIsNone(self.read("trial"))
        self.assertEqual((self.read("off")["why"], self.read("off")["trial"]), ("no_module", "waits"))
        self.machine.without_module.clear()
        self.main("hook")
        self.assertIsNone(self.read("off"))
        self.assertFalse(self.masked())
        self.assertEqual((self.read("trial")["boots"], self.read("trial")["packages"]), ("0", "nvidia-open-dkms"))

    def test_a_driver_installed_before_its_module_is_there_gets_its_trial_later(self):
        self.machine.without_module.add("7.3.6-zen1-1-zen")
        self.install()
        self.assertEqual(self.read("off")["trial"], "waits")
        self.machine.without_module.clear()
        self.main("hook")
        self.assertEqual(self.read("trial")["boots"], "0")

    def test_a_kept_driver_comes_back_without_a_trial(self):
        self.bind("0000:01:00.0", "nvidia")
        self.machine.without_module.add("7.3.6-zen1-1-zen")
        self.main("hook")
        self.assertNotIn("trial", self.read("off"))
        self.machine.without_module.clear()
        self.main("hook")
        self.assertIsNone(self.read("trial"))
        self.assertIsNone(self.read("off"))

    def replace_with_one_from_elsewhere(self):
        self.machine.packages = ["linux-zen", "nvidia-580xx-dkms", "nvidia-580xx-utils"]
        self.main("hook")

    def test_a_driver_from_elsewhere_that_replaces_the_one_on_trial_is_never_turned_off(self):
        for boots_before in (0, 1):
            self.machine.packages = ["linux-zen", "nvidia-open-dkms", "nvidia-utils"]
            self.install()
            for _ in range(boots_before):
                self.main("boot")
            self.replace_with_one_from_elsewhere()
            self.assertIsNone(self.read("trial"))
            self.main("boot")
            self.main("boot")
            self.assertIsNone(self.read("off"))
            self.assertFalse(self.masked())

    def test_a_trial_that_failed_does_not_turn_off_the_driver_from_elsewhere_that_replaces_it(self):
        self.nvidia_utils("nvidia-580xx-utils.conf")
        for why in ("unkept", "session_failed"):
            self.helper.mask_on(why)
            self.replace_with_one_from_elsewhere()
            self.assertEqual(list(self.state.iterdir()), [], why)
            self.assertEqual(list(self.modprobe.iterdir()), [], why)

    def test_a_driver_from_elsewhere_without_its_module_waits_for_it_after_a_trial_that_failed(self):
        self.helper.mask_on("session_failed")
        self.machine.without_module.add("7.3.6-zen1-1-zen")
        self.replace_with_one_from_elsewhere()
        self.assertEqual(self.read("off")["why"], "no_module")
        self.assertTrue(self.masked())
        self.machine.without_module.clear()
        self.main("hook")
        self.assertEqual(list(self.state.iterdir()), [])
        self.assertFalse(self.masked())

    def test_a_driver_turned_off_by_hand_stays_off_when_one_from_elsewhere_replaces_it(self):
        self.main("off")
        self.replace_with_one_from_elsewhere()
        self.assertEqual(self.read("off")["why"], "by_hand")
        self.assertTrue(self.masked())

    def test_a_driver_from_elsewhere_does_not_take_over_a_trial_that_waits(self):
        self.machine.without_module.add("7.3.6-zen1-1-zen")
        self.install()
        self.replace_with_one_from_elsewhere()
        self.assertEqual(self.read("off")["why"], "no_module")
        self.assertNotIn("trial", self.read("off"))
        self.machine.without_module.clear()
        self.main("hook")
        self.assertEqual(list(self.state.iterdir()), [])
        self.assertFalse(self.masked())

    def test_one_of_mars_drivers_replacing_another_leaves_the_trial_counting(self):
        self.install()
        self.main("boot")
        self.bind("0000:01:00.0", "nvidia")
        self.machine.packages = ["linux-zen", "nvidia-open", "nvidia-utils"]
        self.install("nvidia-open\n")
        self.assertEqual(self.read("trial")["boots"], "1")

    def test_a_driver_from_elsewhere_turned_on_again_has_no_trial(self):
        self.machine.packages = ["linux-zen", "nvidia-580xx-dkms", "nvidia-580xx-utils"]
        self.main("off")
        self.assertEqual(self.main("again")[0], 0)
        self.assertEqual(list(self.state.iterdir()), [])
        self.assertFalse(self.masked())

    def test_an_unreadable_boot_count_goes_back(self):
        self.install()
        (self.state / "trial").write_text("device=0000:01:00.0\nboots=x\n")
        self.main("boot")
        self.assertEqual(self.read("off")["why"], "unkept")

    def test_a_failed_session_during_a_trial_masks_and_restarts(self):
        self.install()
        self.main("boot")
        self.bind("0000:01:00.0", "nvidia")
        self.main("session-failed")
        self.assertEqual(self.read("off")["why"], "session_failed")
        self.assertIsNone(self.read("trial"))
        self.assertIn(["systemctl", "reboot"], self.machine.calls)

    def test_a_failed_session_before_the_trial_boots_or_without_nvidia_bound_does_nothing(self):
        self.install()
        self.bind("0000:01:00.0", "nvidia")
        self.main("session-failed")
        self.bind("0000:01:00.0", "nouveau")
        self.main("boot")
        self.main("session-failed")
        self.assertEqual(self.read("trial")["boots"], "1")
        self.assertIsNone(self.read("off"))
        self.assertFalse(self.masked())
        self.assertNotIn(["systemctl", "reboot"], self.machine.calls)

    def test_a_failed_session_without_a_trial_does_nothing(self):
        self.main("session-failed")
        self.assertFalse(self.masked())
        self.assertEqual(self.machine.calls, [])

    def test_off_and_on_by_hand(self):
        self.install()
        self.main("off")
        self.assertEqual(self.read("off")["why"], "by_hand")
        self.assertIsNone(self.read("trial"))
        self.assertTrue(self.masked())
        self.main("on")
        self.assertIsNone(self.read("off"))
        self.assertFalse(self.masked())

    def test_on_by_hand_leaves_the_mask_while_a_kernel_has_no_module(self):
        for why in ("no_module", "by_hand"):
            with self.subTest(why=why):
                self.helper.mask_on(why)
                self.machine.without_module.add("7.3.6-zen1-1-zen")
                self.assertEqual(self.main("on"), (1, ""))
                self.assertEqual(self.read("off")["why"], why)
                self.assertTrue(self.masked())
                self.machine.without_module.clear()
                self.assertEqual(self.main("on")[0], 0)
                self.assertIsNone(self.read("off"))
                self.assertFalse(self.masked())

    def test_trying_again_starts_a_new_trial_that_goes_back_like_the_first(self):
        for why in ("unkept", "session_failed", "by_hand"):
            self.helper.mask_on(why)
            self.assertEqual(self.main("again")[0], 0)
            self.assertIsNone(self.read("off"))
            self.assertFalse(self.masked())
            trial = self.read("trial")
            self.assertEqual((trial["device"], trial["to"], trial["from"]), ("0000:01:00.0", "nvidia", "nouveau"))
            self.assertEqual((trial["boots"], trial["packages"]), ("0", "nvidia-open-dkms"))
        self.main("boot")
        self.main("boot")
        self.assertEqual(self.read("off")["why"], "unkept")
        self.assertTrue(self.masked())

    def test_trying_again_before_the_restart_only_takes_the_mask_away(self):
        self.bind("0000:01:00.0", "nvidia")
        self.helper.mask_on("by_hand")
        self.assertEqual(self.main("again")[0], 0)
        self.assertFalse(self.masked())
        self.assertEqual(list(self.state.iterdir()), [])

    def test_trying_again_leaves_the_mask_when_the_driver_can_not_run(self):
        self.helper.mask_on("unkept")
        self.machine.without_module.add("7.3.6-zen1-1-zen")
        self.assertEqual(self.main("again")[0], 1)
        self.machine.without_module.clear()
        self.machine.provider = False
        self.assertEqual(self.main("again")[0], 1)
        self.machine.provider = True
        os.unlink(self.base / "sys/bus/pci/devices/0000:01:00.0/class")
        self.assertEqual(self.main("again")[0], 1)
        self.assertEqual(self.read("off")["why"], "unkept")
        self.assertTrue(self.masked())
        self.assertIsNone(self.read("trial"))

    def test_trying_again_with_nothing_off_changes_nothing(self):
        self.install()
        self.main("boot")
        before = self.read("trial")
        self.assertEqual(self.main("again")[0], 0)
        self.assertEqual(self.read("trial"), before)

    def test_status_needs_no_root_and_says_why(self):
        self.helper.os = os_proxy(geteuid=lambda: 1000)
        self.assertIn("No driver trial", self.main("status")[1])
        self.assertEqual(self.main("off")[0], 2)
        self.helper.os = os_proxy(geteuid=lambda: 0)
        self.helper.mask_on("session_failed")
        self.assertIn("couldn't start", self.main("status")[1])

    def test_status_says_trying_only_while_the_driver_drives_the_card(self):
        self.install()
        self.assertIn("restart to try it", self.main("status")[1])
        self.main("boot")
        self.assertIn("didn't start", self.main("status")[1])
        self.bind("0000:01:00.0", "nvidia")
        self.assertIn("Trying", self.main("status")[1])

    def test_anything_else_is_refused(self):
        for argv in ([], ["boot", "x"], ["hook", "--trial"], ["rm"], ["keep", "now"], ["again", "0000:01:00.0"]):
            self.assertEqual(self.main(*argv)[0], 2, argv)
        self.assertFalse(self.state.exists())

    def test_state_files_are_replaced_whole_and_not_written_through_a_link(self):
        self.state.mkdir(parents=True)
        target = self.base / "shadow"
        target.write_text("root:secret\n")
        (self.state / ".trial.new").symlink_to(target)
        (self.state / "trial").symlink_to(target)
        self.assertEqual(self.install()[0], 0)
        self.assertEqual(target.read_text(), "root:secret\n")
        self.assertFalse((self.state / "trial").is_symlink())
        self.assertEqual(self.read("trial")["to"], "nvidia")

    def test_boot_unit_writes_the_modprobe_files_before_anything_reads_them(self):
        unit = Path(__file__).parents[2] / "root/etc/systemd/system/mars-drivers-boot.service"
        before = next(line for line in unit.read_text().splitlines() if line.startswith("Before="))
        for reader in ("systemd-udevd", "systemd-udev-trigger", "systemd-modules-load"):
            self.assertIn(f"{reader}.service", before)


if __name__ == "__main__":
    unittest.main()
