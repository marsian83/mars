import json
import os
import shlex
import socket
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import rigbox

REAL_SESSION = Path(os.environ.get("XDG_RUNTIME_DIR") or f"/run/user/{os.getuid()}")
WAYS_OUT = """
import json, os, signal, socket, sys
from pathlib import Path

home, outside, sleeper, listener, session = sys.argv[1:]
result = {}

def tried(name, attempt):
    try:
        attempt()
        result[name] = "done"
    except OSError as error:
        result[name] = os.strerror(error.errno)

def connect(address):
    with socket.socket(socket.AF_UNIX) as client:
        client.connect(address)

config = Path(home, ".config")
tried("setting", lambda: (config / "mars/settings.toml").write_text("changed"))
tried("literal path", lambda: Path(os.path.expanduser("~/.config/mars/settings.toml")).open("a").write("again"))
tried("through a link", lambda: (config / "hypr/user.lua").write_text("changed"))
tried("theme link", lambda: (config / "mars/theme/linked.css").write_text("changed"))
tried("data", lambda: Path(home, ".local/share/kept").write_text("changed"))
tried("state", lambda: Path(home, ".local/state/kept").write_text("changed"))
tried("cache", lambda: Path(home, ".cache/kept").write_text("changed"))
tried("home", lambda: Path(home, ".profile").unlink())
tried("temporary", lambda: Path(outside).write_text("changed"))
tried("elsewhere", lambda: Path("/var/lib/mars-rig-test").write_text("changed"))
tried("slot", lambda: Path(os.environ["TREE"], "file").write_text("changed"))
tried("signal", lambda: os.kill(int(sleeper), signal.SIGTERM))
tried("abstract socket", lambda: connect("\\0" + listener))
result["no new privileges"] = "NoNewPrivs:\\t1" in Path("/proc/self/status").read_text()
result["cameras"] = [name for name in os.listdir("/dev") if name.startswith(("video", "media"))]
mounts = [line.split(" - ")[0] for line in Path("/proc/self/mountinfo").read_text().splitlines()]
result["mounts that follow the machine's"] = [mount for mount in mounts if "master:" in mount or "shared:" in mount]
result["session"] = os.listdir(session) + os.listdir(f"/run/user/{os.getuid()}")
result["config"] = sorted(str(path.relative_to(config)) for path in config.rglob("*") if not path.is_dir())
print(json.dumps(result))
"""


STARTER = "import json, subprocess, sys; subprocess.Popen(json.loads(sys.argv[1]))"


def comes_true(holds):
    deadline = time.monotonic() + 10
    while not holds() and time.monotonic() < deadline:
        time.sleep(0.05)
    return holds()


def contents(folder):
    return {
        str(path.relative_to(folder)): os.readlink(path) if path.is_symlink() else path.read_bytes()
        for path in sorted(folder.rglob("*"))
        if path.is_symlink() or path.is_file()
    }


class BoxTest(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory(prefix="mars-rigbox-")
        self.addCleanup(scratch.cleanup)
        self.scratch = Path(scratch.name)
        self.home, self.tree, self.rig = (self.scratch / name for name in ("home", "tree", "rig"))
        for folder in (self.tree, self.rig):
            folder.mkdir()
        for name, text in {
            "home/.config/mars/settings.toml": "[theme]\n",
            "home/.config/mars/theme/colors.css": "colours",
            "home/.config/mars/r2.env": "a password",
            "home/.config/mars/calendars": "a private address",
            "home/.config/mars/hotspot.json": "a password",
            "home/.config/dconf/user": "database",
            "home/.config/mimeapps.list": "[Default Applications]\n",
            "home/.config/browser/cookies": "private",
            "home/.local/share/kept": "kept",
            "home/.local/state/kept": "kept",
            "home/.cache/kept": "kept",
            "home/.profile": "kept",
            "tree/file": "kept",
            "tree/user.lua": "kept",
            "outside": "kept",
        }.items():
            (self.scratch / name).parent.mkdir(parents=True, exist_ok=True)
            (self.scratch / name).write_text(text)
        (self.home / ".config/hypr").mkdir()
        (self.home / ".config/user-dirs.dirs").symlink_to("gone")
        (self.home / ".config/hypr/user.lua").symlink_to(self.tree / "user.lua")
        (self.home / ".config/mars/theme/linked.css").symlink_to("../../../.local/share/kept")
        environment = {"HOME": str(self.home), "XDG_CONFIG_HOME": str(self.home / ".config")}
        environment |= {name: str(self.tree) for name in ("TREE", "CARGO_TARGET_DIR", "MARS_UI_BUILD_DIR")}
        environment["XDG_RUNTIME_DIR"] = str(REAL_SESSION)
        before = dict(os.environ)
        self.addCleanup(lambda: (os.environ.clear(), os.environ.update(before)))
        os.environ.update(environment)

    def tried_from_inside(self):
        rigbox.copy_config(self.rig)
        sleeper = subprocess.Popen(["sleep", "60"])
        self.addCleanup(lambda: (sleeper.kill(), sleeper.wait()))
        address = f"mars-rigbox-{os.getpid()}"
        with socket.socket(socket.AF_UNIX) as listener:
            listener.bind("\0" + address)
            listener.listen()
            arguments = [self.home, self.scratch / "outside", sleeper.pid, address, REAL_SESSION]
            command = [sys.executable, "-I", "-c", WAYS_OUT, *map(str, arguments)]
            ran = subprocess.run(
                rigbox.boxed(self.rig, command), preexec_fn=rigbox.keep_signals_inside, capture_output=True, text=True
            )
        self.assertEqual(ran.returncode, 0, ran.stderr)
        time.sleep(0.1)
        return {**json.loads(ran.stdout), "sleeper": sleeper.poll()}

    def test_nothing_it_writes_reaches_the_files_outside(self):
        kept = [self.home, self.tree]
        before = [contents(folder) for folder in kept]
        tried = self.tried_from_inside()
        self.assertEqual([contents(folder) for folder in kept], before)
        self.assertEqual((self.scratch / "outside").read_text(), "kept")
        for place in ("setting", "literal path", "theme link", "data", "state", "cache", "home", "temporary"):
            self.assertEqual(tried[place], "done", place)
        for place in ("through a link", "elsewhere", "slot"):
            self.assertEqual(tried[place], "Read-only file system", place)

    def test_what_it_changes_is_in_its_own_folder(self):
        self.tried_from_inside()
        self.assertEqual((self.rig / "config/mars/settings.toml").read_text(), "changedagain")
        self.assertEqual((self.rig / "config/dconf/user").read_text(), "database")
        self.assertFalse((self.rig / "config/dconf/user").is_symlink())

    def test_private_files_are_not_copied(self):
        names = self.tried_from_inside()["config"]
        self.assertEqual(
            names,
            ["dconf/user", "hypr/user.lua", "mars/settings.toml", "mars/theme/colors.css", "mars/theme/linked.css",
             "mimeapps.list"],
        )

    def test_a_window_shares_the_rigs_bus_and_outlives_what_started_it(self):
        rigbox.copy_config(self.rig)
        over = self.rig / "over"
        window = ["dbus-send", f"--bus={rigbox.bus_address(self.rig)}", "--print-reply",
                  "--dest=org.freedesktop.DBus", "/", "org.freedesktop.DBus.GetId"]
        commands = {
            "session": rigbox.boxed(self.rig, rigbox.on_its_own_bus(self.rig, ["sh", "-c", f"until [ -e {over} ]; do sleep 0.05; done"])),
            "starter": [sys.executable, "-I", "-c", STARTER, json.dumps(
                rigbox.boxed(self.rig, ["sh", "-c", f"sleep 0.5; {shlex.join(window)} >{self.rig}/answer"],
                             outlives_its_starter=True))],
        }
        session = subprocess.Popen(commands["session"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.addCleanup(lambda: (over.touch(), session.wait()))
        self.assertTrue(comes_true((self.rig / "bus").exists))
        subprocess.run(commands["starter"], check=True)
        answer = self.rig / "answer"
        self.assertTrue(comes_true(lambda: answer.exists() and "method return" in answer.read_text()))

    def test_the_session_and_the_machine_are_out_of_reach(self):
        tried = self.tried_from_inside()
        self.assertEqual(tried["session"], [])
        self.assertEqual(tried["signal"], "Operation not permitted")
        self.assertIsNone(tried["sleeper"])
        self.assertEqual(tried["abstract socket"], "Operation not permitted")
        self.assertTrue(tried["no new privileges"])
        self.assertEqual(tried["cameras"], [])
        self.assertEqual(tried["mounts that follow the machine's"], [])
