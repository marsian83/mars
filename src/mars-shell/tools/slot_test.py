import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SLOT = Path(__file__).resolve().parent / "slot"


class Keep(unittest.TestCase):
    def setUp(self):
        made = tempfile.TemporaryDirectory(prefix="mars-slot-")
        self.addCleanup(made.cleanup)
        self.cache = Path(made.name)
        self.owner = self.cache / "mars/slots/3/owner"
        self.owner.parent.mkdir(parents=True)

    def slot(self, *args):
        environment = {**os.environ, "XDG_CACHE_HOME": str(self.cache), "MARS_SLOTS": "3"}
        return subprocess.run([sys.executable, "-I", SLOT, *args], env=environment, capture_output=True, text=True)

    def state(self):
        return self.slot("list").stdout.splitlines()[2].split()[1]

    def test_a_free_slot_stays_free(self):
        kept = self.slot("keep", "3")
        self.assertEqual(self.state(), "free")
        self.assertEqual(kept.returncode, 1)
        self.assertIn("slot 3 is free", kept.stderr)

    def test_a_taken_slot_that_went_idle_is_busy_again(self):
        self.owner.write_text("alice\n")
        os.utime(self.owner, (0, 0))
        self.assertEqual(self.state(), "stale")
        self.assertEqual(self.slot("keep", "3").returncode, 0)
        self.assertEqual(self.state(), "busy")
        self.assertEqual(self.owner.read_text(), "alice\n")


if __name__ == "__main__":
    unittest.main()
