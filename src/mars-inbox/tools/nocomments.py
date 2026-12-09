#!/usr/bin/env python3
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CHECKED_TREES = ["src", "tools"]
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


RAW_STRING = re.compile(r'(?<![A-Za-z0-9_])r(?:(#+)"(?:.|\n)*?"\1|"[^"]*")')


def blank_raw_strings(text):
    return RAW_STRING.sub(lambda match: re.sub(r"[^\n]", " ", match.group(0)), text)


CHAR_LITERAL = re.compile(r"'(?:\\(?:u\{[0-9a-fA-F]+\}|x[0-9a-fA-F]{2}|.)|[^\\'\n])'")


def blank_rust_strings(text):
    out = list(text)
    index = 0
    while index < len(text):
        pair = text[index : index + 2]
        if pair == "//":
            index = text.find("\n", index)
            index = len(text) if index < 0 else index
            continue
        if pair == "/*":
            end = text.find("*/", index + 2)
            index = len(text) if end < 0 else end + 2
            continue
        char_literal = CHAR_LITERAL.match(text, index) if text[index] == "'" else None
        if char_literal:
            index = char_literal.end()
            continue
        if text[index] != '"':
            index += 1
            continue
        index += 1
        while index < len(text) and text[index] != '"':
            step = 2 if text[index] == "\\" else 1
            for blanked in range(index, min(index + step, len(text))):
                if out[blanked] != "\n":
                    out[blanked] = " "
            index += step
        index += 1
    return "".join(out)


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


def checked_files():
    for tree in CHECKED_TREES:
        for path in sorted((ROOT / tree).rglob("*")):
            if not path.is_file() or SKIPPED_DIRS & set(path.relative_to(ROOT).parts):
                continue
            if path.suffix in SLASH_LANGUAGES:
                yield path, slash_comments
            elif path.suffix in HASH_LANGUAGES or path.name in HASH_FILES:
                yield path, hash_comments


def main():
    found = 0
    for path, find_comments in checked_files():
        text = path.read_text(errors="replace")
        lines = text.splitlines()
        scanned = blank_rust_strings(blank_raw_strings(text)).splitlines() if path.suffix == ".rs" else lines
        for number in find_comments(scanned):
            found += 1
            if "--count" not in sys.argv:
                print(f"{path.relative_to(ROOT)}:{number}: {lines[number - 1].strip()}")
    if found:
        print(f"{found} comment lines (only `// SAFETY:` is allowed; see AGENTS.md)")
    return 1 if found else 0


sys.exit(main())
