import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import repogit

TOOLS = Path(__file__).resolve().parent
ALICE = ("-c", "user.name=Alice", "-c", "user.email=alice@example.org")
MANIFEST = '[package]\nname = "{name}"\n[dependencies]\n{uses}'
USES_ACCESSORY = 'mars-ext-accessory = { path = "../shared/accessory" }\n'
CARGO = """#!/bin/sh
if [ "$1" = metadata ]; then echo '{"packages": []}'; else echo "$PWD $1" >> "$RAN"; fi
"""
PYTHON = """#!/bin/sh
case "$*" in *affected.py*) exec "$REAL_PYTHON" "$@" ;; esac
"""


def program(path, text):
    path.write_text(text)
    path.chmod(0o755)


class Check(unittest.TestCase):
    def setUp(self):
        made = tempfile.TemporaryDirectory(prefix="mars-check-")
        self.addCleanup(made.cleanup)
        self.folder = Path(made.name).resolve()
        self.repo = self.folder / "repo"
        self.extensions = self.repo / "src/extensions"
        self.ran = self.folder / "ran"
        programs = self.folder / "programs"
        programs.mkdir()
        program(programs / "cargo", CARGO)
        program(programs / "python3", PYTHON)
        for name in ("cmake", "clang-format"):
            program(programs / name, "#!/bin/sh\n")
        environment = mock.patch.dict(
            os.environ,
            HOME=made.name,
            XDG_CONFIG_HOME=made.name,
            PATH=f"{programs}:{os.environ['PATH']}",
            MARS_UI_BUILD_DIR=f"{made.name}/ui-build",
            RAN=str(self.ran),
            REAL_PYTHON=shutil.which("python3"),
        )
        environment.start()
        self.addCleanup(environment.stop)

        tools = self.repo / "src/mars-shell/tools"
        tools.mkdir(parents=True)
        for name in ("check", "affected.py", "repogit.py"):
            shutil.copy(TOOLS / name, tools)
        (self.repo / "src/mars-shell/core/daemon/tests").mkdir(parents=True)
        self.crate("shared/accessory", "")
        self.crate("earbuds", USES_ACCESSORY)
        self.crate("weather", "")
        repogit.git(self.repo, "init", "-q")
        repogit.git(self.repo, "add", ".")
        repogit.git(self.repo, *ALICE, "commit", "-q", "-m", "first")

    def crate(self, name, uses):
        folder = self.extensions / name
        (folder / "src").mkdir(parents=True)
        (folder / "Cargo.toml").write_text(MANIFEST.format(name=name.replace("/", "-"), uses=uses))
        (folder / "src/lib.rs").write_text("")

    def folders_tested(self, *args):
        self.ran.write_text("")
        subprocess.run([self.repo / "src/mars-shell/tools/check", *args], capture_output=True)
        runs = [line.rsplit(" ", 1) for line in self.ran.read_text().splitlines()]
        folders = [Path(folder) for folder, command in runs if command == "test"]
        return sorted(str(folder.relative_to(self.extensions)) for folder in folders if self.extensions in folder.parents)

    def test_everything_covers_the_crates_extensions_share(self):
        self.assertEqual(self.folders_tested(), ["earbuds", "shared/accessory", "weather"])

    def test_a_change_in_a_shared_crate_reaches_it_and_what_is_built_on_it(self):
        (self.extensions / "shared/accessory/src/lib.rs").write_text("pub mod link;\n")
        self.assertEqual(self.folders_tested("changed"), ["earbuds", "shared/accessory"])

    def test_a_change_in_an_extension_reaches_only_itself(self):
        (self.extensions / "earbuds/src/lib.rs").write_text("pub mod link;\n")
        self.assertEqual(self.folders_tested("changed"), ["earbuds"])


if __name__ == "__main__":
    unittest.main()
