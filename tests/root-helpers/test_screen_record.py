import fcntl
import json
import shutil
import subprocess
import time
import unittest

import support
from fakes_store_vpn import BASH, STUB, TempRoot

SCRIPT = support.REPO / "mars/.local/share/mars/bin/mars-toggle-screen-record"
TOOLS = ("cat", "date", "flock", "jq", "mkdir", "mktemp", "rm", "touch", "grep")
REAL_SLEEP = shutil.which("sleep", path="/usr/bin:/bin")
REGION = "10,20 300x200"
PICK = "mars-core-ctl call video_encoder.pick family=ffmpeg"
FORGET = ["mars-core-ctl", "call", "video_encoder.forget", "family=ffmpeg"]
VA = {"kind": "va", "encoder": "h264_vaapi", "node": "/dev/dri/renderD129"}
SOFTWARE = {"kind": "software", "encoder": "libx264"}
LOCK = "mars-screen-record.lock"
NO_ENCODER = ["notify-send", "-a", "Screen recording", "-h", "boolean:x-mars-own:true",
              "-u", "critical", "Recording failed", "This computer has no working video encoder."]
NO_SHELL = NO_ENCODER[:-1] + ["The Mars shell isn't running."]
DIED = NO_ENCODER[:-1]
WAIT_SECONDS = 10

UNTIL_THE_RECORDER_IS_REAPED = """#!{bash}
pid=$(<"{pidfile}")
while [[ -d /proc/$pid ]]; do {sleep} 0.01; done
"""
RECORDER_THAT_RUNS = """#!/usr/bin/python3 -IB
import json, os, sys, time
with open(os.environ["STUB_LOG"], "a") as log:
    log.write(json.dumps({{"argv": ["wf-recorder", *sys.argv[1:]]}}) + "\\n")
time.sleep({seconds})
"""
RECORDER_UNTIL_STOPPED = """#!/usr/bin/python3 -IB
import json, os, signal, sys, time
def ran(*argv):
    with open(os.environ["STUB_LOG"], "a") as log:
        log.write(json.dumps({{"argv": argv}}) + "\\n")
stops = []
signal.signal(signal.SIGINT, lambda *_: (stops.append(1), ran("asked to stop")))
open(sys.argv[-1], "w").close()
ran("wf-recorder", *sys.argv[1:])
for _ in range(2000):
    if stops and os.path.exists("{may_end}"):
        break
    time.sleep(0.01)
"""
STOPPED_WHILE_IT_STARTS = """#!{bash}
[[ $1 == 0.5 ]] || exec {sleep} "$1"
pid=$(<"{pidfile}")
until grep -q '"wf-recorder"' "{log}"; do {sleep} 0.01; done
{bash} "{script}" &
while [[ -d /proc/$pid ]]; do {sleep} 0.01; done
"""
ANSWER_ONCE_LET_GO = """#!{bash}
: > "{asked}"
while [[ ! -e "{gate}" ]]; do {sleep} 0.01; done
printf '%s\\n' '{answer}'
: > "{answered}"
"""
REGION_ONCE_CORE_IS_ASKED = """#!{bash}
for _ in $(seq {tries}); do
    [[ -e "{asked}" ]] && break
    {sleep} 0.01
done
[[ -e "{asked}" ]] && : > "{gate}" && echo "{region}"
"""


class RecordRig:
    def __init__(self):
        self.root = TempRoot()
        base = self.root.path
        self.stubs = base / "stubs"
        self.tools = base / "tools"
        self.bin = base / "prefix/bin"
        self.home = base / "home"
        self.runtime = base / "run"
        self.files = self.runtime / "wf-recorder"
        for d in (self.stubs, self.tools, self.bin, self.home, self.runtime):
            d.mkdir(parents=True)
        for name in (*TOOLS, "seq"):
            (self.tools / name).symlink_to(shutil.which(name, path="/usr/bin:/bin"))
        for stub in (self.stubs / "notify-send", self.stubs / "slurp", self.stubs / "wf-recorder",
                     self.bin / "mars-core-ctl", self.bin / "mars-shell-send"):
            self.fake(stub, STUB)
        self.fake(self.stubs / "sleep", UNTIL_THE_RECORDER_IS_REAPED.format(
            bash=BASH, pidfile=f"{self.files}.pid", sleep=REAL_SLEEP))
        if "/tmp" in SCRIPT.read_text():
            raise AssertionError("mars-toggle-screen-record: a path in /tmp, which every account shares")
        self.log = base / "stub.log"
        self.responses_file = base / "responses.json"
        self.responses = {"slurp": {"out": REGION + "\n"}}

    def close(self):
        self.root.close()

    def fake(self, path, text: str):
        path.write_text(text)
        path.chmod(0o755)

    def reply(self, argv: str, out: str = "", code: int = 0):
        self.responses[argv] = {"out": out, "code": code}

    def core_answers(self, encoder: dict):
        self.reply(PICK, json.dumps(encoder) + "\n")

    def start(self) -> subprocess.Popen:
        self.responses_file.write_text(json.dumps(self.responses))
        env = {"PATH": f"{self.stubs}:{self.tools}", "HOME": str(self.home),
               "XDG_RUNTIME_DIR": str(self.runtime), "MARS_PREFIX": str(self.bin.parent),
               "STUB_LOG": str(self.log), "STUB_RESPONSES": str(self.responses_file), "LC_ALL": "C"}
        return subprocess.Popen([BASH, str(SCRIPT)], env=env, cwd=self.root.path, stdin=subprocess.DEVNULL,
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)

    def ended(self, run: subprocess.Popen) -> subprocess.CompletedProcess:
        with run:
            out, err = run.communicate(timeout=30)
        return subprocess.CompletedProcess(run.args, run.returncode, out, err)

    def run(self) -> subprocess.CompletedProcess:
        return self.ended(self.start())

    def calls(self, name: str | None = None) -> list[list[str]]:
        if not self.log.exists():
            return []
        calls = [json.loads(line)["argv"] for line in self.log.read_text().splitlines()]
        return [argv for argv in calls if name in (None, argv[0])]

    def left_behind(self) -> list[str]:
        return sorted(path.name for path in self.runtime.glob("wf-recorder.*")
                      if path.suffix != ".log")


class ScreenRecord(unittest.TestCase):
    def rig(self) -> RecordRig:
        rig = RecordRig()
        self.addCleanup(rig.close)
        return rig

    def recorder_arguments(self, encoder: dict) -> list[str]:
        rig = self.rig()
        rig.core_answers(encoder)
        rig.run()
        [recorder] = rig.calls("wf-recorder")
        self.assertEqual(recorder[-4:-1], ["-g", REGION, "-f"])
        self.assertTrue(recorder[-1].startswith(f"{rig.home}/Videos/Recordings/recording-"), recorder)
        return recorder[1:-4]

    def test_a_va_answer_records_on_the_node_the_trial_passed(self):
        self.assertEqual(self.recorder_arguments(VA),
                         ["--codec", "h264_vaapi", "-d", "/dev/dri/renderD129"])

    def test_a_low_power_va_answer_records_in_low_power(self):
        self.assertEqual(self.recorder_arguments({**VA, "low_power": True}),
                         ["--codec", "h264_vaapi", "-d", "/dev/dri/renderD129", "-p", "low_power=1"])

    def test_an_nvenc_answer_names_no_node(self):
        self.assertEqual(self.recorder_arguments({"kind": "nvenc", "encoder": "h264_nvenc"}),
                         ["--codec", "h264_nvenc"])

    def test_a_software_answer_records_420_ultrafast_at_30_fps(self):
        self.assertEqual(self.recorder_arguments(SOFTWARE),
                         ["--codec", "libx264", "-x", "yuv420p", "-p", "preset=ultrafast", "-r", "30"])

    def test_no_working_encoder_is_said_and_nothing_records(self):
        rig = self.rig()
        rig.reply(PICK, code=1)
        result = rig.run()
        self.assertEqual(result.returncode, 1)
        self.assertEqual(rig.calls("notify-send"), [NO_ENCODER])
        self.assertEqual(rig.calls("wf-recorder"), [])
        self.assertEqual(rig.calls("mars-shell-send"), [])
        self.assertEqual(rig.left_behind(), [])
        self.assertEqual(sorted(path.name for path in rig.runtime.iterdir()), [LOCK])

    def test_no_core_is_said_and_nothing_records(self):
        rig = self.rig()
        rig.reply(PICK, code=3)
        result = rig.run()
        self.assertEqual(result.returncode, 1)
        self.assertEqual(rig.calls("notify-send"), [NO_SHELL])
        self.assertEqual(rig.calls("wf-recorder"), [])

    def test_a_missing_mars_core_ctl_reads_as_no_core(self):
        rig = self.rig()
        (rig.bin / "mars-core-ctl").unlink()
        result = rig.run()
        self.assertEqual(result.returncode, 1)
        self.assertEqual(rig.calls("notify-send"), [NO_SHELL])

    def test_a_recorder_dead_at_start_makes_core_forget_its_answer(self):
        rig = self.rig()
        rig.core_answers(VA)
        result = rig.run()
        self.assertEqual(result.returncode, 1)
        self.assertEqual(rig.calls("mars-core-ctl")[1:], [FORGET])
        self.assertEqual(rig.calls("notify-send"), [DIED + [f"Check {rig.files}.log"]])
        self.assertEqual(rig.calls("mars-shell-send"), [["mars-shell-send", "send", "bar", "recording"]] * 2)
        self.assertEqual(rig.left_behind(), [])

    def test_a_recording_that_starts_keeps_the_answer_and_its_files(self):
        rig = self.rig()
        rig.core_answers(VA)
        rig.fake(rig.stubs / "wf-recorder", RECORDER_THAT_RUNS.format(seconds=1))
        rig.fake(rig.stubs / "sleep", f"#!{BASH}\n")
        result = rig.run()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(rig.calls("mars-core-ctl"), [PICK.split()])
        self.assertEqual(rig.calls("notify-send"), [])
        self.assertEqual(rig.left_behind(), ["wf-recorder.file", "wf-recorder.pid", "wf-recorder.start"])
        [recorder] = rig.calls("wf-recorder")
        self.assertEqual(rig.files.with_suffix(".file").read_text().strip(), recorder[-1])
        self.assertEqual(sorted(path.name for path in rig.runtime.iterdir()),
                         [LOCK, "wf-recorder.file", "wf-recorder.log", "wf-recorder.pid", "wf-recorder.start"])

    def test_a_recording_stopped_as_it_starts_is_saved_and_did_not_fail(self):
        rig = self.rig()
        rig.core_answers(VA)
        rig.fake(rig.stubs / "wf-recorder", RECORDER_UNTIL_STOPPED.format(may_end=rig.root.path))
        rig.fake(rig.stubs / "sleep", STOPPED_WHILE_IT_STARTS.format(
            bash=BASH, sleep=REAL_SLEEP, pidfile=f"{rig.files}.pid", log=rig.log, script=SCRIPT))
        result = rig.run()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.saved_once(rig)

    def saved_once(self, rig: RecordRig):
        [recorder] = rig.calls("wf-recorder")
        saved = recorder[-1].replace(str(rig.home), "~")
        self.assertEqual(rig.calls("notify-send"), [
            ["notify-send", "-a", "Screen recording", "-h", "boolean:x-mars-own:true", "Recording saved", saved]])
        self.assertEqual(rig.calls("mars-core-ctl"), [PICK.split()])
        self.assertEqual(rig.left_behind(), [])

    def test_pressed_again_while_the_recorder_ends_it_is_saved_once_and_nothing_new_records(self):
        rig = self.rig()
        rig.core_answers(VA)
        may_end = rig.root.path / "may-end"
        rig.fake(rig.stubs / "wf-recorder", RECORDER_UNTIL_STOPPED.format(may_end=may_end))
        rig.fake(rig.stubs / "sleep", f'#!{BASH}\nexec {REAL_SLEEP} "$1"\n')
        runs = [rig.start()]
        self.until(lambda: rig.calls("wf-recorder") and (rig.runtime / "wf-recorder.file").exists())
        for presses in (1, 2):
            runs.append(rig.start())
            self.until(lambda: len(rig.calls("asked to stop")) == presses or len(rig.calls("slurp")) > 1)
        may_end.touch()
        for result in map(rig.ended, runs):
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(len(rig.calls("slurp")), 1)
        self.saved_once(rig)

    def until(self, done):
        deadline = time.monotonic() + WAIT_SECONDS
        while not done():
            self.assertLess(time.monotonic(), deadline)
            time.sleep(0.01)

    def slow_core(self, rig: RecordRig):
        asked, gate, answered = (rig.root.path / name for name in ("asked", "gate", "answered"))
        self.addCleanup(gate.touch)
        rig.fake(rig.bin / "mars-core-ctl", ANSWER_ONCE_LET_GO.format(
            bash=BASH, asked=asked, gate=gate, answered=answered, sleep=REAL_SLEEP,
            answer=json.dumps(SOFTWARE)))
        return asked, gate, answered

    def test_core_is_asked_while_the_region_is_picked(self):
        rig = self.rig()
        asked, gate, _ = self.slow_core(rig)
        rig.fake(rig.stubs / "slurp", REGION_ONCE_CORE_IS_ASKED.format(
            bash=BASH, asked=asked, gate=gate, sleep=REAL_SLEEP, region=REGION,
            tries=WAIT_SECONDS * 100))
        rig.run()
        [recorder] = rig.calls("wf-recorder")
        self.assertEqual(recorder[1:3], ["--codec", "libx264"])

    def test_a_cancelled_pick_leaves_no_file_and_no_lock_to_a_question_still_open(self):
        rig = self.rig()
        _, gate, answered = self.slow_core(rig)
        rig.reply("slurp")
        result = rig.run()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(sorted(path.name for path in rig.runtime.iterdir()), [LOCK])
        with open(rig.runtime / LOCK) as lock:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        gate.touch()
        deadline = time.monotonic() + WAIT_SECONDS
        while not answered.exists() and time.monotonic() < deadline:
            time.sleep(0.01)
        self.assertTrue(answered.exists())
        self.assertEqual(sorted(path.name for path in rig.runtime.iterdir()), [LOCK])
        self.assertEqual(rig.calls(), [["slurp"]])
        self.assertEqual(rig.left_behind(), [])


if __name__ == "__main__":
    unittest.main()
