import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import rigbox
from rigbox_test import contents

REPO = Path(__file__).resolve().parents[3]
SHIPPED = REPO / "mars/.local/share/mars"
CORE = Path(os.environ.get("CARGO_TARGET_DIR") or Path.home() / ".cache/mars/core-target") / "debug/mars-core"
READER = "[Desktop Entry]\nType=Application\nName=Reader\nExec=cat %f\nMimeType=text/plain;\n"
CHANGES = {
    "theme.set": {"scheme": "dracula"},
    "corners.level": {"level": "sharp"},
    "bar.set": {"shape": "floating"},
    "fonts.size": {"factor": 1.15},
    "terminal.prompt": {"id": "robbyrussell"},
    "terminal.set": {"cursor": "bar"},
    "handlers.set_default": {"mime": "text/plain", "app": "reader.desktop"},
}
HYPRLAND_CHANGES = {"windows.set": {"spacing": "roomy"}, "input.set": {"repeat_rate": 41}}
CHANGER = """
import json, os, signal, socket, subprocess, sys, time
from pathlib import Path

core, changes = sys.argv[1], json.loads(sys.argv[2])
door = Path(os.environ["XDG_RUNTIME_DIR"], "core")
door.mkdir()
modules = ",".join({verb.split(".")[0] for verb in changes})
running = subprocess.Popen([core, "--profile", "test", "--dir", door, "--modules", modules],
                           stdout=sys.stderr, start_new_session=True)
while not (door / "core.sock").exists():
    if running.poll() is not None:
        sys.exit("core stopped while starting")
    time.sleep(0.05)
with socket.socket(socket.AF_UNIX) as client:
    client.settimeout(30)
    client.connect(str(door / "core.sock"))
    lines = client.makefile("rw")
    def say(message):
        lines.write(json.dumps(message) + "\\n")
        lines.flush()
    say({"t": "hello", "proto": 1, "role": "ctl"})
    answers = {}
    for verb, args in changes.items():
        say({"t": "cmd", "id": verb, "do": verb, "args": args})
        while verb not in answers:
            heard = json.loads(lines.readline())
            if heard.get("id") == verb:
                answers[verb] = heard
subprocess.run(["gsettings", "set", "org.gnome.desktop.interface", "font-name", "Changed 12"], check=True)
colours = Path(os.environ["XDG_CONFIG_HOME"], "mars/theme/colors.css")
deadline = time.monotonic() + 30
while not colours.exists() and time.monotonic() < deadline:
    time.sleep(0.05)
os.killpg(running.pid, signal.SIGTERM)
running.wait()
print(json.dumps(answers))
"""


@unittest.skipUnless(CORE.exists(), f"no {CORE}: build it first")
class SettingsTest(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory(prefix="mars-rigsettings-")
        self.addCleanup(scratch.cleanup)
        self.scratch = Path(scratch.name)
        self.home, self.rig, session = (self.scratch / name for name in ("home", "rig", "session"))
        prefix = self.rig / "prefix"
        for folder in (session, prefix / "share/mars", prefix / "lib/mars"):
            folder.mkdir(parents=True)
        (prefix / "share/mars/theme").symlink_to(REPO / "theme")
        (prefix / "share/mars/feels.json").symlink_to(REPO / "src/mars-shell/ui/feels.json")
        (prefix / "share/mars/browser").symlink_to(SHIPPED / "browser")
        (prefix / "lib/mars/bin").symlink_to(SHIPPED / "bin")
        for name, text in {
            ".config/mars/settings.toml": '[theme]\nscheme = "mars"\n',
            ".config/mimeapps.list": "[Default Applications]\n",
            ".config/gtk-3.0/settings.ini": "[Settings]\n",
            ".local/share/applications/reader.desktop": READER,
        }.items():
            (self.home / name).parent.mkdir(parents=True, exist_ok=True)
            (self.home / name).write_text(text)
        environment = {
            "HOME": self.home,
            "XDG_CONFIG_HOME": self.home / ".config",
            "XDG_DATA_HOME": self.home / ".local/share",
            "XDG_RUNTIME_DIR": session,
            "MARS_PREFIX": prefix,
            "PATH": f"{prefix}/lib/mars/bin:/usr/bin",
            "DBUS_SYSTEM_BUS_ADDRESS": f"unix:path={session}/no-system-bus",
            "LANG": "C.UTF-8",
            "TREE": REPO,
            "CARGO_TARGET_DIR": CORE.parents[1],
            "MARS_UI_BUILD_DIR": self.rig,
        }
        before = dict(os.environ)
        self.addCleanup(lambda: (os.environ.clear(), os.environ.update(before)))
        os.environ.clear()
        os.environ.update({name: str(value) for name, value in environment.items()})

    def test_settings_changed_in_a_rig_stay_in_it(self):
        before = contents(self.home)
        rigbox.copy_config(self.rig)
        changer = [sys.executable, "-I", "-c", CHANGER, str(CORE), json.dumps({**CHANGES, **HYPRLAND_CHANGES})]
        ran = subprocess.run(
            rigbox.boxed(self.rig, rigbox.on_its_own_bus(self.rig, changer)),
            preexec_fn=rigbox.keep_signals_inside,
            capture_output=True,
            text=True,
        )
        self.assertEqual(ran.returncode, 0, ran.stderr)
        self.assertEqual(contents(self.home), before)

        answers = json.loads(ran.stdout)
        for verb in CHANGES:
            self.assertEqual(answers[verb]["t"], "ok", answers[verb])
        for verb in HYPRLAND_CHANGES:
            self.assertIn("not in Hyprland", answers[verb]["msg"])
        config = self.rig / "config"
        settings = (config / "mars/settings.toml").read_text()
        for written in ("dracula", "sharp", "floating", "roomy", "1.15", "41", "robbyrussell"):
            self.assertIn(written, settings)
        self.assertIn("reader.desktop", (config / "mimeapps.list").read_text())
        self.assertTrue((config / "dconf/user").exists())
        self.assertTrue((config / "mars/theme/colors.css").exists(), ran.stderr)
        self.assertIn("cursor-style = bar", (config / "mars/theme/ghostty-terminal").read_text())


if __name__ == "__main__":
    unittest.main()
