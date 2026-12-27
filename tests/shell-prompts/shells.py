import os
import pty
import re
import select
import shutil
import subprocess
import tempfile
import termios
import time
import unittest
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
PATIENCE = 60
SIZE = (24, 100)
THINKS = 0.5
WHO_ARE_YOU = "\x1b[0c"
I_AM = b"\x1b[?62c"


class ShellTest(unittest.TestCase):
    def setUp(self):
        self.root = Path(tempfile.mkdtemp(prefix="shell-prompts-"))
        self.addCleanup(removed, self.root)
        self.home = self.root / "home"
        self.home.mkdir()
        self.env = {
            "HOME": str(self.home), "USER": "alice", "TERM": "xterm-256color", "LANG": "C.UTF-8",
            "PATH": "/usr/bin", "GIT_CONFIG_GLOBAL": "/dev/null", "GIT_CONFIG_NOSYSTEM": "1", "HISTFILE": "",
        }

    def write(self, path, text):
        path = self.home / path
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)
        return path

    def repo(self, name="work", branch="main"):
        folder = self.home / name
        folder.mkdir()
        self.git(folder, "init", "-q", "-b", branch)
        (folder / "first").write_text("first\n")
        self.git(folder, "add", ".")
        self.git(folder, "-c", "user.name=Alice", "-c", "user.email=alice@example.com",
                 "commit", "-q", "-m", "first")
        return folder

    def git(self, folder, *args):
        subprocess.run(["git", "-C", str(folder), *args], check=True, env=self.env)

    def open(self, argv, folder=None, **env):
        shell = Shell(argv, {**self.env, **env}, folder or self.home)
        self.addCleanup(shell.close)
        return shell


def removed(folder):
    end = time.monotonic() + PATIENCE
    while folder.exists():
        shutil.rmtree(folder, ignore_errors=time.monotonic() < end)


class Shell:
    def __init__(self, argv, env, folder):
        self.asked = 0
        self.heard = ""
        self.pid, self.screen = pty.fork()
        if self.pid == 0:
            termios.tcsetwinsize(0, SIZE)
            os.chdir(folder)
            os.execvpe(argv[0], argv, env)

    def after(self, command=None):
        """What the terminal is sent from COMMAND's end to the next command: its output, then the prompt."""
        self.asked += 1
        start = "" if command is None else f"{command}\n"
        os.write(self.screen, f"{start}echo HEA''RD{self.asked}\n".encode())
        said = self.until(f"HEARD{self.asked}\r\n")
        return said.split("\x1b[?2004l")[-2] if "\x1b[?2004l" in said else said

    def says(self, command):
        self.asked += 1
        os.write(self.screen, f"echo STA''RT; {command}; echo HEA''RD{self.asked}\n".encode())
        said = self.until(f"HEARD{self.asked}\r\n")
        return said.rsplit("START\r\n", 1)[1].rsplit("HEARD", 1)[0].replace("\r\n", "\n").strip()

    def drawn(self, typed):
        """What the line editor draws for TYPED before it is run."""
        self.types(typed)
        os.write(self.screen, b"\n")
        return self.until("\x1b[?2004l")

    def goes_on_with(self, typed, whole):
        """Whether the shell suggests WHOLE after TYPED: the right arrow takes it, and it is run."""
        self.types(typed)
        said = plain(self.after("\x1b[C"))
        return whole.removeprefix("echo ") in [line.strip("\r") for line in said.split("\n")]

    def until(self, mark):
        end = time.monotonic() + PATIENCE
        while mark not in self.heard:
            if time.monotonic() > end:
                raise AssertionError(f"no {mark!r} in {self.heard!r}")
            self.listen()
        said, self.heard = self.heard.split(mark, 1)
        return said + mark

    def types(self, typed):
        os.write(self.screen, typed.encode())
        end = time.monotonic() + THINKS
        while time.monotonic() < end:
            self.listen()

    def listen(self):
        if select.select([self.screen], [], [], 0.1)[0]:
            said = os.read(self.screen, 65536).decode("utf-8", "replace")
            if WHO_ARE_YOU in said:
                os.write(self.screen, I_AM)
            self.heard += said

    def close(self):
        os.close(self.screen)
        os.waitpid(self.pid, 0)


def plain(said):
    said = re.sub(r"\x1b\].*?(\x07|\x1b\\)", "", said)
    return re.sub(r"\x1b\[[0-9;?]*[a-zA-Z]", "", said)
