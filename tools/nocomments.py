#!/usr/bin/env python3
"""usage: tools/nocomments.py FOLDER...
Lists the comment lines in the code of the folders, but for `// SAFETY:`, and fails when there are any."""

import re
import sys
from pathlib import Path

SKIPPED_DIRS = {"target", "build", "node_modules", "__pycache__", "spikes"}
SLASH_LANGUAGES = {".rs", ".cpp", ".h", ".qml", ".js", ".frag", ".vert", ".glsl"}
HASH_LANGUAGES = {".py", ".sh", ".toml", ".cmake"}
HASH_FILES = {"CMakeLists.txt", "Makefile", "build", "run", "check"}
ALLOWED_SLASH = re.compile(r"^\s*// SAFETY: ")
ALLOWED_HASH = re.compile(r"^#!|^\s*# (type|noqa|pyright):")


def strip_strings(line, quote_chars):
    result = []
    quote = None
    escaped = False
    for char in line:
        if quote:
            if escaped:
                escaped = False
            elif char == "\\":
                escaped = True
            elif char == quote:
                quote = None
            result.append(" ")
            continue
        if char in quote_chars:
            quote = char
        result.append(char)
    return "".join(result)


RUST_COMMENT_OR_LITERAL = re.compile(
    r"""(?P<comment>//[^\n]*|/\*[\s\S]*?(?:\*/|\Z))
    |(?<![A-Za-z0-9_])[bc]?r(?P<hashes>\#*)"[\s\S]*?"(?P=hashes)
    |"(?:\\[\s\S]|[^"\\])*"
    |'(?:\\(?:u\{[0-9a-fA-F_]+\}|x[0-9a-fA-F]{2}|.)|[^\\'\n])'""",
    re.VERBOSE,
)


def blank_rust_literals(text):
    def blanked(match):
        return match.group(0) if match["comment"] else re.sub(r"[^\n]", " ", match.group(0))

    return RUST_COMMENT_OR_LITERAL.sub(blanked, text)


def slash_comments(lines):
    in_block = False
    for number, line in enumerate(lines, 1):
        if ALLOWED_SLASH.match(line):
            continue
        code = strip_strings(line, '"')
        if in_block:
            yield number
            in_block = "*/" not in code
            continue
        if "//" in code:
            yield number
        elif "/*" in code:
            yield number
            in_block = "*/" not in code.split("/*", 1)[1]


def hash_comments(lines):
    for number, line in enumerate(lines, 1):
        if ALLOWED_HASH.match(line):
            continue
        code = strip_strings(line, "\"'")
        if re.search(r"(^|\s)#(\s|$)", code):
            yield number


def checked_files(folders):
    for folder in folders:
        if not folder.is_dir():
            sys.exit(f"{folder}: no such folder")
        for path in sorted(folder.rglob("*")):
            if not path.is_file() or SKIPPED_DIRS & set(path.relative_to(folder).parts):
                continue
            if path.suffix in SLASH_LANGUAGES:
                yield path, slash_comments
            elif path.suffix in HASH_LANGUAGES or path.name in HASH_FILES:
                yield path, hash_comments


def main():
    folders = [Path(name) for name in sys.argv[1:]]
    if not folders:
        sys.exit(__doc__)
    found = 0
    for path, find_comments in checked_files(folders):
        text = path.read_text(errors="replace")
        lines = text.splitlines()
        scanned = blank_rust_literals(text).splitlines() if path.suffix == ".rs" else lines
        for number in find_comments(scanned):
            found += 1
            print(f"{path}:{number}: {lines[number - 1].strip()}")
    if found:
        print(f"{found} comment lines (only `// SAFETY:` is allowed; see AGENTS.md)")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
