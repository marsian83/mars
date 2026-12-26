import os
import pwd
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import support

desktops = support.load("desktops")

ALICE, BOB, SVC = 1000, 1001, 970
PEOPLE = {
    "alice": pwd.struct_passwd(("alice", "x", ALICE, ALICE, "Alice", "/home/alice", "/usr/bin/zsh")),
    "bob": pwd.struct_passwd(("bob", "x", BOB, BOB, "Bob", "/home/bob", "/usr/bin/bash")),
    "root": pwd.struct_passwd(("root", "x", 0, 0, "", "/root", "/usr/bin/bash")),
    "daemon": pwd.struct_passwd(("daemon", "x", SVC, SVC, "", "/", "/usr/bin/bash")),
    "nobody": pwd.struct_passwd(("nobody", "x", 65534, 65534, "", "/", "/usr/bin/bash")),
    "guest": pwd.struct_passwd(("guest", "x", 1002, 1002, "", "/home/guest", "/usr/bin/nologin")),
}
CAROL = pwd.struct_passwd(("carol", "x", 1003, 1003, "Carol", "/home/carol", "/usr/bin/zsh"))
NOT_PEOPLE = ("", "root", "daemon", "nobody", "guest", "gone", "../x", "bob.service", "bob ", " bob",
              "bob\nroot", "bob;id", "$(id)", "-bob", ".bob", "a/b", "bob@x", "b" * 33, "b\0b", "бob", "1000")
BOOT_UNIT = "mars-session@alice.service"
BOB_UNIT = "mars-session-other@bob.service"
BOB_STARTS = ["graphical.target.wants/mars-session@bob.service", f"{BOOT_UNIT}.d/mars-desktops.conf"]


def desktop(name, uid, vt, state="online", locked="yes", **other):
    return {"Id": f"c{vt}", "Name": name, "User": str(uid), "Seat": "seat0", "Class": "user",
            "Type": "wayland", "VTNr": str(vt), "State": state, "LockedHint": locked, **other}


class DesktopsCase(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.sessions = [desktop("alice", ALICE, 1, "active")]
        self.ran = []
        self.caller = ALICE
        for name, value in {
            "STATE": str(self.root / "state"), "RUN": str(self.root / "run"),
            "FAILED": str(self.root / "state/failed"), "READY": str(self.root / "state/ready"),
            "ENABLED": str(self.root / "wants"),
            "DISPLAY_MANAGER": str(self.root / "display-manager.service"),
            "LY": str(self.root / "*.wants/ly@*.service"),
            "LOCK": str(self.root / "lock"), "sessions": lambda: self.sessions,
            "told": lambda *command: self.ran.append(command) or "",
            "unit_state": lambda unit: self.units.get(unit, ("inactive", "")),
            "front_vt": lambda: self.front,
        }.items():
            self.replace(desktops, name, value)
        self.units, self.front, self.can_draw = {}, "1", True
        self.system = "running"
        self.replace(desktops.mars_people.pwd, "getpwnam", PEOPLE.__getitem__)
        self.replace(desktops.mars_people.pwd, "getpwall", lambda: list(PEOPLE.values()))
        self.replace(desktops.mars_socket, "peer_uid", lambda: self.caller)
        self.replace(desktops.mars_socket, "peer", lambda: None)
        self.replace(desktops.subprocess, "run", self.run_program)

    def replace(self, owner, name, value):
        patch = mock.patch.object(owner, name, value)
        patch.start()
        self.addCleanup(patch.stop)

    def run_program(self, command, **_):
        self.ran.append(tuple(command))
        return subprocess.CompletedProcess(command, 0 if self.can_draw else 1, f"{self.system}\n", "")

    def desktops_started(self):
        return [ran[-1] for ran in self.ran if "start" in ran and "getty@tty1.service" not in ran]

    def prompt_started(self):
        return ("systemctl", "start", "--no-block", *desktops.LOGIN_PROMPT_UNITS) in self.ran

    def switched_to(self):
        return [ran[-1] for ran in self.ran if "SwitchTo" in ran]

    def marked(self, folder):
        return sorted(path.name for path in (self.root / "state" / folder).glob("*"))

    def kept(self, name):
        path = self.root / "state" / name
        return path.read_text().strip() if path.exists() else None

    def assertNothingDone(self):
        self.assertEqual(self.ran, [])
        self.assertEqual([self.kept("last"), self.kept("first")], [None, None])
        self.assertFalse((self.root / "run").exists())


class Show(DesktopsCase):
    def test_someone_new_gets_a_free_terminal_in_front_before_their_desktop_starts(self):
        self.assertEqual(desktops.answer("show bob\n"), "ok")
        conf = (self.root / f"run/{BOB_UNIT}.d/tty.conf").read_text()
        self.assertIn("TTYPath=/dev/tty7\n", conf)
        self.assertIn("desktop-before bob 7\n", conf)
        switched = next(n for n, ran in enumerate(self.ran) if "SwitchTo" in ran)
        started = self.ran.index(("systemctl", "start", "--no-block", BOB_UNIT))
        self.assertLess(switched, started)
        self.assertIsNone(self.kept("last"))

    def test_a_terminal_in_use_is_passed_over(self):
        self.sessions += [desktop("x", 1005, 7), {"VTNr": "8", "Class": "greeter"}]
        self.assertEqual(desktops.answer("show bob\n"), "ok")
        self.assertIn("tty9", (self.root / f"run/{BOB_UNIT}.d/tty.conf").read_text())

    def test_a_terminal_promised_to_a_desktop_without_a_session_yet_is_passed_over(self):
        for name, vt, state in (("x", 7, "activating"), ("y", 8, "failed")):
            unit = f"mars-session-other@{name}.service"
            (self.root / f"run/{unit}.d").mkdir(parents=True)
            (self.root / f"run/{unit}.d/tty.conf").write_text(f"[Service]\nTTYPath=/dev/tty{vt}\n")
            self.units[unit] = (state, str(vt))
        self.assertEqual(desktops.answer("show bob\n"), "ok")
        self.assertIn("tty8", (self.root / f"run/{BOB_UNIT}.d/tty.conf").read_text())

    def test_a_desktop_on_its_way_is_shown_and_never_started_twice(self):
        for unit in (BOB_UNIT, "mars-session@bob.service"):
            with self.subTest(unit=unit):
                self.units, self.ran = {unit: ("activating", "9")}, []
                self.assertEqual(desktops.answer("show bob\n"), "ok")
                self.assertEqual(self.switched_to(), ["9"])
                self.assertFalse(any("start" in ran for ran in self.ran))

    def test_a_desktop_still_ending_is_not_started_again_yet(self):
        self.units = {BOB_UNIT: ("deactivating", "7")}
        self.assertTrue(desktops.answer("show bob\n").startswith("refused"))
        self.assertNothingDone()

    def test_a_display_manager_keeps_the_screen(self):
        (self.root / "graphical.target.wants").mkdir()
        for manager in ("display-manager.service", "graphical.target.wants/ly@tty2.service"):
            with self.subTest(manager=manager):
                (self.root / manager).symlink_to("/dev/null")
                self.assertIn("display manager", desktops.answer("show bob\n"))
                self.assertEqual((self.switched_to(), (self.root / "run").exists()), ([], False))
                (self.root / manager).unlink()

    def test_the_link_an_uninstalled_display_manager_left_counts_for_nothing(self):
        (self.root / "display-manager.service").symlink_to("/gone")
        self.assertEqual(desktops.answer("show bob\n"), "ok")

    def test_being_picked_is_another_chance_for_a_desktop_that_failed(self):
        desktops.mark(desktops.FAILED, "bob")
        self.assertEqual(desktops.answer("show bob\n"), "ok")
        self.assertEqual(self.marked("failed"), [])

    def test_nobody_but_root_can_hold_the_lock_that_every_switch_waits_for(self):
        desktops.answer("show bob\n")
        self.assertEqual((self.root / "lock").stat().st_mode & 0o777, 0o600)

    def test_someone_signed_in_is_brought_to_the_front_and_nothing_starts(self):
        self.sessions.append(desktop("bob", BOB, 7))
        self.assertEqual(desktops.answer("show bob\n"), "ok")
        self.assertEqual(self.ran, [("loginctl", "activate", "c7")])

    def test_a_desktop_that_is_not_locked_is_never_shown(self):
        self.sessions.append(desktop("bob", BOB, 7, locked="no"))
        self.assertEqual(desktops.answer("show bob\n"), "refused: their screen isn't locked")
        self.assertNothingDone()

    def test_the_desktop_being_left_must_be_locked(self):
        self.sessions = [desktop("alice", ALICE, 1, "active", locked="no")]
        self.assertEqual(desktops.answer("show bob\n"), "refused: lock the screen first")
        self.assertNothingDone()

    def test_only_the_desktop_in_front_may_ask(self):
        self.sessions.append(desktop("bob", BOB, 7))
        for uid in (BOB, SVC, 0, 65534):
            with self.subTest(uid=uid):
                self.caller = uid
                self.assertEqual(desktops.answer("show alice\n"),
                                 "refused: only the desktop in front may ask")
        self.assertNothingDone()

    def test_an_ssh_login_a_text_login_and_another_seat_are_not_the_desktop_in_front(self):
        for other in ({"Seat": ""}, {"Type": "tty"}, {"Class": "manager"}, {"Seat": "seat1"}):
            with self.subTest(other=other):
                self.sessions = [desktop("alice", ALICE, 1, "active", **other)]
                self.assertTrue(desktops.answer("show bob\n").startswith("refused: only"))
        self.assertNothingDone()

    def test_a_name_that_is_not_a_person_of_this_computer_is_refused(self):
        for name in NOT_PEOPLE:
            with self.subTest(name=name):
                self.assertEqual(desktops.answer(f"show {name}\n"),
                                 "refused: not a person of this computer")
        self.assertNothingDone()

    def test_anything_else_is_not_a_request(self):
        for asked in ("", "\n", "bob", "left x", "wait-front 1", "SHOW bob", "show\tbob", "ready bob", "used bob", "used "):
            with self.subTest(asked=asked):
                self.assertEqual(desktops.answer(asked), "refused: not a request")
        self.assertNothingDone()


class Used(DesktopsCase):
    def test_who_signed_in_is_who_the_computer_may_start_with(self):
        self.sessions = [desktop("alice", ALICE, 1, "active", locked="no")]
        self.assertEqual(desktops.answer("used\n"), "ok")
        self.assertEqual(self.kept("last"), "alice")
        self.assertEqual(self.ran, [])

    def test_only_the_unlocked_desktop_in_front_counts(self):
        for sessions, caller in (
                ([desktop("alice", ALICE, 1, "active")], ALICE),
                ([desktop("alice", ALICE, 1, locked="no"), desktop("bob", BOB, 7, "active", locked="no")], ALICE),
                ([desktop("alice", ALICE, 1, "active", locked="no", Type="tty")], ALICE),
                ([desktop("alice", ALICE, 1, "active", locked="no")], BOB),
                ([desktop("root", 0, 1, "active", locked="no")], 0),
                ([], ALICE)):
            with self.subTest(sessions=sessions, caller=caller):
                self.sessions, self.caller = sessions, caller
                self.assertTrue(desktops.answer("used\n").startswith("refused"))
        self.assertNothingDone()


class First(DesktopsCase):
    def allow(self, answer):
        self.asked = []
        self.replace(desktops.mars_socket, "authorized",
                     lambda action, _, within: self.asked.append(action) or answer)

    def test_an_administrator_chooses_a_person_or_the_last_one(self):
        self.allow(True)
        for choice in ("bob", "last"):
            self.assertEqual(desktops.answer(f"first {choice}\n"), "ok")
            self.assertEqual(self.kept("first"), choice)
        self.assertEqual(self.asked, ["com.marslinux.desktops.first"] * 2)

    def test_without_the_password_nothing_changes(self):
        self.allow(False)
        self.assertEqual(desktops.answer("first bob\n"), "denied")
        self.assertNothingDone()

    def test_a_name_that_is_not_a_person_is_refused_before_any_password(self):
        self.allow(True)
        for name in NOT_PEOPLE:
            with self.subTest(name=name):
                self.assertTrue(desktops.answer(f"first {name}\n").startswith("refused"))
        self.assertEqual(self.asked, [])
        self.assertNothingDone()


class Left(DesktopsCase):
    def setUp(self):
        super().setUp()
        self.units = {BOB_UNIT: ("deactivating", "7"), BOOT_UNIT: ("deactivating", "1")}
        self.front = "7"

    def leave(self, unit, result="success"):
        with mock.patch.dict(os.environ, {"SERVICE_RESULT": result}):
            desktops.left(unit)

    def assertStopped(self, unit):
        self.assertEqual(self.ran[-1], ("systemctl", "stop", "--no-block", unit))

    def test_signing_out_ends_the_desktop_and_shows_the_other_one(self):
        self.sessions = [desktop("alice", ALICE, 1)]
        self.leave(BOB_UNIT)
        self.assertEqual(self.switched_to(), ["1"])
        self.assertStopped(BOB_UNIT)

    def test_while_the_computer_shuts_down_nothing_is_shown_or_stopped(self):
        self.sessions = [desktop("alice", ALICE, 1)]
        self.system = "stopping"
        self.leave(BOB_UNIT)
        self.assertFalse(any("stop" in ran or "SwitchTo" in ran for ran in self.ran))

    def test_the_only_person_gets_their_own_lock_screen_back(self):
        self.sessions, self.front = [], "1"
        self.leave(BOOT_UNIT)
        self.assertFalse(any("stop" in ran or "SwitchTo" in ran for ran in self.ran))

    def test_a_crash_in_front_restarts_in_place(self):
        self.sessions = [desktop("alice", ALICE, 1)]
        self.leave(BOB_UNIT, "exit-code")
        self.assertFalse(any("stop" in ran or "SwitchTo" in ran for ran in self.ran))

    def test_a_desktop_that_ends_behind_another_stays_ended_and_changes_no_screen(self):
        self.front = "1"
        for result in ("success", "exit-code", "timeout"):
            for locked in ("yes", "no"):
                with self.subTest(result=result, locked=locked):
                    self.ran = []
                    self.sessions = [desktop("alice", ALICE, 1, "active", locked=locked),
                                     desktop("x", 1005, 8)]
                    self.leave(BOB_UNIT, result)
                    self.assertEqual(self.switched_to(), [])
                    self.assertStopped(BOB_UNIT)
        self.assertIsNone(self.kept("last"))

    def test_an_unlocked_desktop_is_not_brought_forward(self):
        self.sessions = [desktop("alice", ALICE, 1, locked="no")]
        self.leave(BOB_UNIT)
        self.assertFalse(any("stop" in ran or "SwitchTo" in ran for ran in self.ran))

    def test_only_a_desktop_unit_counts(self):
        self.sessions = [desktop("alice", ALICE, 1)]
        for unit in ("sshd.service", "mars-session@../x.service", "x mars-session@bob.service",
                     "mars-session@root.service", ""):
            self.leave(unit)
        self.assertNothingDone()


class Failed(DesktopsCase):
    def setUp(self):
        super().setUp()
        self.sessions = []
        self.units = {"mars-session@bob.service": ("failed", "1"), "mars-session@alice.service": ("failed", "1"),
                      "mars-session-other@bob.service": ("failed", "7"),
                      "mars-session-other@alice.service": ("failed", "7")}
        (self.root / "wants").mkdir()
        (self.root / "wants" / BOOT_UNIT).symlink_to("/dev/null")

    def test_someone_elses_desktop_starts_when_nobodys_runs(self):
        desktops.failed("bob")
        self.assertIn(("systemctl", "start", "--no-block", "mars-session-other@alice.service"), self.ran)
        self.assertEqual(self.marked("failed"), ["bob"])

    def test_the_locked_desktop_of_someone_signed_in_is_shown(self):
        self.sessions, self.front = [desktop("alice", ALICE, 1)], "7"
        desktops.failed("bob")
        self.assertEqual(self.switched_to(), ["1"])
        self.assertFalse(any("start" in ran for ran in self.ran))

    def test_nobody_is_disturbed_by_a_desktop_that_fails_behind_theirs(self):
        for front in ("8", "3"):
            with self.subTest(front=front):
                self.sessions, self.front = [desktop("alice", ALICE, 8, "active", locked="no")], front
                desktops.failed("bob")
                self.assertEqual(self.ran, [])

    def test_someone_who_went_back_to_their_own_desktop_keeps_it(self):
        self.replace(desktops.mars_people.pwd, "getpwall", lambda: [PEOPLE["alice"], PEOPLE["bob"], CAROL])
        for state in ("inactive", "failed"):
            for locked in ("yes", "no"):
                with self.subTest(state=state, locked=locked):
                    self.ran, self.front = [], "1"
                    self.units["mars-session@bob.service"] = (state, "1")
                    self.sessions = [desktop("alice", ALICE, 1, "active", locked=locked), desktop("carol", 1003, 8)]
                    desktops.failed("bob")
                    self.assertEqual(self.ran, [])

    def test_a_text_login_on_the_first_terminal_is_left_alone(self):
        self.units["mars-session@bob.service"] = ("inactive", "1")
        desktops.failed("bob")
        self.assertEqual(self.ran, [])

    def test_when_everyones_failed_it_ends_at_the_login_prompt(self):
        desktops.failed("bob")
        self.ran, self.front = [], "7"
        desktops.failed("alice")
        self.assertEqual((self.switched_to(), self.prompt_started()), (["1"], True))
        self.assertEqual(self.desktops_started(), [])

    def test_the_login_prompt_never_ends_a_desktop_still_on_its_terminal(self):
        for state in ("active", "activating", "deactivating"):
            with self.subTest(state=state):
                self.ran, self.front, self.can_draw = [], "7", False
                self.units["mars-session@alice.service"] = (state, "1")
                desktops.failed("bob")
                self.assertEqual((self.switched_to(), self.prompt_started()), (["1"], False))

    def test_a_display_nobody_can_use_starts_nobody(self):
        self.can_draw = False
        desktops.failed("bob")
        self.assertFalse(any("start" in ran for ran in self.ran))

    def test_with_one_person_nothing_changes(self):
        self.replace(desktops.mars_people.pwd, "getpwall", lambda: [PEOPLE["alice"], PEOPLE["root"]])
        for front in ("1", "2"):
            with self.subTest(front=front):
                self.front = front
                desktops.failed("alice")
                self.assertEqual((self.marked("failed"), self.ran), ([], []))

    def test_the_last_one_left_on_another_terminal_ends_at_the_login_prompt(self):
        self.front = "7"
        for left, name in ((["bob", "root"], "bob"), (["alice", "root"], "bob"), (["root"], "bob")):
            with self.subTest(left=left):
                self.ran = []
                self.replace(desktops.mars_people.pwd, "getpwall", lambda left=left: [PEOPLE[who] for who in left])
                self.replace(desktops.mars_people, "account", lambda name, left=left: PEOPLE[name] if name in left else None)
                self.can_draw = False
                desktops.failed(name)
                self.assertEqual((self.switched_to(), self.prompt_started()), (["1"], True))

    def test_one_that_is_still_ending_or_on_its_way_is_not_started_twice(self):
        for state, switched in (("deactivating", ["1"]), ("activating", ["8"])):
            with self.subTest(state=state):
                self.ran, self.front = [], "7"
                self.units["mars-session-other@alice.service"] = (state, "8")
                desktops.failed("bob")
                self.assertEqual(self.desktops_started(), [])
                self.assertEqual(self.switched_to(), switched)


class WaitFront(DesktopsCase):
    def test_a_desktop_waits_for_its_terminal_only_beside_other_people(self):
        looks = iter(("2", "2", "7"))
        self.replace(desktops, "front_vt", lambda: next(looks))
        self.replace(desktops.time, "sleep", lambda _: None)
        desktops.wait_front("7")
        self.assertEqual(list(looks), [])
        self.replace(desktops.mars_people.pwd, "getpwall", lambda: [PEOPLE["alice"]])
        self.replace(desktops, "front_vt", lambda: "2")
        self.replace(desktops.time, "sleep", mock.Mock(side_effect=AssertionError))
        desktops.wait_front("1")


class RealPrograms(unittest.TestCase):
    """What loginctl and systemctl print, asked of the ones here: nothing is changed."""

    @unittest.skipUnless(os.path.isdir("/run/systemd/sessions"), "no logind here")
    def test_loginctl_gives_every_field_that_is_read(self):
        for session in desktops.sessions():
            self.assertEqual(set(session), set(desktops.SESSION_FIELDS))
            self.assertTrue(session["User"].isdigit())
            self.assertIn(session["LockedHint"], ("yes", "no"))
            self.assertIn(session["State"], ("active", "online", "closing", "opening"))

    @unittest.skipUnless(os.path.isdir("/run/systemd/system"), "no systemd here")
    def test_systemctl_gives_a_units_state_and_terminal(self):
        self.assertIn(desktops.unit_state("getty@tty1.service")[1], ("1", ""))
        self.assertIn(desktops.unit_state("getty@tty1.service")[0], ("active", "inactive", "failed"))
        self.assertEqual(desktops.unit_state("mars-no-such@thing.service"), ("inactive", ""))

    def test_what_they_print_is_read_by_name(self):
        printed = "ActiveState=activating\nTTYPath=/dev/tty7\n"
        with mock.patch.object(desktops, "told", lambda *_: printed):
            self.assertEqual(desktops.unit_state("x"), ("activating", "7"))
        shown = subprocess.CompletedProcess([], 0, "Id=c2\nVTNr=7\nUser=1001\nName=bob\nLockedHint=yes\n", "")
        with (mock.patch.object(desktops, "told", lambda *_: "c2 1001 bob seat0 -\ngone 1 x\n"),
              mock.patch.object(desktops.subprocess, "run", side_effect=[
                  shown, subprocess.CompletedProcess([], 1, "", "No session")])):
            self.assertEqual(desktops.sessions(), [
                {"Id": "c2", "VTNr": "7", "User": "1001", "Name": "bob", "LockedHint": "yes"}])


class Ready(DesktopsCase):
    def setUp(self):
        super().setUp()
        self.home = self.root / "bob"
        self.home.mkdir()
        bob = PEOPLE["bob"]
        self.replace(desktops.mars_people.pwd, "getpwnam", {
            "bob": pwd.struct_passwd((*bob[:5], str(self.home), bob[6]))}.__getitem__)
        self.groups = {"wheel": ["alice"], "network": []}
        self.replace(desktops.mars_people, "members", self.groups.__getitem__)
        self.replace(desktops.mars_people, "told", lambda *command: self.ran.append(command))

    def test_a_first_desktop_gets_the_shell_and_wifi(self):
        desktops.ready("bob")
        self.assertEqual(self.ran, [(desktops.PEOPLE, "reopen", "bob"), ("usermod", "--shell", "/usr/bin/zsh", "bob"),
                                    (desktops.mars_people.TRIPWIRE, "add", "bob", "network")])

    def test_an_administrator_needs_no_wifi_group(self):
        self.groups["wheel"].append("bob")
        desktops.ready("bob")
        self.assertEqual([ran[0] for ran in self.ran], [desktops.PEOPLE, "usermod"])

    def test_a_right_taken_away_later_does_not_come_back_by_deleting_a_folder(self):
        desktops.ready("bob")
        self.ran = []
        desktops.ready("bob")
        self.assertEqual(self.ran, [(desktops.PEOPLE, "reopen", "bob")])

    def test_an_account_from_before_keeps_its_shell(self):
        (self.home / ".config/mars").mkdir(parents=True)
        desktops.ready("bob")
        self.assertEqual(self.ran, [(desktops.PEOPLE, "reopen", "bob")])


class Generator(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        for folder in ("state", "wants"):
            (self.root / folder).mkdir(parents=True)
        (self.root / "wants" / BOOT_UNIT).symlink_to("/dev/null")
        self.people("alice:x:1000:1000:Alice:/home/alice:/usr/bin/zsh", "bob:x:1001:1001::/home/bob:/bin/bash")
        script = (support.HELPERS / "desktops-generator").read_text()
        for fixed, fake in (("</etc/passwd", f"<{self.root}/passwd"),
                            ("/var/lib/mars-desktops", f"{self.root}/state"),
                            ("/etc/systemd/system/graphical.target.wants", f"{self.root}/wants")):
            self.assertEqual(script.count(fixed), 1, fixed)
            script = script.replace(fixed, fake)
        self.script = script

    def people(self, *lines):
        rest = ("root:x:0:0::/root:/usr/bin/bash", "daemon:x:970:970::/:/usr/bin/bash", "broken:x", "",
                "evil/../x:x:1009:1009::/:/bin/sh", "odd:x:10x:1::/:/bin/sh",
                "guest:x:1002:1002::/home/guest:/usr/bin/nologin")
        (self.root / "passwd").write_text("\n".join(rest[:2] + lines + rest[2:]) + "\n")

    def made(self, **state):
        for name, value in state.items():
            (self.root / "state" / name).write_text(value)
        early = self.root / "early"
        shutil.rmtree(early, ignore_errors=True)
        subprocess.run(["sh", "-c", self.script, "generator", "normal", str(early), "late"], check=True)
        return sorted(str(path.relative_to(early)) for path in early.rglob("*") if not path.is_dir())

    def test_the_chosen_person_starts_in_place_of_the_enabled_one(self):
        self.assertEqual(self.made(first="bob\n"), BOB_STARTS)

    def test_with_no_choice_whoever_used_it_last_starts(self):
        self.assertEqual(len(self.made(last="bob\n")), 2)

    def test_a_fixed_choice_beats_the_last_one(self):
        self.assertEqual(self.made(first="alice\n", last="bob\n"), [])

    def test_an_account_that_is_gone_never_leaves_the_boot_without_a_desktop(self):
        self.people("bob:x:1001:1001::/home/bob:/bin/bash")
        for state in ({}, {"first": "alice\n"}, {"first": "last\n", "last": "alice\n"}, {"last": "bob\n"}):
            with self.subTest(state=state):
                for old in ("first", "last"):
                    (self.root / "state" / old).unlink(missing_ok=True)
                self.assertEqual(self.made(**state), BOB_STARTS)

    def test_two_enabled_or_none_are_left_alone(self):
        (self.root / "wants/mars-session@bob.service").symlink_to("/dev/null")
        self.assertEqual(self.made(first="bob\n"), [])
        for link in (self.root / "wants").iterdir():
            link.unlink()
        self.assertEqual(self.made(first="bob\n"), [])

    def test_anything_doubtful_leaves_the_boot_as_it_was(self):
        for name in ("", "gone\n", "root\n", "daemon\n", "../x\n", "bob.service\n", "$(id)\n", "bob x\n", "last\n"):
            with self.subTest(name=name):
                self.assertEqual(self.made(first=name, last="gone\n"), [])

    def test_no_name_service_is_asked(self):
        for asks in ("getent", "id -", "loginctl", "systemctl"):
            self.assertNotIn(asks, self.script)


class Before(unittest.TestCase):
    """desktop-before, with a stand-in for desktops that writes down how it is run."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        for folder in ("ready", "kept", "bin"):
            (self.root / folder).mkdir()
        fake = self.root / "bin/desktops"
        fake.write_text(f"#!/bin/sh\necho \"$*\" >>{self.root}/ran\n[ $1 != ready ]\n")
        fake.chmod(0o755)
        self.script = (support.HELPERS / "desktop-before").read_text()
        for fixed, own in (("/var/lib/mars-desktops/ready", "ready"), ("/home/.mars-people/kept", "kept"),
                           ("/usr/lib/mars/root", "bin"), ("/sys/class/tty/tty0/active", "front")):
            self.assertEqual(self.script.count(fixed), 1, fixed)
            self.script = self.script.replace(fixed, f"{self.root}/{own}")
        self.assertIn('stat -c %U "/home/$1"', self.script)

    def ran(self, front, *files):
        for file in files:
            (self.root / file).touch()
        (self.root / "front").write_text(f"{front}\n")
        (self.root / "ran").write_text("")
        subprocess.run(["sh", "-c", self.script, "desktop-before", "bob", "7"], check=True)
        return (self.root / "ran").read_text().splitlines()

    def test_a_ready_person_in_front_costs_nothing(self):
        self.assertEqual(self.ran("tty7", "ready/bob"), [])

    def test_a_first_desktop_is_made_ready_and_a_failure_there_stops_nothing(self):
        self.assertEqual(self.ran("tty7", "ready/alice"), ["ready bob"])

    def test_a_removal_cut_off_is_looked_at(self):
        self.assertEqual(self.ran("tty7", "ready/bob", "kept/bob"), ["ready bob"])

    def test_a_home_whose_uid_nobody_has_is_looked_at(self):
        self.script = self.script.replace("$(stat -c %U", "$(echo UNKNOWN #")
        self.script = self.script.replace('# "/home/$1" 2>/dev/null)', ")")
        self.assertEqual(self.ran("tty7", "ready/bob"), ["ready bob"])

    def test_a_terminal_that_is_not_in_front_is_waited_for(self):
        for front in ("tty1", "tty77", "tty"):
            self.assertEqual(self.ran(front, "ready/bob"), ["wait-front 7"])


class Units(unittest.TestCase):
    def test_a_display_manager_is_looked_for_where_the_units_do(self):
        for name in ("mars-session@.service", "mars-session-other@.service"):
            text = (support.REPO / f"root/etc/systemd/system/{name}").read_text()
            self.assertIn(f"\nConditionPathExists=!{desktops.DISPLAY_MANAGER}\n", text)
            self.assertIn(f"\nConditionPathExistsGlob=!{desktops.LY}\n", text)

    def test_every_step_before_the_terminal_has_a_limit(self):
        for name in ("mars-session@.service", "mars-session-other@.service"):
            text = (support.REPO / f"root/etc/systemd/system/{name}").read_text()
            steps = [line for line in text.splitlines() if line.startswith("ExecStartPre=") and "desktop-before" not in line]
            self.assertTrue(steps)
            self.assertEqual([step for step in steps if "/usr/bin/timeout " not in step], [])
        self.assertIn("timeout 90 $root/desktops ready", (support.HELPERS / "desktop-before").read_text())

    def service(self, name):
        text = (support.REPO / f"root/etc/systemd/system/{name}").read_text()
        return [line for line in text.partition("[Service]")[2].partition("[Install]")[0].splitlines()
                if line and not line.startswith(("#", "TTYPath", "UtmpIdentifier"))
                and "plymouth" not in line and "desktop-before" not in line]

    def test_both_kinds_of_desktop_run_the_same_way(self):
        self.assertEqual(self.service("mars-session-other@.service"), self.service("mars-session@.service"))

    def test_another_persons_desktop_cannot_end_the_first_ones(self):
        text = (support.REPO / "root/etc/systemd/system/mars-session-other@.service").read_text()
        self.assertNotIn("getty@tty1", text)
