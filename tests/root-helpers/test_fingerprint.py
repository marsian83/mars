import contextlib
import io
import os
import pwd
import re
import signal
import socket
import stat
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from typing import NamedTuple
from unittest import mock
from xml.etree import ElementTree

import support
from fakes_hotspot_power import REAL_POPEN, Commands

fingerprint = support.load("fingerprint")
GATE = support.HELPERS / "fingerprint-gate"

STACK = """\
#%PAM-1.0 written by /etc/mars/fingerprint (Settings > Fingerprint, Approve administrator prompts)
auth      requisite                      pam_faillock.so preauth
auth      [success=1 default=ignore]     pam_exec.so quiet stdout /usr/lib/mars/root/fingerprint-gate offered
auth      [success=3 default=die]        pam_permit.so
-auth     [success=1 default=ignore]     pam_fprintd.so max-tries=3 timeout=20
auth      [success=1 default=die]        pam_permit.so
auth      [success=done default=die]     pam_faillock.so authsucc
auth      [success=ok default=die]       pam_exec.so quiet quiet_log expose_authtok /usr/bin/true
auth      include      system-auth
account   include      system-auth
password  include      system-auth
session   include      system-auth
"""
OLD_STACK = """\
#%PAM-1.0 written by /etc/mars/fingerprint (Settings > Fingerprint, Approve administrator prompts)
auth      requisite                      pam_faillock.so preauth
auth      [success=3 default=ignore]     pam_exec.so quiet /usr/lib/mars/root/fingerprint-gate lid-shut
auth      [success=2 default=ignore]     pam_exec.so quiet /usr/lib/mars/root/fingerprint-gate password-chosen
auth      optional                       pam_exec.so quiet stdout /usr/lib/mars/root/fingerprint-gate announce
-auth      [success=done default=ignore]  pam_fprintd.so max-tries=3 timeout=20
auth      [success=ok default=die]       pam_exec.so quiet quiet_log expose_authtok /usr/bin/true
auth      include      system-auth
account   include      system-auth
password  include      system-auth
session   include      system-auth
"""
VENDOR = "#%PAM-1.0\n\nauth       include      system-auth\n"
SEATED = {"Type": "wayland", "Class": "user", "Seat": "seat0", "Active": "yes", "Remote": "no",
          "LockedHint": "no"}
class FingerprintCase(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        root = Path(self.tmp.name)
        self.pam_dir, self.flags = root / "pam.d", root / "run/mars-fingerprint"
        self.lids = root / "lid"
        self.pam_dir.mkdir()
        self.flags.mkdir(parents=True)
        self.pam = self.pam_dir / "polkit-1"
        self.module = root / "pam_fprintd.so"
        self.module.touch()
        self.cgroups = root / "cgroups"
        self.cgroups.mkdir()
        self.own_pidfd = os.pidfd_open(os.getpid())
        self.addCleanup(os.close, self.own_pidfd)
        uid = os.getuid()
        for name, value in (("PAM_DIR", str(self.pam_dir)), ("FLAGS", str(self.flags)),
                            ("PAM_MODULE", str(self.module)), ("LIDS", str(self.lids)),
                            ("FIRST_UID", uid), ("LAST_UID", uid),
                            ("CGROUP_OF", str(self.cgroups / "{}"))):
            patcher = mock.patch.object(fingerprint, name, value)
            patcher.start()
            self.addCleanup(patcher.stop)
        self.authorized = True
        self.display = "4"
        self.session = dict(SEATED, User=str(uid))
        self.commands = Commands({
            ("pkcheck", "--action-id"): (lambda argv: 0 if self.authorized else 3, ""),
            ("loginctl", "show-user"): (0, lambda argv: f"Display={self.display}\n"),
            ("loginctl", "show-session"): (0, lambda argv: "".join(
                f"{key}={value}\n" for key, value in self.session.items())),
        })
        self.in_cgroup(f"/user.slice/user-{uid}.slice/user@{uid}.service/app.slice/mars-core.service")
        installed = self.commands.installed(answered=True)
        installed.__enter__()
        self.addCleanup(installed.__exit__, None, None, None)

    def in_cgroup(self, path: str, pid=None) -> None:
        (self.cgroups / str(os.getpid() if pid is None else pid)).write_text(f"0::{path}\n")

    def asked(self, request: str) -> str:
        return self.asked_by(request, fingerprint.Caller(os.getpid(), os.getuid(), self.own_pidfd))

    def asked_by(self, request: str, caller) -> str:
        return fingerprint.answer(request, lambda: caller)

    def pkchecks(self):
        return [argv for argv in self.commands.argvs if argv[0] == "pkcheck"]

    def loginctls(self):
        return [argv for argv in self.commands.argvs if argv[0] == "loginctl"]

    def leftovers(self):
        return sorted(name for name in os.listdir(self.pam_dir) if name != "polkit-1")

    def run_main(self, *args):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = fingerprint.main(list(args))
        return code, out.getvalue(), err.getvalue()


AUTH_LINE = re.compile(r"(-?)auth\s+(\[[^\]]*\]|\S+)\s+(\S+)(.*)")
GATE_ARGS = ["quiet", "stdout", "/usr/lib/mars/root/fingerprint-gate", "offered"]


class Line(NamedTuple):
    dashed: bool
    actions: dict
    module: str
    args: list


def auth_lines() -> list[Line]:
    lines = []
    for text in fingerprint.STACK.splitlines():
        found = AUTH_LINE.fullmatch(text)
        if not found:
            continue
        control = found[2]
        if control.startswith("["):
            actions = dict(pair.split("=") for pair in control.strip("[]").split())
        else:
            actions = {"keyword": control}
        lines.append(Line(found[1] == "-", actions, found[3], found[4].split()))
    return lines


def name_of(line: Line) -> str:
    if line.actions.get("keyword") == "include":
        return "include"
    if line.module == "pam_exec.so":
        return "gate" if line.args == GATE_ARGS else "guard" if line.args[-1] == "/usr/bin/true" else "exec"
    if line.module == "pam_faillock.so":
        return line.args[0]
    return line.module.removesuffix(".so")


def walk(outcomes: dict) -> tuple[str, list]:
    """The auth stack as Linux-PAM runs it, up to system-auth: each module's result is
    "success", "fail" or "missing" (outcomes, else success); returns how it ended and the
    modules run, each with its result. A missing "-auth" module is PAM_MODULE_UNKNOWN, a
    missing pam_exec program a failure, both the line's default. Jumps here are taken on
    success only."""
    lines, at, ran = auth_lines(), 0, []
    while at < len(lines):
        line, name = lines[at], name_of(lines[at])
        if name == "include":
            return "system-auth", ran
        result = "success" if name == "pam_permit" else outcomes.get(name, "success")
        ran.append((name, result))
        if line.actions.get("keyword") == "requisite":
            action = "ok" if result == "success" else "die"
        elif result == "missing" and not line.dashed and line.module != "pam_exec.so":
            raise AssertionError(f"{name} may not be missing")
        else:
            action = line.actions["success" if result == "success" else "default"]
        if action in ("ok", "ignore"):
            at += 1
        elif action.isdigit():
            assert result == "success", f"{name} jumps on {result}"
            at += 1 + int(action)
        elif action in ("done", "die"):
            return action, ran
        else:
            raise AssertionError(f"{name}: no action {action}")
    raise AssertionError("the stack ran out before system-auth")


RESULTS = ("success", "fail", "missing")


def overall(outcomes: dict) -> str:
    """What the whole auth stack returns: "done" is a success (nothing before it recorded a
    failure: jumps and ignores record nothing, the requisite preauth an ok), "die" a failure,
    and reaching system-auth leaves it to the password check there."""
    ended, _ = walk(outcomes)
    if ended == "system-auth":
        return outcomes.get("password", "success")
    return "success" if ended == "done" else "fail"


class Stack(unittest.TestCase):
    def test_the_stack_is_exactly_the_planned_one(self):
        self.assertEqual(fingerprint.STACK, STACK)

    def test_the_stack_starts_with_the_marker(self):
        self.assertTrue(fingerprint.STACK.startswith(fingerprint.MARKER))

    def test_every_line_is_a_comment_or_a_known_type(self):
        for line in fingerprint.STACK.splitlines():
            with self.subTest(line=line):
                self.assertTrue(line.startswith("#") or line.split()[0].lstrip("-") in
                                ("auth", "account", "password", "session"))

    def test_only_pam_fprintd_may_be_missing(self):
        dashed = [line for line in fingerprint.STACK.splitlines() if line.startswith("-")]
        self.assertEqual(len(dashed), 1)
        self.assertIn(" pam_fprintd.so ", dashed[0])

    def test_every_control_is_spelled_as_the_walk_reads_it(self):
        for line in auth_lines():
            with self.subTest(line=line):
                self.assertLessEqual(set(line.actions), {"success", "default", "keyword"})
                if "keyword" in line.actions:
                    self.assertIn(line.actions["keyword"], ("requisite", "include"))

    def gate_and_reader(self):
        for gate in ("success", "fail", "missing"):
            for reader in RESULTS:
                for authsucc in ("success", "fail"):
                    for guard in ("success", "fail"):
                        for password in ("success", "fail"):
                            yield {"gate": gate, "pam_fprintd": reader, "authsucc": authsucc,
                                   "guard": guard, "password": password}

    def test_pam_fprintd_runs_only_right_after_the_gate_took_an_offer_and_announced(self):
        for outcomes in self.gate_and_reader():
            with self.subTest(outcomes=outcomes):
                _, ran = walk(outcomes)
                names = [name for name, _ in ran]
                if "pam_fprintd" in names:
                    self.assertEqual(ran[names.index("pam_fprintd") - 1], ("gate", "success"))
                else:
                    self.assertNotEqual(outcomes["gate"], "success")

    def test_without_an_offer_the_stack_goes_straight_to_the_password(self):
        for outcomes in self.gate_and_reader():
            if outcomes["gate"] == "success":
                continue
            with self.subTest(outcomes=outcomes):
                ended, ran = walk(outcomes)
                self.assertEqual([name for name, _ in ran],
                                 ["preauth", "gate", "pam_permit", "guard"])
                self.assertEqual(ended, "system-auth" if outcomes["guard"] == "success" else "die")

    def test_a_touch_passes_authsucc_then_ends(self):
        for outcomes in self.gate_and_reader():
            if (outcomes["gate"], outcomes["pam_fprintd"]) != ("success", "success"):
                continue
            with self.subTest(outcomes=outcomes):
                ended, ran = walk(outcomes)
                self.assertEqual([name for name, _ in ran],
                                 ["preauth", "gate", "pam_fprintd", "authsucc"])
                self.assertEqual(ended, "done" if outcomes["authsucc"] == "success" else "die")

    def test_a_touch_that_failed_or_a_missing_pam_fprintd_asks_for_the_password(self):
        for outcomes in self.gate_and_reader():
            if outcomes["gate"] != "success" or outcomes["pam_fprintd"] == "success":
                continue
            with self.subTest(outcomes=outcomes):
                ended, ran = walk(outcomes)
                self.assertEqual([name for name, _ in ran],
                                 ["preauth", "gate", "pam_fprintd", "pam_permit", "guard"])
                self.assertEqual(ended, "system-auth" if outcomes["guard"] == "success" else "die")

    def test_the_stack_passes_only_with_a_finger_or_the_password(self):
        for outcomes in self.gate_and_reader():
            with self.subTest(outcomes=outcomes):
                _, ran = walk(outcomes)
                touched = ("pam_fprintd", "success") in ran and ("authsucc", "success") in ran
                typed = ("guard", "success") in ran and outcomes["password"] == "success"
                self.assertEqual(overall(outcomes) == "success", touched or typed)
                self.assertFalse(touched and ("guard", "success") in ran)

    def test_a_match_ends_the_stack_at_authsucc_before_any_password(self):
        outcomes = {"gate": "success", "pam_fprintd": "success", "authsucc": "success",
                    "password": "fail"}
        self.assertEqual(walk(outcomes)[0], "done")
        self.assertEqual(overall(outcomes), "success")
        self.assertEqual(overall(dict(outcomes, authsucc="fail")), "fail")

    def test_a_locked_account_stops_before_the_gate(self):
        self.assertEqual(walk({"preauth": "fail"}), ("die", [("preauth", "fail")]))
        self.assertEqual(overall({"preauth": "fail"}), "fail")

    def test_only_authsucc_ends_the_stack_early_and_nothing_else_can_pass(self):
        done = [name_of(line) for line in auth_lines() if "done" in line.actions.values()]
        self.assertEqual(done, ["authsucc"])
        self.assertEqual(auth_lines()[-1].actions, {"keyword": "include"})
        for word in ("sufficient", "optional", "required ", "substack"):
            self.assertNotIn(word, fingerprint.STACK)

    def test_the_guard_dies_on_failure_and_comes_right_before_the_password_check(self):
        lines = auth_lines()
        self.assertEqual(name_of(lines[-2]), "guard")
        self.assertEqual(lines[-2].actions, {"success": "ok", "default": "die"})
        self.assertIn("expose_authtok", lines[-2].args)
        self.assertEqual(name_of(lines[-1]), "include")


class Polkit(unittest.TestCase):
    ROOT = support.HELPERS.parents[1]

    def defaults(self):
        policy = ElementTree.parse(self.ROOT / "usr/share/polkit-1/actions/com.marslinux.fingerprint.policy")
        return {action.get("id"): {child.tag: child.text for child in action.find("defaults")}
                for action in policy.getroot().iter("action")}

    def test_turning_on_takes_an_admin_s_password_every_time_everywhere(self):
        self.assertEqual(self.defaults()[fingerprint.ON],
                         {"allow_any": "auth_admin", "allow_inactive": "auth_admin",
                          "allow_active": "auth_admin"})

    def test_the_policy_holds_only_the_two_actions_and_never_says_yes(self):
        found = self.defaults()
        self.assertEqual(set(found), {fingerprint.ON, fingerprint.OFF})
        self.assertNotIn("yes", [value for action in found.values() for value in action.values()])

    def test_the_rules_say_yes_only_to_off_at_the_seat(self):
        rules = (self.ROOT / "etc/polkit-1/rules.d/50-mars-fingerprint.rules").read_text()
        code = "\n".join(line for line in rules.splitlines() if not line.lstrip().startswith("//"))
        self.assertEqual(code.count("polkit.Result.YES"), 1)
        self.assertEqual(re.findall(r'action\.id\s*===\s*"([^"]+)"', code), [fingerprint.OFF])
        self.assertNotIn(fingerprint.ON, code)
        self.assertNotIn("action.id.indexOf", code)
        self.assertNotIn("startsWith", code)
        self.assertIn("subject.local && subject.active", code)
        self.assertLess(code.index("action.id ==="), code.index("polkit.Result.YES"))


class Sandbox(unittest.TestCase):
    ROOT = support.HELPERS.parents[1]

    def test_the_flag_folder_is_root_s_alone(self):
        conf = (self.ROOT / "etc/tmpfiles.d/mars-fingerprint.conf").read_text()
        lines = [line.split() for line in conf.splitlines() if line and not line.startswith("#")]
        self.assertEqual(lines, [["d", "/run/mars-fingerprint", "0700", "root", "root", "-"]])

    def test_polkit_s_helper_may_write_only_the_flag_folder_and_starts_without_it(self):
        drop_in = self.ROOT / "etc/systemd/system/polkit-agent-helper@.service.d/mars-fingerprint.conf"
        lines = [line for line in drop_in.read_text().splitlines()
                 if line and not line.startswith("#")]
        self.assertEqual(lines, ["[Service]", "ReadWritePaths=-/run/mars-fingerprint"])

    def test_the_gate_and_the_helper_agree_on_the_folder_and_the_flag(self):
        gate = GATE.read_text()
        self.assertIn(f"flags={fingerprint.FLAGS}\n", gate)
        self.assertIn(f"$flags/{fingerprint.FLAG_PREFIX}$uid", gate)
        self.assertIn('[ "$bound" = "$peer_pid $peer_id $stamp" ]', gate)
        self.assertIn(f"fresh_seconds={fingerprint.FRESH_SECONDS}\n", gate)
        self.assertIn("uptime=/proc/uptime\n", gate)

    def test_the_flag_s_clock_is_the_one_proc_uptime_shows(self):
        before = fingerprint.boot_seconds()
        shown = float(Path("/proc/uptime").read_text().split()[0])
        after = fingerprint.boot_seconds()
        self.assertLessEqual(before, int(shown))
        self.assertLessEqual(int(shown), after)


class Switching(FingerprintCase):
    def test_on_writes_the_stack_after_an_admin_said_yes(self):
        self.assertEqual(self.asked("admin-prompts on\n"), "ok")
        self.assertEqual(self.pam.read_text(), STACK)
        self.assertEqual(stat.S_IMODE(self.pam.stat().st_mode), 0o644)
        self.assertEqual(self.leftovers(), [])
        check = self.pkchecks()
        self.assertEqual(len(check), 1)
        self.assertEqual(check[0][:3], ["pkcheck", "--action-id", fingerprint.ON])
        self.assertTrue(check[0][4].startswith(f"{os.getpid()},"))
        self.assertTrue(check[0][4].endswith(f",{os.getuid()}"))
        self.assertIn("--allow-user-interaction", check[0])

    def test_on_while_on_is_ok_without_asking(self):
        self.pam.write_text(STACK)
        self.assertEqual(self.asked("admin-prompts on\n"), "ok")
        self.assertEqual(self.pkchecks(), [])

    def test_on_denied_writes_nothing(self):
        self.authorized = False
        self.assertEqual(self.asked("admin-prompts on\n"), "denied")
        self.assertFalse(self.pam.exists())
        self.assertEqual(self.leftovers(), [])

    def test_on_refuses_a_polkit_1_mars_didnt_write_without_asking(self):
        self.pam.write_text(VENDOR)
        self.assertEqual(self.asked("admin-prompts on\n"), fingerprint.HAND_WRITTEN)
        self.assertEqual(self.pam.read_text(), VENDOR)
        self.assertEqual(self.pkchecks(), [])

    def test_on_refuses_a_link_and_never_writes_through_it(self):
        target = Path(self.tmp.name) / "elsewhere"
        target.write_text(STACK)
        self.pam.symlink_to(target)
        self.assertEqual(self.asked("admin-prompts on\n"), fingerprint.HAND_WRITTEN)
        self.assertTrue(self.pam.is_symlink())
        self.assertEqual(target.read_text(), STACK)
        self.pam.unlink()
        self.pam.symlink_to(Path(self.tmp.name) / "missing")
        self.assertEqual(self.asked("admin-prompts on\n"), fingerprint.HAND_WRITTEN)
        self.assertFalse((Path(self.tmp.name) / "missing").exists())

    def test_a_polkit_1_written_by_hand_after_the_ask_is_left_alone(self):
        def hand_written(argv):
            self.pam.write_text(VENDOR)
            return 0
        self.commands.answers[("pkcheck", "--action-id")] = (hand_written, "")
        self.assertEqual(self.asked("admin-prompts on\n"), fingerprint.HAND_WRITTEN)
        self.assertEqual(self.pam.read_text(), VENDOR)

    def test_on_refuses_without_pam_fprintd(self):
        self.module.unlink()
        self.assertEqual(self.asked("admin-prompts on\n"), fingerprint.NOT_INSTALLED)
        self.assertFalse(self.pam.exists())
        self.assertEqual(self.pkchecks(), [])

    def test_off_removes_mars_s_file_after_the_seat_said_yes(self):
        self.pam.write_text(OLD_STACK)
        self.assertEqual(self.asked("admin-prompts off\n"), "ok")
        self.assertFalse(self.pam.exists())
        self.assertEqual(self.pkchecks()[0][2], fingerprint.OFF)

    def test_off_denied_keeps_it(self):
        self.pam.write_text(STACK)
        self.authorized = False
        self.assertEqual(self.asked("admin-prompts off\n"), "denied")
        self.assertEqual(self.pam.read_text(), STACK)

    def test_off_never_removes_what_mars_didnt_write(self):
        for setup in ("absent", "vendor", "link"):
            with self.subTest(setup=setup):
                target = Path(self.tmp.name) / "target"
                target.write_text(STACK)
                if setup == "vendor":
                    self.pam.write_text(VENDOR)
                if setup == "link":
                    self.pam.symlink_to(target)
                self.assertEqual(self.asked("admin-prompts off\n"), "ok")
                self.assertEqual(self.pkchecks(), [])
                self.assertEqual(target.read_text(), STACK)
                self.assertEqual(self.pam.exists() or self.pam.is_symlink(), setup != "absent")
                if setup != "absent":
                    self.pam.unlink()

    def test_hostile_requests_are_refused_without_asking(self):
        for request in ("", "\n", "admin-prompts\n", "admin-prompts on extra\n",
                        "admin-prompts  on\n", "ADMIN-PROMPTS ON\n", "admin-prompts on\r\n",
                        " admin-prompts on\n", "admin-prompts on\n\n", "status\n", "../x\n",
                        "admin-prompts on\x00\n", "admin-prompts maybe\n"):
            with self.subTest(request=request):
                self.assertEqual(self.asked(request), fingerprint.NOT_A_REQUEST)
        self.assertEqual(self.pkchecks(), [])
        self.assertFalse(self.pam.exists())

    def test_a_caller_that_is_gone_is_denied_without_asking(self):
        child = os.fork()
        if child == 0:
            os._exit(0)
        pidfd = os.pidfd_open(child)
        self.addCleanup(os.close, pidfd)
        os.waitpid(child, 0)
        for caller in (fingerprint.Caller(child, os.getuid(), pidfd),
                       fingerprint.Caller(os.getpid(), os.getuid(), pidfd)):
            with self.subTest(caller=caller):
                self.assertEqual(self.asked_by("admin-prompts on\n", caller), "denied")
        self.assertEqual(self.pkchecks(), [])
        self.assertFalse(self.pam.exists())

    def test_a_caller_that_leaves_ends_the_ask_and_writes_nothing(self):
        asker = REAL_POPEN(["sleep", "0.3"])
        pidfd = os.pidfd_open(asker.pid)
        self.addCleanup(os.close, pidfd)
        self.addCleanup(asker.wait)
        asks = []

        def unanswered(argv, **kwargs):
            asks.append(REAL_POPEN(["sleep", "30"], **kwargs))
            return asks[-1]
        with mock.patch.object(subprocess, "Popen", unanswered):
            said = self.asked_by("admin-prompts on\n", fingerprint.Caller(asker.pid, os.getuid(), pidfd))
        self.assertEqual(said, "denied")
        self.assertEqual([ask.returncode for ask in asks], [-signal.SIGTERM])
        self.assertFalse(self.pam.exists())

    def test_a_pid_of_another_user_is_denied(self):
        pidfd = os.pidfd_open(1)
        self.addCleanup(os.close, pidfd)
        caller = fingerprint.Caller(1, os.getuid(), pidfd)
        self.assertEqual(self.asked_by("admin-prompts on\n", caller), "denied")
        self.assertEqual(self.pkchecks(), [])

    def test_a_caller_that_cant_be_named_is_denied(self):
        def unnamed():
            raise OSError("no SO_PEERPIDFD")
        self.assertEqual(fingerprint.answer("admin-prompts on\n", unnamed), "denied")
        self.assertFalse(self.pam.exists())

    def test_without_so_peerpidfd_the_caller_is_denied(self):
        ours, theirs = socket.socketpair()
        self.addCleanup(ours.close)
        self.addCleanup(theirs.close)
        with mock.patch.object(sys, "stdin", ours), \
                mock.patch.object(support.shared(), "SO_PEERPIDFD", 0x7fff):
            self.assertEqual(fingerprint.answer("admin-prompts on\n", fingerprint.peer), "denied")
        self.assertEqual(self.pkchecks(), [])
        self.assertFalse(self.pam.exists())


class OfferTouch(FingerprintCase):
    def flag(self) -> Path:
        return self.flags / f"touch-offered-{os.getuid()}"

    def lid(self, name: str, state: str) -> None:
        (self.lids / name).mkdir(parents=True, exist_ok=True)
        (self.lids / name / "state").write_text(f"state:      {state}\n")

    def test_the_caller_gets_a_fresh_root_only_flag_named_by_its_uid_without_asking(self):
        self.assertEqual(self.asked("offer-touch\n"), "ok")
        flag = self.flag()
        self.assertTrue(stat.S_ISREG(flag.lstat().st_mode))
        self.assertEqual(stat.S_IMODE(flag.lstat().st_mode), 0o600)
        before = int(time.clock_gettime(time.CLOCK_BOOTTIME))
        pid, pidfd_id, boot = flag.read_text().removesuffix("\n").split(" ")
        self.assertEqual((pid, pidfd_id), (str(os.getpid()), str(os.fstat(self.own_pidfd).st_ino)))
        self.assertLessEqual(before - 5, int(boot))
        self.assertLessEqual(int(boot), int(time.clock_gettime(time.CLOCK_BOOTTIME)))
        self.assertEqual(flag.read_text(), f"{pid} {pidfd_id} {boot}\n")
        self.assertLess(abs(time.time() - flag.stat().st_mtime), 5)
        self.assertEqual(self.pkchecks(), [])
        self.assertEqual(os.listdir(self.flags), [flag.name])

    def test_logind_is_asked_about_the_user_s_display_session(self):
        self.asked("offer-touch\n")
        asked = self.loginctls()
        self.assertEqual(asked[0], ["loginctl", "show-user", str(os.getuid()), "--property=Display"])
        self.assertEqual(asked[1][:3], ["loginctl", "show-session", "4"])
        self.assertEqual(len(asked), 2)

    def test_asking_again_makes_it_fresh_again_and_bound_to_the_new_caller(self):
        flag = self.flag()
        flag.write_text("1 1\n")
        os.utime(flag, (time.time() - 600, time.time() - 600))
        self.assertEqual(self.asked("offer-touch\n"), "ok")
        self.assertLess(abs(time.time() - flag.stat().st_mtime), 5)
        self.assertTrue(flag.read_text().startswith(f"{os.getpid()} "))
        self.assertEqual(os.listdir(self.flags), [flag.name])

    def test_a_caller_in_the_user_s_manager_or_display_session_is_offered(self):
        uid = os.getuid()
        for path in (f"/user.slice/user-{uid}.slice/user@{uid}.service",
                     f"/user.slice/user-{uid}.slice/user@{uid}.service/app.slice/x.service",
                     f"/user.slice/user-{uid}.slice/session-4.scope"):
            with self.subTest(path=path):
                self.in_cgroup(path)
                self.assertEqual(self.asked("offer-touch\n"), "ok")

    def test_a_caller_from_another_session_or_user_or_the_system_is_refused(self):
        uid = os.getuid()
        user = f"/user.slice/user-{uid}.slice"
        for text in (f"0::{user}/session-7.scope\n", f"0::{user}/session-4.scope-x\n",
                     f"0::{user}/user@{uid}.service-x/app.slice/x.service\n",
                     f"0::/user.slice/user-{uid + 1}.slice/user@{uid + 1}.service\n",
                     f"0::/user.slice/user-{uid + 1}.slice/user@{uid}.service\n",
                     "0::/system.slice/sshd.service\n", f"0::{user}\n", "0::/\n",
                     f"0::{user}/user@{uid}.service/../session-7.scope\n",
                     f"0::{user}/session-4.scope\n1:name=x:/\n",
                     f"{user}/session-4.scope\n", "", "\xff\n"):
            with self.subTest(text=text):
                (self.cgroups / str(os.getpid())).write_text(text, encoding="latin-1")
                self.assertEqual(self.asked("offer-touch\n"), fingerprint.NOT_FROM_THE_SESSION)
        (self.cgroups / str(os.getpid())).unlink()
        self.assertEqual(self.asked("offer-touch\n"), fingerprint.NOT_FROM_THE_SESSION)
        self.assertEqual(os.listdir(self.flags), [])

    def test_no_session_at_the_seat_or_a_locked_one_is_refused(self):
        for key, value in (("Active", "no"), ("Remote", "yes"), ("Seat", ""), ("Type", "tty"),
                           ("Type", "unspecified"), ("Class", "greeter"), ("LockedHint", "yes"),
                           ("User", str(os.getuid() + 1)), ("Active", None), ("Remote", None),
                           ("LockedHint", None), ("Seat", None), ("User", None)):
            with self.subTest(key=key, value=value):
                self.session = dict(SEATED, User=str(os.getuid()))
                if value is None:
                    del self.session[key]
                else:
                    self.session[key] = value
                self.assertEqual(self.asked("offer-touch\n"), fingerprint.NOT_AT_THE_SEAT)
                self.assertEqual(os.listdir(self.flags), [])

    def test_no_display_session_or_a_hostile_one_is_refused_before_asking_about_it(self):
        for display in ("", "-p", "--help", "4 5", "../4", "a" * 65, "4\nDisplay=5"):
            with self.subTest(display=display):
                self.display = display
                self.commands.argvs.clear()
                self.assertEqual(self.asked("offer-touch\n"), fingerprint.NOT_AT_THE_SEAT)
                self.assertEqual([argv[1] for argv in self.loginctls()], ["show-user"])
        self.assertEqual(os.listdir(self.flags), [])

    def test_loginctl_failing_or_missing_is_refused(self):
        def missing(argv):
            raise FileNotFoundError(2, "No such file or directory", "loginctl")

        def slow(argv):
            raise subprocess.TimeoutExpired(argv, fingerprint.LOGINCTL_WITHIN_SECONDS)

        for verb in ("show-user", "show-session"):
            for code in (1, missing, slow):
                with self.subTest(verb=verb, code=code):
                    kept = self.commands.answers[("loginctl", verb)]
                    self.commands.answers[("loginctl", verb)] = (code, kept[1])
                    self.assertEqual(self.asked("offer-touch\n"), fingerprint.NOT_AT_THE_SEAT)
                    self.commands.answers[("loginctl", verb)] = kept
        self.assertEqual(os.listdir(self.flags), [])

    def test_a_shut_lid_is_refused(self):
        self.lid("LID0", "open")
        self.assertEqual(self.asked("offer-touch\n"), "ok")
        self.flag().unlink()
        self.lid("LID1", "closed")
        self.assertEqual(self.asked("offer-touch\n"), fingerprint.LID_SHUT)
        self.assertEqual(os.listdir(self.flags), [])

    def test_a_caller_outside_the_people_s_uids_is_refused(self):
        for first, last in ((os.getuid() + 1, os.getuid() + 9), (0, os.getuid() - 1)):
            with self.subTest(first=first, last=last), \
                    mock.patch.object(fingerprint, "FIRST_UID", first), \
                    mock.patch.object(fingerprint, "LAST_UID", last):
                self.assertEqual(self.asked("offer-touch\n"), fingerprint.NOT_A_PERSON)
        self.assertEqual(os.listdir(self.flags), [])
        self.assertEqual(self.loginctls(), [])

    def test_a_caller_that_is_gone_or_can_t_be_named_is_denied(self):
        child = os.fork()
        if child == 0:
            os._exit(0)
        pidfd = os.pidfd_open(child)
        self.addCleanup(os.close, pidfd)
        os.waitpid(child, 0)
        for caller in (fingerprint.Caller(child, os.getuid(), pidfd),
                       fingerprint.Caller(os.getpid(), os.getuid(), pidfd)):
            with self.subTest(caller=caller):
                self.assertEqual(self.asked_by("offer-touch\n", caller), "denied")

        def unnamed():
            raise OSError("no SO_PEERPIDFD")
        self.assertEqual(fingerprint.answer("offer-touch\n", unnamed), "denied")
        self.assertEqual(os.listdir(self.flags), [])
        self.assertEqual(self.loginctls(), [])

    def test_a_pid_of_another_user_is_denied(self):
        pidfd = os.pidfd_open(1)
        self.addCleanup(os.close, pidfd)
        self.assertEqual(self.asked_by("offer-touch\n", fingerprint.Caller(1, os.getuid(), pidfd)),
                         "denied")
        self.assertEqual(self.asked_by("offer-touch\n", fingerprint.Caller(1, 0, pidfd)),
                         fingerprint.NOT_A_PERSON)
        self.assertEqual(os.listdir(self.flags), [])

    def test_hostile_requests_and_the_old_verb_are_refused(self):
        for request in ("offer-touch alice\n", "offer-touch \n", " offer-touch\n",
                        "offer-touch\r\n", "OFFER-TOUCH\n", "offer-touch\n\n",
                        "offer-touch\x00\n", "password-chosen alice\n", "offered\n"):
            with self.subTest(request=request):
                self.assertEqual(self.asked(request), fingerprint.NOT_A_REQUEST)
        self.assertEqual(os.listdir(self.flags), [])
        self.assertEqual(self.loginctls(), [])

    def test_a_refusal_withdraws_the_caller_s_earlier_offer_and_no_other(self):
        other = self.flags / f"touch-offered-{os.getuid() + 1}"
        dead = os.fork()
        if dead == 0:
            os._exit(0)
        dead_pidfd = os.pidfd_open(dead)
        self.addCleanup(os.close, dead_pidfd)
        os.waitpid(dead, 0)

        def lid_shut():
            self.lid("LID0", "closed")

        def not_at_the_seat():
            self.session["Active"] = "no"

        def not_from_the_session():
            self.in_cgroup("/system.slice/sshd.service")

        for refuse, said, caller in (
                (lid_shut, fingerprint.LID_SHUT, None),
                (not_at_the_seat, fingerprint.NOT_AT_THE_SEAT, None),
                (not_from_the_session, fingerprint.NOT_FROM_THE_SESSION, None),
                (lambda: None, "denied", fingerprint.Caller(dead, os.getuid(), dead_pidfd))):
            with self.subTest(said=said):
                self.lid("LID0", "open")
                self.session = dict(SEATED, User=str(os.getuid()))
                self.in_cgroup(f"/user.slice/user-{os.getuid()}.slice/user@{os.getuid()}.service")
                self.assertEqual(self.asked("offer-touch\n"), "ok")
                other.write_text("1 1 1\n")
                refuse()
                if caller is None:
                    self.assertEqual(self.asked("offer-touch\n"), said)
                else:
                    self.assertEqual(self.asked_by("offer-touch\n", caller), said)
                self.assertEqual(os.listdir(self.flags), [other.name])

    def test_a_request_that_isn_t_an_offer_leaves_the_offer(self):
        self.assertEqual(self.asked("offer-touch\n"), "ok")
        self.assertEqual(self.asked("offered\n"), fingerprint.NOT_A_REQUEST)
        self.assertEqual(os.listdir(self.flags), [self.flag().name])

    def test_a_refusal_with_no_flag_there_is_just_a_refusal(self):
        self.lid("LID0", "closed")
        self.assertEqual(self.asked("offer-touch\n"), fingerprint.LID_SHUT)
        self.flags.rmdir()
        self.assertEqual(self.asked("offer-touch\n"), fingerprint.LID_SHUT)

    def test_a_link_in_the_flag_s_place_is_replaced_never_followed(self):
        target = Path(self.tmp.name) / "target"
        target.write_text("kept")
        os.utime(target, (0, 0))
        self.flag().symlink_to(target)
        self.assertEqual(self.asked("offer-touch\n"), "ok")
        self.assertFalse(self.flag().is_symlink())
        self.assertEqual(target.read_text(), "kept")
        self.assertEqual(target.stat().st_mtime, 0)
        self.flag().unlink()
        self.flag().symlink_to(Path(self.tmp.name) / "missing")
        self.assertEqual(self.asked("offer-touch\n"), "ok")
        self.assertFalse((Path(self.tmp.name) / "missing").exists())

    def test_a_fifo_is_replaced_without_waiting_and_a_folder_fails_leaving_nothing(self):
        os.mkfifo(self.flag())
        self.assertEqual(self.asked("offer-touch\n"), "ok")
        self.assertTrue(stat.S_ISREG(self.flag().lstat().st_mode))
        self.flag().unlink()
        self.flag().mkdir()
        self.assertTrue(self.asked("offer-touch\n").startswith("failed: "))
        self.assertEqual(os.listdir(self.flags), [self.flag().name])

    def test_a_flag_folder_that_is_a_link_is_not_followed(self):
        real = Path(self.tmp.name) / "real"
        real.mkdir()
        self.flags.rmdir()
        self.flags.symlink_to(real)
        self.assertTrue(self.asked("offer-touch\n").startswith("failed: "))
        self.assertEqual(os.listdir(real), [])


class CheckAndApply(FingerprintCase):
    def test_nothing_there_is_nothing_to_do_and_apply_never_creates_it(self):
        self.assertEqual(self.run_main("check"), (0, "", ""))
        self.assertEqual(self.run_main("apply"), (0, "", ""))
        self.assertFalse(self.pam.exists())

    def test_an_older_stack_of_mars_s_is_pending_then_rewritten(self):
        self.pam.write_text(OLD_STACK)
        code, out, _ = self.run_main("check")
        self.assertEqual(code, 0)
        self.assertIn("polkit-1", out)
        self.assertEqual(len(out.splitlines()), 1)
        self.assertEqual(self.run_main("apply"), (0, "", ""))
        self.assertEqual(self.pam.read_text(), STACK)
        self.assertEqual(self.leftovers(), [])
        self.assertEqual(self.run_main("check"), (0, "", ""))

    def test_one_written_by_hand_or_a_link_is_left_alone(self):
        self.pam.write_text(VENDOR + "auth sufficient pam_fprintd.so\n")
        self.assertEqual(self.run_main("check"), (0, "", ""))
        self.assertEqual(self.run_main("apply"), (0, "", ""))
        self.assertEqual(self.pam.read_text(), VENDOR + "auth sufficient pam_fprintd.so\n")
        self.pam.unlink()
        target = Path(self.tmp.name) / "target"
        target.write_text(OLD_STACK)
        self.pam.symlink_to(target)
        self.assertEqual(self.run_main("check"), (0, "", ""))
        self.assertEqual(self.run_main("apply"), (0, "", ""))
        self.assertEqual(target.read_text(), OLD_STACK)

    def test_a_failed_write_is_reported_and_leaves_no_temp_file(self):
        self.pam.write_text(OLD_STACK)
        with mock.patch.object(os, "rename", side_effect=OSError(28, "No space left on device")):
            code, _, err = self.run_main("apply")
        self.assertEqual(code, 1)
        self.assertIn("No space left on device", err)
        self.assertEqual(self.pam.read_text(), OLD_STACK)
        self.assertEqual(self.leftovers(), [])

    def test_unknown_arguments_print_the_usage(self):
        self.assertEqual(self.run_main("on")[0], 2)


HELPER_CGROUP = r"0::/system.slice/system-polkit\x2dagent\x2dhelper.slice/polkit-agent-helper@"
PEER_PID, PEER_ID = 49081, 53296
BOOT = 5000
REAL_HELPER_CGROUP = (r"0::/system.slice/system-polkit\x2dagent\x2dhelper.slice/"
                      r"polkit-agent-helper@29-13543-302571_8679118-1000.service")


class Gate(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.flags = Path(self.tmp.name) / "flags"
        self.flags.mkdir()
        self.cgroup = Path(self.tmp.name) / "cgroup"
        self.uptime = Path(self.tmp.name) / "uptime"
        self.uptime.write_text(f"{BOOT}.73 9876.12\n")
        self.uid = os.getuid()
        self.script = self.rooted(GATE.read_text(), self.uid)
        self.user = pwd.getpwuid(self.uid).pw_name
        self.in_helper()

    def rooted(self, script: str, owner: int) -> str:
        for real, fake in (("flags=/run/mars-fingerprint", f"flags={self.flags}"),
                           ("flag_owner=0", f"flag_owner={owner}"),
                           ("own_cgroup=/proc/self/cgroup", f"own_cgroup={self.cgroup}"),
                           ("uptime=/proc/uptime", f"uptime={self.uptime}")):
            self.assertEqual(script.count(f"{real}\n"), 1)
            script = script.replace(f"{real}\n", f"{fake}\n")
        return script

    def in_helper(self, pid=PEER_PID, pidfd_id=PEER_ID, uid=None) -> None:
        uid = self.uid if uid is None else uid
        self.cgroup.write_text(f"{HELPER_CGROUP}80-8288-{pid}_{pidfd_id}-{uid}.service\n")

    def gate(self, *args, user=None, path="/usr/bin", script=None):
        env = {"PATH": path, "PAM_USER": self.user if user is None else user}
        return subprocess.run(["/bin/sh", "-c", script or self.script, "fingerprint-gate", *args],
                              capture_output=True, timeout=10, env=env)

    def flag(self, age: int, uid=None, bound=None) -> Path:
        flag = self.flags / f"touch-offered-{self.uid if uid is None else uid}"
        flag.write_text(f"{PEER_PID} {PEER_ID} {BOOT - age}\n" if bound is None else bound)
        return flag

    def offered(self, **kwargs):
        said = self.gate("offered", **kwargs)
        return said.returncode, said.stdout

    def test_a_fresh_flag_bound_to_this_helper_s_agent_is_taken_once_and_announces(self):
        for age in (0, 1, 7):
            with self.subTest(age=age):
                self.flag(age)
                self.assertEqual(self.offered(), (0, b"mars-fingerprint\n"))
                self.assertEqual(os.listdir(self.flags), [])
                self.assertEqual(self.offered(), (1, b""))

    def test_a_stale_absent_or_future_flag_doesnt_and_stays(self):
        self.assertEqual(self.offered(), (1, b""))
        for age in (10, 12, 50, BOOT, -1, -3600):
            with self.subTest(age=age):
                flag = self.flag(age)
                self.assertEqual(self.offered(), (1, b""))
                self.assertTrue(flag.exists())

    def test_age_is_the_boot_clock_s_never_the_wall_clock_s(self):
        flag = self.flag(12)
        now = time.time()
        os.utime(flag, (now, now))
        self.assertEqual(self.offered(), (1, b""))
        flag = self.flag(1)
        os.utime(flag, (now - 3600, now - 3600))
        self.assertEqual(self.offered(), (0, b"mars-fingerprint\n"))
        flag = self.flag(1)
        os.utime(flag, (now + 3600, now + 3600))
        self.assertEqual(self.offered(), (0, b"mars-fingerprint\n"))

    def test_an_unreadable_boot_clock_or_stamp_doesnt(self):
        for uptime in ("", "x 1\n", f"-{BOOT} 1\n", f"{'9' * 19}.00 1\n", None):
            with self.subTest(uptime=uptime):
                if uptime is None:
                    self.uptime.unlink()
                else:
                    self.uptime.write_text(uptime)
                self.flag(1)
                self.assertEqual(self.offered(), (1, b""))
        self.uptime.write_text(f"{BOOT}\n")
        self.flag(1)
        self.assertEqual(self.offered(), (0, b"mars-fingerprint\n"))
        for stamp in ("", "x", f"0{BOOT - 1}", f"{BOOT - 1}.0", f"-{BOOT}", "9" * 19,
                      f"{BOOT - 1} {BOOT - 1}", f"+{BOOT - 1}"):
            with self.subTest(stamp=stamp):
                flag = self.flag(0, bound=f"{PEER_PID} {PEER_ID} {stamp}\n")
                self.assertEqual(self.offered(), (1, b""))
                self.assertTrue(flag.exists())

    def test_a_flag_bound_to_another_process_doesnt_and_stays(self):
        for bound in (f"{PEER_PID + 1} {PEER_ID} {BOOT}\n", f"{PEER_PID} {PEER_ID + 1} {BOOT}\n",
                      f"{PEER_PID} {BOOT}\n", f"{PEER_ID} {PEER_PID} {BOOT}\n", "", "\n",
                      f"{PEER_PID} {PEER_ID}\n", f"{PEER_PID} {PEER_ID} {BOOT} x\n",
                      f" {PEER_PID} {PEER_ID} {BOOT}\n", f"{PEER_PID}  {PEER_ID} {BOOT}\n",
                      f"{PEER_PID} {PEER_ID}  {BOOT}\n"):
            with self.subTest(bound=bound):
                flag = self.flag(1, bound=bound)
                self.assertEqual(self.offered(), (1, b""))
                self.assertEqual(flag.read_text(), bound)

    def test_a_helper_started_for_another_process_or_user_doesnt(self):
        for peer in ({"pid": PEER_PID + 1}, {"pidfd_id": PEER_ID + 1}, {"uid": self.uid + 1},
                     {"uid": 0}):
            with self.subTest(peer=peer):
                self.flag(1)
                self.in_helper(**peer)
                self.assertEqual(self.offered(), (1, b""))
                self.assertEqual(os.listdir(self.flags), [f"touch-offered-{self.uid}"])

    def test_an_unparsable_cgroup_doesnt(self):
        unit = f"{HELPER_CGROUP}80-8288-{PEER_PID}_{PEER_ID}-{self.uid}.service"
        for text in (f"{HELPER_CGROUP}80-8288-{PEER_PID}-{self.uid}.service",
                     f"{HELPER_CGROUP}8288-{PEER_PID}_{PEER_ID}-{self.uid}.service",
                     f"{HELPER_CGROUP}x-80-8288-{PEER_PID}_{PEER_ID}-{self.uid}.service",
                     f"{HELPER_CGROUP}80-8288-{PEER_PID}_{PEER_ID}_1-{self.uid}.service",
                     f"{HELPER_CGROUP}80-8288-{PEER_PID}_{PEER_ID}-{self.uid}x.service",
                     f"{HELPER_CGROUP}80-8288-{PEER_PID}_{PEER_ID}-{self.uid}.scope",
                     f"{HELPER_CGROUP}80-8288--{PEER_PID}_{PEER_ID}-{self.uid}.service",
                     f"{HELPER_CGROUP}80-8288-{PEER_PID}_{PEER_ID}-.service",
                     f"{HELPER_CGROUP}80-8288-{PEER_PID}_{PEER_ID}-{self.uid}-.service",
                     f"{HELPER_CGROUP}80-8288-{PEER_PID}_{PEER_ID}-{self.uid}_.service",
                     f"{HELPER_CGROUP}80-8288-{PEER_PID}__{PEER_ID}-{self.uid}.service",
                     f"{HELPER_CGROUP}-{PEER_PID}_{PEER_ID}-{self.uid}.service",
                     f"{HELPER_CGROUP}80-8288-{PEER_PID}_{PEER_ID}-{'9' * 21}.service",
                     unit.replace("polkit-agent-helper@", "mars-fingerprint@"),
                     unit.replace("system.slice/system-polkit\\x2dagent\\x2dhelper.slice/",
                                  "user.slice/"),
                     unit.replace("0::", "1::"), unit.replace("0::/", "0::/x/"),
                     f"{unit}/sub", f"{unit}\n0::/x", f"x\n{unit}", "", "0::/"):
            with self.subTest(text=text):
                self.flag(1)
                self.cgroup.write_text(text)
                self.assertEqual(self.offered(), (1, b""))
                self.assertEqual(os.listdir(self.flags), [f"touch-offered-{self.uid}"])
        self.cgroup.unlink()
        self.assertEqual(self.offered(), (1, b""))

    def test_a_name_systemd_262_gave_a_helper_unit_is_read(self):
        if self.uid != 1000:
            self.skipTest("the recorded unit name is uid 1000's")
        self.cgroup.write_text(f"{REAL_HELPER_CGROUP}\n")
        self.flag(1, bound=f"302571 8679118 {BOOT - 1}\n")
        self.assertEqual(self.offered(), (0, b"mars-fingerprint\n"))
        self.flag(1)
        self.assertEqual(self.offered(), (1, b""))

    def test_a_flag_not_root_s_doesnt(self):
        self.flag(1)
        said = self.gate("offered", script=self.rooted(GATE.read_text(), self.uid + 1))
        self.assertEqual((said.returncode, said.stdout), (1, b""))

    def test_a_flag_that_cant_be_removed_doesnt(self):
        self.flag(1)
        self.flags.chmod(0o500)
        self.addCleanup(self.flags.chmod, 0o700)
        self.assertEqual(self.offered(), (1, b""))

    def test_a_link_as_the_flag_doesnt_and_its_target_stays(self):
        fresh = Path(self.tmp.name) / "fresh"
        fresh.write_text(f"{PEER_PID} {PEER_ID} {BOOT}\n")
        (self.flags / f"touch-offered-{self.uid}").symlink_to(fresh)
        self.assertEqual(self.offered(), (1, b""))
        self.assertTrue(fresh.exists())

    def test_a_folder_as_the_flag_doesnt(self):
        (self.flags / f"touch-offered-{self.uid}").mkdir()
        self.assertEqual(self.offered(), (1, b""))

    def test_another_user_s_flag_doesnt_and_stays(self):
        self.flag(1, uid=self.uid + 1)
        self.assertEqual(self.offered(), (1, b""))
        self.assertEqual(os.listdir(self.flags), [f"touch-offered-{self.uid + 1}"])

    def test_hostile_pam_users_never_pass(self):
        self.flag(1)
        self.flag(1, uid=0)
        for user in ("", "../x", f"{self.user}\n", f"{self.user};id", "$(id -un)", "`id -un`",
                     f"-{self.user}", "a" * 33, self.user.upper(), f"{self.user} root",
                     f"{self.uid}", "*", "-u"):
            with self.subTest(user=user):
                self.assertEqual(self.offered(user=user), (1, b""))
        self.assertEqual(sorted(os.listdir(self.flags)),
                         sorted([f"touch-offered-{self.uid}", "touch-offered-0"]))

    def test_the_path_is_fixed(self):
        fakes = Path(self.tmp.name) / "bin"
        fakes.mkdir()
        for name, out in (("id", "4242"), ("stat", "9999999999"), ("date", "9999999999"),
                          ("unlink", ""), ("cat", f"{HELPER_CGROUP}1-1-1_1-4242.service"),
                          ("head", "1 1")):
            (fakes / name).write_text(f"#!/bin/sh\necho '{out}'\n")
            (fakes / name).chmod(0o755)
        self.flag(1, uid=4242)
        self.assertEqual(self.offered(user="nosuchuserhere", path=str(fakes)), (1, b""))

    def test_other_verbs_and_extra_arguments_fail_and_leave_the_flag(self):
        self.flag(1)
        for args in ((), ("",), ("offered", "x"), ("Offered",), ("password-chosen",),
                     ("announce",), ("lid-shut",), ("check",)):
            with self.subTest(args=args):
                said = self.gate(*args)
                self.assertEqual((said.returncode, said.stdout), (1, b""))
        self.assertEqual(os.listdir(self.flags), [f"touch-offered-{self.uid}"])


if __name__ == "__main__":
    unittest.main()
