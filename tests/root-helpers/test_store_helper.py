import contextlib
import fcntl
import io
import json
import os
import shutil
import signal
import subprocess
import tempfile
import threading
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
        helper.STATE = base / "state"
        helper.JOB = helper.STATE / "job"
        helper.REMOVED = helper.STATE / "removed"
        helper.HOOKS = (base / "packaged.hook", base / "checkout.hook")
        helper.DB_LOCK = base / "db.lck"
        helper.UNDO = base / "mars-undo"
        helper.CUT_OFF = base / "cut-off"
        helper.HELD = base / "held"
        outputs = dict(outputs or {})
        outputs.setdefault(("pacman-conf", "CacheDir"), f"{self.cache}\n")
        self.sub = FakeSubprocess(outputs, popen)
        helper.subprocess = self.sub
        self.said = []
        self.execs = []
        self.kills = []
        self.euid = 0
        helper.os = os_proxy(geteuid=lambda: self.euid, write=self.write, execv=self.execv,
                             killpg=self.killpg)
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
                self.assertEqual(helper.parse([verb, name]), (verb, [name], [], [], False, False), (verb, name))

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
        self.assertEqual(helper.parse(["update"]), ("update", [], [], [], False, False))
        self.assertEqual(helper.parse(["repair"]), ("repair", [], [], [], False, False))

    def test_repair_refuses_any_name(self):
        helper = self.rig().helper
        self.assertIsNone(helper.parse(["repair", "alice"]))
        self.assertIsNone(helper.parse(["repair", "-alice"]))

    def test_update_anyway_names_the_packages_whose_hold_ends(self):
        helper = self.rig().helper
        self.assertEqual(helper.parse(["update", "--anyway", "alice", "bob"]),
                         ("update", ["alice", "bob"], [], [], False, True))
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
        self.assertEqual(helper.parse(["install", *names]), ("install", names, [], [], False, False))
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
        self.assertEqual(ran, [("remove", ["alice", "bob"], [], [], False, False)])
        self.assertEqual(rig.execs, [])

    def test_environment_is_cleared_to_path_and_locale(self):
        rig = self.rig()
        rig.helper.os.environ.update(LD_PRELOAD="/tmp/evil.so", PYTHONPATH="/tmp", PATH="/tmp:/usr/bin")
        rig.helper.in_scope = lambda: False
        rig.helper.main(["update"])
        self.assertEqual(rig.helper.os.environ, {"PATH": "/usr/bin", "LC_ALL": "C"})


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
            ["pacman", "-Sw", "--needed", "--noconfirm", "--", "alice", "bob"],
            ["pacman", "-S", "--needed", "--noconfirm", "--", "alice", "bob"]])
        self.assertEqual(rig.sub.runs, [
            ["pacman-conf", "CacheDir"],
            ["pacman", "-Qq"],
            ["systemctl", "stop", "--quiet", "mars-store-download.service"],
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
        self.assertEqual(len(rig.pacman_calls()), 1)

    def test_a_symlinked_changing_file_stops_the_transaction_before_pacman_and_is_not_truncated(self):
        rig = self.rig()
        rig.helper.RUN.mkdir()
        target = rig.root.path / "shadow"
        target.write_text("root:secret\n")
        rig.helper.CHANGING.symlink_to(target)
        self.assertEqual(job(rig, "install", ["alice"]), 1)
        self.assertEqual(target.read_text(), "root:secret\n")
        self.assertEqual(rig.pacman_calls(), [["pacman", "-Sw", "--needed", "--noconfirm", "--", "alice"]])
        self.assertEqual(rig.said[-1]["failed"]["code"], "pacman_failed")
        self.assertTrue(rig.said[-1]["failed"]["unchanged"])

    def test_the_hook_marker_marks_the_job_as_changing(self):
        argv = ("pacman", "-S", "--needed", "--noconfirm", "--", "alice")
        rig = self.rig(popen={argv: (["mars-store: changing", "(1/1) installing alice"], 1)})
        self.assertEqual(job(rig, "install", ["alice"]), 1)
        self.assertIn({"changing": True}, rig.said)
        self.assertFalse(rig.said[-1]["failed"]["unchanged"])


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
        self.assertEqual(rig.pacman_calls()[-2:], [list(redo), ["pacman", "-S", "--noconfirm", "--", "alice"]])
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
    def test_keeps_the_installed_and_two_newest_and_deletes_the_rest_with_signatures(self):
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
                                      for v in ("3-1", "4-1", "5-1") for s in ("", ".sig")))
        self.assertEqual(freed, 22)

    def test_symlinks_and_folders_in_the_cache_are_never_followed_or_removed(self):
        rig = self.rig(outputs={("pacman", "-Q"): ""})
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
        rig = self.rig(outputs={("pacman", "-Q"): ""})
        (rig.cache / "bob-0-1-any.pkg.tar.zst").write_bytes(b"b" * 4)
        for name in ("bob-1-1-any.pkg.tar.zst.part", "bob-1-1-any.pkg.tar.zst~", "bob-1-1-any.pkg.tar.zst.sig.old"):
            (rig.cache / name).write_bytes(b"k")
        self.assertEqual(rig.helper.sweep_cache(rig.helper.Job()), 4)
        self.assertEqual(sorted(p.name for p in rig.cache.iterdir()), [
            "bob-1-1-any.pkg.tar.zst.part", "bob-1-1-any.pkg.tar.zst.sig.old", "bob-1-1-any.pkg.tar.zst~"])

    def test_signature_symlinks_are_removed_as_links_and_counted_at_their_own_size(self):
        rig = self.rig(outputs={("pacman", "-Q"): ""})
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
        for local in ("localhost", "link-local", "10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "fc00::/7"):
            self.assertIn(local, denied.split("=", 2)[2].split())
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
        self.assertEqual(world.stopped, ["mars-store-download.service", rig.helper.build_unit(0)])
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


if __name__ == "__main__":
    unittest.main()
