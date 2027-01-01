"""mars-dictate daemon | file WAV... | cases | prepare | kept-off | retest
| words [add HEARD MEANT | forget HEARD] | snippets [add PHRASE TEXT | forget PHRASE]
(start/stop/cancel: bin/mars-dictate)"""
import sys
import time
import wave
from pathlib import Path

import numpy as np


def read_wav(path):
    with wave.open(str(path)) as w:
        if w.getsampwidth() != 2:
            raise SystemExit(f"{path}: only 16-bit WAV")
        audio = np.frombuffer(w.readframes(w.getnframes()), np.int16).astype(np.float32) / 32768
        audio = audio.reshape(-1, w.getnchannels()).mean(1)
        rate = w.getframerate()
    if rate != 16000:  # linear is enough for test clips; the mic records at 16 kHz already
        n = int(len(audio) * 16000 / rate)
        audio = np.interp(np.linspace(0, len(audio) - 1, n), np.arange(len(audio)), audio).astype(np.float32)
    return audio


def load():
    import openvino as ov
    from .asr import Transcriber
    from .cleanup import load_cleaner
    from .device import pick
    from .paths import CACHE

    core = ov.Core()
    core.set_property({"CACHE_DIR": str(CACHE)})
    device = pick(core)
    asr = Transcriber(core, device)
    asr.warm()
    cleaner, off = load_cleaner(core, device)
    print(f"speech to text on the {device}; cleanup " + (f"off: {off}" if off else f"on the {device}"))
    return asr, cleaner, off


def files(paths, speed=3.0):
    """Each file through the live path, as if spoken SPEED times faster than real time."""
    import threading
    from types import SimpleNamespace
    from .audio import FileRecorder
    from .session import Session

    asr, cleaner, _ = load()
    models = SimpleNamespace(asr=asr, get_cleaner=lambda until=None: cleaner, ready=threading.Event(),
                             loaded=lambda timeout: True, error=None)
    models.ready.set()
    for path in paths:
        audio = read_wav(path)
        seen = []
        session = Session(models, FileRecorder(audio, speed), on_live=lambda s: seen.append(s.live()))
        while session.rec.samples() < len(audio):
            time.sleep(0.02)
        t = time.monotonic()
        summary = session.finish()
        text = session.live()
        print(f"{path} ({len(audio) / 16000:.1f} s): {summary}; done {1000 * (time.monotonic() - t):.0f} ms after key up")
        for live in seen[:: max(1, len(seen) // 4)]:
            print(f"  live: {live}")
        print(f"  typed: {text}")


def words(text):
    import re
    return re.findall(r"[a-z0-9']+", text.lower())


def command_cases():
    """tests/commands.txt: spoken commands, spacing and joins, compared exactly. Returns
    how many failed."""
    import json
    import re
    from . import commands
    from .session import join, lead, trail

    failed = total = 0
    said = None
    for line in open(Path(__file__).parent.parent / "tests/commands.txt", encoding="utf-8"):
        line = line.rstrip("\n")
        if line.startswith("said:"):
            said = line[5:].strip()
            continue
        if line.startswith("want:"):
            what, want, got = said, line[5:].strip().replace("\\n", "\n"), commands.apply(said)
        elif m := re.match(r"(lead|trail|join): (.*) = (.*)$", line):
            kind, parts, want = m.group(1), json.loads(f"[{m.group(2).replace(' + ', ', ')}]"), json.loads(m.group(3))
            what = line
            got = join(parts) if kind == "join" else (lead if kind == "lead" else trail)(*parts)
        else:
            continue
        total += 1
        if got != want:
            failed += 1
            print(f"FAIL {what}\n     → {got!r}\n     want {want!r}")
    print(f"commands and spacing: {total - failed}/{total} right")
    return failed


def cases():
    """tests/commands.txt (no model), then tests/cases.txt: each "said:" must come out with
    the same words as its "want:" (punctuation and capitals aside)."""
    from .cleanup import Cleaner, clean

    failed_commands = command_cases()
    pairs, said = [], None
    for line in open(Path(__file__).parent.parent / "tests/cases.txt", encoding="utf-8"):
        if line.startswith("said:"):
            said = line[5:].strip()
        elif line.startswith("want:"):
            pairs.append((said, line[5:].strip().replace("\\n", "\n")))
    import openvino as ov
    from .device import pick
    from .paths import CACHE
    core = ov.Core()
    core.set_property({"CACHE_DIR": str(CACHE)})
    cleaner = Cleaner(core, pick(core))  # however slow: this tests the prompt, not the machine
    cleaner.warm()
    failed = 0
    for said, want in pairs:
        got, how = clean(said, lambda: cleaner)
        ok = words(got) == words(want)
        failed += not ok
        print(f"{'ok  ' if ok else 'FAIL'} {said}\n     → {got!r} ({how})" + ("" if ok else f"\n     want {want!r}"))
    print(f"\n{len(pairs) - failed}/{len(pairs)} right")
    return 1 if failed or failed_commands else 0


def word_list(args):
    """The personal word list (words.py): show it, add to it, take from it."""
    from . import words
    if args[:1] == ["add"] and len(args) == 3:
        if not words.add(args[1], args[2]):
            print("nothing to add: a word is needed on both sides", file=sys.stderr)
            return 1
        print(f"“{args[1]}” is written “{args[2]}” from now on")
    elif args[:1] == ["forget"] and len(args) == 2:
        if not words.forget(args[1]):
            print(f"not in the list: {args[1]}", file=sys.stderr)
            return 1
    elif args:
        print(__doc__, file=sys.stderr)
        return 2
    else:
        for heard, meant in words.entries():
            print(f"{heard}  →  {meant}")
        print(f"({words.FILE})")
    return 0


def snippet_list(args):
    """Snippets (snippets.py): show them, add one, take one away."""
    from . import snippets
    if args[:1] == ["add"] and len(args) == 3:
        snippets.add(args[1], args[2].replace("\\n", "\n"))
        print(f"say “{args[1]}” on its own and that text goes in")
    elif args[:1] == ["forget"] and len(args) == 2:
        if not snippets.forget(args[1]):
            print(f"no snippet: {args[1]}", file=sys.stderr)
            return 1
    elif args:
        print(__doc__, file=sys.stderr)
        return 2
    else:
        for phrase, text in sorted(snippets.entries().items()):
            print(f"{phrase}  →  {text}")
        print(f"({snippets.FILE})")
    return 0


def retest():
    """Forget whether cleanup is quick enough here (device.py): the daemon starts again and
    measures at the next cleanup, and the install downloads the cleanup model if it was
    deleted (and measures it once it's there)."""
    import subprocess
    from .device import forget
    from .paths import RUNTIME
    forget()
    if (RUNTIME / "mars" / "dictate-off").exists():  # Activity's switch: nothing may download
        print("forgotten: measured again once dictation is switched on")
        return 0
    failed = False
    for verb, unit in (("try-restart", "mars-dictate.service"), ("start", "mars-dictate-install.service")):
        failed |= subprocess.run(["systemctl", "--user", verb, "--no-block", unit]).returncode != 0
    if failed:
        print("forgotten, but systemctl failed: it's measured again at the next login", file=sys.stderr)
        return 1
    print("measuring again; where the cleanup model was deleted, it downloads first")
    return 0


def main():
    cmd, args = (sys.argv[1], sys.argv[2:]) if len(sys.argv) > 1 else ("", [])
    if cmd == "daemon":
        from .daemon import run
        return run()
    if cmd == "file" and args:
        return files(args)
    if cmd == "cases":
        return cases()
    if cmd == "words":
        return word_list(args)
    if cmd == "snippets":
        return snippet_list(args)
    if cmd == "prepare":  # install.sh: compile both models once, so the cache is filled
        from .device import tell_off
        t = time.monotonic()
        tell_off(load()[2])  # the daemon restarts after it, and keeps the reason only if kept
        print(f"compiled and warmed in {time.monotonic() - t:.0f} s")
        return 0
    if cmd == "kept-off":  # install.sh: 0 when the cleanup model can go (device.py), 1 not, 2 unsure
        from .device import any_kept_off, kept_off
        if not any_kept_off():
            return 1
        try:
            import openvino as ov
            return 0 if kept_off(ov.Core()) else 1
        except Exception as e:  # neither delete the model nor download it on a broken venv
            print(f"kept-off: {e}", file=sys.stderr)
            return 2
    if cmd == "retest":
        return retest()
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main())
