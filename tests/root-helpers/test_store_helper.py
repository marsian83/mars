import contextlib
import fcntl
import io
import ipaddress
import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from pathlib import Path

import support
from fakes_store_vpn import Completed, FakeProc, FakeSubprocess, Lines, Proxy, TempRoot, os_proxy

class StoreRig:
    def __init__(self, outputs=None, popen=None):
        self.root = TempRoot()
        base = self.root.path
        self.cache = base / "cache"
        self.cache.mkdir()
        self.helper = helper = support.load("store-helper")
        helper.RUN = base / "run"
        helper.JOB_LOCK = helper.RUN / "job.lock"
        helper.PACMAN_PID = helper.RUN / "pacman.pid"
        helper.CHANGING = helper.RUN / "changing"
        helper.REPLACING = helper.RUN / "replacing"
        helper.ALONE = helper.RUN / "without"
        helper.STATE = base / "state"
        helper.JOB = helper.STATE / "job"
        helper.REMOVED = helper.STATE / "removed"
        helper.BUILT = helper.STATE / "built"
        helper.LOCAL_DB = base / "local"
        helper.HOOKS = (base / "packaged.hook", base / "checkout.hook")
        helper.CONFLICT_HOOKS = (base / "packaged-conflicts.hook", base / "checkout-conflicts.hook")
        helper.DB_LOCK = base / "db.lck"
        helper.UNDO = base / "mars-undo"
        helper.CUT_OFF = base / "cut-off"
        helper.HELD = base / "held"
        helper.RETRY_AFTER = (0, 0)
        outputs = dict(outputs or {})
        outputs.setdefault(("pacman-conf", "CacheDir"), f"{self.cache}\n")
        self.sub = FakeSubprocess(outputs, popen)
        helper.subprocess = self.sub
        self.said = []
        self.execs = []
        self.kills = []
        self.euid = 0
        self.handlers = {}
        self.sessions = 0
        helper.os = os_proxy(geteuid=lambda: self.euid, write=self.write, execv=self.execv,
                             killpg=self.killpg, setsid=self.setsid)
        helper.signal = Proxy(signal, signal=self.handlers.__setitem__)
        helper.sys = Proxy(helper.sys, stdin=io.StringIO(""), stderr=io.StringIO())

    def write(self, fd, data):
        if fd == 1:
            self.said.append(json.loads(data))
            return len(data)
        return os.write(fd, data)

    def execv(self, path, argv):
        self.execs.append((path, list(argv)))

    def killpg(self, pid, sig):
        self.kills.append((pid, sig))

    def setsid(self):
        self.sessions += 1

    def pacman_calls(self):
        return self.sub.popens

    def close(self):
        self.root.close()


class PacmanHook:
    def __init__(self, rig, pacman_pid):
        self.hook = support.load("store-lock-check")
        self.hook.JOB_LOCK = str(rig.helper.JOB_LOCK)
        self.hook.PACMAN_PID = str(rig.helper.PACMAN_PID)
        self.hook.CHANGING = str(rig.helper.CHANGING)
        self.hook.REPLACING = str(rig.helper.REPLACING)
        self.writing = threading.Event()
        self.go_on = threading.Event()
        self.hook.os = os_proxy(getppid=lambda: pacman_pid, pwrite=self.pwrite)
        self.hook.parent_of = no_parent
        rig.helper.RUN.mkdir(exist_ok=True)
        rig.helper.PACMAN_PID.write_text(f"{pacman_pid}\n")
        self.result = None

    def pwrite(self, fd, data, offset):
        self.writing.set()
        self.go_on.wait(5)
        return os.pwrite(fd, data, offset)

    def run(self):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = self.hook.main()
        self.result = (code, out.getvalue())


def no_parent(pid):
    raise OSError(f"no /proc/{pid}")


def job(rig, verb, args):
    return rig.helper.run_job(rig.helper.parse([verb, *args]))


class StoreCase(unittest.TestCase):
    def rig(self, **kwargs) -> StoreRig:
        rig = StoreRig(**kwargs)
        self.addCleanup(rig.close)
        return rig


BAD_NAMES = ["-alice", "--", "-", "", "Alice", "alice bob", "alice\nbob", "alice\0", "alice/bob",
             "../alice", "/alice", "ålice", "alice;bob", "alice*", "a" * 129, "--root=/tmp",
             "-Syu", "alice\t", " alice", "alice\n", "bob\r", "aLICE", "alicE", "lib32-Glibc", "bobÉ"]
GOOD_NAMES = ["alice", "lib32-glibc", "gtk+", "a@b", "python3.12", "a" * 128, "0ad", "_bob", ".charlie"]


class ParseArguments(StoreCase):
    def test_install_remove_update_accept_package_names(self):
        helper = self.rig().helper
        for verb in ("install", "remove", "update"):
            for name in GOOD_NAMES:
                self.assertEqual(helper.parse([verb, name]), (verb, [name], [], [], False, False, [], []), (verb, name))

    def test_every_verb_refuses_each_bad_name(self):
        helper = self.rig().helper
        for verb in ("install", "remove", "update"):
            for name in BAD_NAMES:
                self.assertIsNone(helper.parse([verb, name]), (verb, name))
                self.assertIsNone(helper.parse([verb, "alice", name]), (verb, name))

    def test_unknown_verbs_are_refused(self):
        helper = self.rig().helper
        for args in ([], [""], ["Install", "alice"], ["INSTALL", "alice"], ["--help"], ["sync", "alice"],
                     ["upgrade"], ["-S", "alice"], ["install ", "alice"], ["query", "alice"],
                     ["remove-all"], ["installs", "alice"]):
            self.assertIsNone(helper.parse(args), args)

    def test_install_and_remove_need_a_name(self):
        helper = self.rig().helper
        self.assertIsNone(helper.parse(["install"]))
        self.assertIsNone(helper.parse(["remove"]))

    def test_update_and_repair_take_no_name(self):
        helper = self.rig().helper
        self.assertEqual(helper.parse(["update"]), ("update", [], [], [], False, False, [], []))
        self.assertEqual(helper.parse(["repair"]), ("repair", [], [], [], False, False, [], []))

    def test_repair_refuses_any_name(self):
        helper = self.rig().helper
        self.assertIsNone(helper.parse(["repair", "alice"]))
        self.assertIsNone(helper.parse(["repair", "-alice"]))

    def test_update_anyway_names_the_packages_whose_hold_ends(self):
        helper = self.rig().helper
        self.assertEqual(helper.parse(["update", "--anyway", "alice", "bob"]),
                         ("update", ["alice", "bob"], [], [], False, True, [], []))
        for name in GOOD_NAMES:
            self.assertEqual(helper.parse(["update", "--anyway", name]).names, [name], name)

    def test_update_anyway_refuses_no_name_bad_names_and_the_flag_anywhere_else(self):
        helper = self.rig().helper
        for args in (["update", "--anyway"], ["update", "alice", "--anyway"], ["update", "--anyway", "--anyway"],
                     ["update", "--anyway", "--", "alice"], ["update", "--anyway=alice"], ["update", "--Anyway", "alice"],
                     ["install", "--anyway", "alice"], ["remove", "--anyway", "alice"], ["repair", "--anyway"],
                     ["update", "--anyway", "alice", "--anyway", "bob"]):
            self.assertIsNone(helper.parse(args), args)
        for name in BAD_NAMES:
            self.assertIsNone(helper.parse(["update", "--anyway", name]), name)
            self.assertIsNone(helper.parse(["update", "--anyway", "alice", name]), name)

    def test_at_most_500_names(self):
        helper = self.rig().helper
        names = [f"pkg{i}" for i in range(500)]
        self.assertEqual(helper.parse(["install", *names]), ("install", names, [], [], False, False, [], []))
        self.assertIsNone(helper.parse(["install", *names, "pkg500"]))


class Main(StoreCase):
    def test_files_it_writes_are_world_readable_whatever_umask_it_inherits(self):
        rig = self.rig()
        rig.helper.in_scope = lambda: True
        inherited = os.umask(0o077)
        self.addCleanup(os.umask, inherited)
        self.assertEqual(rig.helper.main(["remove", "alice"]), 0)
        self.assertEqual(rig.helper.REMOVED.stat().st_mode & 0o777, 0o644)
        self.assertEqual(rig.helper.STATE.stat().st_mode & 0o777, 0o755)
        self.assertEqual(rig.helper.RUN.stat().st_mode & 0o777, 0o755)
        self.assertEqual(rig.helper.JOB_LOCK.stat().st_mode & 0o777, 0o600)

    def test_refuses_when_not_root(self):
        rig = self.rig()
        rig.euid = 1000
        rig.helper.in_scope = lambda: False
        self.assertEqual(rig.helper.main(["install", "alice"]), 2)
        self.assertEqual(rig.execs, [])
        self.assertEqual(rig.said, [])

    def test_bad_arguments_exit_2_before_acting(self):
        rig = self.rig()
        rig.helper.in_scope = lambda: True
        ran = []
        rig.helper.run_job = lambda call: ran.append(call) or 0
        for args in (["install", "-alice"], ["bogus"], [], ["repair", "alice"], ["remove", "a/b"]):
            self.assertEqual(rig.helper.main(args), 2, args)
        self.assertEqual(ran, [])
        self.assertEqual(rig.execs, [])
        self.assertEqual(rig.said, [])

    def test_outside_the_scope_execs_exactly_the_scoped_inhibited_self(self):
        rig = self.rig()
        rig.helper.in_scope = lambda: False
        rig.helper.main(["install", "alice", "bob"])
        pid = os.getpid()
        self.assertEqual(rig.execs, [("/usr/bin/systemd-run", [
            "systemd-run", "--scope", f"--unit=mars-store-job-{pid}", "--collect", "--quiet",
            "--description=Store: installing apps", "--",
            "/usr/bin/systemd-inhibit", "--what=sleep:shutdown", "--mode=block", "--who=Store",
            "--why=Installing apps", "--", "/usr/bin/python3", "-I", "/usr/lib/mars/root/store-helper",
            "install", "alice", "bob"])])
        self.assertEqual(rig.said, [{"started": True}])

    def test_inside_the_scope_runs_the_job_with_the_parsed_names(self):
        rig = self.rig()
        rig.helper.in_scope = lambda: True
        ran = []
        rig.helper.run_job = lambda call: ran.append(call) or 0
        self.assertEqual(rig.helper.main(["remove", "alice", "bob"]), 0)
        self.assertEqual(ran, [("remove", ["alice", "bob"], [], [], False, False, [], [])])
        self.assertEqual(rig.execs, [])

    def test_environment_is_cleared_to_path_and_locale(self):
        rig = self.rig()
        rig.helper.os.environ.update(LD_PRELOAD="/tmp/evil.so", PYTHONPATH="/tmp", PATH="/tmp:/usr/bin")
        rig.helper.in_scope = lambda: False
        rig.helper.main(["update"])
        self.assertEqual(rig.helper.os.environ, {"PATH": "/usr/bin", "LC_ALL": "C"})


SHIELDED = (signal.SIGINT, signal.SIGTERM, signal.SIGHUP, signal.SIGQUIT)
SHIELD_CHECK = """
import json, os, subprocess, sys
sys.path.insert(0, sys.argv[1])
import support
helper = support.load("store-helper")
def ignored():
    status = subprocess.run(["cat", "/proc/self/status"], capture_output=True, text=True).stdout
    return int(next(l for l in status.splitlines() if l.startswith("SigIgn:")).split()[1], 16)
helper.ignore_terminal()
before = ignored()
helper.leave_terminal()
for number in helper.TERMINAL_SIGNALS:
    os.kill(os.getpid(), number)
print(json.dumps([before, ignored(), os.getsid(0) == os.getpid()]))
"""


class TerminalSignals(StoreCase):
    def test_what_starts_the_job_ignores_them_in_the_terminals_session(self):
        rig = self.rig()
        rig.helper.in_scope = lambda: False
        rig.helper.main(["update"])
        self.assertEqual(rig.handlers, dict.fromkeys(SHIELDED, signal.SIG_IGN))
        self.assertEqual(rig.sessions, 0)

    def test_the_job_of_every_verb_takes_them_with_handlers_that_do_nothing_in_a_session_of_its_own(self):
        for args in (["update"], ["install", "alice"], ["update-built", build_arg("bob", TOOL, "bob")]):
            rig = self.rig()
            rig.helper.in_scope = lambda: True
            ready = []
            rig.helper.run_job = lambda call: ready.append((set(rig.handlers), rig.sessions)) or 0
            rig.helper.main(args)
            self.assertEqual(ready, [(set(SHIELDED), 1)], args)
            for handler in rig.handlers.values():
                self.assertNotIn(handler, (signal.SIG_IGN, signal.SIG_DFL))
                self.assertIsNone(handler(signal.SIGINT, None))

    def test_real_signals_leave_the_job_running_and_its_programs_open_to_them(self):
        ran = subprocess.run([sys.executable, "-I", "-B", "-c", SHIELD_CHECK, str(Path(__file__).parent)],
                             capture_output=True, text=True, timeout=30,
                             env={**os.environ, "MARS_HELPERS_DIR": str(support.HELPERS)})
        self.assertEqual((ran.returncode, ran.stderr), (0, ""))
        before, after, own_session = json.loads(ran.stdout)
        mask = sum(1 << (number - 1) for number in SHIELDED)
        self.assertEqual((before & mask, after & mask, own_session), (mask, 0, True))


class Scope(StoreCase):
    def in_scope_with(self, cgroup: str) -> bool:
        rig = self.rig()
        path = rig.root.path / "cgroup"
        path.write_text(cgroup)
        real = rig.helper.Path
        rig.helper.Path = lambda p: path if p == "/proc/self/cgroup" else real(p)
        return rig.helper.in_scope()

    def test_the_system_scope_systemd_run_makes_counts(self):
        self.assertTrue(self.in_scope_with("0::/system.slice/mars-store-job-4242.scope\n"))

    def test_other_scopes_do_not_count(self):
        for cgroup in ("0::/system.slice/mars-store-job.scope\n",
                       "0::/system.slice/mars-store-job-abc.scope\n",
                       "0::/system.slice/mars-store-job-1.scope/child\n",
                       "0::/user.slice/user-1000.slice/session-2.scope\n",
                       "0::/system.slice/other-mars-store-job-1.scopex\n",
                       "0::/system.slice/mars-store-job-.scope\n",
                       "0::/system.slice/mars-store-job-1xscope\n",
                       "0::/systemxslice/mars-store-job-1.scope\n",
                       "0::/system.slice/mars-store-job-1.scope.d\n",
                       "1:name=systemd:0::/system.slice/mars-store-job-1.scope\n",
                       "0::/system.slice/mars-store-job-1.scope-\n"):
            self.assertFalse(self.in_scope_with(cgroup), cgroup)

    def test_the_unified_line_counts_among_legacy_lines(self):
        self.assertTrue(self.in_scope_with("1:name=systemd:/user.slice\n0::/system.slice/mars-store-job-17.scope\n"))

    def test_a_user_made_scope_of_the_same_name_does_not_count(self):
        self.assertFalse(self.in_scope_with(
            "0::/user.slice/user-1000.slice/user@1000.service/app.slice/mars-store-job-7.scope\n"))


class JobLock(StoreCase):
    def test_a_held_job_lock_refuses_a_second_job_before_any_pacman(self):
        rig = self.rig()
        rig.helper.RUN.mkdir()
        fd = os.open(rig.helper.JOB_LOCK, os.O_RDWR | os.O_CREAT, 0o600)
        self.addCleanup(os.close, fd)
        fcntl.flock(fd, fcntl.LOCK_EX)
        self.assertEqual(job(rig, "install", ["alice"]), 1)
        self.assertEqual(rig.said[-1]["failed"]["code"], "busy")
        self.assertTrue(rig.said[-1]["failed"]["unchanged"])
        self.assertEqual(rig.pacman_calls(), [])
        self.assertEqual(rig.sub.runs, [])
        self.assertFalse(rig.helper.JOB.exists())

    def test_the_job_lock_is_created_for_root_alone(self):
        rig = self.rig()
        job(rig, "remove", ["alice"])
        self.assertEqual(rig.helper.JOB_LOCK.stat().st_mode & 0o777, 0o600)

    def test_a_symlinked_job_lock_is_not_followed(self):
        rig = self.rig()
        rig.helper.RUN.mkdir()
        target = rig.root.path / "elsewhere"
        target.write_text("keep\n")
        target.chmod(0o644)
        rig.helper.JOB_LOCK.symlink_to(target)
        with self.assertRaises(OSError):
            job(rig, "install", ["alice"])
        self.assertEqual(target.read_text(), "keep\n")
        self.assertEqual(target.stat().st_mode & 0o777, 0o644)
        self.assertEqual(rig.pacman_calls(), [])


class Jobs(StoreCase):
    def test_install_downloads_then_installs_exactly_the_names(self):
        rig = self.rig()
        self.assertEqual(job(rig, "install", ["alice", "bob"]), 0)
        self.assertEqual(rig.pacman_calls(), [
            ["pacman", "-Sy", "--noconfirm"],
            ["pacman", "-Sw", "--needed", "--noconfirm", "--", "alice", "bob"],
            ["pacman", "-S", "--needed", "--noconfirm", "--", "alice", "bob"]])
        self.assertEqual(rig.sub.runs, [
            ["pacman-conf", "CacheDir"],
            ["pacman", "-Qq"],
            ["systemctl", "stop", "--quiet", "mars-store-lists.service"],
            ["pacman", "-Qq"]])
        self.assertEqual(rig.said[-1], {"done": {"unchanged": True}})
        self.assertFalse(rig.helper.JOB.exists())
        self.assertFalse(rig.helper.PACMAN_PID.exists())

    def test_pacman_runs_in_its_own_group_with_no_stdin(self):
        rig = self.rig()
        job(rig, "install", ["alice"])
        for proc in rig.sub.procs:
            self.assertEqual(proc.kwargs["process_group"], 0)
            self.assertEqual(proc.kwargs["stdin"], rig.sub.DEVNULL)

    def test_remove_removes_with_unneeded_dependencies_and_notes_it(self):
        rig = self.rig()
        self.assertEqual(job(rig, "remove", ["bob", "alice"]), 0)
        self.assertEqual(rig.pacman_calls(), [["pacman", "-Rs", "--noconfirm", "--", "bob", "alice"]])
        self.assertEqual(rig.helper.REMOVED.read_text(), "alice\nbob\n")

    def test_remove_never_takes_mars_or_what_starts_the_machine(self):
        for names in (["mars"], ["linux-zen"], ["alice", "mars"], ["base", "alice", "sbctl"]):
            with self.subTest(names=names):
                rig = self.rig()
                self.assertEqual(job(rig, "remove", names), 1)
                self.assertEqual(rig.pacman_calls(), [])
                self.assertFalse(rig.helper.REMOVED.exists())
                self.assertFalse(rig.helper.JOB.exists())
                failed = rig.said[-1]["failed"]
                self.assertTrue(failed["unchanged"])
                self.assertIn("Mars needs", failed["msg"])

    def test_update_with_no_names_upgrades_everything(self):
        rig = self.rig()
        self.assertEqual(job(rig, "update", []), 0)
        self.assertEqual(rig.pacman_calls(), [
            ["pacman", "-Sy", "--noconfirm"],
            ["pacman", "-Swu", "--noconfirm"],
            ["pacman", "-Su", "--needed", "--noconfirm"]])

    def test_update_with_names_puts_them_after_double_dash(self):
        rig = self.rig(outputs={("pacman", "-Qu", "archlinux-keyring"): "archlinux-keyring 1 -> 2\n"})
        self.assertEqual(job(rig, "update", ["alice"]), 0)
        self.assertEqual(rig.pacman_calls(), [
            ["pacman", "-Sy", "--noconfirm"],
            ["pacman", "-Sw", "--needed", "--noconfirm", "--", "archlinux-keyring"],
            ["pacman", "-S", "--needed", "--noconfirm", "--", "archlinux-keyring"],
            ["pacman", "-Swu", "--noconfirm", "--", "alice"],
            ["pacman", "-Su", "--needed", "--noconfirm", "--", "alice"]])

    def test_mars_repo_packages_come_first_in_their_own_transaction_then_a_forced_sync(self):
        query = ("pacman", "-Qq", "mars-keyring", "mars-mirrorlist", "mars-snapshot")
        repos = ("pacman", "-S", "--needed", "--noconfirm", "--", "mars-keyring", "mars-snapshot")
        changing = (["mars-store: changing", "(1/1) upgrading mars-snapshot"], 0)
        rig = self.rig(outputs={query: "mars-keyring\nmars-snapshot\n"}, popen={repos: changing})
        self.assertEqual(job(rig, "update", ["alice"]), 0)
        self.assertEqual(rig.pacman_calls(), [
            ["pacman", "-Sy", "--noconfirm"],
            list(repos),
            ["pacman", "-Syy", "--noconfirm"],
            ["pacman", "-Swu", "--noconfirm", "--", "alice"],
            ["pacman", "-Su", "--needed", "--noconfirm", "--", "alice"]])
        self.assertIn({"changing": True}, rig.said)

    def test_only_mars_repo_package_names_reach_pacman(self):
        query = ("pacman", "-Qq", "mars-keyring", "mars-mirrorlist", "mars-snapshot")
        rig = self.rig(outputs={query: "mars-snapshot\n--root=/tmp\nalice\n"})
        self.assertEqual(job(rig, "update", []), 0)
        self.assertEqual(rig.pacman_calls()[1],
                         ["pacman", "-S", "--needed", "--noconfirm", "--", "mars-snapshot"])

    def test_a_held_repo_package_stays_out_of_the_first_transaction(self):
        query = ("pacman", "-Qq", "mars-keyring", "mars-mirrorlist", "mars-snapshot")
        rig = self.rig(outputs={query: "mars-keyring\nmars-snapshot\n",
                                ("pacman-conf", "IgnorePkg"): "mars-snapshot\nalice\n"})
        self.assertEqual(job(rig, "update", []), 0)
        self.assertEqual(rig.pacman_calls()[1],
                         ["pacman", "-S", "--needed", "--noconfirm", "--", "mars-keyring"])

    def test_with_every_repo_package_held_the_sync_is_still_forced(self):
        query = ("pacman", "-Qq", "mars-keyring", "mars-mirrorlist", "mars-snapshot")
        rig = self.rig(outputs={query: "mars-snapshot\n",
                                ("pacman-conf", "IgnorePkg"): "mars-snapshot\n"})
        self.assertEqual(job(rig, "update", []), 0)
        self.assertEqual(rig.pacman_calls()[:2],
                         [["pacman", "-Sy", "--noconfirm"], ["pacman", "-Syy", "--noconfirm"]])

    def test_a_failed_repo_transaction_stops_before_the_upgrade(self):
        query = ("pacman", "-Qq", "mars-keyring", "mars-mirrorlist", "mars-snapshot")
        repos = ("pacman", "-S", "--needed", "--noconfirm", "--", "mars-snapshot")
        rig = self.rig(outputs={query: "mars-snapshot\n"},
                       popen={repos: (["error: failed retrieving file"], 1)})
        self.assertEqual(job(rig, "update", []), 1)
        self.assertEqual(rig.pacman_calls(), [["pacman", "-Sy", "--noconfirm"], list(repos)])
        self.assertEqual(rig.said[-1]["failed"]["code"], "download_failed")

    def test_a_packaged_system_gets_the_hardware_fixes_the_plan_names_after_the_upgrade(self):
        plan = ("install mars-hw-alice\ninstall broadcom-wl-dkms\nremove mars-hw-bob\n"
                "install --root=/tmp\nremove alice\ninstall mars-hw-../x\nadd mars-hw-charlie\n")
        hw = "/usr/lib/mars/root/hw"
        rig = self.rig(outputs={("pacman", "-Qq"): "mars-system\nalice\n", (hw, "plan"): plan})
        self.assertEqual(job(rig, "update", []), 0)
        self.assertEqual(rig.pacman_calls()[-2:], [
            ["pacman", "-S", "--needed", "--noconfirm", "--", "mars-hw-alice"],
            ["pacman", "-Rs", "--noconfirm", "--", "mars-hw-bob"]])
        self.assertIn([hw, "plan"], rig.sub.runs)

    def test_a_checkout_runs_no_hardware_plan(self):
        rig = self.rig(outputs={("/usr/lib/mars/root/hw", "plan"): "install mars-hw-alice\n"})
        self.assertEqual(job(rig, "update", []), 0)
        self.assertNotIn(["/usr/lib/mars/root/hw", "plan"], rig.sub.runs)
        self.assertEqual(rig.pacman_calls()[-1], ["pacman", "-Su", "--needed", "--noconfirm"])

    def test_a_hardware_fix_that_fails_leaves_the_update_done_and_the_next_fix_installs(self):
        fix = ("pacman", "-S", "--needed", "--noconfirm", "--", "mars-hw-alice")
        rig = self.rig(outputs={("pacman", "-Qq"): "mars-system\n",
                                ("/usr/lib/mars/root/hw", "plan"): "install mars-hw-alice\ninstall mars-hw-bob\n"},
                       popen={fix: (["error: failed retrieving file"], 1)})
        self.assertEqual(job(rig, "update", []), 0)
        self.assertIn("done", rig.said[-1])
        self.assertEqual(rig.pacman_calls()[-1], ["pacman", "-S", "--needed", "--noconfirm", "--", "mars-hw-bob"])
        self.assertTrue(any("next update" in s.get("log", "") for s in rig.said))

    def test_a_failed_hardware_plan_changes_nothing_more(self):
        rig = self.rig(outputs={("pacman", "-Qq"): "mars-system\n",
                                ("/usr/lib/mars/root/hw", "plan"): Completed("install mars-hw-alice\n", 1,
                                                                              "hw: bad.toml")})
        self.assertEqual(job(rig, "update", []), 0)
        self.assertEqual(rig.pacman_calls()[-1], ["pacman", "-Su", "--needed", "--noconfirm"])

    def test_install_clears_the_name_from_removed(self):
        rig = self.rig()
        rig.helper.STATE.mkdir()
        rig.helper.REMOVED.write_text("alice\nbob\n")
        job(rig, "install", ["alice"])
        self.assertEqual(rig.helper.REMOVED.read_text(), "bob\n")

    def test_removed_list_drops_lines_that_are_not_package_names(self):
        rig = self.rig()
        rig.helper.STATE.mkdir()
        rig.helper.REMOVED.write_text("alice\n-rf\nBob\n../x\ncharlie\n")
        self.assertEqual(rig.helper.read_removed(), {"alice", "charlie"})

    def test_a_symlink_where_state_is_written_is_not_followed(self):
        rig = self.rig()
        rig.helper.STATE.mkdir()
        target = rig.root.path / "passwd"
        target.write_text("root:x:0:0\n")
        (rig.helper.STATE / "removed.new").symlink_to(target)
        rig.helper.REMOVED.symlink_to(target)
        rig.helper.note_removed(["alice"], True)
        self.assertEqual(target.read_text(), "root:x:0:0\n")
        self.assertFalse(rig.helper.REMOVED.is_symlink())
        self.assertEqual(rig.helper.read_removed(), {"alice"})

    def test_a_failed_pacman_before_any_change_says_unchanged(self):
        argv = ("pacman", "-Sw", "--needed", "--noconfirm", "--", "alice")
        rig = self.rig(popen={argv: (["error: failed retrieving file 'alice.pkg.tar.zst'"], 1)})
        self.assertEqual(job(rig, "install", ["alice"]), 1)
        self.assertEqual(rig.said[-1]["failed"]["code"], "download_failed")
        self.assertTrue(rig.said[-1]["failed"]["unchanged"])
        self.assertEqual(rig.pacman_calls()[1:], [list(argv)] * 3)

    def test_a_download_that_was_cut_off_goes_on_and_the_install_follows(self):
        argv = ("pacman", "-Sw", "--needed", "--noconfirm", "--", "alice")
        rig = self.rig(popen={argv: (["error: failed retrieving file 'alice.pkg.tar.zst.sig'"], 1)})
        counted_from = []
        popen = rig.sub.Popen

        def second_try_works(asked, **kwargs):
            if rig.sub.popens.count(list(argv)) == 1:
                rig.sub.popen_script[argv] = ([], 0)
            return popen(asked, **kwargs)

        rig.sub.Popen = second_try_works
        rig.helper.Job.count_downloads = lambda _, stop, before: counted_from.append(before)
        (rig.cache / "bob.pkg.tar.zst").touch()
        self.assertEqual(job(rig, "install", ["alice"]), 0)
        self.assertEqual(rig.pacman_calls()[1:], [list(argv)] * 2 + [
            ["pacman", "-S", "--needed", "--noconfirm", "--", "alice"]])
        self.assertIs(counted_from[1], counted_from[2])

    def test_a_download_cut_off_often_goes_on_while_each_try_brings_something(self):
        argv = ("pacman", "-Sw", "--needed", "--noconfirm", "--", "alice")
        for brings, tries in ((lambda n: "x" * n, 7), (lambda n: "same", 3)):
            with self.subTest(tries=tries):
                rig = self.rig(popen={argv: (["warning: failed to retrieve some files"], 1)})
                popen = rig.sub.Popen

                def bring(asked, **kwargs):
                    if tuple(asked) == argv:
                        n = rig.sub.popens.count(list(argv)) + 1
                        (rig.cache / "alice.pkg.tar.zst.part").write_text(brings(n))
                        if n == 7:
                            rig.sub.popen_script[argv] = ([], 0)
                    return popen(asked, **kwargs)

                rig.sub.Popen = bring
                self.assertEqual(job(rig, "install", ["alice"]), 0 if tries == 7 else 1)
                self.assertEqual(rig.pacman_calls().count(list(argv)), tries)

    def test_a_download_that_fails_for_another_reason_is_not_tried_again(self):
        argv = ("pacman", "-Sw", "--needed", "--noconfirm", "--", "alice")
        for said, code in (("error: not enough free disk space", "no_space"), ("error: target not found: alice", "not_found")):
            with self.subTest(code=code):
                rig = self.rig(popen={argv: ([said], 1)})
                self.assertEqual(job(rig, "install", ["alice"]), 1)
                self.assertEqual(rig.said[-1]["failed"]["code"], code)
                self.assertEqual(rig.pacman_calls()[1:], [list(argv)])

    def test_a_cancel_ends_the_wait_before_the_next_try(self):
        argv = ["pacman", "-Sw", "--needed", "--noconfirm", "--", "alice"]
        rig = self.rig(popen={tuple(argv): (["error: failed retrieving file 'alice.pkg.tar.zst'"], 1)})
        rig.helper.RUN.mkdir(exist_ok=True)
        rig.helper.RETRY_AFTER = (20,)
        running = rig.helper.Job()
        threading.Timer(0.2, running.cancel).start()
        started = time.monotonic()
        with self.assertRaises(rig.helper.Failed) as failed:
            running.download(argv)
        self.assertEqual(failed.exception.code, "canceled")
        self.assertLess(time.monotonic() - started, 10)
        self.assertEqual(rig.pacman_calls(), [argv])

    def test_an_install_whose_sync_fails_stops_there_and_says_why(self):
        sync = ("pacman", "-Sy", "--noconfirm")
        rig = self.rig(popen={sync: (["error: failed to synchronize all databases (download library error)"], 1)})
        self.assertEqual(job(rig, "install", ["alice"]), 1)
        self.assertEqual(rig.pacman_calls(), [list(sync)])
        self.assertEqual(rig.said[-1]["failed"]["code"], "download_failed")
        self.assertIn("connection", rig.said[-1]["failed"]["msg"])

    def test_a_sync_that_fails_for_another_reason_says_that_one(self):
        for said in ("invalid or corrupted database (PGP signature)", "unexpected error"):
            with self.subTest(said=said):
                error = f"failed to synchronize all databases ({said})"
                rig = self.rig(popen={("pacman", "-Sy", "--noconfirm"): ([f"error: {error}"], 1)})
                self.assertEqual(job(rig, "install", ["alice"]), 1)
                self.assertEqual(rig.said[-1]["failed"]["code"], "pacman_failed")
                self.assertIn(error, rig.said[-1]["failed"]["msg"])
                self.assertNotIn("connection", rig.said[-1]["failed"]["msg"])

    def test_the_cause_is_told_not_pacmans_summary_of_it(self):
        argv = ("pacman", "-S", "--needed", "--noconfirm", "--", "alice")
        cause = 'alice: signature from "Bob" is unknown trust'
        summary = "failed to commit transaction (invalid or corrupted package (PGP signature))"
        rig = self.rig(popen={argv: ([f"error: {cause}", f"error: {summary}"], 1)})
        self.assertEqual(job(rig, "install", ["alice"]), 1)
        self.assertIn(cause, rig.said[-1]["failed"]["msg"])
        self.assertNotIn(summary, rig.said[-1]["failed"]["msg"])

    def test_a_package_no_repository_has_is_named_as_that(self):
        argv = ("pacman", "-Sw", "--needed", "--noconfirm", "--", "alice")
        rig = self.rig(popen={argv: (["error: target not found: alice"], 1)})
        self.assertEqual(job(rig, "install", ["alice"]), 1)
        self.assertEqual(rig.said[-1]["failed"]["code"], "not_found")
        self.assertIn("don't have this", rig.said[-1]["failed"]["msg"])

    def test_a_failure_without_words_of_its_own_gives_pacmans_last_error(self):
        argv = ("pacman", "-Sw", "--needed", "--noconfirm", "--", "alice")
        rig = self.rig(popen={argv: (["error: first", "error: the disk is on fire", "a hook's line"], 1)})
        self.assertEqual(job(rig, "install", ["alice"]), 1)
        self.assertEqual(rig.said[-1]["failed"], {
            "code": "pacman_failed", "unchanged": True,
            "msg": "Something went wrong: the disk is on fire. Your system is unchanged."})

    def test_a_symlinked_changing_file_stops_the_transaction_before_pacman_and_is_not_truncated(self):
        rig = self.rig()
        rig.helper.RUN.mkdir()
        target = rig.root.path / "shadow"
        target.write_text("root:secret\n")
        rig.helper.CHANGING.symlink_to(target)
        self.assertEqual(job(rig, "install", ["alice"]), 1)
        self.assertEqual(target.read_text(), "root:secret\n")
        self.assertEqual(rig.pacman_calls(), [
            ["pacman", "-Sy", "--noconfirm"],
            ["pacman", "-Sw", "--needed", "--noconfirm", "--", "alice"]])
        self.assertEqual(rig.said[-1]["failed"]["code"], "pacman_failed")
        self.assertTrue(rig.said[-1]["failed"]["unchanged"])

    def test_the_hook_marker_marks_the_job_as_changing(self):
        argv = ("pacman", "-S", "--needed", "--noconfirm", "--", "alice")
        rig = self.rig(popen={argv: (["mars-store: changing", "(1/1) installing alice"], 1)})
        self.assertEqual(job(rig, "install", ["alice"]), 1)
        self.assertIn({"changing": True}, rig.said)
        self.assertFalse(rig.said[-1]["failed"]["unchanged"])


class UpdateRemoving(StoreCase):
    ASKED = ("pacman", "-Sup", "--needed", "--noconfirm", "--print-format", "%n")
    FOREIGN = ("pacman", "-Qqm")
    BLOCKS = (":: installing libtide (2.0-1) breaks dependency 'libtide.so=1-64' required by oldtide\n"
              ":: installing libtide (2.0-1) breaks dependency 'libtide' required by oldtide\n")
    DOWNLOAD = ["pacman", "-Swu", "--noconfirm", "--dbpath"]
    UPGRADE = ["pacman", "-Su", "--needed", "--noconfirm"]
    REMOVE = ["pacman", "-R", "--noconfirm", "--", "oldtide"]

    def blocked_rig(self, said=BLOCKS, foreign="oldtide\nother\n", popen=None, **outputs):
        rig = self.rig(outputs={self.ASKED: said, self.FOREIGN: foreign,
                                ("pacman", "-Q", "--", "oldtide"): "oldtide 1.0-1\n", **outputs},
                       popen={tuple(argv): end for argv, end in popen or []})
        for name in ("oldtide-1.0-1", "oldtide-extras-1.0-1", "libtide-1.0-1"):
            (rig.helper.LOCAL_DB / name).mkdir(parents=True)
        (rig.helper.LOCAL_DB / "ALPM_DB_VERSION").write_text("9\n")
        rig.helper.SYNC_DB = rig.root.path / "sync"
        rig.sub.outputs.setdefault(("pacman", "-Qq"), "libtide\noldtide\noldtide-extras\n")
        rig.sub.outputs.setdefault(("pacman", "-Qq", "--dbpath", str(rig.helper.ALONE)),
                                   "libtide\noldtide-extras\n")
        self.databases = []
        popen_now = rig.sub.Popen

        def watched(argv, **kwargs):
            if argv[:4] == self.DOWNLOAD:
                alone = Path(argv[4])
                self.databases.append((sorted(p.name for p in (alone / "local").iterdir()),
                                       os.readlink(alone / "sync")))
            return popen_now(argv, **kwargs)
        rig.sub.Popen = watched
        return rig

    def assert_nothing_removed(self, rig):
        self.assertEqual([c for c in rig.pacman_calls() if c[1].startswith("-R")], [])
        self.assertNotIn(self.UPGRADE, rig.pacman_calls())
        self.assertFalse(rig.helper.REMOVED.exists())
        self.assertFalse(rig.helper.JOB.exists())
        self.assertTrue(rig.said[-1]["failed"]["unchanged"])

    def test_needs_a_name_and_takes_no_flag(self):
        helper = self.rig().helper
        self.assertEqual(helper.parse(["update-removing", "alice", "bob"]),
                         ("update-removing", ["alice", "bob"], [], [], False, False, [], []))
        for args in ([], ["--anyway", "alice"], ["alice", "--system-first"], ["alice", "--"], ["--repo", "alice"]):
            self.assertIsNone(helper.parse(["update-removing", *args]), args)
        for name in BAD_NAMES:
            self.assertIsNone(helper.parse(["update-removing", "alice", name]), name)

    def test_everything_is_downloaded_without_the_blocker_before_it_goes_and_the_upgrade_follows(self):
        rig = self.blocked_rig()
        self.assertEqual(job(rig, "update-removing", ["oldtide"]), 0)
        self.assertEqual(rig.pacman_calls(), [
            ["pacman", "-Sy", "--noconfirm"],
            [*self.DOWNLOAD, str(rig.helper.ALONE)],
            self.REMOVE,
            self.UPGRADE])
        self.assertEqual(self.databases, [(["ALPM_DB_VERSION", "libtide-1.0-1", "oldtide-extras-1.0-1"],
                                           str(rig.helper.SYNC_DB))])
        self.assertFalse(rig.helper.ALONE.exists())
        self.assertTrue((rig.helper.LOCAL_DB / "oldtide-1.0-1").is_dir())
        self.assertEqual(rig.helper.REMOVED.read_text(), "oldtide\n")

    def test_what_no_longer_blocks_stays(self):
        rig = self.blocked_rig(said="libtide\n")
        self.assertEqual(job(rig, "update-removing", ["oldtide"]), 0)
        self.assertEqual(rig.pacman_calls(), [["pacman", "-Sy", "--noconfirm"],
                                              ["pacman", "-Swu", "--noconfirm"], self.UPGRADE])
        self.assertFalse(rig.helper.REMOVED.exists())

    def test_only_the_named_packages_that_block_go(self):
        rig = self.blocked_rig()
        self.assertEqual(job(rig, "update-removing", ["oldtide", "other"]), 0)
        self.assertIn(self.REMOVE, rig.pacman_calls())
        self.assertEqual(rig.helper.REMOVED.read_text(), "oldtide\n")

    def test_a_blocker_nobody_agreed_to_remove_stops_before_anything_goes(self):
        also = self.BLOCKS + ":: removing tideold breaks dependency 'tideold' required by other\n"
        rig = self.blocked_rig(said=also)
        self.assertEqual(job(rig, "update-removing", ["oldtide"]), 1)
        self.assert_nothing_removed(rig)
        self.assertIn("other can't go", rig.said[-1]["failed"]["msg"])

    def test_a_blocker_a_repository_has_is_never_removed(self):
        rig = self.blocked_rig(foreign="other\n")
        self.assertEqual(job(rig, "update-removing", ["oldtide"]), 1)
        self.assert_nothing_removed(rig)

    def test_what_mars_needs_is_never_removed_even_where_no_repository_has_it(self):
        said = ":: installing libtide (2.0-1) breaks dependency 'libtide' required by mars\n"
        rig = self.blocked_rig(said=said, foreign="mars\n")
        self.assertEqual(job(rig, "update-removing", ["mars"]), 1)
        self.assert_nothing_removed(rig)

    def test_a_failed_download_removes_nothing(self):
        rig = self.blocked_rig()
        fails = [*self.DOWNLOAD, str(rig.helper.ALONE)]
        rig.sub.popen_script[tuple(fails)] = (["error: failed retrieving file 'libtide' from mirror"], 1)
        self.assertEqual(job(rig, "update-removing", ["oldtide"]), 1)
        self.assert_nothing_removed(rig)
        self.assertEqual(rig.said[-1]["failed"]["code"], "download_failed")
        self.assertFalse(rig.helper.ALONE.exists())

    def test_a_refused_removal_stops_before_the_upgrade(self):
        rig = self.blocked_rig(popen=[(self.REMOVE, (["error: failed to prepare transaction"], 1))])
        self.assertEqual(job(rig, "update-removing", ["oldtide"]), 1)
        self.assertNotIn(self.UPGRADE, rig.pacman_calls())
        self.assertFalse(rig.helper.REMOVED.exists())

    def test_an_upgrade_that_fails_after_the_removal_says_what_is_gone(self):
        rig = self.blocked_rig(popen=[
            (self.REMOVE, (["mars-store: changing"], 0)),
            (self.UPGRADE, (["error: failed to commit transaction (conflicting files)"], 1))])
        self.assertEqual(job(rig, "update-removing", ["oldtide"]), 1)
        failed = rig.said[-1]["failed"]
        self.assertFalse(failed["unchanged"])
        self.assertTrue(failed["msg"].endswith("oldtide was already removed. Choose Update all again to finish."))
        self.assertEqual(rig.helper.REMOVED.read_text(), "oldtide\n")

    NEEDED = {("pacman", "-Rp", "--noconfirm", "--print-format", "%n", "--", "oldtide"):
              ":: removing oldtide breaks dependency 'oldtide' required by tideapp\n",
              ("pacman", "-Rp", "--noconfirm", "--print-format", "%n", "--", "oldtide", "tideapp"):
              "oldtide\ntideapp\n"}

    def test_what_needs_a_blocker_goes_with_it_when_agreed(self):
        rig = self.blocked_rig(foreign="oldtide\ntideapp\n")
        rig.sub.outputs.update(self.NEEDED)
        rig.sub.outputs["pacman", "-Qq"] = "libtide\noldtide\noldtide-extras\ntideapp\n"
        self.assertEqual(job(rig, "update-removing", ["oldtide", "tideapp"]), 0)
        self.assertIn([*self.REMOVE, "tideapp"], rig.pacman_calls())
        self.assertEqual(rig.helper.REMOVED.read_text(), "oldtide\ntideapp\n")

    def test_what_needs_a_blocker_stops_the_job_when_nobody_agreed_or_a_repository_has_it(self):
        for names, foreign in ((["oldtide"], "oldtide\ntideapp\n"), (["oldtide", "tideapp"], "oldtide\n")):
            with self.subTest(names=names):
                rig = self.blocked_rig(foreign=foreign)
                rig.sub.outputs.update(self.NEEDED)
                self.assertEqual(job(rig, "update-removing", names), 1)
                self.assert_nothing_removed(rig)

    def test_a_copy_pacman_does_not_read_whole_removes_nothing(self):
        rig = self.blocked_rig()
        rig.sub.outputs["pacman", "-Qq", "--dbpath", str(rig.helper.ALONE)] = ""
        self.assertEqual(job(rig, "update-removing", ["oldtide"]), 1)
        self.assert_nothing_removed(rig)
        self.assertEqual(self.databases, [])

    def test_a_cancel_once_the_removal_began_is_too_late_and_the_upgrade_follows(self):
        rig = self.blocked_rig(popen=[(self.REMOVE, (["mars-store: changing"], 0))])
        run = rig.helper.Job.run

        def canceled_after_the_removal(this, argv, *args, **kwargs):
            run(this, argv, *args, **kwargs)
            if argv == self.REMOVE:
                this.cancel()
        rig.helper.Job.run = canceled_after_the_removal
        self.assertEqual(job(rig, "update-removing", ["oldtide"]), 0)
        self.assertEqual(rig.pacman_calls()[-1], self.UPGRADE)

    def test_a_plain_update_asks_nothing_and_removes_nothing(self):
        rig = self.blocked_rig()
        self.assertEqual(job(rig, "update", []), 0)
        self.assertNotIn(list(self.ASKED), rig.sub.runs)
        self.assertNotIn(self.REMOVE, rig.pacman_calls())


class Repair(StoreCase):
    def test_a_lock_some_process_holds_open_is_left_alone(self):
        rig = self.rig()
        rig.helper.DB_LOCK.write_text("")
        held = rig.helper.DB_LOCK.open()
        self.addCleanup(held.close)
        self.assertEqual(job(rig, "repair", []), 1)
        self.assertTrue(rig.helper.DB_LOCK.exists())
        self.assertEqual(rig.said[-1]["failed"]["code"], "busy")
        self.assertEqual(rig.pacman_calls(), [])

    def test_reinstalls_only_native_packages_with_valid_names(self):
        rig = self.rig(outputs={
            ("pacman", "-Qqn"): "alice\nbob\n-evil\n",
            ("pacman", "-Qkq"): "alice /usr/bin/alice\n-evil /x\ncharlie /usr/lib/c\nbob /usr/share/b\n"})
        rig.helper.DB_LOCK.write_text("")
        self.assertEqual(job(rig, "repair", []), 0)
        self.assertFalse(rig.helper.DB_LOCK.exists())
        self.assertEqual(rig.pacman_calls(), [
            ["pacman", "-Sy", "--noconfirm"],
            ["pacman", "-Swu", "--noconfirm"],
            ["pacman", "-Su", "--needed", "--noconfirm"],
            ["pacman", "-Sw", "--noconfirm", "--", "alice", "bob"],
            ["pacman", "-S", "--noconfirm", "--", "alice", "bob"]])

    def undo_rig(self, **kwargs):
        rig = self.rig(**kwargs)
        rig.helper.UNDO.write_text("")
        rig.helper.DB_LOCK.write_text("")
        rig.helper.lock_held = lambda _: self.fail("mars-undo looks for the lock's holder itself")
        return rig

    def test_with_mars_undo_its_unlock_takes_the_lock_away_before_the_upgrade(self):
        rig = self.undo_rig()
        self.assertEqual(job(rig, "repair", []), 0)
        self.assertTrue(rig.helper.DB_LOCK.exists())
        self.assertEqual(rig.pacman_calls(), [
            [str(rig.helper.UNDO), "unlock", "--noconfirm"],
            ["pacman", "-Sy", "--noconfirm"],
            ["pacman", "-Swu", "--noconfirm"],
            ["pacman", "-Su", "--needed", "--noconfirm"]])

    def test_with_held_packages_the_holds_that_ended_are_dropped_after_the_sync(self):
        rig = self.undo_rig()
        rig.helper.DB_LOCK.unlink()
        rig.helper.HELD.write_text("alice\t2-1\n")
        self.assertEqual(job(rig, "update", []), 0)
        self.assertEqual(rig.pacman_calls(), [
            ["pacman", "-Sy", "--noconfirm"],
            [str(rig.helper.UNDO), "held-release"],
            ["pacman", "-Swu", "--noconfirm"],
            ["pacman", "-Su", "--needed", "--noconfirm"]])

    def test_held_packages_are_released_against_the_day_the_new_snapshot_names(self):
        query = ("pacman", "-Qq", "mars-keyring", "mars-mirrorlist", "mars-snapshot")
        rig = self.undo_rig(outputs={query: "mars-snapshot\n"})
        rig.helper.DB_LOCK.unlink()
        rig.helper.HELD.write_text("alice\t2-1\n")
        self.assertEqual(job(rig, "update", []), 0)
        self.assertEqual(rig.pacman_calls(), [
            ["pacman", "-Sy", "--noconfirm"],
            [str(rig.helper.UNDO), "held-release"],
            ["pacman", "-S", "--needed", "--noconfirm", "--", "mars-snapshot"],
            ["pacman", "-Syy", "--noconfirm"],
            [str(rig.helper.UNDO), "held-release"],
            ["pacman", "-Swu", "--noconfirm"],
            ["pacman", "-Su", "--needed", "--noconfirm"]])

    def test_without_held_packages_no_release_runs(self):
        rig = self.undo_rig()
        rig.helper.DB_LOCK.unlink()
        self.assertEqual(job(rig, "update", []), 0)
        self.assertEqual(rig.pacman_calls(), [
            ["pacman", "-Sy", "--noconfirm"],
            ["pacman", "-Swu", "--noconfirm"],
            ["pacman", "-Su", "--needed", "--noconfirm"]])

    def test_a_release_that_fails_still_lets_the_upgrade_run(self):
        rig = self.undo_rig()
        rig.helper.DB_LOCK.unlink()
        rig.helper.HELD.write_text("alice\t2-1\n")
        rig.sub.popen_script[(str(rig.helper.UNDO), "held-release")] = (["mars-undo: couldn't write"], 1)
        self.assertEqual(job(rig, "update", []), 0)
        self.assertIn(["pacman", "-Su", "--needed", "--noconfirm"], rig.pacman_calls())
        self.assertIn({"log": "mars-undo couldn't tell whether the held packages have newer versions"}, rig.said)

    def test_a_cut_off_update_is_redone_after_the_upgrade_and_before_missing_files(self):
        rig = self.undo_rig(outputs={("pacman", "-Qqn"): "alice\n", ("pacman", "-Qkq"): "alice /usr/bin/alice\n"})
        rig.helper.CUT_OFF.write_text("alice\n")
        self.assertEqual(job(rig, "repair", []), 0)
        self.assertEqual(rig.pacman_calls(), [
            [str(rig.helper.UNDO), "unlock", "--noconfirm"],
            ["pacman", "-Sy", "--noconfirm"],
            ["pacman", "-Swu", "--noconfirm"],
            ["pacman", "-Su", "--needed", "--noconfirm"],
            [str(rig.helper.UNDO), "redo", "--noconfirm"],
            ["pacman", "-Sw", "--noconfirm", "--", "alice"],
            ["pacman", "-S", "--noconfirm", "--", "alice"]])

    def test_a_lock_another_package_manager_holds_stops_before_the_upgrade(self):
        rig = self.undo_rig()
        unlock = (str(rig.helper.UNDO), "unlock", "--noconfirm")
        rig.sub.popen_script[unlock] = (
            ["mars-undo: pacman's lock is held: another package manager is running"], 3)
        self.assertEqual(job(rig, "repair", []), 1)
        self.assertEqual(rig.said[-1]["failed"]["code"], "busy")
        self.assertTrue(rig.said[-1]["failed"]["unchanged"])
        self.assertEqual(rig.pacman_calls(), [list(unlock)])

    def test_a_failed_redo_still_puts_back_missing_files_then_fails_as_not_finished(self):
        rig = self.undo_rig(outputs={("pacman", "-Qqn"): "alice\n", ("pacman", "-Qkq"): "alice /usr/bin/alice\n"})
        rig.helper.CUT_OFF.write_text("bob\n")
        redo = (str(rig.helper.UNDO), "redo", "--noconfirm")
        rig.sub.popen_script[redo] = (["mars-store: changing", "mars-undo: not in a repository or pacman's cache"], 1)
        self.assertEqual(job(rig, "repair", []), 1)
        self.assertEqual(rig.pacman_calls()[-3:], [
            list(redo), ["pacman", "-Sw", "--noconfirm", "--", "alice"], ["pacman", "-S", "--noconfirm", "--", "alice"]])
        failed = rig.said[-1]["failed"]
        self.assertEqual(failed["code"], "pacman_failed")
        self.assertEqual(failed["msg"], "Couldn't finish the update that was cut off: the log says what's left.")

    def test_a_redo_that_failed_before_changing_anything_says_the_system_is_unchanged(self):
        rig = self.undo_rig()
        rig.helper.CUT_OFF.write_text("bob\n")
        rig.sub.popen_script[(str(rig.helper.UNDO), "redo", "--noconfirm")] = ([], 1)
        self.assertEqual(job(rig, "repair", []), 1)
        self.assertEqual(rig.said[-1]["failed"]["msg"],
                         "Couldn't finish the update that was cut off: the log says what's left. Your system is unchanged.")

    def test_a_redo_that_fails_for_a_known_reason_says_that_reason(self):
        rig = self.undo_rig()
        rig.helper.CUT_OFF.write_text("bob\n")
        redo = (str(rig.helper.UNDO), "redo", "--noconfirm")
        rig.sub.popen_script[redo] = (["error: Partition / too full: 1 blocks needed"], 1)
        self.assertEqual(job(rig, "repair", []), 1)
        self.assertEqual(rig.said[-1]["failed"]["code"], "no_space")

    def test_a_failed_redo_then_failed_missing_files_says_the_later_and_logs_the_redo(self):
        rig = self.undo_rig(outputs={("pacman", "-Qqn"): "alice\n", ("pacman", "-Qkq"): "alice /usr/bin/alice\n"})
        rig.helper.CUT_OFF.write_text("bob\n")
        rig.sub.popen_script[(str(rig.helper.UNDO), "redo", "--noconfirm")] = ([], 1)
        rig.sub.popen_script[("pacman", "-S", "--noconfirm", "--", "alice")] = (["error: failed retrieving file"], 1)
        self.assertEqual(job(rig, "repair", []), 1)
        self.assertIn({"log": "the update that was cut off isn't finished"}, rig.said)
        self.assertEqual(rig.said[-1]["failed"]["code"], "download_failed")

    def canceled_at(self, rig, verb):
        run = rig.helper.Job.run
        def canceling(job, argv, *args, **kwargs):
            if argv[:2] == [str(rig.helper.UNDO), verb]:
                raise rig.helper.Failed("canceled")
            return run(job, argv, *args, **kwargs)
        rig.helper.Job.run = canceling

    def test_a_cancel_during_the_unlock_ends_the_repair_there(self):
        rig = self.undo_rig()
        self.canceled_at(rig, "unlock")
        self.assertEqual(job(rig, "repair", []), 1)
        self.assertEqual(rig.said[-1]["failed"]["code"], "canceled")
        self.assertEqual(rig.pacman_calls(), [])

    def test_a_cancel_during_the_redo_skips_the_missing_files(self):
        rig = self.undo_rig(outputs={("pacman", "-Qqn"): "alice\n", ("pacman", "-Qkq"): "alice /usr/bin/alice\n"})
        rig.helper.CUT_OFF.write_text("bob\n")
        self.canceled_at(rig, "redo")
        self.assertEqual(job(rig, "repair", []), 1)
        self.assertEqual(rig.said[-1]["failed"]["code"], "canceled")
        self.assertNotIn(["pacman", "-S", "--noconfirm", "--", "alice"], rig.pacman_calls())

    def test_an_unlock_that_fails_and_leaves_the_lock_stops_before_the_upgrade(self):
        rig = self.undo_rig()
        unlock = (str(rig.helper.UNDO), "unlock", "--noconfirm")
        rig.sub.popen_script[unlock] = (["mars-undo: couldn't note the cut-off update"], 1)
        self.assertEqual(job(rig, "repair", []), 1)
        self.assertEqual(rig.said[-1]["failed"]["code"], "pacman_failed")
        self.assertEqual(rig.pacman_calls(), [list(unlock)])

    def test_the_pid_of_a_program_that_ended_is_not_left_for_the_hook_to_match(self):
        rig = self.undo_rig()
        seen = []
        run = rig.sub.run
        def looking(argv, **kwargs):
            if argv[:2] == ["pacman", "-Qkq"]:
                seen.append(rig.helper.PACMAN_PID.exists())
            return run(argv, **kwargs)
        rig.sub.run = looking
        self.assertEqual(job(rig, "repair", []), 0)
        self.assertEqual(seen, [False])

    def test_an_unlock_that_took_the_lock_but_failed_after_goes_on_to_the_upgrade(self):
        rig = self.undo_rig()
        unlock = (str(rig.helper.UNDO), "unlock", "--noconfirm")
        rig.sub.popen_script[unlock] = (["mars-undo: couldn't set aside a torn entry"], 1)
        rig.helper.DB_LOCK.unlink()
        self.assertEqual(job(rig, "repair", []), 0)
        self.assertEqual(rig.pacman_calls(), [
            list(unlock),
            ["pacman", "-Sy", "--noconfirm"],
            ["pacman", "-Swu", "--noconfirm"],
            ["pacman", "-Su", "--needed", "--noconfirm"]])
        self.assertIn({"log": "mars-undo couldn't make ready the update that was cut off"}, rig.said)


class InstallAnyway(StoreCase):
    def held_rig(self, **kwargs):
        rig = self.rig(**kwargs)
        rig.helper.UNDO.write_text("")
        rig.helper.HELD.write_text("alice\t2-1\nbob\t3-1\n")
        return rig

    def test_the_hold_ends_only_after_the_upgrade_succeeded(self):
        rig = self.held_rig()
        self.assertEqual(job(rig, "update", ["--anyway", "alice"]), 0)
        self.assertEqual(rig.pacman_calls(), [
            ["pacman", "-Sy", "--noconfirm"],
            [str(rig.helper.UNDO), "held-release"],
            ["pacman", "-Swu", "--noconfirm", "--", "alice"],
            ["pacman", "-Su", "--needed", "--noconfirm", "--", "alice"],
            [str(rig.helper.UNDO), "held-drop", "alice"]])

    def test_every_named_package_goes_to_mars_undo_as_its_own_argument(self):
        rig = self.held_rig()
        job(rig, "update", ["--anyway", "alice", "bob"])
        self.assertIn([str(rig.helper.UNDO), "held-drop", "alice", "bob"], rig.pacman_calls())

    def test_an_update_without_the_flag_ends_no_hold(self):
        rig = self.held_rig()
        job(rig, "update", ["alice"])
        self.assertNotIn("held-drop", [argv[1] for argv in rig.pacman_calls() if len(argv) > 1])

    def test_without_mars_undo_or_a_hold_nothing_is_dropped(self):
        no_undo = self.rig()
        no_undo.helper.HELD.write_text("alice\t2-1\n")
        no_hold = self.rig()
        no_hold.helper.UNDO.write_text("")
        for rig in (no_undo, no_hold):
            self.assertEqual(job(rig, "update", ["--anyway", "alice"]), 0)
            self.assertEqual(rig.pacman_calls()[-1], ["pacman", "-Su", "--needed", "--noconfirm", "--", "alice"])
            self.assertNotIn("held-drop", [argv[1] for argv in rig.pacman_calls() if len(argv) > 1])

    def test_a_drop_that_fails_still_reports_the_install_done(self):
        rig = self.held_rig()
        rig.sub.popen_script[(str(rig.helper.UNDO), "held-drop", "alice")] = (["mars-undo: couldn't write"], 1)
        self.assertEqual(job(rig, "update", ["--anyway", "alice"]), 0)
        self.assertIn(["pacman", "-Su", "--needed", "--noconfirm", "--", "alice"], rig.pacman_calls())
        self.assertIn({"log": "mars-undo couldn't end the hold on the packages installed anyway"}, rig.said)
        self.assertIn("done", rig.said[-1])

    def test_a_cancel_before_the_upgrade_keeps_the_hold(self):
        rig = self.held_rig()
        run = rig.helper.Job.run
        def canceling(job, argv, *args, **kwargs):
            if argv[:2] == ["pacman", "-Swu"]:
                raise rig.helper.Failed("canceled")
            return run(job, argv, *args, **kwargs)
        rig.helper.Job.run = canceling
        self.assertEqual(job(rig, "update", ["--anyway", "alice"]), 1)
        self.assertEqual(rig.said[-1]["failed"]["code"], "canceled")
        self.assertNotIn("held-drop", [argv[1] for argv in rig.pacman_calls() if len(argv) > 1])

    def test_a_failed_download_keeps_the_hold(self):
        rig = self.held_rig()
        rig.sub.popen_script[("pacman", "-Swu", "--noconfirm", "--", "alice")] = (["error: failed retrieving file"], 1)
        self.assertEqual(job(rig, "update", ["--anyway", "alice"]), 1)
        self.assertNotIn([str(rig.helper.UNDO), "held-drop", "alice"], rig.pacman_calls())

    def test_a_failed_upgrade_keeps_the_hold(self):
        rig = self.held_rig()
        rig.sub.popen_script[("pacman", "-Su", "--needed", "--noconfirm", "--", "alice")] = (["error: failed to commit transaction"], 1)
        self.assertEqual(job(rig, "update", ["--anyway", "alice"]), 1)
        self.assertNotIn([str(rig.helper.UNDO), "held-drop", "alice"], rig.pacman_calls())

    def test_main_execs_the_update_with_the_flag_unchanged(self):
        rig = self.rig()
        rig.helper.in_scope = lambda: False
        rig.helper.main(["update", "--anyway", "alice"])
        argv = rig.execs[0][1]
        self.assertEqual(argv[argv.index("--why=Updating the system"):],
                         ["--why=Updating the system", "--", "/usr/bin/python3", "-I", "/usr/lib/mars/root/store-helper",
                          "update", "--anyway", "alice"])


class Cancel(StoreCase):
    def running_job(self, rig, transaction):
        job = rig.helper.Job()
        proc = FakeProc(["pacman"], [], 0, {})
        job.proc = proc
        job.transaction = transaction
        rig.helper.RUN.mkdir(exist_ok=True)
        return job, proc

    def test_cancel_before_a_transaction_interrupts_the_download(self):
        rig = self.rig()
        job, proc = self.running_job(rig, False)
        job.cancel()
        self.assertEqual(rig.kills, [(proc.pid, signal.SIGINT)])
        self.assertTrue(job.canceled)

    def test_cancel_once_the_hook_marked_this_pacman_does_nothing(self):
        rig = self.rig()
        rig.helper.HOOKS[0].write_text("")
        job, proc = self.running_job(rig, True)
        rig.helper.CHANGING.write_text(f"{proc.pid}\n")
        job.cancel()
        self.assertEqual(rig.kills, [])
        self.assertTrue(job.changing)
        self.assertFalse(job.canceled)

    def test_cancel_in_a_transaction_not_yet_marked_interrupts_it(self):
        rig = self.rig()
        rig.helper.HOOKS[0].write_text("")
        job, proc = self.running_job(rig, True)
        rig.helper.CHANGING.write_text(f"{proc.pid + 1}\n")
        job.cancel()
        self.assertEqual(rig.kills, [(proc.pid, signal.SIGINT)])
        self.assertTrue(job.canceled)

    def test_cancel_in_a_transaction_with_a_checkouts_hook_interrupts_it(self):
        rig = self.rig()
        rig.helper.HOOKS[1].write_text("")
        job, proc = self.running_job(rig, True)
        rig.helper.CHANGING.write_text(f"{proc.pid + 1}\n")
        job.cancel()
        self.assertEqual(rig.kills, [(proc.pid, signal.SIGINT)])
        self.assertTrue(job.canceled)

    def test_cancel_in_a_transaction_marked_for_a_longer_pid_interrupts_it(self):
        rig = self.rig()
        rig.helper.HOOKS[0].write_text("")
        job, proc = self.running_job(rig, True)
        rig.helper.CHANGING.write_text(f"{proc.pid}7\n")
        job.cancel()
        self.assertEqual(rig.kills, [(proc.pid, signal.SIGINT)])
        self.assertTrue(job.canceled)
        self.assertFalse(job.changing)

    def test_cancel_after_a_change_never_stops_a_later_download(self):
        rig = self.rig()
        job, proc = self.running_job(rig, False)
        job.changing = True
        job.cancel()
        self.assertEqual(rig.kills, [])
        self.assertFalse(job.canceled)

    def test_cancel_in_a_transaction_without_the_hook_does_nothing(self):
        rig = self.rig()
        job, _ = self.running_job(rig, True)
        job.cancel()
        self.assertEqual(rig.kills, [])
        self.assertFalse(job.canceled)

    def test_cancel_waits_for_the_hook_marking_this_pacman_and_then_leaves_it_alone(self):
        rig = self.rig()
        rig.helper.HOOKS[0].write_text("")
        job, proc = self.running_job(rig, True)
        rig.helper.reset_changing()
        hook = PacmanHook(rig, proc.pid)
        hook_side = threading.Thread(target=hook.run, daemon=True)
        hook_side.start()
        self.assertTrue(hook.writing.wait(5))
        cancel_side = threading.Thread(target=job.cancel, daemon=True)
        cancel_side.start()
        cancel_side.join(0.3)
        self.assertTrue(cancel_side.is_alive())
        self.assertEqual(rig.kills, [])
        hook.go_on.set()
        hook_side.join(5)
        cancel_side.join(5)
        self.assertFalse(cancel_side.is_alive())
        self.assertEqual(hook.result, (0, "mars-store: changing\n"))
        self.assertEqual(rig.kills, [])
        self.assertTrue(job.changing)
        self.assertFalse(job.canceled)

    def test_a_symlinked_changing_file_is_not_followed(self):
        rig = self.rig()
        rig.helper.HOOKS[0].write_text("")
        job, proc = self.running_job(rig, True)
        target = rig.root.path / "target"
        target.write_text(f"{proc.pid}\n")
        rig.helper.CHANGING.symlink_to(target)
        job.cancel()
        self.assertEqual(rig.kills, [])
        self.assertFalse(job.canceled)
        self.assertFalse(job.changing)


class Ticks:
    def __init__(self, count):
        self.count = count

    def wait(self, seconds):
        self.count -= 1
        return self.count < 0


class DownloadProgress(StoreCase):
    def test_counts_new_package_files_and_download_folders_but_no_symlinks(self):
        rig = self.rig()
        outside = rig.root.path / "outside"
        outside.mkdir()
        (outside / "big.pkg.tar.zst").write_bytes(b"x" * 5000)
        (rig.cache / "old-1-1-any.pkg.tar.zst").write_bytes(b"o" * 70)
        (rig.cache / "alice-1-1-any.pkg.tar.zst").write_bytes(b"a" * 10)
        (rig.cache / "bob-1-1-any.pkg.tar.zst").symlink_to(outside / "big.pkg.tar.zst")
        (rig.cache / "download-linked").symlink_to(outside)
        partial = rig.cache / "download-abc"
        partial.mkdir()
        (partial / "charlie-1-1-any.pkg.tar.zst.part").write_bytes(b"c" * 3)
        (partial / "dave.part").symlink_to(outside / "big.pkg.tar.zst")
        (rig.cache / "notes.txt").write_bytes(b"n" * 9)
        job = rig.helper.Job()
        job.count_downloads(Ticks(1), {str(rig.cache / "old-1-1-any.pkg.tar.zst")})
        self.assertEqual(rig.said, [{"bytes_done": 13}])


class SweepCache(StoreCase):
    def test_keeps_the_installed_the_one_before_it_and_two_newest_and_deletes_the_rest_with_signatures(self):
        rig = self.rig(outputs={("pacman", "-Q"): "alice 3-1\n"})
        order = {"1-1": 1, "2-1": 2, "3-1": 3, "4-1": 4, "5-1": 5}
        rig.helper.vercmp = lambda a, b: (order[a] > order[b]) - (order[a] < order[b])
        for version in order:
            (rig.cache / f"alice-{version}-x86_64.pkg.tar.zst").write_bytes(b"x" * 10)
            (rig.cache / f"alice-{version}-x86_64.pkg.tar.zst.sig").write_bytes(b"s")
        job = rig.helper.Job()
        freed = rig.helper.sweep_cache(job)
        left = sorted(p.name for p in rig.cache.iterdir())
        self.assertEqual(left, sorted(f"alice-{v}-x86_64.pkg.tar.zst{s}"
                                      for v in ("2-1", "3-1", "4-1", "5-1") for s in ("", ".sig")))
        self.assertEqual(freed, 11)

    def test_nothing_goes_when_pacman_doesnt_say_what_is_installed(self):
        for answer in ("", Completed("", 1), Completed("bob 1-1\n", 1), Completed("bob 1-1\n", -9)):
            rig = self.rig(outputs={("pacman", "-Q"): answer})
            package = rig.cache / "alice-1-1-any.pkg.tar.zst"
            package.write_bytes(b"x")
            self.assertEqual(rig.helper.sweep_cache(rig.helper.Job()), 0)
            self.assertTrue(package.exists())

    def test_symlinks_and_folders_in_the_cache_are_never_followed_or_removed(self):
        rig = self.rig(outputs={("pacman", "-Q"): "alice 1-1\n"})
        outside = rig.root.path / "outside"
        outside.write_text("precious\n")
        (rig.cache / "bob-1-1-any.pkg.tar.zst").symlink_to(outside)
        folder = rig.cache / "bob-2-1-any.pkg.tar.zst"
        folder.mkdir()
        (folder / "inner").write_text("x")
        job = rig.helper.Job()
        rig.helper.sweep_cache(job)
        self.assertEqual(outside.read_text(), "precious\n")
        self.assertTrue((rig.cache / "bob-1-1-any.pkg.tar.zst").is_symlink())
        self.assertTrue((folder / "inner").exists())

    def test_files_that_only_start_like_a_package_are_left_alone(self):
        rig = self.rig(outputs={("pacman", "-Q"): "alice 1-1\n"})
        (rig.cache / "bob-0-1-any.pkg.tar.zst").write_bytes(b"b" * 4)
        for name in ("bob-1-1-any.pkg.tar.zst.part", "bob-1-1-any.pkg.tar.zst~", "bob-1-1-any.pkg.tar.zst.sig.old"):
            (rig.cache / name).write_bytes(b"k")
        self.assertEqual(rig.helper.sweep_cache(rig.helper.Job()), 4)
        self.assertEqual(sorted(p.name for p in rig.cache.iterdir()), [
            "bob-1-1-any.pkg.tar.zst.part", "bob-1-1-any.pkg.tar.zst.sig.old", "bob-1-1-any.pkg.tar.zst~"])

    def test_signature_symlinks_are_removed_as_links_and_counted_at_their_own_size(self):
        rig = self.rig(outputs={("pacman", "-Q"): "alice 1-1\n"})
        outside = rig.root.path / "outside.sig"
        outside.write_bytes(b"s" * 5000)
        (rig.cache / "bob-1-1-any.pkg.tar.zst").write_bytes(b"b" * 10)
        (rig.cache / "bob-1-1-any.pkg.tar.zst.sig").symlink_to(outside)
        (rig.cache / "charlie-1-1-any.pkg.tar.zst").write_bytes(b"c" * 20)
        (rig.cache / "charlie-1-1-any.pkg.tar.zst.sig").symlink_to(rig.root.path / "gone")
        links = sum(os.lstat(rig.cache / f"{n}-1-1-any.pkg.tar.zst.sig").st_size for n in ("bob", "charlie"))
        self.assertEqual(rig.helper.sweep_cache(rig.helper.Job()), 30 + links)
        self.assertEqual(list(rig.cache.iterdir()), [])
        self.assertEqual(outside.read_bytes(), b"s" * 5000)

    def test_only_absolute_cache_dirs_are_used(self):
        rig = self.rig(outputs={("pacman-conf", "CacheDir"): "relative/cache\n/abs/cache\n"})
        self.assertEqual(rig.helper.Job().caches, ["/abs/cache"])


class ClearDownloads(StoreCase):
    """The Rust twin of the rule, counting/app_downloads.rs, is tested with the same dave."""

    HERE = "alice 2-1\nbob 1-1\ncharlie 2-1\ndave 9-1\n"

    def rig(self, here=HERE, **kwargs):
        rig = super().rig(outputs={("pacman", "-Q"): here}, **kwargs)
        rig.helper.DOWNLOADS = rig.cache
        rig.helper.DOWNLOADS_TOP = rig.root.path
        rig.helper.DOWNLOADS_OWNER = os.getuid()
        rig.helper.vercmp = lambda a, b: (key(a) > key(b)) - (key(a) < key(b))
        os.chmod(rig.root.path, 0o755)
        os.chmod(rig.cache, 0o755)
        return rig

    def package(self, rig, name):
        path = rig.cache / f"{name}-x86_64.pkg.tar.zst"
        path.write_bytes(b"x" * 5000)
        return path

    def clear(self, rig):
        return rig.helper.main(["clear-downloads"])

    def left(self, rig):
        return sorted(p.name.removesuffix("-x86_64.pkg.tar.zst") for p in rig.cache.iterdir())

    def refused(self, rig, code):
        self.assertEqual(self.clear(rig), 1)
        self.assertEqual(rig.said[-1]["failed"]["code"], code)
        self.assertTrue(rig.said[-1]["failed"]["unchanged"])

    def test_the_way_back_stays_and_the_rest_goes_with_its_signature(self):
        rig = self.rig()
        for name in ("alice-1-1", "alice-2-1", "bob-1-1", "bob-2-1", "bob-3-1", "bob-4-1", "charlie-0-1",
                     "charlie-1-1", "charlie-2-1", "dave-7-1", "dave-8-1", "dave-9-1", "dave-10-1", "dave-1:1-1",
                     "erin-1-1"):
            self.package(rig, name)
        (rig.cache / "charlie-0-1-x86_64.pkg.tar.zst.sig").write_bytes(b"s")
        self.assertEqual(self.clear(rig), 0)
        self.assertEqual(self.left(rig), ["alice-1-1", "alice-2-1", "bob-1-1", "bob-3-1", "bob-4-1",
                                          "charlie-1-1", "charlie-2-1", "dave-10-1", "dave-1:1-1", "dave-8-1",
                                          "dave-9-1"])
        self.assertEqual(rig.said, [{"started": True}, {"done": {"freed": 20001}}])
        self.assertEqual((rig.execs, rig.pacman_calls()), ([], []))
        self.assertFalse(rig.helper.JOB.exists())

    def test_a_download_no_update_installed_takes_no_place_of_the_way_back(self):
        rig = self.rig(here="alice 3-1\n")
        for version in ("1-1", "2-1", "3-1", "4-1"):
            self.package(rig, f"alice-{version}")
        self.assertEqual(self.clear(rig), 0)
        self.assertEqual(self.left(rig), ["alice-2-1", "alice-3-1", "alice-4-1"])

    def test_nothing_goes_when_pacman_cant_say_what_is_installed(self):
        for answer in (Completed("", 1), Completed("alice 2-1\n", 1)):
            with self.subTest(answer.stdout):
                rig = self.rig(here=answer)
                self.package(rig, "erin-1-1")
                self.refused(rig, "pacman_failed")
                self.assertEqual(self.left(rig), ["erin-1-1"])

    def test_nobody_but_root_clears(self):
        rig = self.rig()
        self.package(rig, "erin-1-1")
        rig.euid = 1000
        self.assertEqual(self.clear(rig), 2)
        self.assertEqual((rig.said, self.left(rig)), ([], ["erin-1-1"]))

    def test_a_lock_is_held_while_somebody_has_it_open(self):
        rig = self.rig()
        rig.helper.DB_LOCK.touch()
        self.assertFalse(rig.helper.lock_held(rig.helper.DB_LOCK))
        with open(rig.helper.DB_LOCK):
            self.assertTrue(rig.helper.lock_held(rig.helper.DB_LOCK))

    def test_nothing_goes_while_pacman_runs_and_a_lock_nobody_holds_needs_repair(self):
        for held, code in ((True, "busy"), (False, "needs_repair")):
            with self.subTest(code):
                rig = self.rig()
                self.package(rig, "erin-1-1")
                rig.helper.DB_LOCK.touch()
                rig.helper.lock_held = lambda lock: held
                self.refused(rig, code)
                self.assertEqual(self.left(rig), ["erin-1-1"])

    def test_nothing_goes_while_a_store_job_runs(self):
        rig = self.rig()
        self.package(rig, "erin-1-1")
        rig.helper.STATE.mkdir()
        rig.helper.JOB.write_text("kept\n")
        rig.helper.RUN.mkdir()
        with open(rig.helper.JOB_LOCK, "w") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            self.refused(rig, "busy")
        self.assertEqual(self.left(rig), ["erin-1-1"])

    def test_a_pacman_that_starts_partway_stops_it(self):
        rig = self.rig()
        for name in ("erin-1-1", "frank-1-1"):
            self.package(rig, name)
        rig.helper.DB_LOCK = PresentFrom(2, rig.helper.DB_LOCK)
        self.assertEqual(self.clear(rig), 1)
        self.assertEqual(rig.said[-1]["failed"]["code"], "busy")
        self.assertFalse(rig.said[-1]["failed"]["unchanged"])
        self.assertEqual(len(self.left(rig)), 1)

    def test_what_repair_may_install_from_stays_and_the_jobs_record_with_it(self):
        for name in ("JOB", "CUT_OFF"):
            with self.subTest(name):
                rig = self.rig()
                self.package(rig, "erin-1-1")
                rig.helper.STATE.mkdir()
                note = getattr(rig.helper, name)
                note.write_text("kept\n")
                rig.helper.DB_LOCK.touch()
                rig.helper.lock_held = lambda lock: True
                self.refused(rig, "needs_repair")
                self.assertEqual(self.left(rig), ["erin-1-1"])
                self.assertEqual(note.read_text(), "kept\n")

    def test_links_folders_pipes_and_other_names_stay(self):
        rig = self.rig()
        outside = rig.root.path / "outside"
        outside.write_text("precious\n")
        (rig.cache / "dave-2-1-any.pkg.tar.zst").symlink_to(outside)
        (rig.cache / "erin-2-1-any.pkg.tar.zst").mkdir()
        (rig.cache / "erin-2-1-any.pkg.tar.zst/dave-2-1-any.pkg.tar.zst").write_text("x")
        os.mkfifo(rig.cache / "frank-3-1-any.pkg.tar.zst")
        for name in ("dave-2-1-any.pkg.tar.zst.part", "dave-2-1-any.pkg.tar.zst~", "dave.txt",
                     "dave-2-1-any.pkg.tar.zst\n"):
            (rig.cache / name).write_text("x")
        before = sorted(rig.cache.rglob("*"))
        self.assertEqual(self.clear(rig), 0)
        self.assertEqual(sorted(rig.cache.rglob("*")), before)
        self.assertEqual(outside.read_text(), "precious\n")

    def test_a_folder_others_can_write_to_or_that_is_a_link_is_left_alone(self):
        for spoil in ("open", "above", "link", "owner"):
            with self.subTest(spoil):
                rig = self.rig()
                self.package(rig, "erin-1-1")
                if spoil == "open":
                    os.chmod(rig.cache, 0o777)
                elif spoil == "above":
                    os.chmod(rig.root.path, 0o775)
                elif spoil == "link":
                    link = rig.root.path / "link"
                    link.symlink_to(rig.cache)
                    rig.helper.DOWNLOADS = link
                else:
                    rig.helper.DOWNLOADS_OWNER = os.getuid() + 1
                self.refused(rig, "not_trusted")
                self.assertEqual(self.left(rig), ["erin-1-1"])

    def test_a_missing_folder_is_nothing_to_do(self):
        rig = self.rig()
        rig.cache.rmdir()
        self.assertEqual(self.clear(rig), 0)
        self.assertEqual(rig.said[-1], {"done": {"freed": 0}})

    def test_it_takes_no_argument_whatever_it_is(self):
        rig = self.rig()
        self.package(rig, "erin-1-1")
        for given in ("erin", "/", "../../etc", "--", "-r", "", "--dbpath=/tmp"):
            with self.subTest(given):
                self.assertIsNone(rig.helper.parse(["clear-downloads", given]))
                self.assertEqual(rig.helper.main(["clear-downloads", given]), 2)
        self.assertEqual(self.left(rig), ["erin-1-1"])


def key(version):
    epoch, _, rest = version.rpartition(":")
    return int(epoch or 0), [int(n) for n in rest.split("-")]


class PresentFrom:
    """A path that is there from the Nth look on."""

    def __init__(self, look, path):
        self.look, self.path = look, path

    def exists(self):
        self.look -= 1
        return self.look < 0

    def __fspath__(self):
        return str(self.path)


LIB = "1" * 40
TOOL = "2" * 40
APP = "3" * 40


class World(FakeSubprocess):
    """pacman, systemctl and the build units as the helper sees them: installs and builds take
    effect when their process ends, transactions print the hook's marker first, and a stopped
    build unit exits 0 having made nothing, as systemd-run --wait does."""

    def __init__(self, rig, installed=None, depends=None):
        super().__init__({("pacman-conf", "CacheDir"): f"{rig.cache}\n"})
        self.helper = rig.helper
        self.installed = dict(installed or {})
        self.depends = depends or {}
        self.builds = {}
        self.codes = {}
        self.on_start = lambda argv: None
        self.stopped = []
        self.build_output = ["working"]
        self.versions = {}
        self.built_at = 1700000000

    def run(self, argv, **kwargs):
        self.runs.append(list(argv))
        if argv[:2] == ["systemctl", "stop"]:
            self.stopped.append(argv[-1])
        if argv[0] == "pacman":
            return Completed(self.query(list(argv[1:])))
        return Completed(self.outputs.get(tuple(argv), ""))

    def query(self, args):
        if args == ["-Qq"]:
            return "".join(f"{n}\n" for n in sorted(self.installed))
        if args == ["-Q"]:
            return "".join(f"{n} {self.versions.get(n, '1-1')}\n" for n in sorted(self.installed))
        if args[:2] == ["-Q", "--"]:
            return "".join(f"{n} {self.versions[n]}\n" for n in args[2:])
        if args == ["-Qdtq"]:
            needed = set().union(*(self.depends.get(n, set()) for n in self.installed))
            return "".join(f"{n}\n" for n, why in sorted(self.installed.items())
                           if why == "dep" and n not in needed)
        if args[:2] == ["-Qp", "--"]:
            path = Path(args[2])
            return f"{path.read_text() if path.is_file() else path.name.split('-')[0]} 1-1\n"
        return ""

    def Popen(self, argv, **kwargs):
        argv = list(argv)
        self.popens.append(argv)
        proc = WorldProc(self, argv, kwargs)
        self.procs.append(proc)
        return proc

    def key(self, argv):
        if argv[0] == "systemd-run":
            return f"build {argv[5].rsplit('-', 1)[1].split('.')[0]}"
        return " ".join(argv[1:2])

    def transaction(self, argv):
        return argv[0] == "pacman" and argv[1] in ("-S", "-Su", "-U", "-R", "-Rs")

    def take_effect(self, argv):
        if argv[0] == "systemd-run":
            n = self.key(argv).split()[1]
            out = self.helper.BUILDS / n / "out"
            out.mkdir(parents=True)
            for name, content in self.builds[int(n)].items():
                (out / name).write_text(content)
            return
        names = argv[argv.index("--") + 1:] if "--" in argv else []
        why = "dep" if "--asdeps" in argv else "explicit"
        if argv[1] == "-S":
            for name in names:
                self.installed.setdefault(name, why)
                for dep in self.depends.get(name, ()):
                    self.installed.setdefault(dep, "dep")
        elif argv[1] == "-U":
            for name in (Path(f).read_text() for f in names):
                self.installed[name] = why if why == "dep" else self.installed.get(name, why)
                self.versions[name] = "2-1"
                self.built_at += 1
                entry = self.helper.LOCAL_DB / f"{name}-2-1"
                entry.mkdir(parents=True, exist_ok=True)
                (entry / "desc").write_text(f"%NAME%\n{name}\n\n%BUILDDATE%\n{self.built_at}\n\n")
        elif argv[1] == "-D":
            self.installed.update(dict.fromkeys(names, why))
        elif argv[1] in ("-R", "-Rs"):
            for name in names:
                self.installed.pop(name, None)


class WorldProc(FakeProc):
    def __init__(self, world, argv, kwargs):
        super().__init__(argv, [], 0, kwargs)
        self.world = world
        self.stdout = Lines(self.lines())

    def lines(self):
        if self.world.transaction(self.argv):
            self.world.helper.CHANGING.write_text(f"{self.pid}\n")
            yield "mars-store: changing\n"
        self.world.on_start(self.argv)
        for line in self.world.build_output if self.argv[0] == "systemd-run" else ["working"]:
            yield f"{line}\n"

    def wait(self):
        stopped = self.argv[0] == "systemd-run" and self.argv[5].removeprefix("--unit=") in self.world.stopped
        code = 0 if stopped else self.world.codes.get(self.world.key(self.argv), 0)
        if code == 0 and not stopped and self.returncode is None:
            self.world.take_effect(self.argv)
        self.returncode = code
        return code


def build_arg(base, commit, *packages):
    return f"{base}@{commit}/{','.join(packages)}"


class BuiltCase(StoreCase):
    def world(self, installed=None, depends=None):
        rig = self.rig()
        helper = rig.helper
        helper.BUILDS = rig.root.path / "var-cache" / "private" / "mars-store-build"
        helper.BUILD_LINKS = rig.root.path / "var-cache" / "mars-store-build"
        helper.STATE.mkdir()
        world = World(rig, installed, depends)
        helper.subprocess = world
        self.jobs = []
        make_job = helper.Job
        helper.Job = lambda: self.jobs.append(make_job()) or self.jobs[-1]
        return rig, world

    def pacman_argvs(self, world):
        return [a for a in world.popens if a[0] == "pacman"]

    def built_argvs(self, world):
        return [a[-2:] for a in world.popens if a[0] == "systemd-run"]


class ParseBuilt(StoreCase):
    def test_install_built_takes_builds_then_repo_names_then_targets_then_system_first(self):
        helper = self.rig().helper
        lib, tool = build_arg("alice-lib", LIB, "alice-lib"), build_arg("bob", TOOL, "bob", "bob-cli")
        lib_split, tool_split = ("alice-lib", LIB, ["alice-lib"]), ("bob", TOOL, ["bob", "bob-cli"])
        call = helper.parse(["install-built", lib, tool, "--repo", "gtk4", "a@b", "--target", "bob", "--system-first"])
        self.assertEqual((call.verb, call.names, call.builds, call.targets, call.system_first),
                         ("install-built", ["gtk4", "a@b"], [lib_split, tool_split], ["bob"], True))
        call = helper.parse(["install-built", tool, "--target", "bob", "bob-cli"])
        self.assertEqual((call.names, call.builds, call.targets, call.system_first),
                         ([], [tool_split], ["bob", "bob-cli"], False))

    def test_an_install_built_that_names_no_app_is_refused(self):
        helper = self.rig().helper
        tool = build_arg("bob", TOOL, "bob")
        for rest in ([], ["--system-first"], ["--repo", "gtk4"], ["--target"], ["--target", "--system-first"],
                     ["--repo", "gtk4", "--target", "gtk4"], ["--repo", "gtk4", "--target", "bob", "alice"]):
            self.assertIsNone(helper.parse(["install-built", tool, *rest]), rest)

    def test_a_target_may_also_be_a_repo_package_beside_a_built_one(self):
        helper = self.rig().helper
        tool = build_arg("bob", TOOL, "bob")
        call = helper.parse(["install-built", tool, "--repo", "alice", "gtk4", "--target", "alice", "bob"])
        self.assertEqual((call.names, call.targets), (["alice", "gtk4"], ["alice", "bob"]))

    def test_flags_out_of_place_are_refused(self):
        helper = self.rig().helper
        tool = build_arg("bob", TOOL, "bob", "bob-cli")
        for rest in (["--repo", "--target", "bob"], ["--repo", "a", "--repo", "b", "--target", "bob"],
                     ["gtk4", "--target", "bob"], ["--target", "bob", "--repo", "gtk4"],
                     ["--target", "bob", "--target", "bob-cli"], ["--system-first", "--target", "bob"],
                     ["--target", "bob", "--system-first", "--system-first"], ["--target", "bob", "--system-first=1"],
                     ["--target", "charlie"], ["--target", "bob", "--asdeps"]):
            self.assertIsNone(helper.parse(["install-built", tool, *rest]), rest)
        for args in (["install-built", "--target", "bob"], ["install-built", "--", tool, "--target", "bob"],
                     ["install", "alice", "--target", "alice"], ["install", tool], ["remove", "--repo", "alice"],
                     ["repair", "--system-first"]):
            self.assertIsNone(helper.parse(args), args)
        for name in BAD_NAMES:
            self.assertIsNone(helper.parse(["install-built", build_arg("bob", TOOL, "bob"), "--target", name]), name)

    def test_hostile_bases_commits_and_packages_are_refused(self):
        helper = self.rig().helper
        for build in ("-bob@" + TOOL + "/bob", "../bob@" + TOOL + "/bob", "a/b@" + TOOL + "/bob",
                      "Bob@" + TOOL + "/bob", "bob@" + TOOL[:39] + "/bob", "bob@" + TOOL + "0/bob",
                      "bob@" + "A" * 40 + "/bob", "bob@" + "g" * 40 + "/bob", "bob@" + TOOL + "/",
                      "bob@" + TOOL + "/bob,", "bob@" + TOOL + "/,bob", "bob@" + TOOL + "/b/c",
                      "bob@" + TOOL + "/-bob", "bob@" + TOOL + "/bob\n", "bob@" + TOOL + " /bob",
                      "@" + TOOL + "/bob", "bob" + TOOL + "/bob", "bob@" + TOOL, "bob@HEAD/bob",
                      "bob@" + TOOL + "/bob;rm", "b" * 129 + "@" + TOOL + "/bob", "bob@" + TOOL + "/bob,,c"):
            self.assertIsNone(helper.parse(["install-built", build, "--target", "bob"]), build)
        for name in BAD_NAMES:
            self.assertIsNone(helper.parse(["install-built", build_arg("bob", TOOL, "bob"), "--repo", name,
                                            "--target", "bob"]), name)

    def test_at_most_500_names_and_bases_in_all(self):
        helper = self.rig().helper
        packages = [f"pkg{i}" for i in range(498)]
        whole = [build_arg("bob", TOOL, *packages), "--target", "pkg0"]
        self.assertIsNotNone(helper.parse(["install-built", *whole]))
        self.assertIsNone(helper.parse(["install-built", whole[0], "--repo", "gtk4", *whole[1:]]))
        self.assertIsNone(helper.parse(["install-built", *whole, "pkg1"]))

    def test_main_execs_install_built_with_its_arguments_unchanged(self):
        rig = self.rig()
        rig.helper.in_scope = lambda: False
        args = [build_arg("bob", TOOL, "bob"), "--repo", "cargo", "--target", "bob", "--system-first"]
        rig.helper.main(["install-built", *args])
        argv = rig.execs[0][1]
        self.assertEqual(argv[argv.index("--why=Installing apps"):],
                         ["--why=Installing apps", "--", "/usr/bin/python3", "-I", "/usr/lib/mars/root/store-helper",
                          "install-built", *args])

    def test_bad_built_arguments_exit_2_before_acting(self):
        rig = self.rig()
        rig.helper.in_scope = lambda: True
        rig.helper.run_job = lambda call: self.fail("ran")
        self.assertEqual(rig.helper.main(["install-built", "bob@" + TOOL[:-1] + "/bob"]), 2)
        self.assertEqual(rig.helper.main(["install-built", build_arg("bob", TOOL, "bob"), "--target", "alice"]), 2)
        self.assertEqual(rig.helper.main(["update", "--built"]), 2)
        self.assertEqual(rig.said, [])

    def test_update_with_builds_exits_2_and_runs_nothing(self):
        rig = self.rig()
        world = World(rig)
        rig.helper.subprocess = world
        for in_scope in (True, False):
            rig.helper.in_scope = lambda: in_scope
            for args in (["--built", build_arg("bob", TOOL, "bob")],
                         ["cargo", "--built", build_arg("bob", TOOL, "bob")]):
                self.assertEqual(rig.helper.main(["update", *args]), 2, args)
        self.assertEqual(world.popens, [])
        self.assertEqual(world.runs, [])
        self.assertEqual(rig.execs, [])
        self.assertEqual(rig.said, [])


class BuildUnit(StoreCase):
    def test_the_build_runs_boxed_as_a_throwaway_user_with_base_and_commit_as_arguments(self):
        helper = self.rig().helper
        argv = helper.build_command(2, "bob", TOOL)
        pid = os.getpid()
        box = argv[:argv.index("--")]
        self.assertEqual(box[:7], [
            "systemd-run", "--wait", "--pipe", "--collect", "--quiet",
            f"--unit=mars-store-build-{pid}-2.service", "--description=Store: building bob"])
        self.assertEqual(box[-1], "--property=CacheDirectory=mars-store-build/2")
        for needed in ("DynamicUser=yes", "ProtectHome=yes", "NoNewPrivileges=yes", "CapabilityBoundingSet="):
            self.assertIn(f"--property={needed}", box)
        self.assertTrue(all(word.startswith("--property=") for word in box[7:]))
        self.assertEqual(argv[argv.index("--") + 1:], [
            "/usr/bin/bash", "-c", helper.BUILD_SCRIPT, "build", "https://aur.archlinux.org/bob.git", TOOL])
        self.assertNotIn("bob", helper.BUILD_SCRIPT)

    def test_a_build_reaches_the_internet_and_the_dns_servers_but_no_other_local_address(self):
        helper = self.rig().helper
        helper.RESOLV = Path(tempfile.mkdtemp(prefix="mars-resolv-")) / "resolv.conf"
        helper.RESOLV.write_text("# made by hand\nnameserver 127.0.0.53\nnameserver fe80::1%wlan0\n"
                                 "nameserver bob; x\nnameserver not-an-address\nsearch lan\n")
        box = helper.build_command(1, "bob", TOOL)
        denied = next(word for word in box if word.startswith("--property=IPAddressDeny="))
        prefixes = denied.split("=", 2)[2].split()
        self.assertEqual(sorted(prefixes), sorted(
            ["127.0.0.0/8", "::1/128", "169.254.0.0/16", "fe80::/10", "224.0.0.0/4", "ff00::/8",
             "10.0.0.0/8", "100.64.0.0/10", "172.16.0.0/12", "192.168.0.0/16", "fc00::/7"]))
        for prefix in prefixes:
            ipaddress.ip_network(prefix, strict=True)
        self.assertIn("--property=IPAddressAllow=127.0.0.53 fe80::1", box)
        helper.RESOLV.write_text("search lan\n")
        self.assertFalse([word for word in helper.build_command(1, "bob", TOOL) if "IPAddressAllow" in word])

    def script(self, commit):
        helper = self.rig().helper
        base = Path(tempfile.mkdtemp(prefix="mars-build-script-"))
        self.addCleanup(shutil.rmtree, base)
        repo, cache, tools = base / "repo", base / "cache", base / "bin"
        for d in (repo, cache, tools):
            d.mkdir()
        git = ["git", "-C", str(repo), "-c", "user.name=Alice", "-c", "user.email=alice@example.org"]
        env = {"PATH": f"{tools}:/usr/bin", "HOME": str(base), "GIT_CONFIG_NOSYSTEM": "1"}
        subprocess.run(["git", "init", "-q", str(repo)], check=True, env=env)
        (repo / "PKGBUILD").write_text("first\n")
        subprocess.run([*git, "add", "PKGBUILD"], check=True, env=env)
        subprocess.run([*git, "commit", "-qm", "first"], check=True, env=env)
        first = subprocess.run([*git, "rev-parse", "HEAD"], check=True, env=env, capture_output=True,
                               text=True).stdout.strip()
        (repo / "PKGBUILD").write_text("second\n")
        subprocess.run([*git, "commit", "-qam", "second"], check=True, env=env)
        makepkg = tools / "makepkg"
        makepkg.write_text('#!/bin/sh\necho "$@" > "$CACHE_DIRECTORY/args"\ncp PKGBUILD "$PKGDEST/bob-1-1-any.pkg.tar.zst"\n')
        self.cache = cache
        makepkg.chmod(0o755)
        done = subprocess.run(["/usr/bin/bash", "-c", helper.BUILD_SCRIPT, "build", str(repo),
                               first if commit is None else commit],
                              env={**env, "CACHE_DIRECTORY": str(cache)}, capture_output=True, text=True)
        built = cache / "out" / "bob-1-1-any.pkg.tar.zst"
        return done.returncode, built.read_text() if built.exists() else None

    def test_the_script_builds_the_pinned_commit_not_the_newest(self):
        self.assertEqual(self.script(None), (0, "first\n"))

    def test_makepkg_runs_with_no_check_no_debug_packages_and_a_job_per_core(self):
        self.assertEqual(self.script(None)[0], 0)
        config = self.cache / "makepkg.conf"
        self.assertEqual((self.cache / "args").read_text().split(),
                         ["--config", str(config), "--noprogressbar", "--nocheck", "--skippgpcheck"])
        self.assertEqual(config.read_text(), "source /etc/makepkg.conf\n"
                         f"MAKEFLAGS=-j{len(os.sched_getaffinity(0))}\nOPTIONS+=(!debug)\n")
        self.assertEqual(os.readlink(self.cache / "makepkg.conf.d"), "/etc/makepkg.conf.d")

    def test_the_script_stops_before_makepkg_on_a_commit_the_repo_lacks(self):
        code, built = self.script("4" * 40)
        self.assertNotEqual(code, 0)
        self.assertIsNone(built)


class PickBuilt(BuiltCase):
    def out(self, rig):
        out = rig.helper.BUILDS / "0" / "out"
        out.mkdir(parents=True)
        return out

    def test_takes_the_named_package_from_the_build_folder(self):
        rig, world = self.world()
        out = self.out(rig)
        (out / "bob-1-1-x86_64.pkg.tar.zst").write_text("bob")
        (out / "bob-debug-1-1-x86_64.pkg.tar.zst").write_text("bob-debug")
        (out / "bob-1-1-x86_64.pkg.tar.zst.sig").write_text("sig")
        path = str(out / "bob-1-1-x86_64.pkg.tar.zst")
        self.assertEqual(rig.helper.built_files(0, ["bob"]), [path])
        self.assertIn(["pacman", "-Qp", "--", path], world.runs)

    def assert_refused(self, rig, packages=("bob",)):
        with self.assertRaises(rig.helper.Failed) as caught:
            rig.helper.built_files(0, list(packages))
        self.assertEqual(caught.exception.code, "build_failed")

    def test_a_symlinked_package_is_not_followed(self):
        rig, _ = self.world()
        secret = rig.root.path / "shadow"
        secret.write_text("bob")
        (self.out(rig) / "bob-1-1-x86_64.pkg.tar.zst").symlink_to(secret)
        self.assert_refused(rig)

    def test_a_symlinked_output_folder_is_not_followed(self):
        rig, _ = self.world()
        elsewhere = rig.root.path / "elsewhere"
        elsewhere.mkdir()
        (elsewhere / "bob-1-1-x86_64.pkg.tar.zst").write_text("bob")
        (rig.helper.BUILDS / "0").mkdir(parents=True)
        (rig.helper.BUILDS / "0" / "out").symlink_to(elsewhere)
        self.assert_refused(rig)

    def test_a_package_named_otherwise_is_not_taken(self):
        rig, _ = self.world()
        (self.out(rig) / "charlie-1-1-x86_64.pkg.tar.zst").write_text("charlie")
        self.assert_refused(rig)

    def test_two_files_for_one_package_are_refused(self):
        rig, _ = self.world()
        out = self.out(rig)
        (out / "bob-1-1-x86_64.pkg.tar.zst").write_text("bob")
        (out / "bob-2-1-x86_64.pkg.tar.zst").write_text("bob")
        self.assert_refused(rig)

    def test_folders_and_fifos_by_the_name_are_refused(self):
        for make in (lambda path: path.mkdir(), lambda path: os.mkfifo(path)):
            rig, _ = self.world()
            make(self.out(rig) / "bob-1-1-x86_64.pkg.tar.zst")
            self.assert_refused(rig)

    def test_a_package_whose_own_name_differs_from_its_file_is_refused(self):
        rig, _ = self.world()
        (self.out(rig) / "bob-1-1-x86_64.pkg.tar.zst").write_text("glibc")
        self.assert_refused(rig)

    def test_a_missing_build_folder_fails_the_build(self):
        rig, _ = self.world()
        self.assert_refused(rig)


class InstallBuilt(BuiltCase):
    def test_deps_as_dependencies_then_builds_in_order_then_only_the_target_as_explicit(self):
        rig, world = self.world(depends={"bob": {"bob-cli"}})
        rig.helper.REMOVED.write_text("bob\ncharlie\n")
        world.builds = {0: {"alice-lib-1-1-any.pkg.tar.zst": "alice-lib"},
                        1: {"bob-1-1-any.pkg.tar.zst": "bob", "bob-cli-1-1-any.pkg.tar.zst": "bob-cli"}}
        args = [build_arg("alice-lib", LIB, "alice-lib"), build_arg("bob", TOOL, "bob", "bob-cli"),
                "--repo", "gtk4", "--target", "bob"]
        self.assertEqual(job(rig, "install-built", args), 0)
        built = rig.helper.BUILDS
        self.assertEqual(self.pacman_argvs(world), [
            ["pacman", "-Sy", "--noconfirm"],
            ["pacman", "-Sw", "--needed", "--noconfirm", "--", "gtk4"],
            ["pacman", "-S", "--needed", "--asdeps", "--noconfirm", "--", "gtk4"],
            ["pacman", "-U", "--noconfirm", "--asdeps", "--", str(built / "0/out/alice-lib-1-1-any.pkg.tar.zst")],
            ["pacman", "-U", "--noconfirm", "--", str(built / "1/out/bob-1-1-any.pkg.tar.zst"),
             str(built / "1/out/bob-cli-1-1-any.pkg.tar.zst")],
            ["pacman", "-D", "--asdeps", "--", "bob-cli"],
            ["pacman", "-R", "--noconfirm", "--", "alice-lib", "gtk4"]])
        self.assertEqual(self.built_argvs(world), [
            ["https://aur.archlinux.org/alice-lib.git", LIB], ["https://aur.archlinux.org/bob.git", TOOL]])
        self.assertEqual(world.installed, {"bob": "explicit", "bob-cli": "dep"})
        self.assertEqual(rig.said[-1], {"done": {"unchanged": False}})
        self.assertEqual(rig.helper.REMOVED.read_text(), "charlie\n")
        self.assertEqual([said["stage"] for said in rig.said if "stage" in said],
                         ["download", "install", "build", "install", "build", "install", "remove"])
        for leftover in (rig.helper.BUILDS, rig.helper.BUILD_LINKS):
            self.assertFalse(leftover.exists(), leftover)

    def test_an_earlier_build_already_installed_keeps_its_reason(self):
        rig, world = self.world(installed={"alice-lib": "explicit"})
        world.depends = {"bob": {"alice-lib"}}
        world.builds = {0: {"alice-lib-2-1-any.pkg.tar.zst": "alice-lib"}, 1: {"bob-1-1-any.pkg.tar.zst": "bob"}}
        args = [build_arg("alice-lib", LIB, "alice-lib"), build_arg("bob", TOOL, "bob"), "--target", "bob"]
        self.assertEqual(job(rig, "install-built", args), 0)
        self.assertNotIn("--asdeps", self.pacman_argvs(world)[0])
        self.assertNotIn("-D", [a[1] for a in self.pacman_argvs(world)])
        self.assertEqual(world.installed, {"alice-lib": "explicit", "bob": "explicit"})

    def test_only_build_tools_this_run_installed_and_nothing_needs_are_removed(self):
        rig, world = self.world(installed={"charlie-old": "dep", "make": "dep"},
                                depends={"bob": {"gtk4"}, "cargo": {"rust"}, "gtk4": set()})
        world.builds = {0: {"bob-1-1-any.pkg.tar.zst": "bob"}}
        args = [build_arg("bob", TOOL, "bob"), "--repo", "gtk4", "cargo", "make", "--target", "bob"]
        self.assertEqual(job(rig, "install-built", args), 0)
        removals = [a for a in self.pacman_argvs(world) if a[1] == "-R"]
        self.assertEqual(removals, [["pacman", "-R", "--noconfirm", "--", "cargo"],
                                    ["pacman", "-R", "--noconfirm", "--", "rust"]])
        self.assertEqual(world.installed, {"bob": "explicit", "gtk4": "dep", "charlie-old": "dep", "make": "dep"})

    def test_a_failed_middle_build_takes_back_what_the_run_installed(self):
        rig, world = self.world(installed={"glibc": "explicit"})
        world.builds = {0: {"alice-lib-1-1-any.pkg.tar.zst": "alice-lib"}}
        world.codes = {"build 1": 1}
        args = [build_arg("alice-lib", LIB, "alice-lib"), build_arg("bob", TOOL, "bob"),
                build_arg("charlie", APP, "charlie"), "--repo", "cargo", "--target", "charlie"]
        self.assertEqual(job(rig, "install-built", args), 1)
        self.assertEqual(len(self.built_argvs(world)), 2)
        self.assertEqual(self.pacman_argvs(world)[-1], ["pacman", "-R", "--noconfirm", "--", "alice-lib", "cargo"])
        self.assertEqual(world.installed, {"glibc": "explicit"})
        failed = rig.said[-1]["failed"]
        self.assertEqual((failed["code"], failed["unchanged"]), ("build_failed", True))
        self.assertEqual(failed["msg"], "Couldn't build bob. Your system is unchanged.")
        self.assertNotIn({"changing": True}, rig.said)
        self.assertFalse(rig.helper.JOB.exists())
        self.assertFalse(rig.helper.BUILDS.exists())

    def test_a_package_that_is_not_what_was_asked_for_is_never_installed(self):
        rig, world = self.world()
        world.builds = {0: {"bob-1-1-any.pkg.tar.zst": "glibc"}}
        self.assertEqual(job(rig, "install-built", [build_arg("bob", TOOL, "bob"), "--target", "bob"]), 1)
        self.assertEqual([a for a in self.pacman_argvs(world) if a[1] == "-U"], [])
        self.assertEqual(rig.said[-1]["failed"]["code"], "build_failed")

    def test_a_failed_take_back_says_the_system_changed(self):
        rig, world = self.world()
        world.codes = {"build 0": 1, "-R": 1}
        self.assertEqual(job(rig, "install-built", [build_arg("bob", TOOL, "bob"), "--repo", "cargo", "--target", "bob"]), 1)
        failed = rig.said[-1]["failed"]
        self.assertEqual((failed["code"], failed["unchanged"]), ("build_failed", False))
        self.assertNotIn({"changing": True}, rig.said)
        self.assertTrue(rig.helper.JOB.exists())

    def test_build_output_is_logged_as_build_lines_never_as_warnings_changing_or_steps(self):
        rig, world = self.world()
        world.codes = {"build 0": 1}
        world.build_output = ["warning: unused variable", "mars-store: changing", "(1/1) installing glibc"]
        self.assertEqual(job(rig, "install-built", [build_arg("bob", TOOL, "bob"), "--target", "bob"]), 1)
        self.assertEqual([said["log"] for said in rig.said if "log" in said],
                         ["build: warning: unused variable", "build: mars-store: changing",
                          "build: (1/1) installing glibc"])
        self.assertNotIn({"changing": True}, rig.said)
        self.assertFalse(any("step" in said for said in rig.said))
        self.assertTrue(rig.said[-1]["failed"]["unchanged"])

    def test_an_endless_build_line_reaches_the_helper_in_pieces_each_a_build_line(self):
        rig, world = self.world()
        world.codes = {"build 0": 1}
        world.build_output = ["x" * (3 * rig.helper.LINE_LIMIT) + "mars-store: changing"]
        self.assertEqual(job(rig, "install-built", [build_arg("bob", TOOL, "bob"), "--target", "bob"]), 1)
        logged = [said["log"] for said in rig.said if "log" in said]
        self.assertEqual(len(logged), 4)
        self.assertTrue(all(line.startswith("build: ") and len(line) <= rig.helper.LINE_LIMIT + 7 for line in logged))
        self.assertNotIn({"changing": True}, rig.said)


class InstallReason(BuiltCase):
    def test_a_repo_app_is_made_explicit_before_the_builds_and_stays_when_one_fails(self):
        rig, world = self.world(depends={"alice": {"gtk4"}})
        world.codes = {"build 0": 1}
        args = [build_arg("bob", TOOL, "bob"), "--repo", "alice", "gtk4", "--target", "alice", "bob"]
        self.assertEqual(job(rig, "install-built", args), 1)
        self.assertEqual([a[1:] for a in self.pacman_argvs(world)], [
            ["-Sy", "--noconfirm"],
            ["-Sw", "--needed", "--noconfirm", "--", "alice", "gtk4"],
            ["-S", "--needed", "--asdeps", "--noconfirm", "--", "alice", "gtk4"],
            ["-D", "--asexplicit", "--", "alice"]])
        self.assertEqual(world.installed, {"alice": "explicit", "gtk4": "dep"})

    def test_a_target_already_there_as_a_dependency_becomes_explicit(self):
        rig, world = self.world(installed={"bob": "dep", "charlie": "explicit"}, depends={"charlie": {"bob"}})
        world.builds = {0: {"bob-2-1-any.pkg.tar.zst": "bob"}}
        self.assertEqual(job(rig, "install-built", [build_arg("bob", TOOL, "bob"), "--target", "bob"]), 0)
        self.assertEqual([a[1:] for a in self.pacman_argvs(world)], [
            ["-U", "--noconfirm", "--", str(rig.helper.BUILDS / "0/out/bob-2-1-any.pkg.tar.zst")],
            ["-D", "--asexplicit", "--", "bob"]])
        self.assertEqual(world.installed, {"bob": "explicit", "charlie": "explicit"})

    def test_a_split_sibling_that_is_not_the_target_goes_in_as_a_dependency(self):
        rig, world = self.world(depends={"bob": {"bob-libs"}})
        world.builds = {0: {"bob-libs-1-1-any.pkg.tar.zst": "bob-libs", "bob-1-1-any.pkg.tar.zst": "bob"}}
        self.assertEqual(job(rig, "install-built", [build_arg("bob", TOOL, "bob-libs", "bob"), "--target", "bob"]), 0)
        self.assertEqual(world.installed, {"bob": "explicit", "bob-libs": "dep"})

    def test_a_reason_that_cannot_be_set_does_not_fail_the_install(self):
        rig, world = self.world()
        world.codes = {"-D": 1}
        world.builds = {0: {"bob-1-1-any.pkg.tar.zst": "bob", "bob-cli-1-1-any.pkg.tar.zst": "bob-cli"}}
        args = [build_arg("bob", TOOL, "bob", "bob-cli"), "--target", "bob"]
        code = job(rig, "install-built", args)
        self.assertEqual((code, rig.said[-1]), (0, {"done": {"unchanged": False}}))
        self.assertEqual(world.installed["bob"], "explicit")
        self.assertIn("bob-cli", world.installed)


class SystemFirst(BuiltCase):
    def test_the_upgrade_first_then_deps_and_builds_then_the_sweep(self):
        rig, world = self.world()
        world.builds = {0: {"bob-1-1-any.pkg.tar.zst": "bob"}}
        args = [build_arg("bob", TOOL, "bob"), "--repo", "cargo", "--target", "bob", "--system-first"]
        self.assertEqual(job(rig, "install-built", args), 0)
        self.assertEqual(self.pacman_argvs(world), [
            ["pacman", "-Sy", "--noconfirm"],
            ["pacman", "-Swu", "--noconfirm"],
            ["pacman", "-Su", "--needed", "--noconfirm"],
            ["pacman", "-Sw", "--needed", "--noconfirm", "--", "cargo"],
            ["pacman", "-S", "--needed", "--asdeps", "--noconfirm", "--", "cargo"],
            ["pacman", "-U", "--noconfirm", "--", str(rig.helper.BUILDS / "0/out/bob-1-1-any.pkg.tar.zst")],
            ["pacman", "-R", "--noconfirm", "--", "cargo"]])
        self.assertLess(world.popens.index(["pacman", "-Su", "--needed", "--noconfirm"]),
                        next(i for i, a in enumerate(world.popens) if a[0] == "systemd-run"))
        self.assertIn("freed", rig.said[-1]["done"])
        self.assertEqual(world.installed, {"bob": "explicit"})
        self.assertLess(world.runs.index(["pacman", "-Qq"]), world.runs.index(["pacman", "-Q"]))

    def test_without_it_nothing_upgrades_and_no_cache_is_swept(self):
        rig, world = self.world()
        world.builds = {0: {"bob-1-1-any.pkg.tar.zst": "bob"}}
        self.assertEqual(job(rig, "install-built", [build_arg("bob", TOOL, "bob"), "--target", "bob"]), 0)
        self.assertFalse([a for a in self.pacman_argvs(world) if a[1] in ("-Sy", "-Su", "-Swu")])
        self.assertEqual(rig.said[-1], {"done": {"unchanged": False}})
        self.assertNotIn(["pacman", "-Q"], world.runs)

    def test_a_failed_build_after_the_upgrade_takes_back_its_deps_and_leaves_the_rest_for_repair(self):
        rig, world = self.world()
        world.codes = {"build 0": 1}
        job(rig, "install-built", [build_arg("bob", TOOL, "bob"), "--repo", "cargo", "--target", "bob",
                                   "--system-first"])
        self.assertEqual(self.pacman_argvs(world)[-1], ["pacman", "-R", "--noconfirm", "--", "cargo"])
        self.assertEqual(world.installed, {})
        failed = rig.said[-1]["failed"]
        self.assertEqual((failed["code"], failed["unchanged"]), ("build_failed", False))

    def test_a_cancel_during_the_upgrade_download_builds_nothing(self):
        rig, world = self.world()
        rig.helper.HOOKS[0].write_text("")
        world.on_start = lambda argv: argv[1:2] == ["-Swu"] and self.jobs[-1].cancel()
        self.assertEqual(job(rig, "install-built", [build_arg("bob", TOOL, "bob"), "--target", "bob",
                                                    "--system-first"]), 1)
        self.assertEqual(self.built_argvs(world), [])
        self.assertEqual(rig.said[-1]["failed"]["code"], "canceled")


class CancelBuilt(BuiltCase):
    def cancel_at(self, world, flag):
        def start(argv):
            if flag in argv:
                self.jobs[-1].cancel()
        world.on_start = start

    def test_cancel_during_a_build_stops_its_unit_and_takes_back_the_deps(self):
        rig, world = self.world()
        rig.helper.HOOKS[0].write_text("")
        self.cancel_at(world, "--wait")
        args = [build_arg("bob", TOOL, "bob"), "--repo", "cargo", "gtk4", "--target", "bob"]
        self.assertEqual(job(rig, "install-built", args), 1)
        self.assertEqual(world.stopped, ["mars-store-lists.service", rig.helper.build_unit(0)])
        self.assertEqual(rig.kills, [])
        self.assertEqual(self.pacman_argvs(world)[-1], ["pacman", "-R", "--noconfirm", "--", "cargo", "gtk4"])
        self.assertEqual(world.installed, {})
        self.assertEqual(rig.said[-1]["failed"]["code"], "canceled")
        self.assertTrue(rig.said[-1]["failed"]["unchanged"])
        self.assertNotIn({"changing": True}, rig.said)
        self.assertFalse(rig.helper.JOB.exists())

    def test_cancel_in_the_deps_transaction_lets_it_end_then_takes_it_back(self):
        rig, world = self.world()
        rig.helper.HOOKS[0].write_text("")
        self.cancel_at(world, "--asdeps")
        args = [build_arg("bob", TOOL, "bob"), "--repo", "cargo", "--target", "bob"]
        self.assertEqual(job(rig, "install-built", args), 1)
        self.assertEqual(rig.kills, [])
        self.assertEqual(self.built_argvs(world), [])
        self.assertEqual(self.pacman_argvs(world)[-1], ["pacman", "-R", "--noconfirm", "--", "cargo"])
        self.assertEqual(rig.said[-1]["failed"]["code"], "canceled")
        self.assertTrue(rig.said[-1]["failed"]["unchanged"])

    def test_cancel_after_a_build_starts_no_further_build(self):
        rig, world = self.world()
        rig.helper.HOOKS[0].write_text("")
        world.builds = {0: {"alice-lib-1-1-any.pkg.tar.zst": "alice-lib"}}
        self.cancel_at(world, "--asdeps")
        args = [build_arg("alice-lib", LIB, "alice-lib"), build_arg("bob", TOOL, "bob"), "--target", "bob"]
        self.assertEqual(job(rig, "install-built", args), 1)
        self.assertEqual(len(self.built_argvs(world)), 1)
        self.assertEqual(self.pacman_argvs(world)[-1], ["pacman", "-R", "--noconfirm", "--", "alice-lib"])
        self.assertEqual(world.installed, {})
        failed = rig.said[-1]["failed"]
        self.assertEqual((failed["code"], failed["unchanged"]), ("canceled", True))

    def test_a_failed_take_back_after_a_cancel_says_canceled_and_changed(self):
        rig, world = self.world()
        rig.helper.HOOKS[0].write_text("")
        world.codes = {"-R": 1}
        self.cancel_at(world, "--wait")
        self.assertEqual(job(rig, "install-built", [build_arg("bob", TOOL, "bob"), "--repo", "cargo", "--target", "bob"]), 1)
        failed = rig.said[-1]["failed"]
        self.assertEqual((failed["code"], failed["unchanged"]), ("canceled", False))
        self.assertEqual(world.installed, {"cargo": "dep"})
        self.assertTrue(rig.helper.JOB.exists())

    def test_cancel_once_the_app_itself_installs_is_ignored(self):
        rig, world = self.world()
        rig.helper.HOOKS[0].write_text("")
        world.builds = {0: {"bob-1-1-any.pkg.tar.zst": "bob"}}
        self.cancel_at(world, "-U")
        self.assertEqual(job(rig, "install-built", [build_arg("bob", TOOL, "bob"), "--target", "bob"]), 0)
        self.assertEqual(rig.kills, [])
        self.assertFalse(self.jobs[-1].canceled)
        self.assertEqual(world.installed, {"bob": "explicit"})
        self.assertEqual(rig.said[-1], {"done": {"unchanged": False}})


class UpdateBuilt(BuiltCase):
    LIB_FILE, TOOL_FILE, APP_FILE = ({f"{n}-2-1-any.pkg.tar.zst": n} for n in ("alice-lib", "bob", "charlie"))
    BUILDS = [build_arg("alice-lib", LIB, "alice-lib"), build_arg("bob", TOOL, "bob"),
              build_arg("charlie", APP, "charlie")]

    def three(self, **kwargs):
        rig, world = self.world(installed={"alice-lib": "dep", "bob": "explicit", "charlie": "explicit"},
                                **kwargs)
        rig.helper.HOOKS[0].write_text("")
        world.depends = {"bob": {"alice-lib"}, **world.depends}
        world.builds = {0: self.LIB_FILE, 1: self.TOOL_FILE, 2: self.APP_FILE}
        return rig, world

    def installs(self, world):
        return [[Path(a).name for a in argv[argv.index("--") + 1:]] for argv in world.popens if argv[1] == "-U"]

    def test_it_takes_builds_then_repo_names_then_system_first(self):
        helper = self.rig().helper
        call = helper.parse(["update-built", *self.BUILDS[:2], "--repo", "gtk4", "a@b", "--system-first"])
        self.assertEqual(call, ("update-built", ["gtk4", "a@b"],
                                [("alice-lib", LIB, ["alice-lib"]), ("bob", TOOL, ["bob"])], [], True, False, [], []))
        call = helper.parse(["update-built", self.BUILDS[0]])
        self.assertEqual((call.names, call.system_first), ([], False))

    def test_hostile_and_misplaced_arguments_are_refused(self):
        helper = self.rig().helper
        tool = self.BUILDS[1]
        for args in ([], ["bob"], ["--system-first"], ["--repo", "gtk4"], [tool, "--repo"],
                     [tool, "--repo", "--system-first"], [tool, "--system-first", "--repo", "gtk4"],
                     [tool, "--repo", "a", "--repo", "b"], [tool, "gtk4"], [tool, "--target", "bob"],
                     [tool, "--repo", "gtk4", "--target", "bob"], [tool, "--start", "bob.service"],
                     [tool, "--join", "bob"], [tool, "--anyway"], ["--anyway", tool], ["--", tool],
                     [tool, "--system-first", "--system-first"], [tool, build_arg("bob", LIB, "bob-cli")],
                     [tool, "--repo", tool], ["../bob@" + TOOL + "/bob"], ["bob@HEAD/bob"],
                     ["bob@" + TOOL + "/bob\n"], ["bob@" + TOOL + "/--root=x"], ["-bob@" + TOOL + "/bob"],
                     [build_arg("bob", TOOL, *(f"pkg{i}" for i in range(500)))]):
            self.assertIsNone(helper.parse(["update-built", *args]), args)
        for name in BAD_NAMES:
            self.assertIsNone(helper.parse(["update-built", tool, "--repo", name]), name)
            self.assertIsNone(helper.parse(["update-built", build_arg("bob", TOOL, name)]), name)

    def test_each_build_in_order_every_package_keeping_its_reason(self):
        rig, world = self.three()
        self.assertEqual(job(rig, "update-built", [*self.BUILDS, "--repo", "cargo"]), 0)
        built = rig.helper.BUILDS
        self.assertEqual(self.pacman_argvs(world), [
            ["pacman", "-Sy", "--noconfirm"],
            ["pacman", "-Sw", "--needed", "--noconfirm", "--", "cargo"],
            ["pacman", "-S", "--needed", "--asdeps", "--noconfirm", "--", "cargo"],
            ["pacman", "-U", "--noconfirm", "--", str(built / "0/out/alice-lib-2-1-any.pkg.tar.zst")],
            ["pacman", "-U", "--noconfirm", "--", str(built / "1/out/bob-2-1-any.pkg.tar.zst")],
            ["pacman", "-U", "--noconfirm", "--", str(built / "2/out/charlie-2-1-any.pkg.tar.zst")],
            ["pacman", "-R", "--noconfirm", "--", "cargo"]])
        self.assertEqual(world.installed, {"alice-lib": "dep", "bob": "explicit", "charlie": "explicit"})
        self.assertEqual([said["building"] for said in rig.said if "building" in said],
                         ["alice-lib", "bob", "charlie"])
        self.assertEqual(rig.said[-1], {"done": {"unchanged": False, "not_built": []}})
        self.assertFalse(built.exists())
        self.assertFalse(rig.helper.JOB.exists())

    def test_a_new_dependency_goes_in_as_one_and_so_does_a_new_split_sibling(self):
        rig, world = self.world(installed={"bob": "explicit"}, depends={"bob": {"alice-lib", "bob-libs"}})
        world.builds = {0: self.LIB_FILE, 1: {**self.TOOL_FILE, "bob-libs-2-1-any.pkg.tar.zst": "bob-libs"}}
        self.assertEqual(job(rig, "update-built", [self.BUILDS[0], build_arg("bob", TOOL, "bob", "bob-libs")]), 0)
        first = next(a for a in self.pacman_argvs(world) if a[1] == "-U")
        self.assertIn("--asdeps", first)
        self.assertIn(["pacman", "-D", "--asdeps", "--", "bob-libs"], self.pacman_argvs(world))
        self.assertEqual(world.installed, {"bob": "explicit", "alice-lib": "dep", "bob-libs": "dep"})

    def test_a_package_that_was_not_there_and_nothing_needs_does_not_stay(self):
        rig, world = self.world(installed={"bob": "explicit"})
        world.builds = {0: self.LIB_FILE}
        self.assertEqual(job(rig, "update-built", [self.BUILDS[0]]), 0)
        self.assertEqual(world.installed, {"bob": "explicit"})

    def test_a_failed_build_is_named_and_the_later_ones_go_on(self):
        rig, world = self.three()
        world.codes = {"build 1": 1}
        self.assertEqual(job(rig, "update-built", self.BUILDS), 0)
        self.assertEqual(self.installs(world), [["alice-lib-2-1-any.pkg.tar.zst"], ["charlie-2-1-any.pkg.tar.zst"]])
        self.assertEqual(rig.said[-1], {"done": {"unchanged": False, "not_built": ["bob"]}})

    def test_a_build_that_fails_for_want_of_space_or_makes_another_package_is_not_built_either(self):
        rig, world = self.three()
        world.codes = {"build 0": 1}
        world.build_output = ["error: no space left on device"]
        world.builds[1] = {"bob-2-1-any.pkg.tar.zst": "glibc"}
        self.assertEqual(job(rig, "update-built", self.BUILDS), 0)
        self.assertEqual(self.installs(world), [["charlie-2-1-any.pkg.tar.zst"]])
        self.assertEqual(rig.said[-1]["done"]["not_built"], ["alice-lib", "bob"])

    def test_every_build_failing_still_ends_done_and_unchanged(self):
        rig, world = self.three()
        world.codes = {f"build {n}": 1 for n in range(3)}
        self.assertEqual(job(rig, "update-built", [*self.BUILDS, "--repo", "cargo"]), 0)
        self.assertEqual(rig.said[-1], {"done": {"unchanged": True, "not_built": ["alice-lib", "bob", "charlie"]}})
        self.assertNotIn("cargo", world.installed)
        self.assertFalse(rig.helper.JOB.exists())

    def test_an_install_pacman_refuses_counts_as_not_built(self):
        rig, world = self.three()
        world.codes = {"-U": 1}
        self.assertEqual(job(rig, "update-built", self.BUILDS), 0)
        self.assertEqual(len(self.built_argvs(world)), 3)
        self.assertEqual(rig.said[-1]["done"]["not_built"], ["alice-lib", "bob", "charlie"])

    def test_a_pacman_killed_partway_fails_the_job_and_leaves_it_for_repair(self):
        rig, world = self.three()
        world.codes = {"-U": -signal.SIGTERM}
        self.assertEqual(job(rig, "update-built", self.BUILDS), 1)
        self.assertEqual(len(self.built_argvs(world)), 1)
        failed = rig.said[-1]["failed"]
        self.assertEqual((failed["code"], failed["unchanged"]), ("pacman_failed", False))
        self.assertTrue(failed["msg"].endswith("Repair finishes the job."))
        self.assertTrue(rig.helper.JOB.exists())

    def test_system_first_does_what_update_does_before_the_first_build(self):
        hw = "/usr/lib/mars/root/hw"
        rig, world = self.three()
        world.installed["mars-system"] = "explicit"
        world.outputs[(hw, "plan")] = "install mars-hw-alice\n"
        for version in (1, 2, 3):
            (rig.cache / f"gone-{version}-1-any.pkg.tar.zst").write_bytes(b"g" * 10)
        world.on_start = lambda argv: argv[0] == "systemd-run" and self.assertEqual(list(rig.cache.iterdir()), [])
        self.assertEqual(job(rig, "update-built", [*self.BUILDS, "--repo", "cargo", "--system-first"]), 0)
        self.assertEqual([a[1:] for a in self.pacman_argvs(world)][:6], [
            ["-Sy", "--noconfirm"], ["-Swu", "--noconfirm"], ["-Su", "--needed", "--noconfirm"],
            ["-S", "--needed", "--noconfirm", "--", "mars-hw-alice"],
            ["-Sw", "--needed", "--noconfirm", "--", "cargo"],
            ["-S", "--needed", "--asdeps", "--noconfirm", "--", "cargo"]])
        self.assertEqual(rig.said[-1], {"done": {"unchanged": False, "freed": 30, "not_built": []}})
        self.assertIn("mars-hw-alice", world.installed)

    def test_a_failed_upgrade_builds_nothing_and_fails(self):
        rig, world = self.three()
        world.codes = {"-Su": 1}
        self.assertEqual(job(rig, "update-built", [*self.BUILDS, "--system-first"]), 1)
        self.assertEqual(self.built_argvs(world), [])
        self.assertEqual(rig.said[-1]["failed"]["code"], "pacman_failed")

    def cancel_at(self, world, wanted):
        world.on_start = lambda argv: wanted(argv) and self.jobs[-1].cancel()

    def test_a_cancel_in_the_first_build_stops_everything_unchanged(self):
        rig, world = self.three()
        self.cancel_at(world, lambda argv: argv[0] == "systemd-run")
        self.assertEqual(job(rig, "update-built", [*self.BUILDS, "--repo", "cargo"]), 1)
        self.assertEqual(world.stopped[-1], rig.helper.build_unit(0))
        self.assertEqual((len(self.built_argvs(world)), self.installs(world)), (1, []))
        self.assertNotIn("cargo", world.installed)
        self.assertEqual(rig.said[-1]["failed"], {"code": "canceled", "unchanged": True,
                                                  "msg": "Canceled. Your system is unchanged."})

    def test_sigterm_to_the_job_cancels_it_so_no_other_build_starts(self):
        rig, world = self.three()

        def terminated(argv):
            if argv[0] == "systemd-run":
                before = set(threading.enumerate())
                rig.handlers[signal.SIGTERM](signal.SIGTERM, None)
                for thread in set(threading.enumerate()) - before:
                    thread.join(10)
        world.on_start = terminated
        self.assertEqual(job(rig, "update-built", self.BUILDS), 1)
        self.assertEqual((len(self.built_argvs(world)), self.installs(world)), (1, []))
        self.assertEqual(rig.said[-1]["failed"]["code"], "canceled")

    def assert_stopped_after_updates(self, rig):
        self.assertEqual(rig.said[-1]["failed"], {"code": "canceled", "unchanged": False,
                                                  "msg": rig.helper.CANCELED_AFTER_UPDATES})
        self.assertFalse(rig.helper.JOB.exists())
        self.assertFalse(rig.helper.BUILDS.exists())

    def test_a_cancel_in_a_later_build_stops_it_and_keeps_what_was_updated(self):
        rig, world = self.three()
        self.cancel_at(world, lambda argv: argv[0] == "systemd-run" and "mars-store-build/1" in " ".join(argv))
        self.assertEqual(job(rig, "update-built", self.BUILDS), 1)
        self.assertEqual(world.stopped[-1], rig.helper.build_unit(1))
        self.assertEqual((len(self.built_argvs(world)), self.installs(world)), (2, [["alice-lib-2-1-any.pkg.tar.zst"]]))
        self.assertLess(rig.said.index({"changing": True}), rig.said.index({"changing": False}))
        self.assert_stopped_after_updates(rig)

    def test_a_cancel_while_pacman_changes_the_system_waits_for_it_then_stops(self):
        for wanted, args, builds in ((lambda argv: argv[1] == "-U", self.BUILDS, 1),
                                     (lambda argv: argv[1] == "-Su", [*self.BUILDS, "--system-first"], 0)):
            rig, world = self.three()
            self.cancel_at(world, wanted)
            self.assertEqual(job(rig, "update-built", args), 1)
            self.assertEqual(rig.kills, [])
            self.assertEqual(len(self.built_argvs(world)), builds)
            self.assert_stopped_after_updates(rig)

    def test_a_cancel_in_the_last_install_changes_nothing_about_it(self):
        rig, world = self.three()
        self.cancel_at(world, lambda argv: argv[1] == "-U" and "charlie" in argv[-1])
        self.assertEqual(job(rig, "update-built", self.BUILDS), 0)
        self.assertEqual(rig.said[-1], {"done": {"unchanged": False, "not_built": []}})


class NoteBuilt(BuiltCase):
    ALICE, BOB = f"alice-lib 2-1 1700000001 alice-lib {LIB}\n", f"bob 2-1 1700000002 bob {TOOL}\n"

    def two(self):
        rig, world = self.world(installed={"alice-lib": "explicit", "bob": "explicit"})
        world.builds = {0: UpdateBuilt.LIB_FILE, 1: UpdateBuilt.TOOL_FILE}
        return rig, world

    def test_an_update_notes_the_base_commit_version_and_build_date_of_each_package(self):
        rig, world = self.two()
        self.assertEqual(job(rig, "update-built", UpdateBuilt.BUILDS[:2]), 0)
        self.assertEqual(rig.helper.BUILT.read_text(), self.ALICE + self.BOB)
        self.assertEqual(rig.helper.BUILT.stat().st_mode & 0o777, 0o644)

    def test_an_install_notes_its_dependencies_and_every_package_of_a_split_base(self):
        rig, world = self.world(depends={"bob": {"alice-lib"}})
        world.builds = {0: UpdateBuilt.LIB_FILE, 1: {**UpdateBuilt.TOOL_FILE, "bob-cli-2-1-any.pkg.tar.zst": "bob-cli"}}
        args = [build_arg("alice-lib", LIB, "alice-lib"), build_arg("bob", TOOL, "bob", "bob-cli"), "--target", "bob"]
        self.assertEqual(job(rig, "install-built", args), 0)
        self.assertEqual(rig.helper.BUILT.read_text(),
                         self.ALICE + self.BOB + f"bob-cli 2-1 1700000003 bob {TOOL}\n")

    def test_a_new_build_takes_the_place_of_the_old_line_and_gone_packages_and_damage_go(self):
        rig, world = self.two()
        world.installed["dave"] = "explicit"
        kept = f"dave 1-1 1600000000 dave {APP}\n"
        rig.helper.BUILT.write_text(f"bob 1-1 1600000000 bob {APP}\ncharlie 1-1 1600000000 charlie {APP}\n"
                                    f"{kept}dave\n../x 1 1 x {APP}\n\0\xff\n", encoding="latin-1")
        self.assertEqual(job(rig, "update-built", UpdateBuilt.BUILDS[:2]), 0)
        self.assertEqual(rig.helper.BUILT.read_text(), kept + self.ALICE + self.BOB)

    def test_a_build_that_was_not_installed_keeps_the_line_of_the_one_that_is(self):
        rig, world = self.two()
        old = f"bob 1-1 1600000000 bob {APP}\n"
        rig.helper.BUILT.write_text(old)
        world.codes = {"build 1": 1}
        self.assertEqual(job(rig, "update-built", UpdateBuilt.BUILDS[:2]), 0)
        self.assertEqual(rig.helper.BUILT.read_text(), old + self.ALICE)

    def test_a_link_in_its_place_is_neither_read_nor_written_through(self):
        rig, world = self.two()
        outside = rig.root.path / "outside"
        outside.write_text(f"bob 1-1 1600000000 bob {APP}\n")
        rig.helper.BUILT.symlink_to(outside)
        self.assertEqual(job(rig, "update-built", UpdateBuilt.BUILDS[:1]), 0)
        self.assertEqual(outside.read_text(), f"bob 1-1 1600000000 bob {APP}\n")
        self.assertFalse(rig.helper.BUILT.is_symlink())
        self.assertEqual(rig.helper.BUILT.read_text(), self.ALICE)

    def test_a_line_that_cannot_be_written_leaves_the_update_done(self):
        def full(path, text):
            if path == rig.helper.BUILT:
                raise OSError("No space left on device")
            write_file(path, text)
        rig, world = self.two()
        write_file = rig.helper.write_file
        rig.helper.write_file = full
        self.assertEqual(job(rig, "update-built", UpdateBuilt.BUILDS[:2]), 0)
        self.assertEqual(rig.said[-1], {"done": {"unchanged": False, "not_built": []}})
        self.assertTrue(any("couldn't note what bob was built from" in said.get("log", "") for said in rig.said))

    def test_the_newest_lines_stay_when_there_are_too_many(self):
        rig, world = self.two()
        rig.helper.MOST_BUILT = 1
        self.assertEqual(job(rig, "update-built", UpdateBuilt.BUILDS[:2]), 0)
        self.assertEqual(rig.helper.BUILT.read_text(), self.BOB)


DRIVER = "libfprint-egismoc-sdcp"
DRIVER_INFO = (f"Name            : {DRIVER}\nVersion         : 1.94.9-1\n"
               "Description     : Name: a driver\n"
               "Provides        : libfprint  libfprint-2.so=2-64\nConflicts With  : libfprint\n")
STOCK_INFO = ("Name            : libfprint\nVersion         : 1.94.9-2\n"
              "Provides        : libfprint-2.so=2-64\nConflicts With  : None\n")
FPRINTD_INFO = ("Name            : fprintd\nVersion         : 1.94.4-1\nProvides        : None\n"
                "Conflicts With  : None\n")


class Replace(StoreCase):
    ASKING = ("pacman", "-S", "--needed", "--noconfirm", "--ask=4", "--", DRIVER)
    PROBE = ("/usr/lib/mars/root/store-lock-check", "replacing", "--probe")

    def replace_rig(self, installed="libfprint\nfprintd\n", outputs=None, probe=3, **kwargs):
        given = {("pacman", "-Qq"): installed, self.PROBE: Completed("", probe),
                 ("pacman", "-Sp", "--needed", "--noconfirm", "--print-format", "%n", "--", DRIVER): f"{DRIVER}\n",
                 ("pacman", "-Si", "--", DRIVER): DRIVER_INFO,
                 ("pacman", "-Qi", "--", "libfprint"): STOCK_INFO,
                 ("pacman", "-Qi", "--", "fprintd"): FPRINTD_INFO,
                 ("pacman", "-Qi", "--", "libfprint", "fprintd"): STOCK_INFO + "\n" + FPRINTD_INFO}
        given.update(outputs or {})
        rig = self.rig(outputs=given, **kwargs)
        rig.helper.HOOKS[0].write_text("")
        rig.helper.CONFLICT_HOOKS[0].write_text("")
        self.listed = []
        self.records = []
        run = rig.helper.Job.run
        def noting(job, argv, *args, **kwargs):
            if f"--ask={rig.helper.ASK_REMOVE_CONFLICTING}" in argv:
                self.listed.append(rig.helper.REPLACING.read_text())
            if argv[:2] in (["pacman", "-Sw"], ["pacman", "-S"]):
                self.records.append((argv[1], json.loads(rig.helper.JOB.read_text()).get("replace")))
            return run(job, argv, *args, **kwargs)
        rig.helper.Job.run = noting
        return rig

    def asked(self, rig):
        return [argv for argv in rig.pacman_calls() if argv == list(self.ASKING)]

    def test_the_rig_keeps_every_run_path_in_its_own_folder(self):
        rig = self.rig()
        for path in (rig.helper.RUN, rig.helper.REPLACING, rig.helper.JOB, *rig.helper.CONFLICT_HOOKS):
            self.assertTrue(str(path).startswith(str(rig.root.path)), path)

    def test_parse_splits_the_packages_from_what_they_replace(self):
        helper = self.rig().helper
        self.assertEqual(helper.parse(["replace", "alice", "bob", "--replacing", "charlie"]),
                         ("replace", ["alice", "bob"], [], ["charlie"], False, False, [], []))
        self.assertEqual(helper.parse(["replace", "alice", "--replacing", "charlie", "--system-first"]),
                         ("replace", ["alice"], [], ["charlie"], True, False, [], []))

    def test_parse_refuses_a_replace_without_both_halves_or_with_bad_names(self):
        helper = self.rig().helper
        for args in (["replace", "alice"], ["replace", "--replacing", "bob"], ["replace", "alice", "--replacing"],
                     ["replace", "alice", "--replacing", "bob", "--replacing", "charlie"],
                     ["replace", "alice", "--replacing", "alice"], ["replace", "alice", "--replacing=bob"],
                     ["install", "alice", "--replacing", "bob"], ["update", "alice", "--replacing", "bob"],
                     ["replace", "alice", "--replacing", "--system-first"],
                     ["replace", "alice", "--system-first", "--replacing", "bob"],
                     ["replace", "alice", "--replacing", "bob", "--system-first", "--system-first"]):
            self.assertIsNone(helper.parse(args), args)
        for name in BAD_NAMES:
            self.assertIsNone(helper.parse(["replace", "alice", "--replacing", name]), name)
            self.assertIsNone(helper.parse(["replace", name, "--replacing", "bob"]), name)

    def test_an_allowed_replace_upgrades_then_installs_with_only_conflicts_answered_yes(self):
        rig = self.replace_rig()
        self.assertEqual(job(rig, "replace", [DRIVER, "--replacing", "libfprint", "--system-first"]), 0)
        self.assertEqual(rig.pacman_calls(), [
            ["pacman", "-Sy", "--noconfirm"],
            ["pacman", "-Swu", "--noconfirm"],
            ["pacman", "-Su", "--needed", "--noconfirm"],
            ["pacman", "-Sw", "--needed", "--noconfirm", "--", DRIVER],
            list(self.ASKING)])
        self.assertEqual(self.listed, ["libfprint\n"])
        self.assertFalse(rig.helper.REPLACING.exists())
        self.assertFalse(rig.helper.JOB.exists())
        self.assertIn("freed", rig.said[-1]["done"])

    def test_a_replace_on_a_current_system_runs_no_upgrade(self):
        rig = self.replace_rig()
        self.assertEqual(job(rig, "replace", [DRIVER, "--replacing", "libfprint"]), 0)
        self.assertEqual(rig.pacman_calls(), [
            ["pacman", "-Sw", "--needed", "--noconfirm", "--", DRIVER],
            list(self.ASKING)])
        self.assertEqual(self.listed, ["libfprint\n"])
        self.assertEqual(rig.said[-1], {"done": {"unchanged": True}})

    def test_the_job_names_the_replace_only_once_its_transaction_is_about_to_run(self):
        rig = self.replace_rig()
        self.assertEqual(job(rig, "replace", [DRIVER, "--replacing", "libfprint"]), 0)
        self.assertEqual(self.records, [
            ("-Sw", None), ("-S", {"names": [DRIVER], "replacing": ["libfprint"]})])

    def test_an_upgrade_that_fails_before_the_replace_leaves_no_replace_for_repair(self):
        broke = (["mars-store: changing", "(1/2) upgrading glibc", "error: something broke"], 1)
        rig = self.replace_rig(popen={("pacman", "-Su", "--needed", "--noconfirm"): broke})
        self.assertEqual(job(rig, "replace", [DRIVER, "--replacing", "libfprint", "--system-first"]), 1)
        self.assertEqual(self.asked(rig), [])
        self.assertTrue(rig.said[-1]["failed"]["msg"].endswith("Repair finishes the job."))
        record = json.loads(rig.helper.JOB.read_text())
        self.assertNotIn("replace", record)
        rig.sub.popen_script.clear()
        rig.helper.job_locked = lambda: True
        self.assertIsNone(rig.helper.unfinished_replace())
        self.assertEqual(job(rig, "repair", []), 0)
        self.assertEqual(self.asked(rig), [])
        self.assertFalse(any(a.startswith("--ask") for argv in rig.pacman_calls() for a in argv))

    def test_a_replace_transaction_that_never_began_takes_its_record_back(self):
        refusal = (["mars-store: not one the plan replaces: ufw"], 1)
        rig = self.replace_rig(popen={self.ASKING: refusal})
        rig.helper.STATE.mkdir()
        rig.helper.RUN.mkdir(parents=True, exist_ok=True)
        carried = {"names": [DRIVER], "replacing": ["libfprint"]}
        rig.helper.JOB.write_text(json.dumps({"verb": "repair", "names": [], "replace": carried}))
        job_ = rig.helper.Job()
        job_.call = rig.helper.parse(["replace", DRIVER, "--replacing", "libfprint"])
        with self.assertRaises(rig.helper.Failed):
            rig.helper.replace_packages(job_, [DRIVER], ["libfprint"])
        self.assertEqual(self.records[-1], ("-S", carried))
        self.assertNotIn("replace", json.loads(rig.helper.JOB.read_text()))

    def test_the_way_back_is_allowed_by_the_installed_driver_conflicting_with_the_stock_one(self):
        back = ("pacman", "-S", "--needed", "--noconfirm", "--ask=4", "--", "libfprint")
        rig = self.replace_rig(installed=f"{DRIVER}\nfprintd\n", outputs={
            ("pacman", "-Sp", "--needed", "--noconfirm", "--print-format", "%n", "--", "libfprint"): "libfprint\n",
            ("pacman", "-Si", "--", "libfprint"): STOCK_INFO,
            ("pacman", "-Qi", "--", DRIVER): DRIVER_INFO})
        self.assertEqual(job(rig, "replace", ["libfprint", "--replacing", DRIVER]), 0)
        self.assertEqual(rig.pacman_calls()[-1], list(back))
        self.assertEqual(self.listed, [f"{DRIVER}\n"])

    def test_only_installed_packages_are_listed_for_the_hook(self):
        rig = self.replace_rig(installed="fprintd\n")
        job(rig, "replace", [DRIVER, "--replacing", "libfprint", "ufw"])
        self.assertEqual(self.listed, [""])

    def test_a_named_package_nothing_conflicts_with_refuses_the_replace(self):
        rig = self.replace_rig()
        self.assertEqual(job(rig, "replace", [DRIVER, "--replacing", "libfprint", "fprintd"]), 1)
        self.assertEqual(self.asked(rig), [])
        self.assertEqual(self.listed, [])
        failed = rig.said[-1]["failed"]
        self.assertEqual(failed["code"], "conflict")
        self.assertIn("Couldn't replace fprintd", failed["msg"])
        self.assertIn("Nothing was replaced.", failed["msg"])
        self.assertNotIn("Repair", failed["msg"])

    def test_a_conflict_outside_its_version_bound_is_no_conflict(self):
        bounded = DRIVER_INFO.replace("Conflicts With  : libfprint", "Conflicts With  : libfprint<1.90")
        rig = self.replace_rig(outputs={("pacman", "-Si", "--", DRIVER): bounded,
                                        ("vercmp", "1.94.9-2", "1.90"): "1\n"})
        self.assertEqual(job(rig, "replace", [DRIVER, "--replacing", "libfprint"]), 1)
        self.assertEqual(self.asked(rig), [])

    def test_a_package_the_replace_installs_is_never_one_it_replaces(self):
        rig = self.replace_rig(outputs={
            ("pacman", "-Sp", "--needed", "--noconfirm", "--print-format", "%n", "--", DRIVER): f"{DRIVER}\nlibfprint\n",
            ("pacman", "-Si", "--", DRIVER, "libfprint"): DRIVER_INFO + "\n" + STOCK_INFO})
        self.assertEqual(job(rig, "replace", [DRIVER, "--replacing", "libfprint"]), 1)
        self.assertEqual(self.asked(rig), [])

    def test_a_conflict_the_hook_refuses_fails_as_a_clash_and_leaves_no_list(self):
        refusal = (["mars-store: not one the plan replaces: ufw",
                    "error: command failed to execute correctly"], 1)
        rig = self.replace_rig(popen={self.ASKING: refusal})
        self.assertEqual(job(rig, "replace", [DRIVER, "--replacing", "libfprint"]), 1)
        self.assertEqual(rig.said[-1]["failed"]["code"], "conflict")
        self.assertTrue(rig.said[-1]["failed"]["unchanged"])
        self.assertFalse(rig.helper.REPLACING.exists())

    def test_a_refusal_after_an_upgrade_that_changed_says_nothing_was_replaced_and_leaves_no_job(self):
        refusal = (["mars-store: not one the plan replaces: ufw"], 1)
        upgraded = (["mars-store: changing", "(1/1) upgrading glibc"], 0)
        rig = self.replace_rig(popen={self.ASKING: refusal,
                                      ("pacman", "-Su", "--needed", "--noconfirm"): upgraded})
        self.assertEqual(job(rig, "replace", [DRIVER, "--replacing", "libfprint", "--system-first"]), 1)
        failed = rig.said[-1]["failed"]
        self.assertFalse(failed["unchanged"])
        self.assertEqual(failed["msg"], "This clashes with software that's already installed. Nothing was replaced.")
        self.assertFalse(rig.helper.JOB.exists())

    def test_a_replace_cut_off_once_begun_leaves_it_for_repair(self):
        begun = (["mars-store: changing", "(1/2) removing libfprint", "error: something broke"], 1)
        rig = self.replace_rig(popen={self.ASKING: begun})
        self.assertEqual(job(rig, "replace", [DRIVER, "--replacing", "libfprint"]), 1)
        self.assertTrue(rig.said[-1]["failed"]["msg"].endswith("Repair finishes the job."))
        record = json.loads(rig.helper.JOB.read_text())
        self.assertEqual(record["replace"], {"names": [DRIVER], "replacing": ["libfprint"]})

    def test_repair_runs_a_cut_off_replace_again_under_the_same_list(self):
        rig = self.replace_rig()
        rig.helper.STATE.mkdir()
        rig.helper.JOB.write_text(json.dumps({"verb": "replace", "names": [DRIVER], "started": 1,
                                              "replace": {"names": [DRIVER], "replacing": ["libfprint"]}}))
        self.assertEqual(job(rig, "repair", []), 0)
        self.assertEqual(self.asked(rig), [list(self.ASKING)])
        self.assertEqual(self.listed, ["libfprint\n"])
        self.assertFalse(rig.helper.JOB.exists())

    def test_repair_finishes_the_replace_before_its_upgrade(self):
        rig = self.replace_rig(installed="fprintd\n")
        rig.helper.STATE.mkdir()
        rig.helper.JOB.write_text(json.dumps({"verb": "replace", "names": [DRIVER], "started": 1,
                                              "replace": {"names": [DRIVER], "replacing": ["libfprint"]}}))
        self.assertEqual(job(rig, "repair", []), 0)
        calls = rig.pacman_calls()
        self.assertLess(calls.index(list(self.ASKING)), calls.index(["pacman", "-Sy", "--noconfirm"]))

    def test_an_upgrade_failing_after_the_replace_finished_carries_it_no_more(self):
        rig = self.replace_rig(popen={("pacman", "-Sy", "--noconfirm"): (["error: failed to synchronize all databases (download library error)"], 1)})
        rig.helper.STATE.mkdir()
        carried = {"names": [DRIVER], "replacing": ["libfprint"]}
        rig.helper.JOB.write_text(json.dumps({"verb": "replace", "names": [DRIVER], "replace": carried}))
        rig.helper.Job.unchanged = lambda job: False
        self.assertEqual(job(rig, "repair", []), 1)
        self.assertEqual(self.asked(rig), [list(self.ASKING)])
        self.assertEqual(rig.said[-1]["failed"]["code"], "download_failed")
        self.assertNotIn("replace", json.loads(rig.helper.JOB.read_text()))

    def test_a_repair_stopped_before_its_replace_still_carries_it(self):
        rig = self.replace_rig()
        rig.helper.UNDO.write_text("")
        unlock = (str(rig.helper.UNDO), "unlock", "--noconfirm")
        rig.sub.popen_script[unlock] = (["error: unable to lock database"], 1)
        rig.helper.STATE.mkdir()
        carried = {"names": [DRIVER], "replacing": ["libfprint"]}
        rig.helper.JOB.write_text(json.dumps({"verb": "replace", "names": [DRIVER], "replace": carried}))
        rig.helper.Job.unchanged = lambda job: False
        self.assertEqual(job(rig, "repair", []), 1)
        self.assertEqual(rig.said[-1]["failed"]["code"], "busy")
        self.assertEqual(self.asked(rig), [])
        self.assertEqual(json.loads(rig.helper.JOB.read_text())["replace"], carried)

    def test_a_canceled_repair_replace_still_carries_it(self):
        rig = self.replace_rig()
        rig.helper.STATE.mkdir()
        carried = {"names": [DRIVER], "replacing": ["libfprint"]}
        rig.helper.JOB.write_text(json.dumps({"verb": "replace", "names": [DRIVER], "replace": carried}))
        rig.helper.Job.unchanged = lambda job: False
        run = rig.helper.Job.run
        def canceling(job_, argv, *args, **kwargs):
            if argv[:2] == ["pacman", "-Sw"]:
                job_.canceled = True
            return run(job_, argv, *args, **kwargs)
        rig.helper.Job.run = canceling
        self.assertEqual(job(rig, "repair", []), 1)
        self.assertEqual(rig.said[-1]["failed"]["code"], "canceled")
        self.assertEqual(json.loads(rig.helper.JOB.read_text())["replace"], carried)

    def test_a_repair_that_cannot_replace_says_plainly_it_did_not_happen(self):
        rig = self.replace_rig(installed="fprintd\n", probe=0)
        rig.helper.STATE.mkdir()
        rig.helper.JOB.write_text(json.dumps({"verb": "replace", "names": [DRIVER],
                                              "replace": {"names": [DRIVER], "replacing": ["libfprint"]}}))
        self.assertEqual(job(rig, "repair", []), 1)
        self.assertEqual(self.asked(rig), [])
        self.assertEqual(rig.said[-1]["failed"]["msg"],
                         f"The replace didn't happen: {DRIVER} isn't installed, and libfprint is gone too. "
                         f"Install {DRIVER}, or put libfprint back. Your system is unchanged.")
        self.assertFalse(rig.helper.JOB.exists())

    def test_the_cut_off_message_reads_right_for_one_name_and_several(self):
        helper = self.rig().helper
        self.assertEqual(helper.not_replaced(["alice"], []), "The replace didn't happen: alice isn't installed.")
        self.assertEqual(helper.not_replaced(["alice", "bob"], ["charlie", "dave", "eve"]),
                         "The replace didn't happen: alice and bob aren't installed, and charlie, dave "
                         "and eve are gone too. Install alice and bob, or put charlie, dave and eve back.")

    def test_only_the_first_repo_entry_of_a_name_counts(self):
        plain = DRIVER_INFO.replace("Conflicts With  : libfprint", "Conflicts With  : None")
        rig = self.replace_rig(outputs={("pacman", "-Si", "--", DRIVER): plain + "\n" + DRIVER_INFO})
        self.assertEqual(job(rig, "replace", [DRIVER, "--replacing", "libfprint"]), 1)
        self.assertEqual(self.asked(rig), [])
        rig = self.replace_rig(outputs={("pacman", "-Si", "--", DRIVER): DRIVER_INFO + "\n" + plain})
        self.assertEqual(job(rig, "replace", [DRIVER, "--replacing", "libfprint"]), 0)
        self.assertEqual(rig.helper.package_info(["-Si", "--", DRIVER])[0]["conflicts"], ["libfprint"])
        self.assertEqual(len(rig.helper.package_info(["-Si", "--", DRIVER])), 1)

    def test_a_job_record_with_bad_names_carries_no_replace(self):
        rig = self.replace_rig()
        rig.helper.STATE.mkdir()
        for replace in ({"names": ["-rf"], "replacing": ["libfprint"]}, {"names": [DRIVER], "replacing": []},
                        {"names": [DRIVER], "replacing": [DRIVER]}, {"names": DRIVER, "replacing": "libfprint"},
                        ["libfprint"], None):
            rig.helper.JOB.write_text(json.dumps({"verb": "replace", "replace": replace}))
            self.assertIsNone(rig.helper.unfinished_replace(), replace)
        rig.helper.JOB.write_text("not json")
        self.assertIsNone(rig.helper.unfinished_replace())

    def test_without_the_conflicts_hook_nothing_runs(self):
        rig = self.replace_rig()
        rig.helper.CONFLICT_HOOKS[0].unlink()
        self.assertEqual(job(rig, "replace", [DRIVER, "--replacing", "libfprint"]), 1)
        self.assertEqual(rig.pacman_calls(), [])
        self.assertEqual(rig.said[-1]["failed"]["code"], "conflict")

    def test_without_the_lock_hook_nothing_runs_even_with_the_conflicts_hook(self):
        rig = self.replace_rig()
        rig.helper.HOOKS[0].unlink()
        self.assertTrue(rig.helper.CONFLICT_HOOKS[0].is_file())
        self.assertEqual(job(rig, "replace", [DRIVER, "--replacing", "libfprint"]), 1)
        self.assertEqual(rig.pacman_calls(), [])
        self.assertEqual(rig.said[-1]["failed"]["code"], "conflict")
        self.assertTrue(rig.said[-1]["failed"]["unchanged"])
        self.assertNotIn("Nothing was replaced", rig.said[-1]["failed"]["msg"])

    def test_the_record_names_only_what_the_replace_may_take_out(self):
        rig = self.replace_rig()
        self.assertEqual(job(rig, "replace", [DRIVER, "--replacing", "libfprint", "ufw"]), 0)
        self.assertEqual(self.records[-1], ("-S", {"names": [DRIVER], "replacing": ["libfprint"]}))

    def test_other_verbs_are_refused_while_a_cut_off_replace_waits_for_repair(self):
        carried = {"names": [DRIVER], "replacing": ["libfprint"]}
        for verb, args in (("install", ["alice"]), ("remove", ["alice"]), ("update", []),
                           ("replace", [DRIVER, "--replacing", "libfprint"])):
            rig = self.replace_rig()
            rig.helper.STATE.mkdir()
            record = json.dumps({"verb": "replace", "names": [DRIVER], "started": 1, "replace": carried})
            rig.helper.JOB.write_text(record)
            self.assertEqual(job(rig, verb, args), 1, verb)
            self.assertEqual(rig.pacman_calls(), [], verb)
            failed = rig.said[-1]["failed"]
            self.assertTrue(failed["unchanged"], verb)
            self.assertIn("Repair the system first", failed["msg"], verb)
            self.assertEqual(rig.helper.JOB.read_text(), record, verb)
            rig.helper.job_locked = lambda: True
            self.assertEqual(job(rig, "repair", []), 0, verb)
            self.assertEqual(self.asked(rig), [list(self.ASKING)], verb)

    def test_a_store_lock_check_that_does_not_answer_the_probe_stops_the_replace_before_acting(self):
        for answer in (0, 1, 2):
            rig = self.replace_rig(probe=answer)
            self.assertEqual(job(rig, "replace", [DRIVER, "--replacing", "libfprint"]), 1)
            self.assertEqual(rig.pacman_calls(), [], answer)
            self.assertTrue(rig.said[-1]["failed"]["unchanged"])
            self.assertIn(list(self.PROBE), rig.sub.runs)

    def test_a_list_left_by_an_earlier_job_is_gone_before_any_pacman(self):
        rig = self.rig()
        rig.helper.RUN.mkdir()
        rig.helper.REPLACING.write_text("ufw\n")
        job(rig, "install", ["alice"])
        self.assertFalse(rig.helper.REPLACING.exists())

    def test_other_verbs_never_answer_a_conflict(self):
        rig = self.rig()
        for verb, args in (("install", ["alice"]), ("update", ["alice"]), ("remove", ["alice"])):
            job(rig, verb, args)
        self.assertFalse(any(argv for argv in rig.pacman_calls() if any(a.startswith("--ask") for a in argv)))


if __name__ == "__main__":
    unittest.main()
