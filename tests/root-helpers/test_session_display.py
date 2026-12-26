import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

import support

DRM = "/sys/class/drm/"
ISSUE = "/run/issue.d/mars-session.issue"
PATH_LINE = "PATH=/usr/bin\n"


class SessionDisplay(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        root = Path(self.tmp.name)
        self.drm = root / "drm"
        self.drivers = root / "drivers"
        self.bin = root / "bin"
        self.issue = root / "issue"
        for folder in (self.drm, self.drivers, self.bin):
            folder.mkdir()
        script = (support.HELPERS / "session-display").read_text()
        for fixed in (DRM, ISSUE, PATH_LINE):
            self.assertEqual(script.count(fixed), 1, fixed)
        self.script = (script.replace(DRM, f"{self.drm}/").replace(ISSUE, str(self.issue))
                       .replace(PATH_LINE, f"PATH={self.bin}:/usr/bin\n"))
        self.machine("none")

    def machine(self, virt: str):
        fake = self.bin / "systemd-detect-virt"
        code = 1 if virt == "none" else 0
        fake.write_text(f"#!/bin/sh\ncase \"$*\" in *--quiet*) ;; *) echo {virt} ;; esac\nexit {code}\n")
        fake.chmod(0o755)

    def card(self, name: str, driver: str):
        (self.drivers / driver).mkdir(exist_ok=True)
        device = self.drm / name / "device"
        device.mkdir(parents=True)
        (device / "driver").symlink_to(self.drivers / driver)
        (self.drm / f"{name}-Virtual-1").mkdir()

    def run_helper(self, *args, env=None):
        return subprocess.run(["/bin/sh", "-c", self.script, "session-display", *args], input=b"",
                              capture_output=True, timeout=10, env=env or {"PATH": "/nowhere"})

    def said(self) -> str:
        self.assertEqual(self.run_helper("failed").returncode, 0)
        return self.issue.read_text()

    def test_a_physical_machine_passes_whatever_its_driver(self):
        self.card("card0", "simple-framebuffer")
        self.assertEqual(self.run_helper("check").returncode, 0)

    def test_a_virtual_machine_with_only_undrawable_displays_fails(self):
        for driver in ("qxl", "vboxvideo", "simple-framebuffer"):
            with self.subTest(driver):
                self.setUp()
                self.machine("kvm")
                self.card("card0", driver)
                self.assertEqual(self.run_helper("check").returncode, 1)

    def test_asking_whether_it_can_draw_leaves_the_words_at_the_login_prompt(self):
        self.issue.write_text("why")
        for virt, driver, code in (("kvm", "qxl", 1), ("kvm", "virtio_gpu", 0), ("none", "qxl", 0)):
            with self.subTest(virt=virt, driver=driver):
                shutil.rmtree(self.drm)
                self.drm.mkdir()
                self.machine(virt)
                self.card("card0", driver)
                self.assertEqual(self.run_helper("can-draw").returncode, code)
                self.assertEqual(self.issue.read_text(), "why")

    def test_one_drawable_display_among_others_passes(self):
        self.machine("kvm")
        self.card("card0", "simple-framebuffer")
        self.card("card1", "virtio_gpu")
        self.assertEqual(self.run_helper("check").returncode, 0)

    def test_a_virtual_machine_with_no_card_passes(self):
        self.machine("kvm")
        self.assertEqual(self.run_helper("check").returncode, 0)

    def test_the_next_start_takes_the_message_away(self):
        self.said()
        self.assertEqual(self.run_helper("check").returncode, 0)
        self.assertFalse(self.issue.exists())

    def test_virtualbox_is_named(self):
        self.machine("oracle")
        self.card("card0", "vmwgfx")
        text = self.said()
        self.assertIn("Mars could not start its desktop.", text)
        self.assertIn("VirtualBox", text)

    def test_vmware_is_told_about_3d(self):
        self.machine("vmware")
        self.card("card0", "vmwgfx")
        text = self.said()
        self.assertIn("Accelerate 3D graphics", text)
        self.assertIn("untested", text)

    def test_a_failed_check_names_the_drivers_in_the_journal(self):
        self.machine("kvm")
        self.card("card0", "qxl")
        self.assertIn(b"qxl", self.run_helper("check").stderr)

    def test_an_undrawable_display_is_named_with_the_one_to_pick(self):
        self.machine("kvm")
        self.card("card0", "qxl")
        text = self.said()
        self.assertIn("(qxl)", text)
        self.assertIn("Virtio", text)

    def test_a_physical_machine_is_pointed_at_the_journal(self):
        self.card("card0", "i915")
        text = self.said()
        self.assertIn("journalctl -b -u 'mars-session@*'", text)
        self.assertNotIn("virtual", text)

    def test_the_text_has_nothing_agetty_would_expand(self):
        for virt, driver in (("none", "i915"), ("oracle", "vmwgfx"), ("vmware", "vmwgfx"),
                             ("kvm", "qxl"), ("kvm", "virtio_gpu"), ("microsoft", "hyperv_drm")):
            with self.subTest(virt=virt, driver=driver):
                self.setUp()
                self.machine(virt)
                self.card("card0", driver)
                self.assertNotIn("\\", self.said())

    def test_the_callers_path_and_arguments_change_nothing(self):
        planted = Path(self.tmp.name) / "planted"
        planted.mkdir()
        marker = Path(self.tmp.name) / "ran"
        for name in ("systemd-detect-virt", "readlink", "sort", "paste"):
            tool = planted / name
            tool.write_text(f"#!/bin/sh\ntouch {marker}\n")
            tool.chmod(0o755)
        self.machine("kvm")
        self.card("card0", "qxl")
        out = self.run_helper("failed", "; touch /tmp/x", env={"PATH": str(planted)})
        self.assertEqual(out.returncode, 0)
        self.assertFalse(marker.exists())
        self.assertEqual(self.run_helper("$(id)").returncode, 2)
        self.assertEqual(self.run_helper().returncode, 2)


if __name__ == "__main__":
    unittest.main()
