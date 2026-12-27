import re
import subprocess
import time
import unicodedata
from pathlib import Path

COLUMNS = 68
ROWS = 24
TYPED = [("cd src", True), ("ls", True), ("grep TODO main.rs", True), ("git sta", False)]
EARLIER = "git status"
SUGGESTION_MARK = (1, 2, 3)
BUILT_IN = "JetBrains Mono"
SYMBOLS = Path(__file__).resolve().parents[2] / "src/mars-shell/ui/fonts/PromptSymbols"
SETTLED = 1.0
STEP = 0.1
GIVE_UP = 60.0
SGR = re.compile(r"\x1b\[([0-9;:]*)m")


def typed_into(name: str, command: str, folder: Path) -> str:
    tmux = ["tmux", "-L", f"prompts-{name}", "-f", "/dev/null"]

    def ask(*args: str) -> str:
        return subprocess.run([*tmux, *args], capture_output=True, text=True, check=True).stdout

    def settled() -> str:
        last, since = "", time.monotonic()
        end = since + GIVE_UP
        while time.monotonic() - since < SETTLED or ask("display", "-p", "-t", "0", "#{cursor_x}") == "0\n":
            if time.monotonic() > end:
                raise TimeoutError(f"{name}: no prompt that stands still after {GIVE_UP:.0f} s:\n{last}")
            time.sleep(STEP)
            now = ask("capture-pane", "-e", "-p", "-t", "0")
            if now != last:
                last, since = now, time.monotonic()
        return last

    ask("new-session", "-d", "-x", str(COLUMNS), "-y", str(ROWS), "-c", str(folder), command)
    try:
        settled()
        for text, enter in TYPED:
            ask("send-keys", "-t", "0", "-l", text)
            settled()
            if enter:
                ask("send-keys", "-t", "0", "Enter")
                settled()
        return settled()
    finally:
        subprocess.run([*tmux, "kill-server"], check=False)


class Pen:
    def __init__(self) -> None:
        self.reset()

    def reset(self) -> None:
        self.fg = self.bg = None
        self.bold = self.italic = self.underline = False

    def apply(self, codes: str) -> None:
        parts = [int(p or 0) for p in re.split(r"[;:]", codes or "0")]
        while parts:
            code = parts.pop(0)
            if code in (38, 48):
                kind = parts.pop(0)
                colour = parts.pop(0) if kind == 5 else tuple(parts[:3])
                if kind == 2:
                    del parts[:3]
                    if colour != SUGGESTION_MARK:
                        raise SystemExit(f"a fixed colour {colour}: not a palette theme")
                    colour = "suggestion"
                elif colour > 15:
                    raise SystemExit(f"256-colour {colour}: not a palette theme")
                setattr(self, "fg" if code == 38 else "bg", colour)
            elif code == 0:
                self.reset()
            elif code in (1, 3, 4):
                setattr(self, {1: "bold", 3: "italic", 4: "underline"}[code], True)
            elif code in (22, 23, 24):
                setattr(self, {22: "bold", 23: "italic", 24: "underline"}[code], False)
            elif code == 39:
                self.fg = None
            elif code == 49:
                self.bg = None
            elif 30 <= code <= 37 or 90 <= code <= 97:
                self.fg = code - 30 if code < 90 else code - 82
            elif 40 <= code <= 47 or 100 <= code <= 107:
                self.bg = code - 40 if code < 100 else code - 92
            else:
                raise SystemExit(f"unhandled SGR {code}")

    def style(self) -> str:
        return "".join(mark for mark, on in
                       (("b", self.bold), ("i", self.italic), ("u", self.underline)) if on)


def cells_of(screen: str) -> list[list[tuple[str, object, object, str]]]:
    pen = Pen()
    rows = []
    for line in screen.split("\n"):
        cells = []
        for index, piece in enumerate(SGR.split(line)):
            if index % 2:
                pen.apply(piece)
            else:
                cells.extend((ch, pen.fg, pen.bg, pen.style()) for ch in piece)
        rows.append(cells)
    return rows


def marked(rows):
    def text_of(cells) -> str:
        return "".join(ch for ch, *_ in cells)

    def mark(cells, start: int, end: int, sign: str) -> None:
        cells[start:end] = [(ch, fg, bg, style + sign) for ch, fg, bg, style in cells[start:end]]

    rows = [list(cells) for cells in rows]
    line = 0
    for text, _ in TYPED:
        while text not in text_of(rows[line]):
            line += 1
        cells = rows[line]
        start = text_of(cells).index(text)
        end = start + len(text)
        mark(cells, start, end, "t")
        line += 1
    rest = EARLIER.removeprefix(text)
    if text_of(cells)[end:].startswith(rest):
        mark(cells, end, end + len(rest), "s")
    if end == len(cells):
        cells.append((" ", None, None, ""))
    mark(cells, end, end + 1, "c")
    return rows


def faces_of(characters: set[str]) -> dict[str, str]:
    faces = {}
    for ch in sorted(characters):
        said = subprocess.run(["ghostty", "+show-face", f"--cp=0x{ord(ch):x}"],
                              capture_output=True, text=True).stdout
        found = re.search(r"found in face “([^”]+)”", said)
        if found:
            faces[ch] = found[1].replace("\x00", "")
    return faces


def face_of(ch: str, faces: dict[str, str], code_face: str, emoji_face: str) -> tuple[str, str | None]:
    face = faces.get(ch)
    if face is None or face.startswith(code_face):
        return "", None
    if face.startswith(BUILT_IN):
        return "", BUILT_IN
    if face.startswith(emoji_face):
        return "e", None
    return "", face


def runs_of(rows, faces, code_face, emoji_face):
    lines = []
    for cells in rows:
        runs = []
        for ch, fg, bg, style in cells:
            emoji, face = face_of(ch, faces, code_face, emoji_face)
            run = [ch, fg, bg, style + emoji] + ([face] if face else [])
            if runs and runs[-1][1:] == run[1:] and "c" not in run[3]:
                runs[-1][0] += ch
            else:
                runs.append(run)
        lines.append(runs)
    while lines and all(r[0].strip() == "" and r[2] is None and "c" not in r[3] for r in lines[-1]):
        lines.pop()
    while lines and all(r[0].strip() == "" and r[2] is None for r in lines[0]):
        lines.pop(0)
    return lines


def last_prompt(lines) -> int:
    typed = [i for i, line in enumerate(lines) if any("t" in run[3] for run in line)]
    first = typed[-2] + 1
    while not "".join(run[0] for run in lines[first]).strip():
        first += 1
    return first


def built_in_characters(prompts) -> set[str]:
    return {ch for prompt in prompts for line in prompt["lines"] for run in line
            if run[4:] == [BUILT_IN] for ch in run[0]}


def shipped_symbols() -> set[str]:
    from fontTools.ttLib import TTFont
    return set.intersection(*({chr(c) for c in TTFont(SYMBOLS.parent / f"{SYMBOLS.name}-{weight}.ttf").getBestCmap()}
                              for weight in ("Regular", "Bold")))
