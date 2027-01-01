import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import support

SCRIPT = support.REPO / "mars/.local/share/mars/bin/mars-sleep-log"


class SleepLog(unittest.TestCase):
    def asleep(self, seconds: int) -> str:
        with tempfile.TemporaryDirectory() as folder:
            log = Path(folder) / "sleep.jsonl"
            ends = ({"event": event, "action": "suspend", "t": at, "ac": True}
                    for event, at in (("pre", 1_800_000_000), ("post", 1_800_000_000 + seconds)))
            log.write_text("".join(json.dumps(end) + "\n" for end in ends))
            shown = subprocess.run([sys.executable, "-I", "-B", str(SCRIPT)], capture_output=True, text=True,
                                   check=True, timeout=20, env={**os.environ, "MARS_SLEEP_LOG": str(log)})
        return shown.stdout.splitlines()[1].split("suspend")[1].split()[0]

    def test_a_time_asleep_never_shows_sixty_minutes(self):
        for seconds, shown in ((45 * 60, "45m"), (3569, "59m"), (3585, "1h00"), (3600 + 5 * 60, "1h05"),
                               (7185, "2h00"), (7 * 3600 + 42 * 60, "7h42")):
            with self.subTest(seconds=seconds):
                self.assertEqual(self.asleep(seconds), shown)


if __name__ == "__main__":
    unittest.main()
