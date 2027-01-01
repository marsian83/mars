import io
import os
import socket
import subprocess
import sys
import tempfile
import time
import types
import unittest
from pathlib import Path
from unittest import mock

import support

mars_socket = support.shared()

FAKE_PKCHECK = """#!/bin/sh
echo "$$ $*" >> "$MARS_TEST_PKCHECK_LOG"
[ -n "$MARS_TEST_PKCHECK_SLEEP" ] && exec sleep "$MARS_TEST_PKCHECK_SLEEP"
exit "${MARS_TEST_PKCHECK_CODE:-0}"
"""


class Request(unittest.TestCase):
    def read(self, sent: bytes, limit: int = 16, whole_line: bool = False) -> str:
        with mock.patch.object(sys, "stdin", types.SimpleNamespace(buffer=io.BytesIO(sent))):
            return mars_socket.request(limit, whole_line)

    def test_a_line_is_read_up_to_the_limit(self):
        self.assertEqual(self.read(b"status\nmore\n"), "status\n")
        self.assertEqual(self.read(b"x" * 40 + b"\n"), "x" * 16)
        self.assertEqual(self.read(b"on"), "on")
        self.assertEqual(self.read(b"on\xff\n"), "on�\n")

    def test_a_helper_can_wait_less_and_read_utf8(self):
        with mock.patch.object(sys, "stdin", types.SimpleNamespace(buffer=io.BytesIO("undo dö\n".encode()))), \
                mock.patch.object(mars_socket.signal, "alarm") as alarm:
            self.assertEqual(mars_socket.request(16, True, within=2, encoding="utf-8"), "undo dö\n")
        self.assertEqual(alarm.call_args_list, [mock.call(2), mock.call(0)])

    def test_a_whole_line_is_nothing_when_cut_short_or_too_long(self):
        self.assertEqual(self.read(b"x" * 40 + b"\n", whole_line=True), "")
        self.assertEqual(self.read(b"status", whole_line=True), "")
        self.assertEqual(self.read(b"status\n", whole_line=True), "status\n")

    def test_serve_answers_the_line_on_one_line(self):
        out = io.StringIO()
        with mock.patch.object(sys, "stdin", types.SimpleNamespace(buffer=io.BytesIO(b"ping\n"))), \
                mock.patch.object(sys, "stdout", out):
            mars_socket.serve(lambda line: f"got {line.strip()}", 16)
        self.assertEqual(out.getvalue(), "got ping\n")

    def test_an_asker_that_hung_up_before_the_answer_is_no_failure(self):
        script = ("import sys; sys.path.append(sys.argv[1]); import mars_socket\n"
                  "mars_socket.serve(lambda line: sys.stdin.buffer.read() and '' or line * 9, 64)")
        argv = ["-c", script, os.path.dirname(mars_socket.__file__)]
        for asker_waits in (True, False):
            with self.subTest(asker_waits=asker_waits):
                self.assertEqual(self.asked(argv, asker_waits), b"status\n" * 9 + b"\n" if asker_waits else None)

    def test_every_helper_with_a_socket_outlasts_an_asker_that_hung_up(self):
        for helper, *args in (["power"], ["fingerprint", "serve"], ["tripwire", "serve"], ["locale"]):
            for asker_waits in (True, False):
                with self.subTest(helper=helper, asker_waits=asker_waits):
                    said = self.asked([str(support.HELPERS / helper), *args], asker_waits)
                    if asker_waits:
                        self.assertTrue(said.startswith(b"refused"), said)

    def asked(self, argv: list[str], asker_waits: bool) -> bytes | None:
        """What a helper run on a socket answers a request it refuses, and that it ends well."""
        said = None
        ours, theirs = socket.socketpair()
        with ours, theirs:
            helper = subprocess.Popen([sys.executable, "-I", "-B", *argv],
                                      stdin=theirs, stdout=theirs, stderr=subprocess.PIPE)
            theirs.close()
            ours.sendall(b"status\n")
            if asker_waits:
                ours.shutdown(socket.SHUT_WR)
                said = ours.recv(4096)
            else:
                ours.close()
            _, err = helper.communicate(timeout=20)
        self.assertEqual((helper.returncode, err), (0, b""))
        return said


class Asking(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.tmp = Path(folder.name)
        pkcheck = self.tmp / "pkcheck"
        pkcheck.write_text(FAKE_PKCHECK)
        pkcheck.chmod(0o755)
        self.log = self.tmp / "log"
        env = mock.patch.dict(os.environ, {"PATH": f"{self.tmp}:/usr/bin:/bin",
                                           "MARS_TEST_PKCHECK_LOG": str(self.log)})
        env.start()
        self.addCleanup(env.stop)
        self.own_pidfd = os.pidfd_open(os.getpid())
        self.addCleanup(os.close, self.own_pidfd)
        self.me = mars_socket.Caller(os.getpid(), os.getuid(), self.own_pidfd)

    def runs(self) -> list[list[str]]:
        return [line.split()[1:] for line in self.log.read_text().splitlines()] if self.log.exists() else []

    def child(self, lives: float) -> mars_socket.Caller:
        pid = os.fork()
        if pid == 0:
            time.sleep(lives)
            os._exit(0)
        pidfd = os.pidfd_open(pid)
        self.addCleanup(os.close, pidfd)
        self.addCleanup(os.waitpid, pid, 0)
        return mars_socket.Caller(pid, os.getuid(), pidfd)

    def test_polkits_answer_stands_and_names_the_caller_by_pid_start_and_uid(self):
        self.assertTrue(mars_socket.authorized("a.b.c", self.me))
        os.environ["MARS_TEST_PKCHECK_CODE"] = "3"
        self.assertFalse(mars_socket.authorized("a.b.c", self.me, interactive=False))
        subject = f"{os.getpid()},{mars_socket.start_time(os.getpid())},{os.getuid()}"
        self.assertEqual(self.runs(), [
            ["--action-id", "a.b.c", "--process", subject, "--allow-user-interaction"],
            ["--action-id", "a.b.c", "--process", subject]])

    def test_a_detail_goes_to_polkit_as_one_word_whatever_it_says(self):
        self.assertTrue(mars_socket.authorized("a.b.c", self.me, who="--process 1; $(id)"))
        self.assertIn("--detail who --process 1; $(id)", self.log.read_text())
        with mock.patch.object(mars_socket.subprocess, "Popen", side_effect=RuntimeError) as asked:
            with self.assertRaises(RuntimeError):
                mars_socket.authorized("a.b.c", self.me, who="a b")
        argv = asked.call_args[0][0]
        self.assertEqual(argv[argv.index("--detail") + 1:][:2], ["who", "a b"])

    def test_a_caller_that_leaves_while_polkit_asks_is_denied_and_the_ask_ended(self):
        os.environ["MARS_TEST_PKCHECK_SLEEP"] = "30"
        caller = self.child(lives=0.5)
        started = time.monotonic()
        self.assertFalse(mars_socket.authorized("a.b.c", caller))
        self.assertLess(time.monotonic() - started, 10)
        pkcheck = int(self.log.read_text().split()[0])
        with self.assertRaises(ProcessLookupError):
            os.kill(pkcheck, 0)

    def test_an_ask_not_answered_within_its_deadline_is_denied_and_ended(self):
        os.environ["MARS_TEST_PKCHECK_SLEEP"] = "30"
        started = time.monotonic()
        self.assertFalse(mars_socket.authorized("a.b.c", self.me, within=0.5))
        self.assertLess(time.monotonic() - started, 10)
        pkcheck = int(self.log.read_text().split()[0])
        with self.assertRaises(ProcessLookupError):
            os.kill(pkcheck, 0)

    def test_an_ask_answered_within_its_deadline_stands(self):
        self.assertTrue(mars_socket.authorized("a.b.c", self.me, within=10))

    def test_a_caller_that_is_gone_is_denied_without_asking(self):
        pid = os.fork()
        if pid == 0:
            os._exit(0)
        pidfd = os.pidfd_open(pid)
        self.addCleanup(os.close, pidfd)
        os.waitpid(pid, 0)
        for caller in (mars_socket.Caller(pid, os.getuid(), pidfd),
                       mars_socket.Caller(os.getpid(), os.getuid(), pidfd)):
            with self.subTest(caller=caller):
                self.assertFalse(mars_socket.authorized("a.b.c", caller))
        self.assertEqual(self.runs(), [])

    def test_a_caller_is_named_by_its_real_uid_not_its_proc_entrys_owner(self):
        real_stat = os.stat
        root_owned = os.stat_result((0o40555, 0, 0, 0, 0, 0, 0, 0, 0, 0))
        with mock.patch.object(os, "stat", lambda path, *args, **kwargs: (
                root_owned if str(path).startswith("/proc/") else real_stat(path, *args, **kwargs))):
            self.assertTrue(mars_socket.authorized("a.b.c", self.me))

    def test_a_pid_of_another_user_is_denied(self):
        pidfd = os.pidfd_open(1)
        self.addCleanup(os.close, pidfd)
        self.assertFalse(mars_socket.authorized("a.b.c", mars_socket.Caller(1, os.getuid(), pidfd)))
        self.assertEqual(self.runs(), [])

    def test_the_peer_is_named_by_pid_uid_and_a_pidfd_of_its_own(self):
        ours, theirs = socket.socketpair()
        self.addCleanup(ours.close)
        self.addCleanup(theirs.close)
        with mock.patch.object(sys, "stdin", ours):
            caller = mars_socket.peer()
        self.addCleanup(os.close, caller.pidfd)
        self.assertEqual((caller.pid, caller.uid), (os.getpid(), os.getuid()))
        self.assertEqual(mars_socket.pid_of(caller.pidfd), os.getpid())
        self.assertTrue(mars_socket.alive(caller.pidfd))

    def test_the_peer_uid_alone_leaves_no_fd_behind(self):
        ours, theirs = socket.socketpair()
        self.addCleanup(ours.close)
        self.addCleanup(theirs.close)
        before = set(os.listdir("/proc/self/fd"))
        with mock.patch.object(sys, "stdin", ours):
            self.assertEqual(mars_socket.peer_uid(), os.getuid())
        self.assertEqual(set(os.listdir("/proc/self/fd")), before)


if __name__ == "__main__":
    unittest.main()
