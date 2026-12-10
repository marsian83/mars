import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import types
from pathlib import Path

import support

TESTS = Path(__file__).resolve().parent
BASH = shutil.which("bash", path="/usr/bin:/bin")


class Proxy:
    def __init__(self, real, **overrides):
        self._real = real
        self.__dict__.update(overrides)

    def __getattr__(self, name):
        return getattr(self._real, name)


def os_proxy(**overrides):
    overrides.setdefault("environ", dict(os.environ))
    return Proxy(os, **overrides)


def text_stdin(data: bytes):
    return io.TextIOWrapper(io.BytesIO(data), encoding="utf-8", errors="strict")


class Completed:
    def __init__(self, stdout="", returncode=0):
        self.stdout = stdout
        self.returncode = returncode


class Lines:
    def __init__(self, lines):
        self.lines, self.rest = iter(lines), ""

    def readline(self, limit=-1):
        text = self.rest or next(self.lines, "")
        cut = len(text) if limit < 0 else limit
        self.rest = text[cut:]
        return text[:cut]


class FakeProc:
    next_pid = 4100

    def __init__(self, argv, lines, code, kwargs):
        FakeProc.next_pid += 1
        self.pid = FakeProc.next_pid
        self.argv = argv
        self.kwargs = kwargs
        self.stdout = Lines(f"{line}\n" for line in lines)
        self._code = code
        self.returncode = None
        self.on_line = None

    def poll(self):
        return self.returncode

    def wait(self):
        self.returncode = self._code
        return self._code


class FakeSubprocess:
    DEVNULL = subprocess.DEVNULL
    PIPE = subprocess.PIPE
    STDOUT = subprocess.STDOUT

    def __init__(self, outputs=None, popen=None):
        self.outputs = outputs or {}
        self.popen_script = popen or {}
        self.runs = []
        self.popens = []
        self.procs = []

    def run(self, argv, **kwargs):
        self.runs.append(list(argv))
        out = self.outputs.get(tuple(argv), "")
        if isinstance(out, Completed):
            return out
        return Completed(out)

    def Popen(self, argv, **kwargs):
        argv = list(argv)
        self.popens.append(argv)
        lines, code = self.popen_script.get(tuple(argv), ([], 0))
        proc = FakeProc(argv, lines, code, kwargs)
        self.procs.append(proc)
        return proc


class TempRoot:
    def __init__(self):
        self._dir = tempfile.TemporaryDirectory(prefix="mars-root-helpers-")
        self.path = Path(self._dir.name)

    def close(self):
        self._dir.cleanup()


STUB = """#!/usr/bin/python3 -IB
import json, os, sys
name = os.path.basename(sys.argv[0])
argv = [name, *sys.argv[1:]]
entry = {"argv": argv}
if name == "nft" and sys.argv[1:] == ["-f", "-"]:
    entry["stdin"] = sys.stdin.read()
with open(os.environ["STUB_LOG"], "a") as log:
    log.write(json.dumps(entry) + "\\n")
with open(os.environ["STUB_RESPONSES"]) as f:
    responses = json.load(f)
reply = responses.get(" ".join(argv), {})
sys.stdout.write(reply.get("out", ""))
if reply.get("touch"):
    open(reply["touch"], "a").close()
sys.exit(reply.get("code", 0))
"""

HELPER_WRAPPER = """#!/usr/bin/python3 -IB
import os, sys
sys.path.insert(0, {tests!r})
import support
import fakes_store_vpn
helper = support.load("vpn-helper")
helper.os = fakes_store_vpn.os_proxy(geteuid=lambda: 0)
sys.exit(helper.main(sys.argv[1:]))
"""


class VpnRig:
    def __init__(self):
        self.root = TempRoot()
        base = self.root.path
        self.bin = base / "bin"
        self.mars = base / "mars"
        self.wireguard = base / "wireguard"
        self.run_dir = base / "state"
        self.log = base / "stub.log"
        self.responses_file = base / "responses.json"
        for d in (self.bin, self.mars, self.wireguard):
            d.mkdir()
        for name in ("nft", "ip", "wg"):
            stub = self.bin / name
            stub.write_text(STUB)
            stub.chmod(0o755)
        wrapper = self.mars / "vpn-helper"
        wrapper.write_text(HELPER_WRAPPER.format(tests=str(TESTS)))
        wrapper.chmod(0o755)
        for name in ("vpn-killswitch", "vpn-lan", "vpn-lib.sh"):
            target = self.mars / name
            target.write_text(self.relocate((support.HELPERS / name).read_text(), name))
            target.chmod(0o755)
        self.responses = {}

    def relocate(self, text: str, name: str) -> str:
        if name != "vpn-lib.sh":
            if text.count("PATH=/usr/bin\n") != 1:
                raise AssertionError(f"{name}: no single PATH=/usr/bin line to point at the stubs")
            text = text.replace("PATH=/usr/bin\n", f"PATH={self.bin}:/usr/bin\n")
        text = (text.replace("/usr/lib/mars/root/", f"{self.mars}/")
                .replace("/etc/wireguard/", f"{self.wireguard}/")
                .replace("/run/mars-vpn", str(self.run_dir)))
        code = "\n".join(line.split("#", 1)[0] for line in text.splitlines()
                         if not line.lstrip().startswith("#")).replace(str(self.root.path), "")
        for prefix in ("/etc/", "/run/", "/var/"):
            if prefix in code:
                raise AssertionError(f"{name}: an absolute path {prefix} left after relocating")
        return text

    def close(self):
        self.root.close()

    def reply(self, argv: str, out: str = "", code: int = 0, touch: str | None = None):
        self.responses[argv] = {"out": out, "code": code, **({"touch": touch} if touch else {})}

    def conf(self, name: str, text: str) -> Path:
        path = self.wireguard / f"{name}.conf"
        path.write_text(text)
        return path

    def run(self, script: str, *args: str, timeout: float = 30):
        self.responses_file.write_text(json.dumps(self.responses))
        env = {"STUB_LOG": str(self.log), "STUB_RESPONSES": str(self.responses_file),
               "MARS_HELPERS_DIR": str(support.HELPERS), "HOME": str(self.root.path), "LC_ALL": "C"}
        return subprocess.run([BASH, str(self.mars / script), *args], env=env, cwd=self.root.path,
                              stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=timeout)

    def calls(self) -> list[dict]:
        if not self.log.exists():
            return []
        return [json.loads(line) for line in self.log.read_text().splitlines()]

    def argvs(self) -> list[list[str]]:
        return [c["argv"] for c in self.calls()]

    def nft_script(self) -> str:
        scripts = [c["stdin"] for c in self.calls() if c["argv"] == ["nft", "-f", "-"]]
        if len(scripts) != 1:
            raise AssertionError(f"expected one nft -f - call, got {len(scripts)}")
        return scripts[0]


def module_sys(stdin=None):
    return Proxy(sys, stdin=stdin if stdin is not None else text_stdin(b""), stderr=io.StringIO())


def namespace(**fields):
    return types.SimpleNamespace(**fields)
