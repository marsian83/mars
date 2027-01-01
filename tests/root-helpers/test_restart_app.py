import json
import shutil
import subprocess
import time
import unittest

import support
from fakes_store_vpn import STUB, TempRoot

SCRIPT = support.REPO / "mars/.local/share/mars/bin/mars-restart-app"
NOBODY, TIMED_OUT = 1, 124
WAIT_SECONDS = 10


class RestartApp(unittest.TestCase):
    def setUp(self):
        root = TempRoot()
        self.addCleanup(root.close)
        self.stubs = root.path / "stubs"
        self.stubs.mkdir()
        self.log = root.path / "stub.log"
        self.responses = root.path / "responses.json"
        for name in ("pkill", "timeout", "mars-app"):
            (self.stubs / name).write_text(STUB)
            (self.stubs / name).chmod(0o755)
        for name, stand_in in (("id", "echo 1000"), ("setsid", 'exec "$@"')):
            (self.stubs / name).write_text(f"#!/bin/sh\n{stand_in}\n")
            (self.stubs / name).chmod(0o755)

    def restart(self, name: str, codes: dict[str, int]) -> list[str]:
        """What it ran, in order, each command answered with its code."""
        self.responses.write_text(json.dumps({argv: {"code": code} for argv, code in codes.items()}))
        subprocess.run([shutil.which("sh"), str(SCRIPT), name], timeout=20, check=True, capture_output=True,
                       env={"PATH": str(self.stubs), "STUB_LOG": str(self.log),
                            "STUB_RESPONSES": str(self.responses)})
        deadline = time.monotonic() + WAIT_SECONDS
        while not (ran := self.ran()) or not ran[-1].startswith("mars-app"):
            self.assertLess(time.monotonic(), deadline, ran)
            time.sleep(0.01)
        return ran

    def ran(self) -> list[str]:
        if not self.log.exists():
            return []
        return [" ".join(json.loads(line)["argv"]) for line in self.log.read_text().splitlines()]

    def test_it_starts_again_only_once_the_old_one_has_closed(self):
        ran = self.restart("spotify", {"pkill -KILL -u 1000 -x -- spotify": NOBODY})
        self.assertEqual(ran, ["pkill -u 1000 -x -- spotify", "timeout 20 pidwait -u 1000 -x -- spotify",
                               "pkill -KILL -u 1000 -x -- spotify", "mars-app -- spotify"])

    def test_one_too_stuck_to_close_is_ended(self):
        ran = self.restart("spotify", {"timeout 20 pidwait -u 1000 -x -- spotify": TIMED_OUT})
        self.assertEqual(ran, ["pkill -u 1000 -x -- spotify", "timeout 20 pidwait -u 1000 -x -- spotify",
                               "pkill -KILL -u 1000 -x -- spotify", "timeout 5 pidwait -u 1000 -x -- spotify",
                               "mars-app -- spotify"])

    def test_a_long_name_is_looked_for_as_the_kernel_keeps_it(self):
        ran = self.restart("telegram-desktop", {"pkill -u 1000 -x -- telegram-deskto": NOBODY})
        self.assertEqual(ran, ["pkill -u 1000 -x -- telegram-deskto", "mars-app -- telegram-desktop"])


if __name__ == "__main__":
    unittest.main()
