import subprocess
import tempfile
import unittest
from pathlib import Path

import support


class WifiPowerSave(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        (self.root / "sys/class/net/wlan0/wireless").mkdir(parents=True)
        (self.root / "sys/class/net/eth0").mkdir()
        self.asked = self.root / "asked"
        iw = self.root / "iw"
        iw.write_text(f'#!/bin/sh\necho "$@" >>"{self.asked}"\n')
        iw.chmod(0o755)
        script = (support.HELPERS / "wifi-power-save").read_text()
        self.assertEqual(script.count("/usr/bin/iw "), 1)
        self.script = script.replace("/sys/", f"{self.root}/sys/").replace("/usr/bin/iw ", f"{iw} ")

    def supply(self, name, **files):
        folder = self.root / "sys/class/power_supply" / name
        folder.mkdir(parents=True, exist_ok=True)
        for key, value in files.items():
            (folder / key).write_text(value + "\n")

    def power_save(self):
        self.asked.unlink(missing_ok=True)
        out = subprocess.run(["/bin/sh", "-c", self.script, "wifi-power-save"], capture_output=True,
                             timeout=10, env={"PATH": "/usr/bin"})
        self.assertEqual(out.returncode, 0, out.stderr)
        asked = self.asked.read_text()
        self.assertTrue(asked.startswith("dev wlan0 set power_save ") and asked.count("\n") == 1, asked)
        return asked.split()[-1]

    def test_a_laptop_saves_on_battery_and_not_on_the_charger(self):
        self.supply("AC", type="Mains", online="0")
        self.supply("BAT0", type="Battery", status="Discharging")
        self.assertEqual(self.power_save(), "on")
        self.supply("AC", online="1")
        self.assertEqual(self.power_save(), "off")

    def test_a_charger_that_is_out_is_enough_while_the_battery_has_not_appeared(self):
        self.supply("AC", type="Mains", online="0")
        self.assertEqual(self.power_save(), "on")

    def test_a_battery_without_a_charger_to_report_saves(self):
        self.supply("BAT0", type="Battery", status="Discharging")
        self.assertEqual(self.power_save(), "on")

    def test_one_charger_of_two_is_enough(self):
        self.supply("AC0", type="Mains", online="1")
        self.supply("AC1", type="Mains", online="0")
        self.supply("BAT0", type="Battery", status="Charging")
        self.assertEqual(self.power_save(), "off")

    def test_a_desktop_does_not_save(self):
        self.assertEqual(self.power_save(), "off")

    def test_a_desktop_with_a_wireless_mouse_does_not_save(self):
        self.supply("hidpp_battery_0", type="Battery", scope="Device", status="Discharging")
        self.assertEqual(self.power_save(), "off")


if __name__ == "__main__":
    unittest.main()
