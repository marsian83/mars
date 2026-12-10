import json
import os
import subprocess
import tempfile
import threading
import time
import unittest
from pathlib import Path
from unittest import mock

import support

tripwire = support.load("tripwire")

PASSWD = """root:x:0:0::/root:/bin/bash
daemon:x:2:2::/:/usr/bin/nologin
alice:x:1000:1000::/home/alice:/usr/bin/zsh
bob:x:1001:1001::/home/bob:/usr/bin/zsh
nobody:x:65534:65534:Kernel Overflow User:/:/usr/bin/nologin
"""

GROUPS = {
    "root": ["root"],
    "wheel": ["alice"],
    "docker": [],
    "input": [],
    "video": ["daemon"],
    "network": [],
    "alice": [],
    "bob": [],
}


class Machine:
    def __init__(self, root: Path):
        self.root = root
        self.groups = {name: list(names) for name, names in GROUPS.items()}
        self.shadow_only: dict[str, list[str]] = {}
        self.passwd = PASSWD
        self.gpasswd_calls: list[list[str]] = []
        self.gpasswd_works = True
        self.on_gpasswd = None
        self.write()

    def write(self):
        (self.root / "passwd").write_text(self.passwd)
        (self.root / "group").write_text("".join(
            f"{name}:x:{1100 + at}:{','.join(names)}\n" for at, (name, names) in enumerate(self.groups.items())))
        (self.root / "gshadow").write_text("".join(
            f"{name}:!::{','.join(names + self.shadow_only.get(name, []))}\n"
            for name, names in self.groups.items()))

    def add(self, user: str, group: str):
        self.groups[group].append(user)
        self.write()

    def remove(self, user: str, group: str):
        self.groups[group].remove(user)
        self.write()

    def run(self, argv, **_kwargs):
        self.gpasswd_calls.append(list(argv))
        if self.on_gpasswd is not None:
            self.on_gpasswd()
        if self.gpasswd_works and argv[0] == "gpasswd" and argv[1] in ("-a", "-d") and argv[3] == "--":
            user, group = argv[2], argv[4]
            if group not in self.groups:
                return subprocess.CompletedProcess(argv, 3, "", f"gpasswd: group '{group}' does not exist\n")
            if argv[1] == "-a" and user not in self.groups[group]:
                self.groups[group].append(user)
            if argv[1] == "-d":
                if user in self.groups[group]:
                    self.groups[group].remove(user)
                if user in self.shadow_only.get(group, []):
                    self.shadow_only[group].remove(user)
            self.write()
            return subprocess.CompletedProcess(argv, 0, "", "")
        return subprocess.CompletedProcess(argv, 3, "", "gpasswd: cannot lock /etc/group; try again later.\n")


def caller(uid: int):
    return lambda: uid


class Tripwire(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        self.machine = Machine(root)
        self.state = root / "state"
        self.login_defs = root / "login.defs"
        for name, value in {"PASSWD": root / "passwd", "GROUP": root / "group",
                            "GSHADOW": root / "gshadow", "STATE": self.state,
                            "LOGIN_DEFS": self.login_defs}.items():
            patcher = mock.patch.object(tripwire, name, str(value))
            patcher.start()
            self.addCleanup(patcher.stop)
        runner = mock.patch.object(tripwire.subprocess, "run", self.machine.run)
        runner.start()
        self.addCleanup(runner.stop)
        self.logged = []
        logs = mock.patch.object(tripwire, "log", self.logged.append)
        logs.start()
        self.addCleanup(logs.stop)

    def pending(self, uid: int):
        path = self.state / "users" / str(uid) / "pending"
        return json.loads(path.read_text()) if path.exists() else None

    def groups_asked(self, uid: int):
        return [change["group"] for change in self.pending(uid) or []]

    def known(self):
        return json.loads((self.state / "known.json").read_text())

    def answer(self, line: str, uid: int = 1000) -> str:
        return tripwire.answer(line, caller(uid))

    def new_group(self, name: str):
        self.machine.groups[name] = []
        self.machine.write()

    def test_the_first_scan_records_what_is_there_and_asks_nothing(self):
        self.assertEqual(tripwire.scan(), 0)
        self.assertEqual(self.known(), {"alice": {"uid": 1000, "groups": ["wheel"]},
                                        "bob": {"uid": 1001, "groups": []}})
        self.assertTrue((self.state / "users" / "1000").is_dir())
        self.assertTrue((self.state / "users" / "1001").is_dir())
        self.assertIsNone(self.pending(1000))
        self.assertEqual(os.stat(self.state / "known.json").st_mode & 0o777, 0o644)

    def test_a_group_gained_is_asked_of_that_account_only(self):
        tripwire.scan()
        before = int(time.time())
        self.machine.add("alice", "docker")
        tripwire.scan()
        [change] = self.pending(1000)
        self.assertEqual(change["group"], "docker")
        self.assertGreaterEqual(change["at"], before)
        self.assertLessEqual(change["at"], int(time.time()))
        self.assertIsNone(self.pending(1001))
        self.assertEqual(os.stat(self.state / "users" / "1000" / "pending").st_mode & 0o777, 0o644)

    def test_system_accounts_are_not_followed(self):
        tripwire.scan()
        self.machine.add("daemon", "docker")
        self.machine.add("nobody", "docker")
        tripwire.scan()
        self.assertEqual(sorted(self.known()), ["alice", "bob"])
        self.assertEqual(sorted(path.name for path in (self.state / "users").iterdir()), ["1000", "1001"])

    def test_who_is_a_person_follows_login_defs(self):
        self.login_defs.write_text("# comment\nUID_MIN\t\t\t 1001\nUID_MAX\t\t60000\nGID_MIN 1000\n")
        tripwire.scan()
        self.assertEqual(sorted(self.known()), ["bob"])
        self.assertEqual(self.answer("confirm docker\n", uid=1000), tripwire.NOT_A_PERSON)
        for text in ["UID_MIN 0\n", "UID_MIN 5000\nUID_MAX 4000\n", "UID_MIN x\nUID_MAX -1\n", ""]:
            self.login_defs.write_text(text)
            self.assertEqual(tripwire.uid_range(), (1000, 60000), text)

    def test_a_member_listed_only_in_gshadow_counts(self):
        tripwire.scan()
        self.machine.shadow_only["input"] = ["bob"]
        self.machine.write()
        tripwire.scan()
        self.assertEqual(self.groups_asked(1001), ["input"])

    def test_a_change_waiting_is_not_asked_twice_and_keeps_its_time(self):
        tripwire.scan()
        self.machine.add("alice", "docker")
        tripwire.scan()
        first = self.pending(1000)
        self.machine.add("alice", "input")
        tripwire.scan()
        tripwire.scan()
        self.assertEqual(self.pending(1000)[0], first[0])
        self.assertEqual(self.groups_asked(1000), ["docker", "input"])

    def test_a_group_lost_takes_its_change_away_and_asks_nothing(self):
        tripwire.scan()
        self.machine.add("alice", "docker")
        tripwire.scan()
        self.machine.remove("alice", "docker")
        self.machine.remove("alice", "wheel")
        tripwire.scan()
        self.assertEqual(self.pending(1000), [])
        self.assertEqual(self.known()["alice"]["groups"], [])

    def test_a_group_mars_adds_is_never_asked(self):
        tripwire.scan()
        self.assertEqual(tripwire.add("alice", "input"), 0)
        self.assertEqual(self.machine.gpasswd_calls, [["gpasswd", "-a", "alice", "--", "input"]])
        self.assertIn("alice", self.machine.groups["input"])
        self.assertIn("input", self.known()["alice"]["groups"])
        tripwire.scan()
        self.assertEqual(self.groups_asked(1000), [])
        self.machine.remove("alice", "input")
        tripwire.scan()
        self.machine.add("alice", "input")
        tripwire.scan()
        self.assertEqual(self.groups_asked(1000), ["input"])

    def test_add_names_one_account_and_one_group(self):
        tripwire.scan()
        tripwire.add("alice", "input")
        self.machine.add("bob", "input")
        self.machine.add("alice", "docker")
        tripwire.scan()
        self.assertEqual(self.groups_asked(1001), ["input"])
        self.assertEqual(self.groups_asked(1000), ["docker"])

    def test_add_holds_the_lock_so_the_scan_its_change_starts_finds_it_known(self):
        tripwire.scan()
        scans = []

        def started_by_the_change():
            if not scans:
                scans.append(threading.Thread(target=tripwire.scan))
                scans[0].start()
                scans[0].join(0.2)
                self.assertTrue(scans[0].is_alive(), "the scan didn't wait for add's lock")
        self.machine.on_gpasswd = started_by_the_change
        self.assertEqual(tripwire.add("alice", "docker"), 0)
        scans[0].join(5)
        self.assertEqual(self.groups_asked(1000), [])
        self.assertIn("docker", self.known()["alice"]["groups"])

    def test_add_before_the_first_look_only_adds(self):
        self.assertEqual(tripwire.add("alice", "input"), 0)
        self.assertIn("alice", self.machine.groups["input"])
        self.assertFalse((self.state / "known.json").exists())
        tripwire.scan()
        self.assertEqual(self.known()["alice"]["groups"], ["input", "wheel"])

    def test_add_that_gpasswd_refuses_fails_and_records_nothing(self):
        tripwire.scan()
        with mock.patch.object(tripwire.sys, "stderr", open(os.devnull, "w")) as quiet:
            self.addCleanup(quiet.close)
            self.assertEqual(tripwire.add("alice", "nosuch"), 1)
        self.assertEqual(self.known()["alice"]["groups"], ["wheel"])

    def test_add_takes_only_names(self):
        tripwire.scan()
        with mock.patch.object(tripwire.sys, "stderr", open(os.devnull, "w")) as quiet:
            self.addCleanup(quiet.close)
            for user, group in [("alice", "a:b"), ("al ice", "input"), ("alice", ""), ("a,b", "input"),
                                ("alice", "g" * 65)]:
                self.assertEqual(tripwire.add(user, group), 2, (user, group))
        self.assertEqual(self.machine.gpasswd_calls, [])

    def test_a_new_account_starts_with_the_groups_it_was_made_with(self):
        tripwire.scan()
        self.machine.passwd += "carol:x:1002:1002::/home/carol:/usr/bin/zsh\n"
        self.machine.groups["carol"] = []
        self.machine.add("carol", "wheel")
        tripwire.scan()
        self.assertEqual(self.pending(1002), [])
        self.assertEqual(self.known()["carol"], {"uid": 1002, "groups": ["wheel"]})
        self.machine.add("carol", "docker")
        tripwire.scan()
        self.assertEqual(self.groups_asked(1002), ["docker"])

    def test_a_reused_uid_starts_with_nothing_waiting(self):
        tripwire.scan()
        self.machine.add("bob", "docker")
        tripwire.scan()
        self.assertEqual(self.groups_asked(1001), ["docker"])
        self.machine.passwd = self.machine.passwd.replace("bob:x:1001:1001::/home/bob",
                                                          "carol:x:1001:1001::/home/carol")
        self.machine.remove("bob", "docker")
        self.machine.add("carol", "docker")
        tripwire.scan()
        self.assertEqual(self.pending(1001), [])
        self.assertEqual(self.known()["carol"], {"uid": 1001, "groups": ["docker"]})
        self.assertNotIn("bob", self.known())
        self.assertEqual(self.answer("undo docker\n", uid=1001), tripwire.NOT_PENDING)

    def test_a_name_known_with_another_uid_is_a_new_account(self):
        tripwire.scan()
        self.machine.add("alice", "docker")
        tripwire.scan()
        self.machine.passwd = self.machine.passwd.replace("alice:x:1000:", "alice:x:1005:")
        self.machine.add("alice", "input")
        tripwire.scan()
        self.assertEqual(self.pending(1005), [])
        self.assertEqual(self.known()["alice"]["uid"], 1005)

    def test_names_sharing_a_uid_are_neither_followed_nor_answered_for(self):
        tripwire.scan()
        self.machine.add("alice", "docker")
        tripwire.scan()
        self.machine.passwd += "alice2:x:1000:1000::/home/alice:/usr/bin/zsh\n"
        self.machine.add("alice", "input")
        self.machine.add("alice2", "video")
        tripwire.scan()
        self.assertEqual(self.pending(1000), [])
        self.assertEqual(self.known()["alice"], {"uid": 1000, "groups": ["wheel"]})
        self.assertNotIn("alice2", self.known())
        self.assertTrue((self.state / "users" / "1000").is_dir())
        self.assertTrue(any("alice, alice2" in line for line in self.logged), self.logged)
        self.assertEqual(self.answer("confirm docker\n"), tripwire.NOT_A_PERSON)
        self.assertEqual(self.answer("undo docker\n"), tripwire.NOT_A_PERSON)
        self.assertEqual(self.machine.gpasswd_calls, [])
        self.machine.passwd = self.machine.passwd.replace("alice2:x:1000:1000::/home/alice:/usr/bin/zsh\n", "")
        self.machine.write()
        tripwire.scan()
        self.assertEqual(self.groups_asked(1000), ["docker", "input"])

    def test_a_group_added_while_a_scan_runs_is_asked_by_that_scan(self):
        tripwire.scan()
        saved = tripwire.json_written
        changes = [lambda: self.machine.add("bob", "docker")]

        def written_then_changed(path, value):
            saved(path, value)
            if path.endswith(tripwire.KNOWN) and changes:
                changes.pop()()

        with mock.patch.object(tripwire, "json_written", written_then_changed):
            self.assertEqual(tripwire.scan(), 0)
        self.assertEqual(self.groups_asked(1001), ["docker"])
        self.assertIn("docker", self.known()["bob"]["groups"])

    def test_files_that_never_settle_stop_the_scan_after_a_few_rounds(self):
        tripwire.scan()
        rounds = []

        def always_changed(path, value):
            rounds.append(path)
            self.new_group(f"g{len(rounds)}")

        with mock.patch.object(tripwire, "json_written", always_changed):
            self.assertEqual(tripwire.scan(), 0)
        self.assertEqual(len(rounds), tripwire.SCAN_ROUNDS)
        self.assertTrue(any("kept changing" in line for line in self.logged), self.logged)

    def test_a_gone_account_loses_its_folder(self):
        tripwire.scan()
        self.machine.add("bob", "docker")
        tripwire.scan()
        self.machine.passwd = self.machine.passwd.replace("bob:x:1001:1001::/home/bob:/usr/bin/zsh\n", "")
        self.machine.write()
        tripwire.scan()
        self.assertFalse((self.state / "users" / "1001").exists())
        self.assertNotIn("bob", self.known())

    def test_a_known_entry_that_cant_be_read_is_a_new_account_never_a_crash(self):
        for entry in ["x", None, [], {"uid": 1000}, {"uid": 1000, "groups": "wheel"},
                      {"uid": "1000", "groups": []}, {"uid": True, "groups": []},
                      {"uid": 1000, "groups": [1]}, {"uid": 1000, "groups": [None, "wheel"]}]:
            with self.subTest(entry=entry):
                tripwire.scan()
                self.machine.add("alice", "docker")
                tripwire.scan()
                known = self.known()
                known["alice"] = entry
                known["gone"] = entry
                (self.state / "known.json").write_text(json.dumps(known))
                self.machine.add("alice", "input")
                self.logged.clear()
                self.assertEqual(tripwire.scan(), 0)
                self.assertEqual(self.pending(1000), [])
                self.assertEqual(self.known()["alice"], {"uid": 1000, "groups": ["docker", "input", "wheel"]})
                self.assertNotIn("gone", self.known())
                self.assertTrue(any("alice" in line and "can't be read" in line for line in self.logged))
                self.machine.remove("alice", "docker")
                self.machine.remove("alice", "input")
                tripwire.scan()

    def test_temp_files_a_crash_left_never_stop_a_scan(self):
        tripwire.scan()
        target = self.state.parent / "elsewhere"
        target.write_text("secret\n")
        for name in (f".known.json.{os.getpid()}", ".known.json.abcd1234.tmp"):
            (self.state / name).symlink_to(target)
        (self.state / "users" / "1000" / f".pending.{os.getpid()}").write_text("left by a crash\n")
        self.machine.add("alice", "docker")
        self.assertEqual(tripwire.scan(), 0)
        self.assertEqual(self.groups_asked(1000), ["docker"])
        self.assertIn("docker", self.known()["alice"]["groups"])
        self.assertEqual(target.read_text(), "secret\n")

    def test_confirm_answers_the_change_and_changes_no_group(self):
        tripwire.scan()
        self.machine.add("alice", "docker")
        tripwire.scan()
        self.assertEqual(self.answer("confirm docker\n"), "ok confirmed")
        self.assertEqual(self.pending(1000), [])
        self.assertIn("docker", self.known()["alice"]["groups"])
        self.assertEqual(self.machine.gpasswd_calls, [])
        tripwire.scan()
        self.assertEqual(self.pending(1000), [])

    def test_undo_takes_the_account_out_of_that_group_only(self):
        tripwire.scan()
        self.machine.add("alice", "docker")
        self.machine.add("alice", "input")
        tripwire.scan()
        self.assertEqual(self.answer("undo docker\n"), "ok removed")
        self.assertEqual(self.machine.gpasswd_calls, [["gpasswd", "-d", "alice", "--", "docker"]])
        self.assertNotIn("alice", self.machine.groups["docker"])
        self.assertIn("alice", self.machine.groups["input"])
        self.assertEqual(self.groups_asked(1000), ["input"])
        self.assertNotIn("docker", self.known()["alice"]["groups"])
        tripwire.scan()
        self.assertEqual(self.groups_asked(1000), ["input"])

    def test_undo_holds_the_lock_so_its_own_change_is_never_asked(self):
        tripwire.scan()
        self.machine.add("alice", "docker")
        tripwire.scan()
        scans = []

        def started_by_the_change():
            scans.append(threading.Thread(target=tripwire.scan))
            scans[0].start()
            scans[0].join(0.2)
            self.assertTrue(scans[0].is_alive(), "the scan didn't wait for serve's lock")
        self.machine.on_gpasswd = started_by_the_change
        self.assertEqual(self.answer("undo docker\n"), "ok removed")
        scans[0].join(5)
        self.assertFalse(scans[0].is_alive())
        self.assertEqual(self.pending(1000), [])
        self.assertNotIn("docker", self.known()["alice"]["groups"])

    def test_undo_reaches_a_membership_listed_only_in_gshadow(self):
        tripwire.scan()
        self.machine.shadow_only["docker"] = ["alice"]
        self.machine.write()
        tripwire.scan()
        self.assertEqual(self.answer("undo docker\n"), "ok removed")
        self.assertNotIn("docker", tripwire.accounts()["alice"]["groups"])

    def test_an_undo_gpasswd_could_not_do_fails_with_a_code_and_still_waits(self):
        tripwire.scan()
        self.machine.add("alice", "docker")
        tripwire.scan()
        self.machine.gpasswd_works = False
        self.assertEqual(self.answer("undo docker\n"), "failed undo")
        self.assertTrue(any("cannot lock /etc/group" in line for line in self.logged), self.logged)
        self.assertEqual(self.groups_asked(1000), ["docker"])
        self.assertIn("docker", self.known()["alice"]["groups"])

    def test_any_group_name_a_scan_can_ask_about_can_be_answered(self):
        tripwire.scan()
        odd = ["Docker", "my.group", "vbox$", "-r", "../x", "dö", "g" * 64]
        for group in odd:
            self.new_group(group)
            self.machine.add("alice", group)
        tripwire.scan()
        self.assertEqual(sorted(self.groups_asked(1000)), sorted(odd))
        for at, group in enumerate(odd):
            word, said = ("undo", "ok removed") if at % 2 else ("confirm", "ok confirmed")
            self.assertEqual(self.answer(f"{word} {group}\n"), said, group)
        self.assertEqual(self.pending(1000), [])
        self.assertEqual([call for call in self.machine.gpasswd_calls],
                         [["gpasswd", "-d", "alice", "--", group] for group in odd[1::2]])

    def test_a_group_with_no_change_waiting_is_refused_and_untouched(self):
        tripwire.scan()
        self.assertEqual(self.answer("undo wheel\n"), "refused not-pending")
        self.assertEqual(self.answer("confirm docker\n"), "refused not-pending")
        self.assertEqual(self.answer("undo -r\n"), "refused not-pending")
        self.assertEqual(self.machine.gpasswd_calls, [])
        self.assertIn("alice", self.machine.groups["wheel"])

    def test_one_person_cannot_answer_for_another(self):
        tripwire.scan()
        self.machine.add("alice", "docker")
        tripwire.scan()
        self.assertEqual(self.answer("undo docker\n", uid=1001), tripwire.NOT_PENDING)
        self.assertEqual(self.answer("confirm docker\n", uid=1001), tripwire.NOT_PENDING)
        self.assertEqual(self.groups_asked(1000), ["docker"])
        self.assertEqual(self.machine.gpasswd_calls, [])

    def test_only_a_persons_uid_is_answered_for(self):
        tripwire.scan()
        for uid in (0, 2, 999, 65534, 1005):
            self.assertEqual(self.answer("confirm docker\n", uid=uid), tripwire.NOT_A_PERSON, uid)

    def test_anything_but_one_answer_and_one_group_name_is_refused_before_the_caller_is_named(self):
        tripwire.scan()
        self.machine.add("alice", "docker")
        tripwire.scan()
        named = mock.Mock(side_effect=AssertionError("the caller was named"))
        for line in ["", "\n", "undo\n", "undo docker extra\n", "remove docker\n", "UNDO docker\n",
                     "keep docker\n", "undo a:b\n", "undo a,docker\n", "undo " + "d" * 65 + "\n",
                     "undo " + "ö" * 33 + "\n", "undo\tdocker extra\n", "confirm docker undo docker\n"]:
            self.assertEqual(tripwire.answer(line, named), tripwire.NOT_A_REQUEST, line)
        self.assertEqual(self.groups_asked(1000), ["docker"])
        self.assertEqual(self.machine.gpasswd_calls, [])

    def test_the_longest_request_fits_the_read_limit(self):
        line = "confirm " + "g" * tripwire.NAME_BYTES + "\n"
        self.assertEqual(len(line.encode()), tripwire.REQUEST_BYTES)

    def test_an_answer_before_the_first_look_is_refused(self):
        self.assertEqual(self.answer("confirm docker\n"), tripwire.NOT_SET_UP)

    def test_a_pending_file_that_is_not_a_list_of_changes_waits_for_nothing(self):
        tripwire.scan()
        pending = self.state / "users" / "1000" / "pending"
        for text in ["not json", "{}", '[{"group": 1, "at": 2}, "docker"]', '[{"group": "docker", "at": true}]']:
            pending.write_text(text)
            self.assertEqual(tripwire.pending_of(1000), [], text)
            self.assertEqual(self.answer("confirm docker\n"), tripwire.NOT_PENDING)

    def test_main_takes_only_its_three_forms(self):
        with mock.patch.object(tripwire.sys, "stderr", open(os.devnull, "w")) as quiet:
            self.addCleanup(quiet.close)
            self.assertEqual(tripwire.main([]), 2)
            self.assertEqual(tripwire.main(["undo", "docker"]), 2)
            self.assertEqual(tripwire.main(["add", "alice"]), 2)
            self.assertEqual(tripwire.main(["expect", "alice", "input"]), 2)
            self.assertFalse(self.state.exists())


class Units(unittest.TestCase):
    UNITS = ("mars-tripwire.socket", "mars-tripwire@.service", "mars-tripwire-scan.service",
             "mars-tripwire-scan.path")

    def test_the_units_run_the_packaged_helper_never_a_copy_in_etc(self):
        runs = []
        for name in self.UNITS:
            for line in (support.REPO / "root/etc/systemd/system" / name).read_text().splitlines():
                if line.startswith("ExecStart="):
                    runs.append(line.split("=", 1)[1].split()[0])
                self.assertNotIn("/etc/mars/", line, name)
        self.assertEqual(runs, ["/usr/lib/mars/root/tripwire"] * 2)

    def test_the_system_preset_and_install_script_turn_on_what_apply_does(self):
        preset = (support.REPO / "pkg/90-mars-system.preset").read_text().split("\n")
        for unit in ("mars-tripwire.socket", "mars-tripwire-scan.path",
                     "mars-tripwire-scan.service"):
            self.assertIn(f"enable {unit}", preset)
        script = (support.REPO / "pkg/mars-system.install").read_text()
        sockets = script.split("_mars_sockets=", 1)[1].split('"')[1].split()
        self.assertIn("mars-tripwire.socket", sockets)
        self.assertIn("mars-tripwire-scan.path", sockets)


if __name__ == "__main__":
    unittest.main()
