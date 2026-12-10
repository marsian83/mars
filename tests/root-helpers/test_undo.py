import json
import re
import shutil
import socket
import subprocess
import tempfile
import unittest
from pathlib import Path
from xml.etree import ElementTree

import support

UNDO = support.REPO / "src/mars-undo"
UNDO_TO = "com.marslinux.undo.undo-to"
MANAGE_UNITS = "org.freedesktop.systemd1.manage-units"


class Policy(unittest.TestCase):
    def actions(self):
        policy = ElementTree.parse(UNDO / "com.marslinux.undo.policy")
        return {action.get("id"): action for action in policy.getroot().iter("action")}

    def test_the_policy_holds_only_undo_to(self):
        self.assertEqual(set(self.actions()), {UNDO_TO})

    def test_undo_to_runs_only_the_installed_script_with_its_verb(self):
        annotations = {a.get("key"): a.text for a in self.actions()[UNDO_TO].iter("annotate")}
        self.assertEqual(annotations, {
            "org.freedesktop.policykit.exec.path": "/usr/lib/mars-undo/mars-undo",
            "org.freedesktop.policykit.exec.argv1": "undo-to",
        })

    def test_undo_to_takes_an_admin_s_password_every_time_everywhere(self):
        defaults = {child.tag: child.text for child in self.actions()[UNDO_TO].find("defaults")}
        self.assertEqual(defaults, {"allow_any": "auth_admin", "allow_inactive": "auth_admin",
                                    "allow_active": "auth_admin"})

    def test_the_message_says_what_is_undone(self):
        self.assertIn("undo", self.actions()[UNDO_TO].findtext("message"))

    def test_the_makefile_installs_the_policy_the_rule_and_the_cancel_unit(self):
        makefile = (UNDO / "Makefile").read_text()
        for line in ("install -Dm644 com.marslinux.undo.policy "
                     "$(DESTDIR)/usr/share/polkit-1/actions/com.marslinux.undo.policy",
                     "install -Dm644 mars-undo-cancel.service "
                     "$(DESTDIR)/usr/lib/systemd/system/mars-undo-cancel.service",
                     "install -Dm644 50-mars-undo.rules "
                     "$(DESTDIR)/usr/share/polkit-1/rules.d/50-mars-undo.rules"):
            self.assertIn(line, makefile)


RULES = UNDO / "50-mars-undo.rules"
JS_RUNTIME = shutil.which("node") or shutil.which("bun")

# polkit's rule API, enough for one rule: the answer for one action and subject, as JSON
HARNESS = """
const fs = require("fs");
const [rulesPath, actionJson, subjectJson] = process.argv.slice(-3);
const rules = [];
const polkit = {Result: {YES: "yes", NO: "no", AUTH_ADMIN: "auth_admin",
                         AUTH_ADMIN_KEEP: "auth_admin_keep", NOT_HANDLED: null},
                addRule: (rule) => rules.push(rule), log: () => {}};
new Function("polkit", fs.readFileSync(rulesPath, "utf8"))(polkit);
const details = JSON.parse(actionJson);
const action = {id: details.id, lookup: (key) => details[key]};
const subject = JSON.parse(subjectJson);
let answer = null;
for (const rule of rules) {
  answer = rule(action, subject);
  if (answer !== null && answer !== undefined) break;
}
process.stdout.write(JSON.stringify(answer === undefined ? null : answer));
"""

SEAT = {"local": True, "active": True, "user": "alice", "isInGroup": None}


class Rules(unittest.TestCase):
    def code(self):
        return "\n".join(line for line in RULES.read_text().splitlines()
                         if not line.lstrip().startswith("//"))

    def test_yes_is_said_once_and_only_at_the_seat_to_starting_two_named_units(self):
        code = self.code()
        self.assertEqual(code.count("polkit.Result.YES"), 1)
        self.assertEqual(re.findall(r'action\.id\s*!==\s*"([^"]+)"', code), [MANAGE_UNITS])
        self.assertEqual(sorted(re.findall(r'unit\s*===\s*"([^"]+)"', code)),
                         ["mars-undo-cancel.service", "mars-undo-now.service"])
        self.assertIn('action.lookup("verb") === "start"', code)
        self.assertIn("subject.local && subject.active", code)
        self.assertNotIn(UNDO_TO, code)
        for loose in ("indexOf", "startsWith", "match(", "RegExp", "isInGroup"):
            self.assertNotIn(loose, code)

    def answer(self, unit, verb="start", action_id=MANAGE_UNITS, **subject):
        details = {"id": action_id, "unit": unit, "verb": verb}
        with tempfile.TemporaryDirectory() as folder:
            harness = Path(folder) / "harness.js"
            harness.write_text(HARNESS)
            done = subprocess.run([JS_RUNTIME, str(harness), str(RULES), json.dumps(details),
                                   json.dumps({**SEAT, **subject})],
                                  capture_output=True, text=True, timeout=30, check=True)
        return json.loads(done.stdout)

    @unittest.skipUnless(JS_RUNTIME, "no JavaScript runtime to run the rule")
    def test_the_seat_may_start_the_cancel_and_the_undo(self):
        self.assertEqual(self.answer("mars-undo-cancel.service"), "yes")
        self.assertEqual(self.answer("mars-undo-now.service"), "yes")

    @unittest.skipUnless(JS_RUNTIME, "no JavaScript runtime to run the rule")
    def test_off_the_seat_the_cancel_is_left_to_systemd_s_admin_prompt(self):
        self.assertIsNone(self.answer("mars-undo-cancel.service", local=False))
        self.assertIsNone(self.answer("mars-undo-cancel.service", active=False))
        self.assertIsNone(self.answer("mars-undo-cancel.service", local=False, active=False))

    @unittest.skipUnless(JS_RUNTIME, "no JavaScript runtime to run the rule")
    def test_only_start_and_only_these_units(self):
        for verb in ("stop", "restart", "reload", "enable", "", None):
            self.assertIsNone(self.answer("mars-undo-cancel.service", verb=verb))
        for unit in ("mars-undo-cancel", "mars-undo-cancel.service ", "mars-undo-after.service",
                     "mars-undo-cancel@x.service", "../mars-undo-cancel.service", "", None):
            self.assertIsNone(self.answer(unit))
        self.assertIsNone(self.answer("mars-undo-cancel.service", action_id=UNDO_TO))


APPLY = support.REPO / "root/apply.sh"


def function_end(lines, start):
    return next(i for i in range(start, len(lines)) if lines[i] == "}")


def apply_part():
    """apply.sh's snapper settings, from snapper_conf= to the end of set_snapper_limits, and its
    once()."""
    lines = APPLY.read_text().splitlines()
    start = next(i for i, line in enumerate(lines) if line.startswith("snapper_conf="))
    setter = next(i for i in range(start, len(lines)) if lines[i].startswith("set_snapper_limits()"))
    once = next(i for i, line in enumerate(lines) if line.startswith("once()"))
    return "\n".join(lines[start:function_end(lines, setter) + 1]
                     + lines[once:function_end(lines, once) + 1])


# snapper, systemd-detect-virt and pgrep as the test sets them up; snapper notes its arguments
FAKES = """
snapper() { echo "$*" >>"$calls"; return ${snapper_fails:-0}; }
systemd-detect-virt() { [ -n "$in_chroot" ]; }
pgrep() { [ -n "$snapperd_runs" ]; }
"""


class SnapperLimits(unittest.TestCase):
    def setUp(self):
        self.folder = tempfile.TemporaryDirectory()
        self.addCleanup(self.folder.cleanup)
        folder = Path(self.folder.name)
        self.conf = folder / "configs/root"
        self.marker = folder / "lib/mars/snapper-limits-1"
        self.bus = folder / "system_bus_socket"
        self.calls = folder / "calls"
        self.env = {}

    def run_part(self, then):
        part = (apply_part()
                .replace("snapper_conf=/etc/snapper/configs/root", f"snapper_conf={self.conf}", 1)
                .replace("snapper_limits_set=/var/lib/mars/snapper-limits-1",
                         f"snapper_limits_set={self.marker}", 1)
                .replace("system_bus=/run/dbus/system_bus_socket", f"system_bus={self.bus}", 1))
        env = {"PATH": "/usr/bin:/bin", "calls": str(self.calls), **self.env}
        return subprocess.run(["bash", "-c", f"{FAKES}{part}\n{then}"], capture_output=True,
                              text=True, timeout=30, env=env)

    def pending(self):
        return self.run_part("snapper_limits_pending").returncode == 0

    def apply(self):
        """apply.sh's step: the limits once, and whether it noted a failure."""
        done = self.run_part("pkg_failed=0\nsnapper_limits_pending && once $snapper_limits_set "
                             "set_snapper_limits\necho $pkg_failed")
        return done.stdout.split()[-1] == "1"

    def snapper_calls(self):
        return self.calls.read_text().splitlines() if self.calls.exists() else []

    def with_config(self, mode=0o600):
        self.conf.parent.mkdir()
        self.conf.write_text('NUMBER_LIMIT="50"\n')
        self.conf.chmod(mode)

    def with_bus(self):
        server = socket.socket(socket.AF_UNIX)
        server.bind(str(self.bus))
        self.addCleanup(server.close)

    def test_the_part_is_the_one_apply_sh_defines(self):
        part = apply_part()
        self.assertIn("snapper_conf=/etc/snapper/configs/root", part)
        self.assertIn("snapper_limits=(NUMBER_LIMIT=2-10 SPACE_LIMIT=0.3 FREE_LIMIT=0.2)", part)
        self.assertIn("snapper_limits_set=/var/lib/mars/snapper-limits-1", part)
        self.assertIn("system_bus=/run/dbus/system_bus_socket", part)

    def test_nothing_is_pending_without_snapper_s_root_config(self):
        self.assertFalse(self.pending())
        self.assertFalse(self.apply())
        self.assertEqual(self.snapper_calls(), [])
        self.assertFalse(self.marker.exists())

    def test_a_config_check_can_t_read_is_pending_until_the_marker(self):
        self.with_config(mode=0o000)
        self.assertTrue(self.pending())
        self.marker.parent.mkdir(parents=True)
        self.marker.touch(mode=0o000)
        self.assertFalse(self.pending())

    def test_apply_sets_them_through_snapperd_once_and_notes_it_world_readable(self):
        self.with_config()
        self.with_bus()
        self.assertFalse(self.apply())
        self.assertEqual(self.snapper_calls(),
                         ["-c root set-config NUMBER_LIMIT=2-10 SPACE_LIMIT=0.3 FREE_LIMIT=0.2"])
        self.assertEqual(self.marker.stat().st_mode & 0o777, 0o644)
        self.assertFalse(self.pending())

    def test_an_admin_s_later_values_stay(self):
        self.with_config()
        self.with_bus()
        self.apply()
        self.conf.write_text('NUMBER_LIMIT="4"\n')
        self.assertFalse(self.pending())
        self.assertFalse(self.apply())
        self.assertEqual(len(self.snapper_calls()), 1)
        self.assertEqual(self.conf.read_text(), 'NUMBER_LIMIT="4"\n')

    def test_a_failure_is_noted_and_tried_again_next_run(self):
        self.with_config()
        self.with_bus()
        self.env["snapper_fails"] = "1"
        self.assertTrue(self.apply())
        self.assertFalse(self.marker.exists())
        self.assertTrue(self.pending())
        del self.env["snapper_fails"]
        self.assertFalse(self.apply())
        self.assertEqual(len(self.snapper_calls()), 2)
        self.assertTrue(self.marker.exists())

    def test_into_the_file_only_without_a_bus_and_without_snapperd(self):
        self.with_config()
        self.assertFalse(self.apply())
        self.assertEqual(self.snapper_calls(), [
            "--no-dbus -c root set-config NUMBER_LIMIT=2-10 SPACE_LIMIT=0.3 FREE_LIMIT=0.2"])

    def test_a_chroot_with_the_host_s_bus_writes_the_file(self):
        self.with_config()
        self.with_bus()
        self.env["in_chroot"] = "1"
        self.assertFalse(self.apply())
        self.assertEqual([call.split()[0] for call in self.snapper_calls()], ["--no-dbus"])

    def test_never_behind_a_running_snapperd_s_back(self):
        self.with_config()
        self.env["snapperd_runs"] = "1"
        self.assertTrue(self.apply())
        self.assertEqual(self.snapper_calls(), [])
        self.assertFalse(self.marker.exists())
        self.env["in_chroot"] = "1"
        self.with_bus()
        self.assertTrue(self.apply())
        self.assertEqual(self.snapper_calls(), [])

    def test_check_reports_it_and_apply_sets_it_once_before_any_pacman_run(self):
        apply = APPLY.read_text()
        as_root = apply.index('\n[ "$EUID" -eq 0 ] || {')
        check = apply[apply.index('if [ "$mode" = check ]; then'):as_root]
        self.assertIn("snapper_limits_pending && pending+=(", check)
        setting = apply.index("snapper_limits_pending && once $snapper_limits_set "
                              "set_snapper_limits\n")
        self.assertGreater(setting, apply.index("\nonce() {"))
        self.assertGreater(setting, as_root)
        self.assertLess(setting, apply.index("/usr/lib/mars/root/repos || pkg_failed=1"))
        self.assertLess(setting, apply.index("pacman -Rn --noconfirm"))
        self.assertNotIn("--no-dbus", apply[as_root:])


def makefile_sources(makefile):
    """The repo files a Makefile's install lines copy, relative to its folder."""
    sources = []
    for line in makefile.splitlines():
        command = line.strip().split("|| ")[-1].split()
        options = [arg for arg in command if arg.startswith("-")]
        if command[:1] != ["install"] or any("d" in option for option in options):
            continue
        args, skip = [], False
        for arg in command[1:]:
            if skip:
                skip = False
            elif arg == "-t":
                skip = True
            elif not arg.startswith("-"):
                args.append(arg)
        sources += args if "-t" in command else args[:-1]
    return sources


class MakefileInstalls(unittest.TestCase):
    def test_every_file_the_makefile_installs_is_in_the_repo(self):
        sources = makefile_sources((UNDO / "Makefile").read_text())
        self.assertIn("mars-undo", sources)
        self.assertIn("watch", sources)
        self.assertIn("mars-undo-notice.path", sources)
        self.assertNotIn("../mars-undo-sleep.service", sources)
        self.assertEqual([source for source in sources if not (UNDO / source).is_file()], [])


if __name__ == "__main__":
    unittest.main()
