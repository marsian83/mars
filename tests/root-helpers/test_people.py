import fcntl
import os
import pwd
import shutil
import signal
import subprocess
import tempfile
import threading
import unittest
from pathlib import Path
from unittest import mock

import support

people = support.load("people")

ME = os.getuid()
ALICE = 4242
HASH = "$y$j9T$" + "a" * 22 + "$" + "b" * 43
OTHER_HASHES = ("", "x", "$6$salt$" + "a" * 86, HASH + "\n", HASH + ":0", "$y$j9T$a b$" + "b" * 43, "!" + HASH)
NOT_NAMES = ("", "root:x", "../x", "-bob", "BOB", "bob.x", "b" * 33, "bob\x00", "бob", "$(id)", "b;id", "1000")


class PeopleCase(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.homes = self.root / "home"
        self.homes.mkdir()
        self.accounts = {"alice": self.entry("alice", ALICE), "root": self.entry("root", 0),
                         "daemon": self.entry("daemon", 970)}
        self.asked, self.ran, self.typed = [], [], []
        self.lets, self.fails, self.states = True, set(), {}
        self.ends, self.details = True, {}
        self.chowned, self.killed, self.owners = [], [], {}
        self.caller = ALICE
        for name, value in {"STATE": str(self.root), "KEPT": str(self.root / "kept"), "DELETING": str(self.root / "deleting"),
                            "HIGHEST_UID": str(self.root / "highest-uid"), "HOMES": str(self.homes),
                            "home_owners": lambda: set(self.owners.values()),
                            "DESKTOPS": str(self.root / "desktops"),
                            "FAILED_DESKTOPS": str(self.root / "desktops/failed"), "kill_all": self.killed.append,
                            "FINGERPRINTS": str(self.root / "fprint"),
                            "told": self.told, "login_state": lambda uid: self.states.get(uid),
                            "ended": self.ended}.items():
            self.replace(people, name, value)
        self.groups = {"wheel": ["alice", "carol"], "network": []}
        self.replace(people.pwd, "getpwall", lambda: list(self.accounts.values()))
        self.replace(people.mars_people, "account", lambda name: self.accounts.get(name))
        self.replace(people.mars_people, "members", lambda group: self.groups[group])
        self.replace(people.mars_people, "told", self.told)
        self.replace(people.mars_socket, "peer", lambda: people.mars_socket.Caller(1, self.caller, -1))
        self.replace(people.mars_socket, "authorized", self.authorized)
        self.replace(people.os, "fchown", self.fchown)
        for name in ("lstat", "fstat"):
            self.replace(people.os, name, self.owned_stat(getattr(os, name)))

    def replace(self, owner, name, value):
        patch = mock.patch.object(owner, name, value)
        patch.start()
        self.addCleanup(patch.stop)

    def fchown(self, fd, uid, gid):
        """Only root can give a folder away, so who owns a home is remembered here."""
        path = os.readlink(f"/proc/self/fd/{fd}")
        self.chowned.append((path, uid, gid))
        self.owners[path] = uid

    def owned_stat(self, real):
        def looked(at, **more):
            if more:
                return real(at, **more)
            path = os.readlink(f"/proc/self/fd/{at}") if isinstance(at, int) else str(at)
            seen = real(at)
            owner = self.owners.get(path)
            return seen if owner is None else os.stat_result((*seen[:4], owner, owner, *seen[6:10]))
        return looked

    def entry(self, name, uid):
        return pwd.struct_passwd((name, "x", uid, uid, "", str(self.homes / name), "/usr/bin/bash"))

    def authorized(self, action, _caller, within, **details):
        self.assertLessEqual(within, 180)
        self.asked.append(action)
        self.details = details
        return self.lets

    def ended(self, _person):
        self.ran.append(("ended",))
        return self.ends

    def verbs(self):
        return [next((word for word in ran if word == "DeleteUser"), ran[0]) for ran in self.ran]

    def told(self, *command, typed=None):
        self.ran.append(command)
        self.typed.append(typed)
        words = " ".join(command)
        if any(word in words for word in self.fails):
            raise subprocess.CalledProcessError(1, command)
        if command[0] == "useradd":
            name = command[-1]
            self.accounts[name] = self.entry(name, ME)
            if not (self.homes / name).exists():
                (self.homes / name).mkdir()
                self.owners[str(self.homes / name)] = ME
        if "DeleteUser" in command:
            self.accounts = {name: entry for name, entry in self.accounts.items()
                             if str(entry.pw_uid) != command[-2]}

    def assertNothingDone(self, asked=()):
        self.assertEqual((self.ran, self.chowned, self.asked), ([], [], list(asked)))


class Add(PeopleCase):
    def test_one_password_covers_the_account_its_password_shell_and_wifi(self):
        self.assertEqual(people.answer(f"add bob standard {HASH} Bob Ross\n"), "ok")
        self.assertEqual(self.asked, [people.ADD_ACTION])
        self.assertEqual(self.ran[0], ("useradd", "--create-home", "--user-group", "--uid", str(ALICE + 1),
                                       "--comment", "Bob Ross", "--", "bob"))
        self.assertIn((people.mars_people.TRIPWIRE, "add", "bob", "network"), self.ran)
        self.assertEqual(self.ran[-1], ("chpasswd", "--encrypted"))
        self.assertEqual(self.typed[-1], f"bob:{HASH}\n")

    def test_the_prompt_says_who_and_what_they_may_do(self):
        people.answer(f"add bob standard {HASH} Bob\n")
        self.assertEqual(self.details, {"who": "bob"})
        people.answer(f"add dave admin {HASH} Dave\n")
        self.assertEqual(self.details, {"who": "dave as an administrator"})

    def test_a_uid_is_never_given_twice(self):
        def uid_given():
            self.ran = []
            self.assertEqual(people.answer(f"add zoe standard {HASH} Zoe\n"), "ok")
            self.accounts.pop("zoe")
            shutil.rmtree(self.homes / "zoe")
            return int(self.ran[0][self.ran[0].index("--uid") + 1])

        self.assertEqual(uid_given(), ALICE + 1)
        people.highest_uid(ALICE + 7)
        self.assertEqual(uid_given(), ALICE + 8)
        self.assertEqual((self.root / "highest-uid").stat().st_mode & 0o777, 0o600)
        self.accounts["yan"] = self.entry("yan", ALICE + 20)
        self.assertEqual(uid_given(), ALICE + 21)

    def test_a_uid_that_still_owns_a_home_is_not_given_out(self):
        self.owners = {"/home/gone": ALICE + 3, "/home/lost+found": 0, "/home/odd": 70000}
        self.assertEqual(people.answer(f"add zoe standard {HASH} Zoe\n"), "ok")
        self.assertEqual(self.ran[0][self.ran[0].index("--uid") + 1], str(ALICE + 4))

    def test_accounts_that_are_no_people_count_for_no_uid(self):
        self.accounts["nobody"] = self.entry("nobody", 65534)
        self.assertEqual(people.highest_uid(), ALICE)

    def test_no_uid_left_makes_nobody(self):
        self.accounts["last"] = self.entry("last", 59999)
        self.assertEqual(people.answer(f"add bob standard {HASH} Bob\n"), "failed create")
        self.assertEqual(self.ran, [])

    def test_the_hash_is_on_no_command_line(self):
        people.answer(f"add bob admin {HASH} Bob\n")
        self.assertFalse([ran for ran in self.ran if HASH in " ".join(ran)])

    def test_a_full_name_that_looks_like_an_option_stays_a_name(self):
        for full_name in ("-x Carol", "--host=evil", "--"):
            with self.subTest(full_name=full_name):
                self.accounts.pop("bob", None)
                self.ran = []
                (self.homes / "bob").rmdir() if (self.homes / "bob").exists() else None
                self.assertEqual(people.answer(f"add bob standard {HASH} {full_name}\n"), "ok")
                made = self.ran[0]
                self.assertEqual(made[made.index("--comment") + 1], full_name)
                self.assertEqual(made[-2:], ("--", "bob"))

    def test_an_administrator_needs_no_wifi_group(self):
        self.assertEqual(people.answer(f"add bob admin {HASH} \n"), "ok")
        self.assertEqual(self.ran[0][-4:], ("--groups", "wheel", "--", "bob"))
        self.groups["wheel"].append("dave")
        self.assertEqual(people.answer(f"add dave admin {HASH} \n"), "ok")
        self.ran = [ran for ran in self.ran if "dave" in ran]
        self.assertFalse([ran for ran in self.ran if people.mars_people.TRIPWIRE in ran])

    def test_hostile_requests_ask_and_do_nothing(self):
        hostile = [f"add {name} standard {HASH} Bob\n" for name in NOT_NAMES]
        hostile += [f"add bob standard {hashed} Bob\n" for hashed in OTHER_HASHES]
        hostile += [f"add bob {kind} {HASH} Bob\n" for kind in ("", "root", "ADMIN", "2")]
        hostile += [f"add bob standard {HASH} {full}\n" for full in ("a:0:0", "a\x1b[2J", "a\tb", "x" * 129, "a\nb")]
        hostile += ["", "\n", "add", "add bob", f"add bob standard {HASH}\n", "remove", "remove bob", "ADD bob"]
        for request in hostile:
            with self.subTest(request=request):
                self.assertEqual(people.answer(request), "refused not-a-request")
        self.assertNothingDone()

    def test_a_name_in_use_is_refused_before_the_password(self):
        for name in ("alice", "root", "daemon"):
            self.assertEqual(people.answer(f"add {name} admin {HASH} x\n"), "refused name-taken")
        self.assertNothingDone()

    def test_a_folder_already_there_is_never_handed_over(self):
        (self.homes / "bob").mkdir()
        self.owners[str(self.homes / "bob")] = 970
        self.assertEqual(people.answer(f"add bob standard {HASH} Bob\n"), "refused home-exists")
        (self.homes / "eve").symlink_to(self.homes / "alice")
        self.assertEqual(people.answer(f"add eve standard {HASH} Eve\n"), "refused home-exists")
        self.assertNothingDone()

    def test_no_password_no_account(self):
        self.lets = False
        self.assertEqual(people.answer(f"add bob standard {HASH} Bob\n"), "denied")
        self.assertNothingDone([people.ADD_ACTION])

    def test_an_account_that_cannot_be_finished_is_taken_away_with_its_new_folder(self):
        for step in ("chpasswd", "tripwire", "usermod"):
            with self.subTest(step=step):
                self.fails, self.ran = {step}, []
                self.assertEqual(people.answer(f"add bob standard {HASH} Bob\n"), "failed set-up")
                self.assertEqual(self.ran[-1][-4:], ("DeleteUser", "xb", str(ME), "false"))
                self.assertNotIn("bob", self.accounts)
                self.assertFalse((self.homes / "bob").exists())
                self.assertFalse((self.root / "kept/bob").exists())

    def test_the_daemon_refusing_leaves_nothing(self):
        self.fails = {"useradd"}
        self.assertEqual(people.answer(f"add bob standard {HASH} Bob\n"), "failed create")
        self.assertEqual(len(self.ran), 1)


class Remove(PeopleCase):
    def setUp(self):
        super().setUp()
        self.accounts["bob"] = self.entry("bob", ME)
        self.home = self.homes / "bob"
        self.home.mkdir(mode=0o755)
        (self.home / "diary").write_text("dear")
        (self.root / "desktops/ready").mkdir(parents=True)
        (self.root / "desktops/failed").mkdir()
        (self.root / "fprint/bob/reader").mkdir(parents=True)

    def owner_and_mode(self):
        return self.chowned[-1][1:], self.home.stat().st_mode & 0o777

    def test_the_home_is_sealed_before_the_account_goes(self):
        sealed_at_delete = []
        daemon = people.accounts_daemon

        def watched(method, *rest):
            if method == "DeleteUser":
                sealed_at_delete.append((self.owner_and_mode(), (self.root / "kept/bob").read_text()))
            daemon(method, *rest)

        self.replace(people, "accounts_daemon", watched)
        for files in people.FILES:
            with self.subTest(files=files):
                self.setUp()
                self.replace(people, "accounts_daemon", watched)
                sealed_at_delete.clear()
                self.assertEqual(people.answer(f"remove bob {files}\n"), "ok")
                self.assertEqual(sealed_at_delete, [(((0, 0), 0o700), f"{ME} {ME}\n")])
                self.assertEqual(self.verbs(), ["ended", "DeleteUser"])
                self.assertEqual(self.ran[-1][-4:], ("DeleteUser", "xb", str(ME), "false"))

    def test_kept_files_stay_and_are_remembered(self):
        self.assertEqual(people.answer("remove bob keep\n"), "ok")
        self.assertEqual((self.home / "diary").read_text(), "dear")
        self.assertEqual((self.root / "kept/bob").read_text(), f"{ME} {ME}\n")

    def test_deleted_files_go_and_no_link_in_them_is_followed(self):
        (self.root / "others").mkdir()
        (self.root / "others/file").write_text("x")
        (self.home / "link").symlink_to(self.root / "others")
        self.assertEqual(people.answer("remove bob delete\n"), "ok")
        self.assertFalse(self.home.exists())
        self.assertFalse((self.root / "kept/bob").exists())
        self.assertTrue((self.root / "others/file").exists())

    def test_what_root_knows_by_name_goes_with_the_account(self):
        for choice in ("first", "last"):
            (self.root / "desktops" / choice).write_text("bob\n")
        for folder in ("ready", "failed"):
            (self.root / "desktops" / folder / "bob").touch()
            (self.root / "desktops" / folder / "carol").touch()
        self.assertEqual(people.answer("remove bob keep\n"), "ok")
        left = sorted(str(path.relative_to(self.root)) for path in (self.root / "desktops").rglob("*"))
        self.assertEqual(left, ["desktops/failed", "desktops/failed/carol", "desktops/ready", "desktops/ready/carol"])
        self.assertFalse((self.root / "fprint/bob").exists())
        self.assertTrue((self.root / "fprint").exists())

    def test_whoever_still_runs_is_ended_and_the_uid_is_spent(self):
        self.assertEqual(people.answer("remove bob keep\n"), "ok")
        self.assertEqual(self.killed, [ME])
        self.assertEqual((self.root / "highest-uid").read_text(), f"{max(ME, ALICE)}\n")

    def cut_off(self):
        self.assertEqual(people.seal(self.accounts["bob"]), 0o755)

    def test_a_removal_that_was_cut_off_can_be_finished(self):
        self.cut_off()
        self.assertEqual(people.answer("remove bob keep\n"), "ok")
        self.assertEqual((self.home / "diary").read_text(), "dear")
        self.assertEqual((self.root / "kept/bob").read_text(), f"{ME} {ME}\n")

    def test_one_that_was_cut_off_can_still_delete_the_files(self):
        self.cut_off()
        self.assertEqual(people.answer("remove bob delete\n"), "ok")
        self.assertEqual((self.home.exists(), (self.root / "kept/bob").exists()), (False, False))

    def test_a_removal_that_was_cut_off_is_undone_at_the_next_sign_in(self):
        self.cut_off()
        people.reopen("bob")
        self.assertEqual(self.owner_and_mode(), ((ME, ME), 0o700))
        self.assertFalse((self.root / "kept/bob").exists())
        self.assertEqual(self.ran, [])

    def test_nothing_else_is_reopened(self):
        people.reopen("bob")
        (self.root / "kept").mkdir()
        (self.root / "kept/bob").write_text("1007 1007\n")
        for owner in (ME, ALICE, 0, 970, 70000):
            self.owners[str(self.home)] = owner
            for name in ("bob", "alice", "gone", "../x", "root"):
                people.reopen(name)
        self.assertEqual((self.chowned, self.ran), ([], []))

    def test_a_home_of_an_undone_time_is_its_persons_again(self):
        self.owners[str(self.home)] = 1007
        people.reopen("bob")
        self.assertEqual(self.ran, [("chown", "-hR", "--from=1007", str(ME), str(self.home)),
                                    ("chown", "-hR", "--from=:1007", f":{ME}", str(self.home))])
        self.assertEqual([owner for _, owner, _ in self.chowned], [0, ME])
        self.assertFalse((self.root / "kept/bob").exists())

    def test_changing_hands_that_was_cut_off_goes_on_and_stays_sealed_until_done(self):
        self.owners[str(self.home)] = 1007
        self.fails = {"--from=:1007"}
        with self.assertRaises(subprocess.CalledProcessError):
            people.reopen("bob")
        self.assertEqual(self.owners[str(self.home)], 0)
        self.assertEqual((self.root / "kept/bob").read_text(), f"1007 1007\n{ME} {ME}\n")
        for files, stays in (("keep", True), ("delete", False)):
            with self.subTest(files=files):
                kept = dict(self.accounts)
                self.assertEqual(people.answer(f"remove bob {files}\n"), "ok")
                self.assertEqual(self.home.exists(), stays)
                self.accounts = kept

        self.setUp()
        self.owners[str(self.home)] = 1007
        self.fails = {"--from=:1007"}
        with self.assertRaises(subprocess.CalledProcessError):
            people.reopen("bob")
        self.fails, self.ran = set(), []
        people.reopen("bob")
        self.assertEqual(len(self.ran), 2)
        self.assertEqual(self.owners[str(self.home)], ME)

    def test_an_undone_home_is_removed_with_its_person(self):
        self.owners[str(self.home)] = 1007
        self.assertEqual(people.answer("remove bob delete\n"), "ok")
        self.assertFalse(self.home.exists())

    def test_no_reopening_in_the_middle_of_a_removal(self):
        self.cut_off()
        turn = os.open(self.root, os.O_RDONLY)
        self.addCleanup(os.close, turn)
        fcntl.flock(turn, fcntl.LOCK_EX)
        waiting = threading.Thread(target=people.reopen, args=("bob",))
        waiting.start()
        waiting.join(0.2)
        self.assertTrue(waiting.is_alive())
        del self.accounts["bob"]
        fcntl.flock(turn, fcntl.LOCK_UN)
        waiting.join(5)
        self.assertFalse(waiting.is_alive())
        self.assertEqual(self.owners[str(self.home)], 0)

    def test_two_administrators_cannot_both_go(self):
        self.groups["wheel"] = ["bob", "alice"]
        self.replace(people.mars_people, "is_last_administrator",
                     lambda name: [who for who in self.groups["wheel"] if who in self.accounts] == [name])

        def meanwhile(*_, **__):
            del self.accounts["alice"]
            return True

        self.replace(people.mars_socket, "authorized", meanwhile)
        self.assertEqual(people.answer("remove bob keep\n"), "refused last-administrator")
        self.assertEqual(self.ran, [])

    def test_the_account_must_still_be_the_one_that_was_asked_about(self):
        def meanwhile(*_, **__):
            self.accounts["bob"] = self.entry("bob", 1008)
            return True

        self.replace(people.mars_socket, "authorized", meanwhile)
        self.assertEqual(people.answer("remove bob delete\n"), "refused not-a-person")
        self.assertEqual((self.ran, self.chowned), ([], []))

    def test_what_a_power_cut_left_of_deleted_files_goes_with_the_next_change(self):
        (self.root / "deleting/1003/letters").mkdir(parents=True)
        self.assertEqual(people.answer("remove bob keep\n"), "ok")
        self.assertFalse((self.root / "deleting").exists())

    def test_a_home_that_is_a_disk_of_its_own_is_emptied_in_place(self):
        self.replace(people.os, "rename", mock.Mock(side_effect=OSError(16, "busy")))
        self.assertEqual(people.answer("remove bob delete\n"), "ok")
        self.assertFalse(self.home.exists())

    def test_a_choice_of_someone_else_stays(self):
        (self.root / "desktops/first").write_text("carol\n")
        people.answer("remove bob keep\n")
        self.assertEqual((self.root / "desktops/first").read_text(), "carol\n")

    def test_the_daemon_refusing_gives_everything_back(self):
        self.fails = {"DeleteUser"}
        self.assertEqual(people.answer("remove bob delete\n"), "failed remove")
        self.assertEqual(self.owner_and_mode(), ((ME, ME), 0o755))
        self.assertFalse((self.root / "kept/bob").exists())
        self.assertTrue((self.home / "diary").exists())
        self.assertTrue((self.root / "fprint/bob").exists())

    def test_what_will_not_end_keeps_the_account(self):
        self.ends = False
        self.assertEqual(people.answer("remove bob delete\n"), "refused still-running")
        self.assertEqual((self.verbs(), self.chowned), (["ended"], []))

    def test_the_last_administrator_stays(self):
        self.groups["wheel"] = ["bob", "gone", "root"]
        self.assertEqual(people.answer("remove bob keep\n"), "refused last-administrator")
        self.assertNothingDone()

    def test_signing_in_while_the_password_is_asked_stops_it(self):
        def signs_in(*_, **__):
            self.states[ME] = "online"
            return True

        self.replace(people.mars_socket, "authorized", signs_in)
        self.assertEqual(people.answer("remove bob keep\n"), "refused signed-in")
        self.assertNothingDone()

    def test_someone_only_lingering_can_go(self):
        self.states[ME] = "lingering"
        self.assertEqual(people.answer("remove bob keep\n"), "ok")

    def test_the_prompt_names_who_goes(self):
        people.answer("remove bob keep\n")
        self.assertEqual(self.details, {"who": "bob"})

    def test_a_name_made_elsewhere_can_be_removed(self):
        self.accounts["John.D"] = self.entry("John.D", 1005)
        self.assertEqual(people.answer("remove John.D keep\n"), "ok")

    def test_a_home_that_is_a_link_or_anothers_is_left_alone(self):
        (self.home / "diary").unlink()
        self.home.rmdir()
        self.home.symlink_to(self.root)
        self.assertEqual(people.answer("remove bob delete\n"), "failed files")
        self.assertIn("bob", self.accounts)
        self.accounts["carol"] = self.entry("carol", 1005)
        (self.homes / "carol").mkdir()
        self.owners[str(self.homes / "carol")] = ALICE
        self.assertEqual(people.answer("remove carol delete\n"), "ok")
        self.assertEqual(self.chowned, [])
        self.assertTrue((self.homes / "carol").exists())

    def test_who_is_never_removed(self):
        self.states[ME] = "active"
        self.accounts["nobody"] = self.entry("nobody", 65534)
        for name, answer in {"alice": "refused yourself", "bob": "refused signed-in",
                             "root": "refused not-a-person", "daemon": "refused not-a-person",
                             "nobody": "refused not-a-person", "gone": "refused not-a-person"}.items():
            with self.subTest(name=name):
                self.assertEqual(people.answer(f"remove {name} delete\n"), answer)
        self.assertNothingDone()

    def test_hostile_requests_ask_and_do_nothing(self):
        for request in [f"remove {name} keep\n" for name in NOT_NAMES if name not in ("BOB", "bob.x")] + [
                "remove bob\n", "remove bob KEEP\n", "remove bob keep now\n", "remove bob keep \n", "remove  bob keep\n"]:
            with self.subTest(request=request):
                self.assertEqual(people.answer(request), "refused not-a-request")
        self.assertNothingDone()

    def test_no_password_nobody_removed(self):
        self.lets = False
        self.assertEqual(people.answer("remove bob delete\n"), "denied")
        self.assertNothingDone([people.REMOVE_ACTION])

    def test_added_again_the_kept_files_come_back_and_only_theirs(self):
        people.answer("remove bob keep\n")
        self.ran, self.chowned = [], []
        (self.root / "kept/bob").write_text("1007 1007\n")
        self.assertEqual(people.answer(f"add bob standard {HASH} Bob\n"), "ok")
        self.assertIn(("chown", "-hR", "--from=1007", str(ME), str(self.home)), self.ran)
        self.assertIn(("chown", "-hR", "--from=:1007", f":{ME}", str(self.home)), self.ran)
        self.assertEqual(self.chowned, [(str(self.home), 0, 0), (str(self.home), ME, ME)])
        self.assertFalse((self.root / "kept/bob").exists())

    def test_added_again_after_an_undone_update_the_home_nobody_has_is_theirs(self):
        del self.accounts["bob"]
        self.owners[str(self.home)] = 1007
        self.assertEqual(people.answer(f"add bob standard {HASH} Bob\n"), "ok")
        self.assertIn(("chown", "-hR", "--from=1007", str(ME), str(self.home)), self.ran)
        self.assertEqual(self.owners[str(self.home)], ME)

    def test_a_home_someone_has_is_not(self):
        del self.accounts["bob"]
        for owner in (ALICE, 0, 970, 70000):
            with self.subTest(owner=owner):
                self.owners[str(self.home)] = owner
                self.assertEqual(people.answer(f"add bob standard {HASH} Bob\n"), "refused home-exists")
        self.assertNothingDone()


class LoginState(unittest.TestCase):
    def test_logind_lists_the_state_of_each_uid(self):
        listed = '[{"uid":0,"user":"root","state":"active"},{"uid":1001,"user":"bob","state":"lingering"}]'
        with mock.patch.object(people.subprocess, "run",
                               return_value=subprocess.CompletedProcess([], 0, listed, "")):
            self.assertEqual([people.login_state(uid) for uid in (0, 1001, 1002)], ["active", "lingering", None])

    @unittest.skipUnless(os.path.isdir("/run/systemd/users"), "no logind here")
    def test_the_real_loginctl_answers_what_is_read(self):
        self.assertIn(people.login_state(ME), (None, "active", "online", "lingering", "closing", "opening"))

    def test_an_answer_that_cannot_be_read_removes_nobody(self):
        bob = pwd.struct_passwd(("bob", "x", 1001, 1001, "", "/home/bob", "/bin/sh"))
        with (mock.patch.object(people.mars_people, "account", lambda _: bob),
              mock.patch.object(people.mars_socket, "peer", lambda: people.mars_socket.Caller(1, ALICE, -1)),
              mock.patch.object(people, "told", side_effect=AssertionError),
              mock.patch.object(people.subprocess, "run",
                                return_value=subprocess.CompletedProcess([], 0, "UID USER", ""))):
            self.assertEqual(people.answer("remove bob delete\n"), "failed remove")


class Ended(unittest.TestCase):
    """The real one, on a made-up /proc."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.proc = Path(tmp.name)
        for folder in ("self", "sys", "12"):
            (self.proc / folder).mkdir()
        (self.proc / "12/status").write_text("Name:\tx\nUid:\t0\t0\t0\t0\n")
        self.ran = []
        self.bob = pwd.struct_passwd(("bob", "x", 1001, 1001, "", "/home/bob", "/bin/sh"))
        for owner, name, value in ((people, "PROC", str(self.proc)), (people, "ENDS_WITHIN", 0.05),
                                   (people, "WAIT_BETWEEN_LOOKS", 0.01), (people, "login_state", lambda _: None),
                                   (people.subprocess, "run", self.run_command)):
            patch = mock.patch.object(owner, name, value)
            patch.start()
            self.addCleanup(patch.stop)
        self.obeys = True

    def run_command(self, command, **_):
        self.ran.append(tuple(command))
        if self.obeys and "terminate-user" in command:
            (self.proc / "40/status").unlink()

    def runs(self, uids):
        (self.proc / "40").mkdir(exist_ok=True)
        (self.proc / "40/status").write_text(f"Name:\tUid: 0\nUid:\t{uids}\n")

    def test_nobody_there_needs_no_ending(self):
        self.assertTrue(people.ended(self.bob))
        self.assertEqual(self.ran, [])

    def test_a_process_under_any_of_its_uids_is_ended(self):
        for uids in ("1001\t1001\t1001\t1001", "0\t0\t1001\t0", "1001\t0\t0\t0"):
            with self.subTest(uids=uids):
                self.ran = []
                self.runs(uids)
                self.assertTrue(people.ended(self.bob))
                self.assertEqual(self.ran, [("loginctl", "disable-linger", "bob"), ("loginctl", "terminate-user", "bob")])

    def test_killing_reaches_only_theirs(self):
        self.runs("1001\t1001\t1001\t1001")
        with mock.patch.object(people.os, "kill") as killed:
            people.kill_all(1001)
        killed.assert_called_once_with(40, signal.SIGKILL)

    def test_one_that_will_not_end_is_told(self):
        self.obeys = False
        self.runs("1001\t1001\t1001\t1001")
        self.assertFalse(people.ended(self.bob))

    def test_a_uid_that_only_looks_alike_is_not_theirs(self):
        self.runs("11001\t10010\t1\t100")
        self.assertTrue(people.ended(self.bob))
        self.assertEqual(self.ran, [])


if __name__ == "__main__":
    unittest.main()
