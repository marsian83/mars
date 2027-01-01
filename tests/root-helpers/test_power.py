import errno
import os
import select
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

import support
from fakes_hotspot_power import RootedOs

power = support.load("power")
mars_files = support.shared("mars_files")

PROFILE = "/sys/firmware/acpi/platform_profile"
CHOICES = "/sys/firmware/acpi/platform_profile_choices"
BAT = "/sys/class/power_supply/BAT0"
END = f"{BAT}/charge_control_end_threshold"
START = f"{BAT}/charge_control_start_threshold"
TYPES = f"{BAT}/charge_types"
SWITCH = "/sys/class/firmware-attributes/samsung-galaxybook/attributes/power_on_lid_open/current_value"
REFUSED = "refused: not a power setting this machine offers"


class PowerCase(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.fs = RootedOs(self.tmp.name)
        self.fs.put(PROFILE, "balanced\n")
        self.fs.put(CHOICES, "low-power [balanced] performance\n")
        self.fs.put(END, "100\n")
        self.fs.put(START, "95\n")
        self.fs.put(TYPES, "[Standard] Custom Long_Life\n")
        self.fs.put(SWITCH, "0\n")
        self.fs.put("/etc/shadow", "untouched")
        installed = self.fs.installed(power)
        installed.__enter__()
        self.addCleanup(installed.__exit__, None, None, None)

    def ask(self, request):
        return power.answer(request)

    def assertWrote(self, path, value):
        self.assertEqual(self.fs.writes[-1], (path, value.encode()))
        self.assertTrue(self.fs.read(path).startswith(value))

    def assertUnchanged(self, path, before):
        self.assertEqual(self.fs.read(path), before)
        self.assertNotIn(path, [written for written, _ in self.fs.writes])


class HibernateAfter(PowerCase):
    KEPT = "/etc/systemd/sleep.conf.d/zz-mars-hibernate.conf"
    REFUSED_TIME = "refused: not a time to hibernate after"

    def setUp(self):
        super().setUp()
        real_written = mars_files.written
        rooted = mock.patch.object(mars_files, "written",
                                   lambda path, *args: real_written(self.fs.at(path), *args))
        rooted.start()
        self.addCleanup(rooted.stop)

    def kept(self):
        """The settings systemd-sleep reads from the file: everything but its comment."""
        return [line for line in self.fs.read(self.KEPT).splitlines() if not line.startswith("#")]

    def test_each_offered_time_is_kept_where_systemd_reads_it(self):
        for seconds in ("7200", "21600", "43200", "86400"):
            with self.subTest(seconds=seconds):
                self.assertEqual(self.ask(f"hibernate-after {seconds}\n"), "ok")
                self.assertEqual(self.kept(), ["[Sleep]", f"HibernateDelaySec={seconds}"])

    def test_never_leaves_a_plain_sleep(self):
        self.ask("hibernate-after 7200\n")
        self.assertEqual(self.ask("hibernate-after never\n"), "ok")
        self.assertEqual(self.kept(), ["[Sleep]", "AllowSuspendThenHibernate=no"])

    def test_the_file_is_everyones_to_read_and_nothing_half_written_stays(self):
        self.ask("hibernate-after 7200\n")
        folder = os.path.dirname(self.fs.at(self.KEPT))
        self.assertEqual(os.listdir(folder), [os.path.basename(self.KEPT)])
        self.assertEqual(os.stat(self.fs.at(self.KEPT)).st_mode & 0o777, 0o644)

    def test_a_kept_time_outlasts_a_power_cut(self):
        steps = []
        fsync, replace = os.fsync, os.replace

        def synced(fd):
            steps.append(("synced", os.path.isdir(f"/proc/self/fd/{fd}")))
            fsync(fd)

        def replaced(source, target):
            steps.append(("replaced", os.path.basename(target)))
            replace(source, target)

        with mock.patch.object(os, "fsync", synced), mock.patch.object(os, "replace", replaced):
            self.assertEqual(self.ask("hibernate-after 7200\n"), "ok")
        self.assertEqual(steps, [("synced", False), ("replaced", os.path.basename(self.KEPT)), ("synced", True)])

    def test_anything_else_is_refused_and_keeps_the_time_there_was(self):
        self.ask("hibernate-after 7200\n")
        for value in ("", "0", "1", "7201", "-7200", "+7200", " 7200", "7200 ", "7200\r", "7200s", "Never",
                      "never\nAllowSuspend=no", "7200\nHibernateMode=reboot", "infinity", "７２００",
                      "/etc/shadow", "../../shadow"):
            with self.subTest(value=value):
                self.assertEqual(self.ask(f"hibernate-after {value}"), self.REFUSED_TIME)
                self.assertEqual(self.kept(), ["[Sleep]", "HibernateDelaySec=7200"])

    def test_the_kept_file_is_not_writable_by_its_path(self):
        self.ask("hibernate-after 7200\n")
        self.assertEqual(self.ask(f"{self.KEPT} 7200\n"), REFUSED)
        self.assertEqual(self.kept(), ["[Sleep]", "HibernateDelaySec=7200"])


class PlatformProfile(PowerCase):
    def test_a_listed_mode_is_written_exactly(self):
        self.assertEqual(self.ask(f"{PROFILE} performance\n"), "ok")
        self.assertWrote(PROFILE, "performance")

    def test_the_bracketed_active_mode_counts_as_listed(self):
        self.assertEqual(self.ask(f"{PROFILE} balanced\n"), "ok")
        self.assertWrote(PROFILE, "balanced")

    def test_a_mode_the_firmware_does_not_list_is_refused(self):
        for value in ("quiet", "[balanced]", "", "performance extra", "Performance", "balanced\r"):
            with self.subTest(value=value):
                self.assertEqual(self.ask(f"{PROFILE} {value}"), REFUSED)
                self.assertUnchanged(PROFILE, "balanced\n")

    def test_the_choices_file_itself_is_not_writable(self):
        self.assertEqual(self.ask(f"{CHOICES} performance\n"), REFUSED)
        self.assertUnchanged(CHOICES, "low-power [balanced] performance\n")

    def test_without_a_choices_file_nothing_is_a_mode(self):
        os.unlink(self.fs.at(CHOICES))
        self.assertEqual(self.ask(f"{PROFILE} balanced\n"), REFUSED)


class ChargeLimit(PowerCase):
    def test_the_whole_range_50_to_100_is_written(self):
        for value in ("50", "80", "100"):
            with self.subTest(value=value):
                self.assertEqual(self.ask(f"{END} {value}\n"), "ok")
                self.assertWrote(END, value)

    def test_values_outside_the_range_or_not_plain_digits_are_refused(self):
        for value in ("49", "0", "101", "1000", "-50", "+80", "80.0", "8e1", " 80", "80 ", "80\r",
                      "٨٠", "８０", "0x50", "", "80\n81"):
            with self.subTest(value=value):
                self.assertEqual(self.ask(f"{END} {value}"), REFUSED)
                self.assertUnchanged(END, "100\n")

    def test_another_battery_name_with_dash_and_underscore_is_accepted(self):
        path = "/sys/class/power_supply/CMB_1-x/charge_control_end_threshold"
        self.fs.put(path, "100\n")
        self.assertEqual(self.ask(f"{path} 60\n"), "ok")
        self.assertWrote(path, "60")

    def test_a_supply_name_that_walks_out_of_sysfs_is_refused(self):
        for path in ("/sys/class/power_supply/../../../etc/shadow",
                     "/sys/class/power_supply/BAT0/../../../../etc/shadow",
                     "/sys/class/power_supply/../../../etc/charge_control_end_threshold",
                     "/sys/class/power_supply/BAT0/charge_control_end_threshold/../../../../../etc/shadow",
                     "/sys/class/power_supply/BAT0//charge_control_end_threshold",
                     "/sys/class/power_supply/BAT.0/charge_control_end_threshold",
                     "sys/class/power_supply/BAT0/charge_control_end_threshold",
                     "/sys/class/power_supply/BAT0/charge_control_end_threshold\x00"):
            with self.subTest(path=path):
                self.assertEqual(self.ask(f"{path} 60\n"), REFUSED)
        self.assertUnchanged("/etc/shadow", "untouched")
        self.assertUnchanged(END, "100\n")

    def test_a_battery_this_machine_does_not_have_is_not_written(self):
        answer = self.ask("/sys/class/power_supply/BAT9/charge_control_end_threshold 60\n")
        self.assertEqual(answer, os.strerror(errno.ENOENT))
        self.assertFalse(os.path.exists(self.fs.at("/sys/class/power_supply/BAT9")))

    def test_a_battery_without_a_limit_does_not_get_one_made(self):
        self.fs.put("/sys/class/power_supply/BAT1/capacity", "80\n")
        for path in ("/sys/class/power_supply/BAT1/charge_control_end_threshold",
                     "/sys/class/power_supply/BAT1/charge_control_start_threshold",
                     "/sys/class/firmware-attributes/samsung-galaxybook/attributes/power_on_lid_open/current_value"):
            with self.subTest(path=path):
                if "firmware" in path:
                    os.unlink(self.fs.at(path))
                self.assertEqual(self.ask(f"{path} 60\n" if "power_supply" in path else f"{path} 1\n"),
                                 os.strerror(errno.ENOENT))
                self.assertFalse(os.path.exists(self.fs.at(path)))
        self.assertEqual(os.listdir(self.fs.at("/sys/class/power_supply/BAT1")), ["capacity"])

    def test_a_path_with_a_line_end_inside_it_is_refused(self):
        for path in (END, START, TYPES, SWITCH, PROFILE):
            with self.subTest(path=path):
                self.fs.put(path + "\n", "x")
                self.assertEqual(self.ask(f"{path}\n 60\n"), REFUSED)
                self.assertUnchanged(path + "\n", "x")

    def test_an_unknown_file_next_to_the_limit_is_refused(self):
        path = f"{BAT}/charge_control_limit_max"
        self.fs.put(path, "100\n")
        self.assertEqual(self.ask(f"{path} 60\n"), REFUSED)
        self.assertUnchanged(path, "100\n")


class ChargeStart(PowerCase):
    def test_ten_under_any_limit_or_99_is_written(self):
        for value in ("40", "70", "89", "99"):
            with self.subTest(value=value):
                self.assertEqual(self.ask(f"{START} {value}\n"), "ok")
                self.assertWrote(START, value)

    def test_other_start_levels_are_refused(self):
        for value in ("39", "90", "98", "100", "0", "-1", "099x", ""):
            with self.subTest(value=value):
                self.assertEqual(self.ask(f"{START} {value}\n"), REFUSED)
                self.assertUnchanged(START, "95\n")


class ChargeTypes(PowerCase):
    def test_with_a_settable_limit_custom_and_standard_are_written(self):
        for value in ("Custom", "Standard"):
            with self.subTest(value=value):
                self.fs.put(TYPES, "[Standard] Custom Long_Life\n")
                self.assertEqual(self.ask(f"{TYPES} {value}\n"), "ok")
                self.assertWrote(TYPES, value)

    def test_with_a_settable_limit_long_life_and_others_are_refused(self):
        for value in ("Long_Life", "Fast", "Trickle", "custom", ""):
            with self.subTest(value=value):
                self.assertEqual(self.ask(f"{TYPES} {value}\n"), REFUSED)
                self.assertUnchanged(TYPES, "[Standard] Custom Long_Life\n")

    def test_with_a_settable_limit_standard_needs_custom_listed(self):
        self.fs.put(TYPES, "[Standard] Long_Life\n")
        self.assertEqual(self.ask(f"{TYPES} Standard\n"), REFUSED)
        self.assertUnchanged(TYPES, "[Standard] Long_Life\n")

    def test_without_a_settable_limit_long_life_and_standard_are_written(self):
        os.unlink(self.fs.at(END))
        for value in ("Long_Life", "Standard"):
            with self.subTest(value=value):
                self.fs.put(TYPES, "[Standard] Custom Long_Life\n")
                self.assertEqual(self.ask(f"{TYPES} {value}\n"), "ok")
                self.assertWrote(TYPES, value)

    def test_without_a_settable_limit_custom_is_refused(self):
        os.unlink(self.fs.at(END))
        self.assertEqual(self.ask(f"{TYPES} Custom\n"), REFUSED)

    def test_without_a_settable_limit_both_must_be_listed(self):
        os.unlink(self.fs.at(END))
        self.fs.put(TYPES, "[Standard] Fast\n")
        self.assertEqual(self.ask(f"{TYPES} Standard\n"), REFUSED)
        self.assertUnchanged(TYPES, "[Standard] Fast\n")


class FirmwareSwitch(PowerCase):
    def test_zero_and_one_are_written(self):
        for value in ("1", "0"):
            with self.subTest(value=value):
                self.assertEqual(self.ask(f"{SWITCH} {value}\n"), "ok")
                self.assertWrote(SWITCH, value)

    def test_other_values_are_refused(self):
        for value in ("2", "01", "true", "", "1 ", "-1"):
            with self.subTest(value=value):
                self.assertEqual(self.ask(f"{SWITCH} {value}\n"), REFUSED)
                self.assertUnchanged(SWITCH, "0\n")

    def test_other_drivers_and_odd_attribute_names_are_refused(self):
        for path in ("/sys/class/firmware-attributes/thinklmi/attributes/x/current_value",
                     "/sys/class/firmware-attributes/samsung-galaxybook/attributes/Upper/current_value",
                     "/sys/class/firmware-attributes/samsung-galaxybook/attributes/../../../../../etc/shadow",
                     "/sys/class/firmware-attributes/samsung-galaxybook/attributes/x/possible_values",
                     f"{SWITCH}/../../../../../../../../etc/shadow", f"{SWITCH}x"):
            with self.subTest(path=path):
                self.assertEqual(self.ask(f"{path} 1\n"), REFUSED)
        self.assertUnchanged("/etc/shadow", "untouched")

    def test_an_attribute_name_with_a_dot_is_refused_even_when_it_exists(self):
        for name in ("power.on", "..", "x.y"):
            path = f"/sys/class/firmware-attributes/samsung-galaxybook/attributes/{name}/current_value"
            with self.subTest(path=path):
                if name != "..":
                    self.fs.put(path, "0\n")
                self.assertEqual(self.ask(f"{path} 1\n"), REFUSED)
                if name != "..":
                    self.assertUnchanged(path, "0\n")


class Requests(PowerCase):
    def test_files_outside_the_list_are_refused(self):
        for request in ("/etc/shadow 1\n", "/sys/power/state mem\n", "/sys/kernel/mm/x 1\n",
                        "/proc/sys/kernel/sysrq 1\n", "\n", "", " 80\n", f"{END}\n", f"{END}  80\n",
                        f" {END} 80\n", f"{END}\t80\n"):
            with self.subTest(request=request):
                self.assertEqual(self.ask(request), REFUSED)
        self.assertUnchanged("/etc/shadow", "untouched")
        self.assertUnchanged(END, "100\n")

    def test_a_second_line_never_reaches_the_value(self):
        self.assertEqual(self.ask(f"{END} 80\n{PROFILE} performance\n"), REFUSED)
        self.assertUnchanged(END, "100\n")
        self.assertUnchanged(PROFILE, "balanced\n")

    def test_a_file_that_cannot_be_opened_answers_why_and_writes_nothing(self):
        os.unlink(self.fs.at(END))
        os.makedirs(self.fs.at(END))
        self.assertEqual(self.ask(f"{END} 80\n"), os.strerror(errno.EISDIR))


class AsService(unittest.TestCase):
    def start(self):
        return subprocess.Popen([sys.executable, "-I", "-B", str(support.HELPERS / "power")],
                                stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)

    def answer_within(self, proc, seconds):
        ready, _, _ = select.select([proc.stdout], [], [], seconds)
        if not ready:
            proc.kill()
            proc.wait()
            self.fail(f"no answer within {seconds} s")
        return proc.stdout.readline()

    def test_a_request_with_no_line_end_is_answered_after_its_byte_limit(self):
        proc = self.start()
        self.addCleanup(proc.wait)
        self.addCleanup(proc.kill)
        proc.stdin.write(b"a" * 4096)
        proc.stdin.flush()
        self.assertEqual(self.answer_within(proc, 5), (REFUSED + "\n").encode())

    def test_only_the_first_line_is_read(self):
        proc = self.start()
        self.addCleanup(proc.wait)
        self.addCleanup(proc.kill)
        proc.stdin.write(b"/etc/shadow 1\n" + b"x" * 100000)
        proc.stdin.flush()
        self.assertEqual(self.answer_within(proc, 5), (REFUSED + "\n").encode())

    def test_non_ascii_bytes_are_refused_not_crashed_on(self):
        out = subprocess.run([sys.executable, "-I", "-B", str(support.HELPERS / "power")],
                             input=END.encode() + b" 8\xff0\n", capture_output=True, timeout=10)
        self.assertEqual(out.stdout, (REFUSED + "\n").encode())
        self.assertEqual(out.returncode, 0)


if __name__ == "__main__":
    unittest.main()
