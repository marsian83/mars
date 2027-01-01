import fcntl
import json
import os
import resource
import shutil
import signal
import subprocess
import tempfile
import time
import unittest
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
SCRIPT = REPO / "mars/.local/share/mars/bin/mars-screenshot"
BASH = shutil.which("bash")
TOOLS = ("cat", "date", "flock", "grep", "head", "jq", "mkdir", "mktemp", "mv", "rm", "seq", "sleep",
         "timeout")
WAIT_SECONDS = 10
PICTURE_BYTES = 200_000

GRIM = """
n=1
while ! mkdir "$RIG/shot-$n" 2>/dev/null; do n=$((n + 1)); done
[ -e "$RIG/grim-fails" ] && exit 1
out=${@: -1}
[ "$out" = - ] && out=/dev/stdout
{
  printf 'P'
  while [ -e "$RIG/hold-$n" ]; do sleep 0.01; done
  printf 'icture %s ' "$n"
  head -c %SIZE% /dev/zero
  [ ! -e "$RIG/grim-dies" ]
} >"$out"
"""
STUBS = {
    "grim": GRIM.replace("%SIZE%", str(PICTURE_BYTES)),
    "hyprpicker": 'echo $$ >"$RIG/freeze"\nexec sleep 30',
    "hyprctl": """[ "$1" = layers ] && [ -s "$RIG/freeze" ] && echo 'namespace: hyprpicker'
[ "$2" = monitors ] && echo '[{"name":"A-1","focused":true,"activeWorkspace":{"id":1,"name":"1"},"specialWorkspace":{"name":""}}]'
[ "$2" = clients ] && [ -e "$RIG/windows" ] && cat "$RIG/windows"
[ "$2" = activewindow ] && [ -e "$RIG/windows" ] && jq '.[0]' "$RIG/windows"
true""",
    "slurp": "echo '10,20 300x200'",
    "pkill": "true",
    "xdg-user-dir": 'echo "$HOME/Pictures"',
    "wl-copy": 'if [ -e "$RIG/clipboard-sticks" ]; then mv "$RIG/clipboard-sticks" "$RIG/clipboard-stuck"; exec sleep 30; fi\n'
               'head -c 10 >>"$RIG/clipboard"; echo >>"$RIG/clipboard"; cat >/dev/null',
    "notify-send": 'echo "notify $*" >>"$RIG/shell"',
    "mars-shell-send": '[ -e "$RIG/core-stuck" ] && exec sleep 30\necho "$*" >>"$RIG/shell"',
}


def until(what):
    end = time.monotonic() + WAIT_SECONDS
    while time.monotonic() < end:
        if what():
            return
        time.sleep(0.01)
    raise AssertionError("waited too long")


def running(pid):
    try:
        return Path(f"/proc/{pid}/stat").read_text().split(") ")[1][0] != "Z"
    except FileNotFoundError:
        return False


class Screenshot(unittest.TestCase):
    def setUp(self):
        self.rig = Path(tempfile.mkdtemp(prefix="mars-screenshot-test."))
        self.addCleanup(shutil.rmtree, self.rig)
        for name in ("bin", "run", "home"):
            (self.rig / name).mkdir()
        for name in TOOLS:
            (self.rig / "bin" / name).symlink_to(shutil.which(name, path="/usr/bin:/bin"))
        for name, body in STUBS.items():
            stub = self.rig / "bin" / name
            stub.write_text(f"#!{BASH}\n{body}\n")
            stub.chmod(0o755)
        self.pictures = self.rig / "home/Pictures/screenshots"
        self.started = []
        self.addCleanup(self.end_all)

    def end_all(self):
        for process in self.started:
            if process.poll() is None:
                os.killpg(process.pid, signal.SIGKILL)
                process.wait()

    def start(self, *args, **options):
        env = {"PATH": str(self.rig / "bin"), "HOME": str(self.rig / "home"), "RIG": str(self.rig),
               "XDG_RUNTIME_DIR": str(self.rig / "run"), "MARS_PREFIX": str(self.rig)}
        process = subprocess.Popen([BASH, str(SCRIPT), *args], env=env, start_new_session=True,
                                   stdin=subprocess.DEVNULL, **options)
        self.started.append(process)
        return process

    def read(self, name):
        path = self.rig / name
        return path.read_text().splitlines() if path.exists() else []

    def last_told(self):
        """The sound is played on its own meanwhile, so the shell can hear of it at any time."""
        return [line for line in self.read("shell") if "screen-capture" not in line][-1]

    def saved(self, folder=None):
        folder = folder or self.pictures
        return sorted(p.name for p in folder.iterdir()) if folder.exists() else []

    def hold(self, shot):
        (self.rig / f"hold-{shot}").touch()

    def release(self, shot):
        (self.rig / f"hold-{shot}").unlink()

    def freeze_is_gone(self):
        pid = self.read("freeze")
        return bool(pid) and not running(int(pid[0]))

    def assert_whole(self, path, shot):
        self.assertEqual(path.read_bytes(), f"Picture {shot} ".encode() + bytes(PICTURE_BYTES))

    def assert_failed(self, process, reason):
        self.assertEqual(process.wait(WAIT_SECONDS), 1)
        self.assertEqual([line for line in self.read("shell") if "capture taken" in line], [])
        self.assertIn(reason, self.last_told())
        self.assertEqual(self.saved(), [])
        self.assertEqual(self.read("clipboard"), [])
        self.assertTrue(self.freeze_is_gone())

    def test_the_freeze_leaves_while_grim_is_still_compressing(self):
        self.hold(1)
        process = self.start("region")
        until(self.freeze_is_gone)
        until(lambda: any("screen-capture" in line for line in self.read("shell")))
        self.assertIsNone(process.poll())
        self.assertEqual(self.read("clipboard"), [])
        self.assertEqual([n for n in self.saved() if not n.startswith(".")], [])
        self.release(1)
        self.assertEqual(process.wait(WAIT_SECONDS), 0)
        [name] = self.saved()
        self.assert_whole(self.pictures / name, 1)
        self.assertEqual(self.read("clipboard"), ["Picture 1 "])
        self.assertEqual(self.last_told(), f"send capture taken saved {self.pictures / name}")

    def windows(self, *windows):
        base = {"hidden": False, "pinned": False, "floating": False, "fullscreen": 0, "focusHistoryID": 0,
                "workspace": {"name": "1"}, "at": [0, 0], "size": [800, 600]}
        (self.rig / "windows").write_text(json.dumps([base | window for window in windows]))

    def told_of(self, *args):
        self.assertEqual(self.start(*args).wait(WAIT_SECONDS), 0)
        return self.last_told().split(".png")[1]

    def test_the_shell_hears_which_window_the_middle_of_a_region_is_in(self):
        self.windows({"pid": 1, "title": "Behind", "focusHistoryID": 1},
                     {"pid": 2, "title": "A page, 100%", "at": [100, 100]},
                     {"pid": 3, "title": "Minimized", "hidden": True, "floating": True},
                     {"pid": 4, "title": "Elsewhere", "workspace": {"name": "2"}, "floating": True},
                     {"pid": 5, "title": "Beside", "at": [161, 0], "floating": True})
        self.assertEqual(self.told_of("region"), " 2 A%20page%2C%20100%25 60,20")

    def test_a_window_without_a_title_still_gets_its_notification(self):
        self.windows({"pid": 7, "title": ""})
        self.assertEqual(self.told_of("region"), " 7  160,120")

    def test_a_shot_of_the_screen_names_the_window_in_use(self):
        self.windows({"pid": 7, "title": "Page"})
        self.assertEqual(self.told_of("screen"), " 7 Page")

    def test_a_second_shot_during_the_first_is_taken_and_reaches_the_clipboard_last(self):
        self.hold(1)
        first = self.start("screen")
        until(lambda: any("screen-capture" in line for line in self.read("shell")))
        second = self.start("screen")
        until(lambda: (self.rig / "shot-2").exists())
        time.sleep(0.3)
        self.assertEqual(self.read("clipboard"), [])
        self.release(1)
        self.assertEqual(first.wait(WAIT_SECONDS), 0)
        self.assertEqual(second.wait(WAIT_SECONDS), 0)
        self.assertEqual(self.read("clipboard"), ["Picture 1 ", "Picture 2 "])
        taken = [line.split()[-1] for line in self.read("shell") if "capture taken" in line]
        self.assertEqual(len(set(taken)), 2)
        for shot, path in enumerate(taken, 1):
            self.assert_whole(Path(path), shot)

    def test_a_stuck_core_loses_no_picture_and_blocks_no_press(self):
        (self.rig / "core-stuck").touch()
        for shot in (1, 2, 3):
            began = time.monotonic()
            self.start("screen")
            until(lambda: len(self.read("clipboard")) == shot)
            self.assertLess(time.monotonic() - began, 3)
            self.assertEqual(len([n for n in self.saved() if not n.startswith(".")]), shot)
        self.assertEqual(self.read("clipboard"), ["Picture 1 ", "Picture 2 ", "Picture 3 "])

    def lets_the_next_start(self, shot):
        """A press while an earlier one still holds the lock only cancels it."""
        if not (self.rig / f"shot-{shot}").exists():
            return False
        with open(self.rig / "run/mars-screenshot.lock") as lock:
            try:
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                return False
        return True

    def three_quick_shots(self):
        shots = []
        for shot in (1, 2, 3):
            shots.append(self.start("screen"))
            until(lambda: self.lets_the_next_start(shot))
        return shots

    def test_three_quick_shots_end_with_the_newest_on_the_clipboard(self):
        self.hold(1)
        shots = self.three_quick_shots()
        time.sleep(0.3)
        self.assertEqual(self.read("clipboard"), [])
        self.release(1)
        self.assertEqual([shot.wait(WAIT_SECONDS) for shot in shots], [0, 0, 0])
        self.assertEqual(self.read("clipboard"), ["Picture 1 ", "Picture 2 ", "Picture 3 "])
        self.assertEqual(len(self.saved()), 3)

    def test_a_killed_shot_lets_no_older_picture_over_a_newer_one(self):
        self.hold(1)
        first = self.start("screen")
        until(lambda: self.lets_the_next_start(1))
        second = self.start("screen")
        until(lambda: self.lets_the_next_start(2))
        time.sleep(0.5)
        os.killpg(second.pid, signal.SIGKILL)
        second.wait()
        self.assertEqual(self.start("screen").wait(WAIT_SECONDS), 0)
        self.assertEqual(self.read("clipboard"), ["Picture 3 "])
        self.release(1)
        self.assertEqual(first.wait(WAIT_SECONDS), 0)
        self.assertEqual(self.read("clipboard"), ["Picture 3 "])
        self.assertEqual(len([line for line in self.read("shell") if "capture taken saved" in line]), 2)
        self.assertEqual(len([name for name in self.saved() if not name.startswith(".")]), 2)

    def test_a_damaged_note_of_the_last_copy_stops_no_picture(self):
        note = self.rig / "run/mars-screenshot.copied"
        damaged = [b"", b"\0\xff\n", b"999999999999.00\n", b"9" * 40 + b"\n", b"-1\n", b"a[$(exit)]\n", b"08.09"]
        for shot, content in enumerate(damaged, 1):
            with self.subTest(content=content):
                note.write_bytes(content)
                self.assertEqual(self.start("screen").wait(WAIT_SECONDS), 0)
                self.assertEqual(self.read("clipboard")[-1], f"Picture {shot} ")
                self.assertEqual(len(self.saved()), shot)

    def test_a_note_of_the_last_copy_that_cannot_be_written_stops_no_picture(self):
        (self.rig / "run/mars-screenshot.copied").mkdir()
        for shot in (1, 2):
            self.assertEqual(self.start("screen").wait(WAIT_SECONDS), 0)
            self.assertEqual(self.read("clipboard")[-1], f"Picture {shot} ")
        self.assertEqual(len(self.saved()), 2)

    def test_a_stuck_clipboard_holds_the_next_shots_about_five_seconds(self):
        (self.rig / "clipboard-sticks").touch()
        began = time.monotonic()
        shots = self.three_quick_shots()
        self.assertEqual([shot.wait(WAIT_SECONDS) for shot in shots], [1, 0, 0])
        self.assertTrue(any("Couldn't copy the picture" in line for line in self.read("shell")))
        self.assertLess(time.monotonic() - began, 7)
        self.assertEqual(self.read("clipboard"), ["Picture 2 ", "Picture 3 "])
        self.assertEqual(len(self.saved()), 3)

    def test_a_failed_shot_whose_notice_hangs_holds_up_no_other(self):
        notify = self.rig / "bin/notify-send"
        notify.write_text(f"#!{BASH}\nexec sleep 30\n")
        (self.rig / "grim-dies").touch()
        self.start("screen")
        until(lambda: (self.rig / "shot-1").exists())
        time.sleep(0.5)
        (self.rig / "grim-dies").unlink()
        self.assertEqual(self.start("screen").wait(WAIT_SECONDS / 2), 0)
        self.assertEqual(self.read("clipboard"), ["Picture 2 "])

    def test_a_clipboard_only_shot_that_never_got_there_is_not_called_copied(self):
        (self.rig / "clipboard-sticks").touch()
        self.assertEqual(self.start("screen", "--clipboard").wait(WAIT_SECONDS), 1)
        self.assertIn("Couldn't copy the picture", self.last_told())

    def test_clipboard_only_keeps_the_picture_in_the_cache(self):
        self.assertEqual(self.start("region", "--clipboard").wait(WAIT_SECONDS), 0)
        cache = self.rig / "home/.cache/mars/screenshots"
        [name] = self.saved(cache)
        self.assert_whole(cache / name, 1)
        self.assertEqual(self.saved(), [])
        self.assertEqual(self.read("clipboard"), ["Picture 1 "])

    def test_grim_that_takes_nothing_is_reported(self):
        (self.rig / "grim-fails").touch()
        self.assert_failed(self.start("region"), "grim -g 10,20 300x200")
        self.assertFalse(any("screen-capture" in line for line in self.read("shell")))

    def test_grim_that_dies_halfway_leaves_no_file(self):
        (self.rig / "grim-dies").touch()
        self.assert_failed(self.start("region"), "grim -g")

    def test_a_full_disk_leaves_no_half_picture(self):
        def small_files_only():
            signal.signal(signal.SIGXFSZ, signal.SIG_IGN)
            resource.setrlimit(resource.RLIMIT_FSIZE, (65536, 65536))

        self.assert_failed(self.start("region", preexec_fn=small_files_only), "Couldn't save the picture")

    def test_a_logout_halfway_leaves_nothing_behind(self):
        self.hold(1)
        process = self.start("region")
        until(self.freeze_is_gone)
        os.killpg(process.pid, signal.SIGTERM)
        process.wait(WAIT_SECONDS)
        self.assertEqual(self.saved(), [])
        self.assertEqual(self.read("clipboard"), [])


if __name__ == "__main__":
    unittest.main()
