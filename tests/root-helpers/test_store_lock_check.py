import contextlib
import fcntl
import io
import os
import shutil
import signal
import subprocess
import threading
import unittest

import support
from fakes_store_vpn import FakeProc, TempRoot, namespace, os_proxy
from test_store_helper import StoreRig

PACMAN = 31337


class Clock:
    def __init__(self, on_sleep=None):
        self.now = 1000.0
        self.slept = 0
        self.on_sleep = on_sleep

    def monotonic(self):
        return self.now

    def sleep(self, seconds):
        self.slept += 1
        self.now += seconds
        if self.on_sleep:
            self.on_sleep(self.slept)


class LockCheck(unittest.TestCase):
    def setUp(self):
        root = TempRoot()
        self.addCleanup(root.close)
        self.base = root.path
        self.hook = support.load("store-lock-check")
        self.lock = self.base / "job.lock"
        self.pid_file = self.base / "pacman.pid"
        self.changing = self.base / "changing"
        self.hook.JOB_LOCK = str(self.lock)
        self.hook.PACMAN_PID = str(self.pid_file)
        self.hook.CHANGING = str(self.changing)
        self.hook.os = os_proxy(getppid=lambda: PACMAN)
        self.parents = {}
        self.hook.parent_of = self.parent_of
        self.clock = Clock()
        self.hook.time = namespace(monotonic=self.clock.monotonic, sleep=self.clock.sleep)

    def parent_of(self, pid):
        if pid not in self.parents:
            raise OSError(f"no /proc/{pid}")
        return self.parents[pid]

    def hold_job_lock(self):
        fd = os.open(self.lock, os.O_RDWR | os.O_CREAT, 0o600)
        self.addCleanup(os.close, fd)
        fcntl.flock(fd, fcntl.LOCK_EX)

    def run_hook(self):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = self.hook.main()
        return code, out.getvalue()

    def test_no_store_job_lets_any_pacman_go_on_untouched(self):
        self.assertEqual(self.run_hook(), (0, ""))
        self.assertFalse(self.changing.exists())

    def test_an_unheld_job_lock_lets_any_pacman_go_on(self):
        self.lock.write_text("")
        self.pid_file.write_text("1\n")
        self.assertEqual(self.run_hook(), (0, ""))
        self.assertFalse(self.changing.exists())

    def test_another_pacman_during_a_store_job_is_stopped(self):
        self.hold_job_lock()
        self.pid_file.write_text(f"{PACMAN + 1}\n")
        code, out = self.run_hook()
        self.assertEqual(code, 1)
        self.assertEqual(out, "The Store is installing software. Try again when it's done.\n")
        self.assertFalse(self.changing.exists())
        self.assertGreater(self.clock.slept, 0)

    def test_the_stores_own_pacman_is_marked_as_changing(self):
        self.hold_job_lock()
        self.pid_file.write_text(f"{PACMAN}\n")
        self.assertEqual(self.run_hook(), (0, "mars-store: changing\n"))
        self.assertEqual(self.changing.read_text(), f"{PACMAN}\n")

    def test_a_pacman_a_program_of_the_store_started_is_marked_with_that_programs_pid(self):
        self.hold_job_lock()
        self.parents = {PACMAN: 700, 700: 600, 600: 1}
        self.pid_file.write_text("600\n")
        self.assertEqual(self.run_hook(), (0, "mars-store: changing\n"))
        self.assertEqual(self.changing.read_text(), "600\n")

    def test_a_pacman_the_store_did_not_start_is_stopped_whoever_its_parents_are(self):
        self.hold_job_lock()
        self.parents = {PACMAN: 700, 700: 1}
        self.pid_file.write_text("600\n")
        self.assertEqual(self.run_hook()[0], 1)
        self.assertFalse(self.changing.exists())

    def test_a_pacman_under_the_store_by_more_generations_than_it_looks_through_is_stopped(self):
        self.hold_job_lock()
        self.parents = {pid: pid + 1 for pid in range(PACMAN, PACMAN + 40)}
        self.pid_file.write_text(f"{PACMAN + 30}\n")
        self.assertEqual(self.run_hook()[0], 1)

    def test_an_unreadable_parent_ends_the_look_without_letting_pacman_through(self):
        self.hold_job_lock()
        self.parents = {PACMAN: 700}
        self.pid_file.write_text("600\n")
        self.assertEqual(self.run_hook()[0], 1)

    def test_the_parent_is_read_past_a_program_name_with_a_bracket_and_spaces(self):
        hook = support.load("store-lock-check")
        program = self.base / "a) b c"
        shutil.copy("/usr/bin/sleep", program)
        child = subprocess.Popen([program, "30"])
        self.addCleanup(child.wait)
        self.addCleanup(child.kill)
        self.assertEqual(hook.parent_of(child.pid), os.getpid())
        self.assertEqual(hook.lineage(child.pid)[:3], [child.pid, os.getpid(), os.getppid()])

    def test_the_mark_replaces_an_older_longer_pid(self):
        self.hold_job_lock()
        self.pid_file.write_text(f"{PACMAN}\n")
        self.changing.write_text("123456789012\n")
        self.run_hook()
        self.assertEqual(self.changing.read_text(), f"{PACMAN}\n")

    def test_the_pid_written_late_still_counts_as_the_stores(self):
        self.hold_job_lock()
        self.clock.on_sleep = lambda n: n == 3 and self.pid_file.write_text(f"{PACMAN}\n")
        self.assertEqual(self.run_hook(), (0, "mars-store: changing\n"))
        self.assertEqual(self.changing.read_text(), f"{PACMAN}\n")

    def test_a_pid_file_with_extra_text_is_not_the_stores(self):
        self.hold_job_lock()
        self.pid_file.write_text(f"{PACMAN}\nextra\n")
        self.assertEqual(self.run_hook()[0], 1)
        self.assertFalse(self.changing.exists())

    def test_a_pid_file_that_only_parses_to_the_pid_is_not_the_stores(self):
        self.hold_job_lock()
        for text in ("+31337\n", "031337\n", "31_337\n", "٣١٣٣٧\n"):
            self.pid_file.write_text(text)
            self.assertEqual(self.run_hook(), (1, "The Store is installing software. Try again when it's done.\n"), text)
            self.assertFalse(self.changing.exists(), text)

    def test_the_mark_waits_for_whoever_holds_the_changing_flock(self):
        self.hold_job_lock()
        self.pid_file.write_text(f"{PACMAN}\n")
        self.changing.write_text("")
        fd = os.open(self.changing, os.O_RDWR)
        self.addCleanup(os.close, fd)
        fcntl.flock(fd, fcntl.LOCK_EX)
        results = []
        worker = threading.Thread(target=lambda: results.append(self.hook.main()), daemon=True)
        worker.start()
        worker.join(0.3)
        self.assertTrue(worker.is_alive())
        self.assertEqual(self.changing.read_text(), "")
        fcntl.flock(fd, fcntl.LOCK_UN)
        worker.join(5)
        self.assertEqual(results, [0])
        self.assertEqual(self.changing.read_text(), f"{PACMAN}\n")

    def test_a_symlinked_changing_file_is_not_written_through(self):
        self.hold_job_lock()
        self.pid_file.write_text(f"{PACMAN}\n")
        target = self.base / "shadow"
        target.write_text("root:secret\n")
        self.changing.symlink_to(target)
        self.assertEqual(self.run_hook(), (0, ""))
        self.assertEqual(target.read_text(), "root:secret\n")

    def test_a_symlinked_job_lock_is_not_taken_as_held(self):
        real = self.base / "real.lock"
        fd = os.open(real, os.O_RDWR | os.O_CREAT, 0o600)
        self.addCleanup(os.close, fd)
        fcntl.flock(fd, fcntl.LOCK_EX)
        self.lock.symlink_to(real)
        self.pid_file.write_text(f"{PACMAN + 1}\n")
        self.assertEqual(self.run_hook(), (0, ""))


class CancelAgainstTheHook(unittest.TestCase):
    def setUp(self):
        self.rig = StoreRig()
        self.addCleanup(self.rig.close)
        helper = self.rig.helper
        helper.HOOKS[0].write_text("")
        helper.RUN.mkdir()
        self.job = helper.Job()
        self.proc = FakeProc(["pacman"], [], 0, {})
        self.job.proc = self.proc
        self.job.transaction = True
        helper.reset_changing()
        helper.PACMAN_PID.write_text(f"{self.proc.pid}\n")
        self.hook = support.load("store-lock-check")
        self.hook.JOB_LOCK = str(helper.JOB_LOCK)
        self.hook.PACMAN_PID = str(helper.PACMAN_PID)
        self.hook.CHANGING = str(helper.CHANGING)
        self.hook.os = os_proxy(getppid=lambda: self.proc.pid)
        self.signalling = threading.Event()
        self.signal_sent = threading.Event()
        helper.os.killpg = self.killpg

    def killpg(self, pid, sig):
        self.rig.kills.append((pid, sig))
        self.signalling.set()
        self.signal_sent.wait(5)

    def run_hook(self, results):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = self.hook.main()
        results.append((code, out.getvalue()))

    def test_a_hook_that_comes_while_a_cancel_signals_pacman_marks_only_after_it(self):
        cancel_side = threading.Thread(target=self.job.cancel, daemon=True)
        cancel_side.start()
        self.assertTrue(self.signalling.wait(5))
        results = []
        hook_side = threading.Thread(target=self.run_hook, args=(results,), daemon=True)
        hook_side.start()
        hook_side.join(0.3)
        self.assertTrue(hook_side.is_alive())
        self.assertEqual(self.rig.helper.CHANGING.read_text(), "")
        self.signal_sent.set()
        cancel_side.join(5)
        hook_side.join(5)
        self.assertEqual(self.rig.kills, [(self.proc.pid, signal.SIGINT)])
        self.assertTrue(self.job.canceled)
        self.assertFalse(self.job.changing)
        self.assertEqual(results, [(0, "mars-store: changing\n")])
        self.assertEqual(self.rig.helper.CHANGING.read_text(), f"{self.proc.pid}\n")

    def test_a_cancel_after_the_hook_marked_this_pacman_leaves_it_alone(self):
        results = []
        self.run_hook(results)
        self.assertEqual(results, [(0, "mars-store: changing\n")])
        self.job.cancel()
        self.assertEqual(self.rig.kills, [])
        self.assertTrue(self.job.changing)
        self.assertFalse(self.job.canceled)


if __name__ == "__main__":
    unittest.main()
