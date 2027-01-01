import re
import sys
from pathlib import Path

SRC = Path(__file__).resolve().parent.parent.parent
FOLDERS = ("mars-shell/ui/qml", "mars-shell/ui/kit", "extensions")
MADE_BY_HAND = re.compile(r"([\"'])file:/+\1\s*\+|`file:/+\$\{")


def lines_with_one(text):
    return [text.count("\n", 0, found.start()) + 1 for found in MADE_BY_HAND.finditer(text)]


def main():
    found = [f"{path.relative_to(SRC)}:{line}" for folder in FOLDERS for path in sorted((SRC / folder).rglob("*.qml"))
             for line in lines_with_one(path.read_text())]
    if found:
        print("\n".join(found))
        print("A #, ? or % in a file's name breaks an address put together by hand: use Shell.fileUrl"
              " (Tokens.fileUrl when there may be no path).")
        sys.exit(1)


if __name__ == "__main__":
    main()
