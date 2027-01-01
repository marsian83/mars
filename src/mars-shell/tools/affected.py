#!/usr/bin/env python3
"""usage: tools/affected.py [REV]
What a change since REV (HEAD unless given) reaches, for `tools/check changed`: one answer a line."""

import json
import re
import subprocess
import sys
import tomllib
from collections import defaultdict
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import repogit

ROOT = Path(__file__).resolve().parents[3]
CORE = ROOT / "src/mars-shell/core"
UI = ROOT / "src/mars-shell/ui"
EXTENSIONS = ROOT / "src/extensions"
DAEMON = "mars-core"
DAEMON_TESTS = CORE / "daemon/tests"
WHOLE_CORE = {CORE / "Cargo.toml", CORE / "Cargo.lock"}
INLINE = re.compile(r'#\[path = "([^"]+)"\]\s*(?:pub(?:\([^)]*\))? )?mod \w+ \{(.*?)^\}', re.S | re.M)
SINGLE = re.compile(r'#\[path = "([^"]+)"\]\s*(?:pub(?:\([^)]*\))? )?mod \w+;')
MODULE = re.compile(r"^\s*(?:pub(?:\([^)]*\))? )?mod (\w+);", re.M)


def git(*args):
    out = repogit.git(ROOT, *args)
    return [ROOT / name.decode() for name in out.split(b"\0") if name]


def changed_files(rev):
    return {*git("diff", "--name-only", "--no-renames", "-z", rev, "--"), *git("ls-files", "-o", "--exclude-standard", "-z")}


def packages():
    out = subprocess.run(
        ["cargo", "metadata", "--no-deps", "--offline", "--locked", "--format-version", "1"],
        cwd=CORE, check=True, capture_output=True,
    ).stdout
    return {package["name"]: package for package in json.loads(out)["packages"]}


def sources_elsewhere(folder):
    found = []
    for source in (folder / "src").glob("**/*.rs"):
        text = source.read_text()
        if "#[path" not in text:
            continue
        for base, body in INLINE.findall(text):
            for name in MODULE.findall(body):
                found += module_files((source.parent / base / name).resolve())
        for path in SINGLE.findall(text):
            target = (source.parent / path).resolve()
            found += [target.parent] if target.name == "mod.rs" else module_files(target.with_suffix(""))
    return found


def module_files(stem):
    return [stem, stem.with_suffix(".rs")]


def owner(path, places):
    for place in (path, *path.parents):
        if place in places:
            return places[place]
    return None


def reached(changed, users):
    found, waiting = set(changed), list(changed)
    while waiting:
        for user in users[waiting.pop()]:
            if user not in found:
                found.add(user)
                waiting.append(user)
    return found


def path_dependencies(folder):
    manifest = tomllib.loads((folder / "Cargo.toml").read_text())
    tables = [manifest, *manifest.get("target", {}).values()]
    for table in tables:
        for kind in ("dependencies", "dev-dependencies", "build-dependencies"):
            for value in table.get(kind, {}).values():
                if isinstance(value, dict) and "path" in value:
                    yield (folder / value["path"]).resolve()


def affected_extensions(files, core_folders):
    def reaches(folder, seen):
        if folder in seen:
            return False
        seen.add(folder)
        if folder in core_folders or any(folder in path.parents for path in files if path.suffix != ".md"):
            return True
        if CORE in folder.parents:
            return False
        return any(reaches(used, seen) for used in path_dependencies(folder))

    crates = sorted(m.parent for places in ("*", "shared/*") for m in EXTENSIONS.glob(f"{places}/Cargo.toml"))
    return [crate.relative_to(EXTENSIONS) for crate in crates if reaches(crate, set())]


def daemon_tests(files, crates, folders, elsewhere):
    tests = {path.stem: path.read_text() for path in DAEMON_TESTS.glob("*.rs")}
    if any(DAEMON_TESTS in path.parents and path.parent != DAEMON_TESTS for path in files):
        return set(tests)
    if any(CORE / "modules" not in folders[name].parents for name in crates if name != DAEMON):
        return set(tests)
    if any(CORE / "daemon" in path.parents and path.parent != DAEMON_TESTS and not owner(path, elsewhere) for path in files):
        return set(tests)
    names = {name.removeprefix("mars-core-").replace("-", "_") for name in crates}
    names |= {place.stem for place, crate in elsewhere.items() if crate in crates}
    wanted = {path.stem for path in files if path.parent == DAEMON_TESTS and path.exists()}
    for stem, text in tests.items():
        if any(stem == name or stem.startswith(f"{name}_") or re.search(rf'"{name}[".]', text) for name in names):
            wanted.add(stem)
    return wanted


def main():
    if len(sys.argv) > 2 or sys.argv[1:2] in (["-h"], ["--help"]):
        sys.exit(__doc__)
    every = changed_files(sys.argv[1] if len(sys.argv) == 2 else "HEAD")
    files = {path for path in every if path.suffix != ".md"}
    core_files = {path for path in files if CORE in path.parents}
    known = packages()
    folders = {name: Path(package["manifest_path"]).parent for name, package in known.items()}
    elsewhere = {place: name for name, folder in folders.items() for place in sources_elsewhere(folder)}
    owners = {path: owner(path, elsewhere) or owner(path, {f: n for n, f in folders.items()}) for path in core_files}
    changed = {name for name in owners.values() if name}
    whole = bool(core_files & WHOLE_CORE) or None in owners.values()
    users = defaultdict(set)
    for name, package in known.items():
        for used in package["dependencies"]:
            if used.get("path"):
                users[used["name"]].add(name)
    if whole:
        changed = set(known)
    crates = reached(changed, users)
    if whole:
        print("core everything")
    elif crates:
        print("crates", *sorted(crates))
        if DAEMON in crates:
            wanted = daemon_tests(core_files, changed, folders, elsewhere)
            print("daemon-tests", *sorted(wanted))
    for name in affected_extensions(files, {folders[name] for name in crates}):
        print("extension", name)
    if any(UI in path.parents for path in files):
        print("ui")
    covered = (CORE, UI, EXTENSIONS)
    for path in sorted(files):
        if not any(place in path.parents for place in covered):
            print("other", path.relative_to(ROOT))


main()
