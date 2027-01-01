import os
import socket
import subprocess
import tempfile
import time
import unittest
from pathlib import Path

SOURCE = Path(__file__).resolve().parent.parent / "vm/tree/package/mars-mux/src/mars-mux.c"
SHELL_INSTEAD_OF_LOGIN = f"""#define _GNU_SOURCE
#include <stdlib.h>
#include <unistd.h>
#define execl(...) execl("/bin/sh", "sh", "-c", getenv("MUX_SHELL"), (char *)NULL)
#include "{SOURCE}"
"""
SHELL = """stty -echo; echo ready; read -r what
case $what in
stuck) exec sleep 60;;
cat) stty raw; echo going; exec cat;;
late) stty raw; echo going; until [ -e "$MUX_GO" ]; do sleep 0.05; done; exec cat;;
*) echo "answered $what";;
esac"""
ANSWER_S = 10
HELD_MOST = 1 << 20


class Mux:
    def __init__(self, program, go):
        self.link, end = socket.socketpair()
        self.process = subprocess.Popen([program], stdin=end, stdout=subprocess.DEVNULL, env={**os.environ, "MUX_SHELL": SHELL, "MUX_GO": str(go)})
        end.close()
        self.held = b""
        self.shown = {}

    def send(self, kind, session, payload=b""):
        self.link.sendall(kind + bytes([session]) + len(payload).to_bytes(2, "little") + payload)

    def shows(self, session, text):
        until = time.monotonic() + ANSWER_S
        while text not in self.shown.get(session, b""):
            left = until - time.monotonic()
            if left <= 0:
                return False
            self.link.settimeout(left)
            try:
                self.held += self.link.recv(65536)
            except TimeoutError:
                return False
            while len(self.held) >= 4 and len(self.held) >= 4 + int.from_bytes(self.held[2:4], "little"):
                size = int.from_bytes(self.held[2:4], "little")
                if self.held[:1] == b"D":
                    self.shown[self.held[1]] = self.shown.get(self.held[1], b"") + self.held[4:4 + size]
                self.held = self.held[4 + size:]
        return True

    def close(self):
        self.process.kill()
        self.process.wait()
        self.link.close()


class MarsMux(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.folder = tempfile.TemporaryDirectory()
        cls.addClassCleanup(cls.folder.cleanup)
        source = Path(cls.folder.name) / "mux.c"
        source.write_text(SHELL_INSTEAD_OF_LOGIN)
        cls.program = str(source.with_suffix(""))
        subprocess.run(["cc", "-Wall", "-Wextra", "-o", cls.program, str(source)], check=True)

    def setUp(self):
        self.go = Path(self.folder.name) / self.id()
        self.mux = Mux(self.program, self.go)
        self.addCleanup(self.mux.close)

    def start(self, session, what):
        self.mux.send(b"O", session, b"80 24")
        self.assertTrue(self.mux.shows(session, b"ready"))
        self.mux.send(b"D", session, what + b"\n")

    def test_a_program_that_does_not_read_holds_up_no_other_terminal(self):
        self.start(1, b"stuck")
        self.mux.send(b"D", 1, b"mars\n" * 12000)
        self.start(2, b"hello")
        self.assertTrue(self.mux.shows(2, b"answered hello"))

    def test_a_large_paste_comes_back_whole_from_cat(self):
        self.start(1, b"cat")
        self.assertTrue(self.mux.shows(1, b"going"))
        self.mux.send(b"D", 1, b"m" * 60000)
        self.assertTrue(self.mux.shows(1, b"m" * 60000))

    def test_what_a_program_does_not_read_is_held_up_to_a_limit(self):
        self.start(1, b"late")
        self.assertTrue(self.mux.shows(1, b"going"))
        for _ in range(64):
            self.mux.send(b"D", 1, b"m" * 32768)
        self.start(2, b"hello")
        self.assertTrue(self.mux.shows(2, b"answered hello"))
        self.go.touch()
        self.assertTrue(self.mux.shows(1, b"m" * HELD_MOST))
        self.mux.send(b"D", 1, b"typed after")
        self.assertTrue(self.mux.shows(1, b"typed after"))
        self.assertLess(self.mux.shown[1].count(b"m"), HELD_MOST * 5 // 4)


if __name__ == "__main__":
    unittest.main()
