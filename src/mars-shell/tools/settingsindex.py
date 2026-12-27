#!/usr/bin/env python3
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
QML = ROOT / "ui" / "qml"
SETTINGS = QML / "settings"
SETTINGS_PARTS = QML / "design" / "parts" / "settings"
CORE = ROOT / "core" / "daemon" / "src"
APP = SETTINGS / "SettingsApp.qml"
INDEX = SETTINGS / "index.json"
ROW_ROOT = "SettingsRow"
HEADER = "Header"
ROWS_OF_ONE_APP = {"AppChoices", "AppDefaults"}

SECTION = re.compile(r'\{\s*key:\s*"([^"]+)",\s*name:\s*"([^"]+)"[^{}]*?page:\s*(\w+)\s*\}')
PAGE_COMPONENT = re.compile(r"Component\s*\{\s*id:\s*(\w+)\s*;?\s*([A-Z]\w*)\s*\{")
ROOT_TYPE = re.compile(r"^([A-Z]\w*)\s*\{", re.MULTILINE)
INLINE_COMPONENT = re.compile(r"\bcomponent\s+([A-Z]\w*)\s*:\s*([A-Z]\w*)\s*\{")
USED_TYPE = re.compile(r"\b([A-Z]\w*)\s*\{")
TOKEN = re.compile(
    r"(?P<note>\btitleColor\s*:\s*Theme\.alpha\(\s*Theme\.fg\s*,\s*Tokens\.secondaryAlpha\s*\)"
    r'|\brole\s*:\s*"(?:caption|sub|note)")'
    r'|(?P<prop>\b(?:title|text)\s*:\s*"(?:[^"\\\n]|\\.)*")'
    r"|(?P<choice>\bchoice\s*:\s*true\b)"
    r'|"(?:[^"\\\n]|\\.)*"'
    r"|'(?:[^'\\\n]|\\.)*'"
    r"|`(?:[^`\\]|\\.)*`"
    r"|(?P<typed>\b[A-Z][\w.]*)\s*\{"
    r"|(?P<open>\{)"
    r"|(?P<close>\})"
)
HOLDS = re.compile(r"\bholds\s*:([^\n]*)")
TEXT = re.compile(r'"(?:[^"\\\n]|\\.)*"')
FOLD = re.compile(r"\bdetail\s*:\s*Component\s*\{")
LINK = re.compile(r'"settings\.open",\s*(?:args:\s*|json!\(\s*)?(\{[^{}]*\})')
LINK_VALUE = r'(?:^|[{{,\s])"?{}"?:\s*(.*?)(?=,\s*"?\w+"?:|\s*\}}$)'
COMPARED = re.compile(r'[!=]==?\s*"(?:[^"\\\n]|\\.)*"')
LINK_CALL = re.compile(r'\bopenPage\(\s*"([^"]+)"\s*,([^()]*)\)')
RUST_TEXT = re.compile(r'\bconst\s+(\w+)\s*:\s*&str\s*=\s*("(?:[^"\\\n]|\\.)*")\s*;')
PROP = re.compile(r'(title|text)\s*:\s*"((?:[^"\\\n]|\\.)*)"')


def qml_files():
    return {path: path.read_text() for path in QML.rglob("*.qml")}


def page_files(files):
    by_type = {}
    for path in files:
        if path.is_relative_to(SETTINGS) or path.is_relative_to(SETTINGS_PARTS):
            by_type.setdefault(path.stem, []).append(path)
    return by_type


def types_based_on(root, files):
    bases = {}
    for path, text in files.items():
        found = ROOT_TYPE.search(text)
        if found:
            bases.setdefault(path.stem, set()).add(found.group(1))
        for name, base in INLINE_COMPONENT.findall(text):
            bases.setdefault(name, set()).add(base)
    found_types = {root}
    grew = True
    while grew:
        grew = False
        for name, named_bases in bases.items():
            if name not in found_types and named_bases & found_types:
                found_types.add(name)
                grew = True
    return found_types


def shown_title(frame, rows, headers):
    if frame["choice"] or frame["note"] or frame["title"] is None:
        return None
    kind, value = frame["title"]
    if (kind == "title" and frame["type"] in rows) or (kind == "text" and frame["type"] in headers):
        return json.loads(f'"{value}"')
    return None


def titles_in(text, rows, headers):
    found = set()
    stack = []
    for token in TOKEN.finditer(text):
        frame = stack[-1] if stack else None
        if token.group("note") and frame:
            frame["note"] = True
        elif token.group("prop") and frame:
            frame["title"] = PROP.match(token.group("prop")).groups()
        elif token.group("choice") and frame:
            frame["choice"] = True
        elif token.group("typed") or token.group("open"):
            stack.append({"type": token.group("typed"), "title": None, "choice": False, "note": False})
        elif token.group("close") and stack:
            title = shown_title(stack.pop(), rows, headers)
            if title is not None:
                found.add(title)
    return found


def held_titles_in(text):
    return {json.loads(title) for titles in HOLDS.findall(text) for title in TEXT.findall(titles)}


def folds_in(text):
    for fold in FOLD.finditer(text):
        depth = 1
        for token in TOKEN.finditer(text, fold.end()):
            depth += 1 if token.group("typed") or token.group("open") else -1 if token.group("close") else 0
            if depth == 0:
                yield text[fold.end() : token.start()]
                break


def without_folds(text):
    for fold in folds_in(text):
        text = text.replace(fold, "")
    return text


def folded_titles_in(text, files, by_type, rows, headers):
    titles = set()
    for fold in folds_in(text):
        titles |= titles_in(fold, rows, headers)
        titles |= titles_of(USED_TYPE.findall(fold), files, by_type, rows, headers)[0]
    return titles


def titles_of(types, files, by_type, rows, headers):
    titles = set()
    held = set()
    seen = set()
    waiting = list(types)
    while waiting:
        for path in by_type.get(waiting.pop(), []):
            if path in seen:
                continue
            seen.add(path)
            titles |= titles_in(files[path], rows, headers)
            held |= held_titles_in(files[path])
            waiting.extend(used for used in USED_TYPE.findall(files[path]) if used not in ROWS_OF_ONE_APP)
    return titles, held, seen


def sections():
    app = APP.read_text()
    page_types = dict(PAGE_COMPONENT.findall(app))
    return [
        (key, name, page_types.get(component))
        for key, name, component in SECTION.findall(app)
    ]


def texts_of(name, link, named):
    found = re.search(LINK_VALUE.format(name), link, re.DOTALL)
    value = found.group(1).strip().rstrip(",") if found else ""
    return [json.loads(text) for text in TEXT.findall(COMPARED.sub("", named.get(value, value)))]


def links_in(text):
    named = dict(RUST_TEXT.findall(text))
    for link in LINK.findall(text):
        for key in texts_of("page", link, named):
            yield key, texts_of("row", link, named)
    for key, row in LINK_CALL.findall(text):
        yield key, [json.loads(title) for title in TEXT.findall(row)]


def links_written_out(files):
    core = {path: path.read_text() for path in CORE.rglob("*.rs")}
    for path, text in [*files.items(), *core.items()]:
        for key, titles in links_in(text):
            for title in titles or [""]:
                yield path.relative_to(ROOT), key, title


def problems_with_links(files, titles_of_page):
    problems = []
    for path, key, title in links_written_out(files):
        if key not in titles_of_page:
            problems.append(f"{path}: a link opens no page {key!r}")
        elif title and title not in titles_of_page[key]:
            problems.append(f"{path}: a link opens {key} at {title!r}, a title that page doesn't have")
    return problems


def problems_with(index, pages):
    problems = []
    named = {key: name for key, name, _ in pages}
    seen_pages = set()
    listed = {key: set() for key in named}
    for entry in index:
        key, title = entry.get("page"), entry.get("title")
        words = entry.get("words", [])
        if key not in named:
            problems.append(f"index: {title!r} names no page {key!r}")
            continue
        if not isinstance(words, list) or not all(isinstance(word, str) for word in words):
            problems.append(f"index: {key} {title!r}: words must be a list of strings")
        needs = entry.get("needs")
        if key in seen_pages and needs is not None:
            problems.append(f"index: {key} {title!r}: only a page's first entry has needs")
        if needs is not None and not isinstance(needs, str):
            problems.append(f"index: {key}: needs must name a state topic")
        if key not in seen_pages:
            seen_pages.add(key)
            if title != named[key]:
                problems.append(f"index: {key}'s first entry must be the page, {named[key]!r}")
            continue
        listed[key].add(title)
    titles_of_page = {}
    for key, name, titles, held, unheld in pages_with_titles(pages):
        titles_of_page[key] = titles
        for title in sorted(held - titles):
            problems.append(f"index: {key} has a fold that holds {title!r}, a row of no such title")
        for title in sorted(unheld):
            problems.append(f"index: {key} has {title!r} only in a fold whose row doesn't list it in holds")
        if key not in seen_pages:
            problems.append(f"index: no entry for the page {key} ({name!r})")
        for title in sorted(titles - listed[key] - {name}):
            problems.append(f"index: {key} has {title!r}, missing from the index")
        for title in sorted(listed[key] - titles):
            problems.append(f"index: {key} {title!r} is on no row or header of the page")
    return problems + problems_with_links(qml_files(), titles_of_page)


def pages_with_titles(pages):
    files = qml_files()
    rows = types_based_on(ROW_ROOT, files)
    headers = types_based_on(HEADER, files)
    by_type = page_files(files)
    outside_folds = {path: without_folds(text) for path, text in files.items()}
    for key, name, page_type in pages:
        titles, held, paths = titles_of([page_type] if page_type else [], files, by_type, rows, headers)
        unheld = set()
        for path in paths:
            unheld |= folded_titles_in(files[path], files, by_type, rows, headers) - held_titles_in(files[path])
        unfolded, _, _ = titles_of([page_type] if page_type else [], outside_folds, by_type, rows, headers)
        yield key, name, titles, held, unheld - unfolded


def main():
    try:
        index = json.loads(INDEX.read_text())
    except (OSError, json.JSONDecodeError) as error:
        print(f"{INDEX}: {error}")
        return 1
    problems = problems_with(index, sections())
    for problem in problems:
        print(problem)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
