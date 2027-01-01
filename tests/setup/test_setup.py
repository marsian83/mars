import os
import re
import shlex
import subprocess
import tempfile
import tomllib
import unittest
from pathlib import Path

REPO = Path(os.environ.get("MARS_SETUP_REPO") or Path(__file__).resolve().parents[2])
SETUP = (REPO / "setup.sh").read_text()
SHELL = REPO / "src/mars-shell"


def part(start: str, end: str) -> str:
    """setup.sh from the line that starts with `start` to the first line after it that is `end`."""
    lines = SETUP.splitlines()
    first = next(i for i, line in enumerate(lines) if line.startswith(start))
    last = next(i for i in range(first, len(lines)) if lines[i] == end or lines[i].endswith(end))
    return "\n".join(lines[first:last + 1])


class Home(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.home = Path(tmp.name)

    def bash(self, script: str, path: str = "/usr/bin") -> str:
        out = subprocess.run(["/usr/bin/bash", "-c", script], capture_output=True, text=True, timeout=20,
                             env={"HOME": str(self.home), "PATH": path})
        self.assertEqual((out.returncode, out.stderr), (0, ""))
        return out.stdout


class ShellSource(unittest.TestCase):
    """What the shell is built from is all in shell_src: a change to anything else isn't built."""

    def setUp(self):
        listed = shlex.split(part("shell_src=(", ")").removeprefix("shell_src=(").removesuffix(")"))
        self.listed = [REPO / path for path in listed]
        for path in self.listed:
            self.assertTrue(path.exists(), path)

    def unlisted(self, paths):
        return sorted(str(path.relative_to(REPO)) for path in paths
                      if not any(path.is_relative_to(listed) for listed in self.listed))

    def test_every_crate_of_the_installed_programs_is_listed(self):
        core = SHELL / "core"
        workspace = tomllib.loads((core / "Cargo.toml").read_text())["workspace"]
        manifests = {}
        for member in workspace["members"]:
            manifest = tomllib.loads((core / member / "Cargo.toml").read_text())
            manifests[manifest["package"]["name"]] = (core / member, manifest)
        makefile = (SHELL / "Makefile").read_text()
        waiting = [name for variable in ("CORE_BINARIES", "CORE_HELPERS")
                   for name in re.search(rf"(?m)^{variable}\s*= (.+)$", makefile)[1].split()]
        built = {}
        while waiting:
            name = waiting.pop()
            if name in built or name not in manifests:
                continue
            built[name], manifest = manifests[name]
            for table in (manifest, *manifest.get("target", {}).values()):
                for kind in ("dependencies", "build-dependencies"):
                    waiting += table.get(kind, {})
        self.assertIn("mars-core-kit", built)
        self.assertEqual(self.unlisted(folder / file for folder in built.values()
                                       for file in ("Cargo.toml", "src")), [])

    def test_every_file_the_window_program_holds_is_listed(self):
        ui = SHELL / "ui"
        cmake = (ui / "CMakeLists.txt").read_text()
        named = {ui / name for name in re.findall(r"[\w./-]+\.(?:ttf|png|json)\b", cmake)}
        named = {path for path in named if path.is_file()}
        self.assertTrue(named)
        self.assertEqual(self.unlisted(named), [])
        outside = {REPO / name for name in re.findall(r'CMAKE_CURRENT_SOURCE_DIR\}/\.\./\.\./\.\./(theme/[\w./-]+)', cmake)}
        self.assertTrue(outside)
        headers = {REPO / "src/hypr/plugins/shared" / name
                   for source in (ui / "src").rglob("*") if source.suffix in (".h", ".cpp")
                   for name in re.findall(r'#include "(mars_hypr/[\w.]+)"', source.read_text())}
        self.assertTrue(headers)
        self.assertEqual(self.unlisted(outside | headers), [])


class PointerSpeed(Home):
    """A machine setup.sh ran on while every pointer had the speed 0.3 keeps it; no other gets it."""

    def setUp(self):
        super().setUp()
        (self.home / ".config/mars").mkdir(parents=True)
        (self.home / ".config/hypr").mkdir()
        (self.home / ".config/hypr/monitors.lua").write_text("-- the screens\n")
        self.settings = self.home / ".config/mars/settings.toml"
        self.settings.write_text('[features]\noff = ["dictation"]\n')

    def run_setup(self):
        before = "\n".join(line for line in SETUP.splitlines() if re.match(r"set_up_before=|\[ .*set_up_before=1$", line))
        self.assertEqual(before.count("\n"), 1)
        moved = SETUP[SETUP.index("input_moved="):]
        moved = moved[:moved.index("\n  fi\nfi\n") + len("\n  fi\nfi\n")]
        self.bash(f"{before}\n{moved}")
        self.assertTrue((self.home / ".local/state/mars/input-moved").exists())
        return tomllib.loads(self.settings.read_text()).get("input")

    def test_an_installed_account_that_moves_to_a_checkout_keeps_the_default_speed(self):
        self.assertIsNone(self.run_setup())

    def test_a_machine_setup_ran_on_before_keeps_its_speed(self):
        (self.home / ".cache/mars/setup").mkdir(parents=True)
        self.assertEqual(self.run_setup(), {"sensitivity": 0.3})

    def test_a_speed_the_person_chose_stays(self):
        (self.home / ".cache/mars/setup").mkdir(parents=True)
        self.settings.write_text("[input]\nsensitivity = -0.2\n")
        self.assertEqual(self.run_setup(), {"sensitivity": -0.2})


class Editor(Home):
    """EDITOR names a program the machine has, or nothing."""

    def editor(self, *installed):
        programs = self.home / "programs"
        programs.mkdir()
        for name in ("df", "tail", "tr"):
            (programs / name).symlink_to(f"/usr/bin/{name}")
        for name in installed:
            (programs / name).write_text("#!/bin/sh\n")
            (programs / name).chmod(0o755)
        env = (REPO / "uwsm/.config/uwsm/env.in").read_text().replace("@MARS_PREFIX@", str(self.home / "prefix"))
        return self.bash(f"{env}\nprintf %s \"${{EDITOR-unset}}\"", path=str(programs))

    def test_vs_code_when_it_is_installed(self):
        self.assertEqual(self.editor("code", "micro"), "code --wait")

    def test_micro_without_vs_code(self):
        self.assertEqual(self.editor("micro"), "micro")

    def test_unset_without_either(self):
        self.assertEqual(self.editor(), "unset")

    def test_a_variable_left_unset_is_not_handed_to_the_running_session(self):
        env = self.home / "uwsm/.config/uwsm/env.in"
        env.parent.mkdir(parents=True)
        env.write_text("export EDITOR\nexport RUSTC_WRAPPER=\nexport TERMINAL=xdg-terminal-exec\n")
        self.assertEqual(self.bash(f"cd ~\n{part('uwsm_env() (', '  done')}\n)\nuwsm_env"),
                         "RUSTC_WRAPPER=''\nTERMINAL=xdg-terminal-exec\n")


if __name__ == "__main__":
    unittest.main()
