"""mars-undo's check with several people signed in: whose desktop it follows, and what counts as a
crash. Its two functions run as they are, on a made-up /run/user."""

import os
import re
import socket
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[2] / "src/mars-undo/mars-undo"
ALICE, BOB, ROOT = "1000", "1001", "0"
STUBS = """
set -euo pipefail
each_user() { local uid; for uid in $USERS; do echo "$uid $uid"; done; }
setpriv() { while [[ $1 == --* ]]; do shift; done; "$@"; }
unit_status() {
  local word uid=
  for word; do case $word in XDG_RUNTIME_DIR=*) uid=${word##*/} ;; esac; done
  local unit="UNIT_$uid"
  echo "${!unit:-inactive - 0}"
}
"""


def function(name: str) -> str:
    return re.search(rf"^{name}\(\) \{{\n.*?^\}}\n", SCRIPT.read_text(), re.M | re.S)[0]


class Check(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.run_user = Path(folder.name)
        for uid in (ROOT, ALICE, BOB):
            (self.run_user / uid / "systemd").mkdir(parents=True)
            (self.run_user / uid / "mars").mkdir()
            manager = socket.socket(socket.AF_UNIX)
            self.addCleanup(manager.close)
            manager.bind(str(self.run_user / uid / "systemd/private"))

    def told(self, call: str, people: list[str], **units: str) -> str:
        body = STUBS + function("status_of") + function("desktop_crashes")
        # setpriv is a function here, which timeout can't start
        body = body.replace("/run/user/", f"{self.run_user}/").replace("timeout 5 ", "")
        env = {**os.environ, "USERS": " ".join(people), **units}
        run = subprocess.run(["bash", "-c", body + call], env=env, capture_output=True, text=True)
        self.assertEqual(run.stderr, "")
        return run.stdout.strip()

    def crashed(self, uid: str, *times: str):
        (self.run_user / uid / "mars/desktop-crashes").write_text("".join(f"{time}\n" for time in times))

    def test_the_desktop_followed_is_told_while_someone_listed_before_it_signs_in(self):
        self.assertEqual(self.told("status_of user desktop bobs", [ALICE, BOB],
                                   UNIT_1000="active alices 0", UNIT_1001="active bobs 0"), "active bobs 0")

    def test_one_that_stays_up_never_hides_the_restarts_of_anothers(self):
        for bobs in ("active bobs-next 3", "activating - 3", "failed - 3"):
            for people in ([ALICE, BOB], [BOB, ALICE]):
                with self.subTest(bobs=bobs, people=people):
                    self.assertEqual(self.told("status_of user desktop alices", people,
                                               UNIT_1000="active alices 0", UNIT_1001=bobs), "active alices 3")

    def test_with_none_followed_yet_the_first_that_is_up_is_told(self):
        self.assertEqual(self.told("status_of user desktop", [ROOT, ALICE, BOB],
                                   UNIT_1000="active alices 0", UNIT_1001="active bobs 0"), "active alices 0")

    def test_when_the_one_followed_ended_another_that_is_up_is_told(self):
        self.assertEqual(self.told("status_of user desktop bobs", [ALICE, BOB],
                                   UNIT_1000="active alices 0", UNIT_1001="failed - 0"), "active alices 0")

    def test_the_one_followed_started_again_is_told_with_its_new_name(self):
        self.assertEqual(self.told("status_of user desktop bobs", [BOB], UNIT_1001="active bobs-next 1"),
                         "active bobs-next 1")

    def test_a_desktop_that_gave_up_is_told_when_none_is_up(self):
        self.assertEqual(self.told("status_of user desktop bobs", [ROOT, BOB, ALICE], UNIT_1001="failed - 5"),
                         "failed - 5")

    def test_someone_signing_in_or_out_changes_nothing_about_the_crashes(self):
        alone = self.told("desktop_crashes", [ALICE])
        self.assertEqual(self.told("desktop_crashes", [ROOT, ALICE, BOB]), alone)
        self.crashed(ALICE, "100")
        self.assertEqual(self.told("desktop_crashes", [ALICE]), self.told("desktop_crashes", [ROOT, ALICE, BOB]))

    def test_each_crash_of_anyone_changes_them_and_the_most_is_told(self):
        seen = [self.told("desktop_crashes", [ALICE, BOB])]
        self.crashed(ALICE, "100")
        seen.append(self.told("desktop_crashes", [ALICE, BOB]))
        self.crashed(BOB, "101")
        seen.append(self.told("desktop_crashes", [ALICE, BOB]))
        self.crashed(BOB, "101", "102")
        seen.append(self.told("desktop_crashes", [ALICE, BOB]))
        self.assertEqual(len(set(seen)), 4)
        self.assertEqual([told.split()[0] for told in seen], ["0", "1", "1", "2"])


if __name__ == "__main__":
    unittest.main()
