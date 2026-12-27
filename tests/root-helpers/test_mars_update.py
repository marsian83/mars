import json
import os
import pty
import re
import select
import shutil
import signal
import subprocess
import time
import unittest
from pathlib import Path

import support
from fakes_store_vpn import BASH, STUB, TempRoot

SCRIPT = support.REPO / "mars/.local/share/mars/bin/mars-update"
TOOLS = ("awk", "cat", "cut", "dirname", "env", "find", "grep", "head", "mkdir", "mktemp", "paste", "readlink", "rm",
         "sed", "setsid", "tail", "test", "tr", "wc")
SUDO = """#!{bash}
[ "$1" = -k ] && exec {stubs}/sudo-locked
[ "$1" = -n ] && shift
case $1 in true | -v) exit 0 ;; esac
exec "$@"
"""
# systemd-run and systemd-inhibit: note what they were asked, then run what follows their "--".
# Asked to run true, only whether they work.
WRAPPER = """#!{bash}
[ ! -e {wrapped}-broken-"${{0##*/}}" ] || exit 127
[ "${{@: -1}}" != true ] || exit 0
echo "${{0##*/}} $*" >>{wrapped}
while [ "$1" != -- ]; do shift; done
shift
exec "$@"
"""
PACMAN_AT_WORK = """#!{bash}
case $1 in -Q*) exit 0 ;; esac
trap 'echo stopped >>{order}; exit 1' INT USR1
[ ! -t 0 ] || echo has-the-terminal >>{order}
echo "{says}"
for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15; do {wait} 0.1; done
echo finished >>{order}
"""
QUERY = "pacman -Qq mars-keyring mars-mirrorlist mars-snapshot"
AUR = [["sudo-locked"], ["mars-store", "update-aur"]]
REPOS = ["pacman", "-Sy", "--needed", "--noconfirm", "--", "mars-keyring", "mars-snapshot"]


class UpdateRig:
    def __init__(self, yay=False):
        self.root = TempRoot()
        base = self.root.path
        self.stubs = base / "stubs"
        self.tools = base / "tools"
        self.undo = base / "undo"
        self.boot = base / "boot"
        self.prefix = base / "prefix"
        refresh = self.prefix / "lib/mars/libexec"
        for d in (self.stubs, self.tools, self.undo, self.boot, refresh, base / "home"):
            d.mkdir(parents=True)
        for name in TOOLS:
            (self.tools / name).symlink_to(shutil.which(name, path="/usr/bin:/bin"))
        self.store = self.prefix / "bin/mars-store"
        self.store.parent.mkdir()
        stubs = [self.stubs / "pacman", self.stubs / "pacman-conf", self.stubs / "sudo-locked",
                 self.undo / "mars-undo", refresh / "mars-refresh", self.store]
        if yay:
            stubs.append(self.stubs / "yay")
        for stub in stubs:
            stub.write_text(STUB)
            stub.chmod(0o755)
        sudo = self.stubs / "sudo"
        sudo.write_text(SUDO.format(bash=BASH, stubs=self.stubs))
        sudo.chmod(0o755)
        sleep = self.stubs / "sleep"
        sleep.write_text(f"#!{BASH}\nexit 1\n")
        sleep.chmod(0o755)
        self.wrapped = base / "wrapped"
        for name in ("systemd-run", "systemd-inhibit"):
            wrapper = self.stubs / name
            wrapper.write_text(WRAPPER.format(bash=BASH, wrapped=self.wrapped))
            wrapper.chmod(0o755)
        self.order = base / "order"
        self.script = base / "mars-update"
        text = (SCRIPT.read_text().replace("/usr/lib/mars-undo/mars-undo", str(self.undo / "mars-undo"))
                .replace("/var/lib/mars-boot", str(self.boot))
                .replace("/var/lib/pacman/db.lck", str(base / "db.lck")))
        for path in ("/usr/lib/mars-undo", "/var/lib/"):
            if path in text:
                raise AssertionError(f"mars-update: {path} left after relocating")
        self.script.write_text(text)
        self.log = base / "stub.log"
        self.responses_file = base / "responses.json"
        self.responses = {}

    def close(self):
        self.root.close()

    def reply(self, argv: str, out: str = "", code: int = 0):
        self.responses[argv] = {"out": out, "code": code}

    def env(self) -> dict[str, str]:
        self.responses_file.write_text(json.dumps(self.responses))
        base = self.root.path
        return {"PATH": f"{self.stubs}:{self.tools}", "HOME": str(base / "home"),
               "XDG_CACHE_HOME": str(base / "cache"), "MARS_PREFIX": str(self.prefix),
               "STUB_LOG": str(self.log), "STUB_RESPONSES": str(self.responses_file), "LC_ALL": "C"}

    def pacman_at_work(self, says: str):
        (self.stubs / "pacman").write_text(PACMAN_AT_WORK.format(
            bash=BASH, order=self.order, says=says, wait=shutil.which("sleep", path="/usr/bin:/bin")))

    def killer(self, code: int):
        systemctl = self.stubs / "systemctl"
        # USR1 stands in for the INT: bash, unlike pacman, can't catch one it was started ignoring
        stop = "" if code else f'{shutil.which("pkill")} -USR1 -f "^{BASH} {self.stubs}/pacman"\n'
        systemctl.write_text(f'#!{BASH}\necho "asked:$2:${{3%%-[0-9]*}}" >>{self.order}\n{stop}exit {code}\n')
        systemctl.chmod(0o755)

    def happened(self) -> list[str]:
        return self.order.read_text().split() if self.order.exists() else []

    def run(self):
        return subprocess.run([BASH, str(self.script)], env=self.env(), cwd=self.root.path,
                              stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=30)

    def run_in_terminal(self, awaited: str, typed: bytes) -> tuple[str, int]:
        """Runs it on a terminal of its own and types once it has said what is awaited."""
        env = self.env()
        pid, terminal = pty.fork()
        if pid == 0:
            # ignored in a test run started in the background, which bash couldn't trap
            signal.signal(signal.SIGINT, signal.SIG_DFL)
            os.chdir(self.root.path)
            os.execve(BASH, [BASH, str(self.script)], env)
        said, pending = b"", typed
        while select.select([terminal], [], [], 30)[0]:
            try:
                said += os.read(terminal, 4096)
            except OSError:
                break
            if pending and awaited.encode() in said:
                os.write(terminal, pending)
                pending = b""
        else:
            os.kill(pid, signal.SIGKILL)
        os.close(terminal)
        return said.decode(errors="replace"), os.waitstatus_to_exitcode(os.waitpid(pid, 0)[1])

    def calls(self) -> list[list[str]]:
        if not self.log.exists():
            return []
        calls = [json.loads(line)["argv"] for line in self.log.read_text().splitlines()]
        return [argv for argv in calls
                if argv[:2] not in (["pacman", "-Q"], ["pacman", "-Qq"]) and argv[0] != "pacman-conf"]


class MarsUpdate(unittest.TestCase):
    def rig(self, **kwargs) -> UpdateRig:
        rig = UpdateRig(**kwargs)
        self.addCleanup(rig.close)
        return rig

    def test_mars_repo_packages_come_first_then_a_forced_sync_upgrade(self):
        rig = self.rig()
        rig.reply(QUERY, "mars-keyring\nmars-snapshot\n")
        result = rig.run()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(rig.calls(), [
            ["mars-undo", "unlock", "--noconfirm"],
            REPOS,
            ["pacman", "-Syyu", "--noconfirm"],
            ["mars-refresh"],
            *AUR])

    def test_a_held_repo_package_stays_out_of_the_first_transaction(self):
        rig = self.rig()
        rig.reply(QUERY, "mars-keyring\nmars-snapshot\n")
        rig.reply("pacman-conf IgnorePkg", "mars-snapshot\nalice\n")
        result = rig.run()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(rig.calls(), [
            ["mars-undo", "unlock", "--noconfirm"],
            ["pacman", "-Sy", "--needed", "--noconfirm", "--", "mars-keyring"],
            ["pacman", "-Syyu", "--noconfirm"],
            ["mars-refresh"],
            *AUR])

    def test_with_every_repo_package_held_the_sync_is_still_forced(self):
        rig = self.rig()
        rig.reply(QUERY, "mars-snapshot\n")
        rig.reply("pacman-conf IgnorePkg", "mars-snapshot\n")
        result = rig.run()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(rig.calls(), [
            ["mars-undo", "unlock", "--noconfirm"],
            ["pacman", "-Syyu", "--noconfirm"],
            ["mars-refresh"],
            *AUR])

    def test_held_packages_are_released_against_the_new_day(self):
        rig = self.rig()
        rig.reply(QUERY, "mars-keyring\nmars-snapshot\n")
        (rig.boot / "held").write_text("alice\t2-1\n")
        result = rig.run()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(rig.calls(), [
            ["mars-undo", "unlock", "--noconfirm"],
            ["pacman", "-Sy", "--noconfirm"],
            ["mars-undo", "held-release"],
            REPOS,
            ["pacman", "-Syy", "--noconfirm"],
            ["mars-undo", "held-release"],
            ["pacman", "-Syyu", "--noconfirm"],
            ["mars-refresh"],
            *AUR])

    def test_without_mars_repo_packages_a_plain_upgrade_runs(self):
        rig = self.rig()
        result = rig.run()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(rig.calls(), [
            ["mars-undo", "unlock", "--noconfirm"],
            ["pacman", "-Syu", "--noconfirm"],
            ["mars-refresh"],
            *AUR])

    def test_yay_is_never_run_even_where_it_is_installed(self):
        rig = self.rig(yay=True)
        rig.reply(QUERY, "mars-snapshot\n")
        result = rig.run()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(rig.calls(), [
            ["mars-undo", "unlock", "--noconfirm"],
            ["pacman", "-Sy", "--needed", "--noconfirm", "--", "mars-snapshot"],
            ["pacman", "-Syyu", "--noconfirm"],
            ["mars-refresh"],
            *AUR])

    def test_the_aur_apps_come_last_with_sudo_locked_before_they_are_read(self):
        rig = self.rig()
        rig.reply("mars-store update-aur", "  1 app from the AUR has an update\n")
        result = rig.run()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(rig.calls()[-3:], [["mars-refresh"], *AUR])
        self.assertLess(result.stdout.index("from the AUR has an update"), result.stdout.index("Update took"))

    def test_a_password_being_kept_fresh_never_unlocks_sudo_after_the_lock(self):
        rig = self.rig()
        order = rig.root.path / "order"
        wait = shutil.which("sleep", path="/usr/bin:/bin")
        (rig.stubs / "sleep").write_text(f"#!{BASH}\nexit 0\n")
        (rig.stubs / "sudo").write_text(
            f'#!{BASH}\n[ "$1" = -k ] && {{ echo locked >>{order}; exit; }}\n[ "$1" = -n ] && shift\n'
            f'[ "$1" = -v ] && {{ {wait} 0.3; echo unlocked >>{order}; exit; }}\n[ "$1" = true ] && exit\nexec "$@"\n')
        result = rig.run()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        time.sleep(0.5)
        said = order.read_text().split()
        self.assertIn("unlocked", said)
        self.assertEqual((said[-1], said.count("locked")), ("locked", 1))

    def test_aur_apps_that_did_not_update_never_fail_the_update(self):
        for code, warned in ((1, False), (2, True), (101, True)):
            with self.subTest(code=code):
                rig = self.rig()
                rig.reply("mars-store update-aur", "", code)
                result = rig.run()
                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
                self.assertIn("Update took", result.stdout)
                self.assertEqual("couldn't check for updates" in result.stdout, warned)

    def test_an_update_without_mars_store_still_ends_well(self):
        rig = self.rig()
        rig.store.unlink()
        result = rig.run()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(rig.calls()[-2:], [["mars-refresh"], ["sudo-locked"]])
        self.assertIn("couldn't check for updates", result.stdout)
        self.assertIn("Update took", result.stdout)

    def test_a_failed_upgrade_never_gets_to_the_aur_apps(self):
        rig = self.rig()
        rig.reply("pacman -Syu --noconfirm", "error: failed retrieving file\n", 1)
        result = rig.run()
        self.assertEqual(result.returncode, 1)
        self.assertNotIn(["mars-store", "update-aur"], rig.calls())

    def cut_off(self, rig, times: int, brings: str = ":", summary: str = "unexpected error") -> Path:
        """pacman -Syu is cut off that many times, and each time does what brings says first."""
        tries = rig.root.path / "tries"
        cache = rig.root.path / "pkg"
        cache.mkdir()
        rig.reply("pacman-conf CacheDir", f"{cache}\n")
        (rig.stubs / "pacman").write_text(
            f'#!{BASH}\n[ "$1" = -Syu ] || exit 0\necho try >>{tries}\nn=$(wc -l <{tries})\n[ "$n" -le {times} ] || exit 0\n'
            f'cd {cache}\n{brings}\necho "warning: failed to retrieve some files"\n'
            f'echo "error: failed to commit transaction ({summary})"\nexit 1\n')
        return tries

    def test_an_upgrade_whose_download_was_cut_off_goes_on(self):
        for summary in ("failed to retrieve some files", "download library error", "unexpected error"):
            with self.subTest(summary=summary):
                rig = self.rig()
                tries = self.cut_off(rig, 1, summary=summary)
                result = rig.run()
                self.assertEqual(result.returncode, 0, result.stdout)
                self.assertEqual(tries.read_text(), "try\n" * 2)
                self.assertIn("trying again in 10 s", result.stdout)

    def test_a_download_cut_off_often_goes_on_while_each_try_brings_something(self):
        rig = self.rig()
        tries = self.cut_off(rig, 6, "echo more >>alice.pkg.tar.zst.part")
        result = rig.run()
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertEqual(tries.read_text(), "try\n" * 7)

    def test_a_download_that_only_brings_the_same_again_is_given_up(self):
        rig = self.rig()
        tries = self.cut_off(rig, 99, 'mkdir "download-$n"; echo same >alice.pkg.tar.zst')
        self.assertEqual(rig.run().returncode, 1)
        self.assertEqual(tries.read_text(), "try\n" * 3)

    def test_a_download_cut_off_three_times_fails_the_update(self):
        rig = self.rig()
        rig.reply("pacman -Syu --noconfirm",
                  "warning: failed to retrieve some files\nerror: failed to commit transaction (unexpected error)\n", 1)
        self.assertEqual(rig.run().returncode, 1)
        self.assertEqual(rig.calls().count(["pacman", "-Syu", "--noconfirm"]), 3)

    def test_an_upgrade_that_fails_for_another_reason_runs_once(self):
        rig = self.rig()
        rig.reply("pacman -Syu --noconfirm", "error: failed retrieving file 'alice'\n"
                  "error: failed to commit transaction (conflicting files)\n", 1)
        self.assertEqual(rig.run().returncode, 1)
        self.assertEqual(rig.calls().count(["pacman", "-Syu", "--noconfirm"]), 1)

    def test_ctrl_c_in_a_terminal_ends_the_aur_part_and_not_the_update(self):
        rig = self.rig()
        rig.store.write_text(f"#!{BASH}\ntrap 'echo apps left; exit 0' INT\necho asking\nread -r answer\n")
        said, code = rig.run_in_terminal("asking", b"\x03")
        self.assertEqual(code, 0, said)
        self.assertIn("apps left", said)
        self.assertIn("Update took", said)
        self.assertNotIn("interrupted", said)

    def test_a_failed_repo_transaction_stops_before_the_upgrade(self):
        rig = self.rig()
        rig.reply(QUERY, "mars-keyring\nmars-snapshot\n")
        rig.reply(" ".join(REPOS), "error: failed to synchronize all databases\n", 1)
        result = rig.run()
        self.assertEqual(result.returncode, 1)
        self.assertEqual(rig.calls(), [["mars-undo", "unlock", "--noconfirm"], REPOS])
        self.assertIn("Updating Mars's repositories failed", result.stdout)


    def test_a_transaction_runs_in_a_scope_of_its_own_holding_off_sleep_and_shutdown(self):
        rig = self.rig()
        result = rig.run()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        scope, inhibit = rig.wrapped.read_text().splitlines()
        self.assertRegex(scope, r"^systemd-run --scope .*--unit=mars-update-\d+-1\.scope -- ")
        self.assertIn("--what=sleep:shutdown --mode=block", inhibit)

    def test_each_transaction_has_a_scope_name_of_its_own(self):
        rig = self.rig()
        rig.reply(QUERY, "mars-keyring\nmars-snapshot\n")
        result = rig.run()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        names = re.findall(r"--unit=mars-update-\d+-(\d+)\.scope", rig.wrapped.read_text())
        self.assertEqual(names, ["1", "2"])

    def test_the_upgrade_runs_where_systemd_s_tools_do_not(self):
        for broken in (["systemd-inhibit"], ["systemd-run"], ["systemd-run", "systemd-inhibit"]):
            with self.subTest(broken=broken):
                rig = self.rig()
                for tool in broken:
                    Path(f"{rig.wrapped}-broken-{tool}").touch()
                result = rig.run()
                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
                self.assertIn(["pacman", "-Syu", "--noconfirm"], rig.calls())

    def test_closing_the_terminal_leaves_the_transaction_to_finish(self):
        rig = self.rig()
        rig.pacman_at_work("Packages are on their way")
        pid, terminal = pty.fork()
        env = rig.env()
        if pid == 0:
            os.execve(BASH, [BASH, str(rig.script)], env)
        said = b""
        while b"on their way" not in said:
            self.assertTrue(select.select([terminal], [], [], 30)[0], said)
            said += os.read(terminal, 4096)
        os.close(terminal)
        os.waitpid(pid, 0)
        for _ in range(100):
            if rig.happened():
                break
            time.sleep(0.1)
        self.assertEqual(rig.happened(), ["finished"])

    def test_ctrl_c_leaves_a_transaction_replacing_packages_to_finish(self):
        rig = self.rig()
        rig.pacman_at_work(":: Running pre-transaction hooks...")
        said, code = rig.run_in_terminal("pre-transaction", b"\x03")
        self.assertEqual(code, 0, said)
        self.assertIn("It goes on.", said)
        self.assertEqual(rig.happened(), ["finished"])

    def test_ctrl_c_stops_a_transaction_still_downloading(self):
        rig = self.rig()
        rig.pacman_at_work(":: Retrieving packages...")
        rig.killer(0)
        said, code = rig.run_in_terminal("Retrieving", b"\x03")
        self.assertEqual(code, 130, said)
        self.assertIn("interrupted", said)
        self.assertEqual(rig.happened(), ["asked:--signal=INT:mars-update", "stopped"])

    def test_a_ctrl_c_that_reaches_nothing_says_so_and_the_update_goes_on(self):
        rig = self.rig()
        rig.pacman_at_work(":: Retrieving packages...")
        rig.killer(1)
        said, code = rig.run_in_terminal("Retrieving", b"\x03")
        self.assertEqual(code, 0, said)
        self.assertIn("can't be stopped", said)
        self.assertNotIn("interrupted", said)
        self.assertIn("finished", rig.happened())
        self.assertIn(["mars-refresh"], rig.calls())


class ItsRepository(unittest.TestCase):
    """Which repository it pulls and whose setup.sh runs, also with GIT_DIR naming another one."""

    def setUp(self):
        self.rig = UpdateRig()
        self.addCleanup(self.rig.close)
        self.base = self.rig.root.path
        (self.rig.tools / "git").symlink_to(shutil.which("git", path="/usr/bin:/bin"))
        self.identity = {
            "PATH": "/usr/bin:/bin", "HOME": str(self.base / "home"), "GIT_CONFIG_NOSYSTEM": "1",
            **{f"GIT_{who}_{what}": value for who in ("AUTHOR", "COMMITTER")
               for what, value in (("NAME", "Alice"), ("EMAIL", "alice@example.org"))}}
        self.published = self.repository("published")
        self.other = self.repository("other")
        self.git(self.other, "clone", "-q", str(self.other), str(self.base / "named"))
        self.named = self.base / "named"
        self.commit(self.other, "newer")
        (self.named / "own work").write_text("not committed")

    def git(self, folder, *args):
        return subprocess.run(["git", "-C", str(folder), *args], env=self.identity, check=True,
                              capture_output=True, text=True).stdout.strip()

    def commit(self, folder, name):
        (folder / name).write_text(name)
        self.git(folder, "add", "-A")
        self.git(folder, "commit", "-qm", name)

    def repository(self, name):
        folder = self.base / name
        (folder / "bin").mkdir(parents=True)
        self.git(folder, "init", "-q", "-b", "dev")
        shutil.copy(self.rig.script, folder / "bin/mars-update")
        setup = folder / "setup.sh"
        setup.write_text(f'#!{BASH}\necho "$(cd "${{0%/*}}" && pwd -P)" >>{self.rig.order}\n')
        setup.chmod(0o755)
        self.commit(folder, "first")
        return folder

    def update(self, environment):
        env = self.rig.env()
        self.rig.env = lambda: {**env, **environment}
        result = self.rig.run()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.rig.env = lambda: env

    def environments(self):
        named = {"GIT_DIR": f"{self.named}/.git"}
        return {}, named, {**named, "GIT_WORK_TREE": str(self.named), "GIT_INDEX_FILE": f"{self.named}/.git/index"}

    def named_is_untouched(self):
        self.assertEqual(self.git(self.named, "log", "--format=%s"), "first")
        self.assertEqual(self.git(self.named, "status", "--short"), '?? "own work"')

    def pulls_and_sets_up(self, checkout):
        self.rig.script.unlink()
        self.rig.script.symlink_to(checkout / "bin/mars-update")
        for turn, environment in enumerate(self.environments()):
            with self.subTest(names=sorted(environment)):
                self.commit(self.published, f"change {turn}")
                self.rig.order.unlink(missing_ok=True)
                self.update(environment)
                self.assertEqual(self.git(checkout, "log", "-1", "--format=%s"), f"change {turn}")
                self.assertEqual(self.git(checkout, "status", "--short"), "")
                self.assertEqual(self.rig.happened(), [str(checkout.resolve())])
                self.named_is_untouched()
        self.assertNotIn(["mars-refresh"], self.rig.calls())

    def test_a_checkout_it_is_linked_into(self):
        checkout = self.base / "some/where/else"
        self.git(self.base, "clone", "-q", str(self.published), str(checkout))
        self.pulls_and_sets_up(checkout)

    def test_a_linked_worktree(self):
        checkout, desk = self.base / "checkout", self.base / "desk"
        self.git(self.base, "clone", "-q", str(self.published), str(checkout))
        self.git(checkout, "worktree", "add", "-q", "-b", "desk", "--track", str(desk), "origin/dev")
        self.pulls_and_sets_up(desk)

    def test_installed_from_packages_it_pulls_nothing(self):
        for environment in self.environments():
            with self.subTest(names=sorted(environment)):
                self.rig.log.unlink(missing_ok=True)
                self.update(environment)
                self.assertEqual(self.rig.happened(), [])
                self.assertIn(["mars-refresh"], self.rig.calls())
                self.named_is_untouched()


if __name__ == "__main__":
    unittest.main()
