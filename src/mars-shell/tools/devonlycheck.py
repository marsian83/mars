import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import repogit

SHELL = Path(__file__).resolve().parent.parent
REPO = SHELL.parent.parent
DEV_ONLY = ("tools/rig", "MARS_UI_RIG=on", "MARS_UI_QML_DIR")
INSTALLED_BUILD = "-DMARS_UI_RIG=off"
SOURCE = "src/"
PACKED = "src/mars-iso/"


def reaches_a_machine(name):
    return (not name.startswith(SOURCE) or name.startswith(PACKED)) and not name.endswith(".md")


def main():
    found = []
    if INSTALLED_BUILD not in (SHELL / "Makefile").read_text():
        found.append(f"src/mars-shell/Makefile: the installed mars-ui must be configured with {INSTALLED_BUILD}")
    listed = repogit.git(REPO, "ls-files", "-z")
    for name in filter(reaches_a_machine, listed.decode().split("\0")):
        path = REPO / name
        if not path.is_file() or path.is_symlink():
            continue
        text = path.read_bytes().decode(errors="replace")
        found += [f"{name}: names {word}, which is for development only" for word in DEV_ONLY if word in text]
    for line in found:
        print(line)
    sys.exit(1 if found else 0)


main()
