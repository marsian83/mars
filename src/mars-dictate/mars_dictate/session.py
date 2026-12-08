"""One dictation, worked on while the user is still talking.

About every PASS_S, the audio is looked at for pauses: stretches where the mic level drops
to the room's noise (found in the audio itself; the recognizer's word timings are too rough
to cut by). The speech before a pause is transcribed on its own; if it ends a sentence, or
the pause is long, it's final: a unit, cleaned in the background right away. The words after
the last pause are read again each pass for the preedit, only where that's quick
(LIVE_BUDGET_S, from the recognizer's measured speed). On a slow CPU the preedit shows what
was heard up to the latest pause instead, and a pass hears only up to that pause: its passes
take seconds, and several pauses come in one, each of which would be heard from the last cut. Cuts always
fall in silence, so no word is clipped or heard twice. When the key comes up, only the last
sentence is left to do, however long the dictation was.

A unit that starts with a correction ("No, sorry, six") or goes on with a list ("Second,
...") is joined to the one before it and cleaned again together, so a correction across a
pause still reaches what it corrects.
"""
import queue
import re
import threading
import time

import numpy as np

from .asr import RATE
from .cleanup import CORRECTION, clean, needs_model, strip_fillers
from . import commands, settings, snippets, words

PASS_S = 0.7  # how often the audio is looked at while recording
FRAME = RATE // 50  # 20 ms: the level is measured per frame
PAUSE_S = 0.4  # this much quiet after a finished sentence ends it
LONG_PAUSE_S = 0.9  # this much ends one anyway (cutting mid-sentence is harmless)
# The words in progress are read again each pass only while that takes at most this long: a
# slow CPU would spend the whole dictation re-reading the same sentence.
LIVE_BUDGET_S = 0.35
FORCE_S = 18  # a window this long is cut at its longest quiet: windows stay short (asr WARM_UPTO)
SILENCE_S = 3  # a window this long with no speech is dropped (keeping its last second)


def levels(audio):
    n = len(audio) // FRAME
    return np.sqrt(np.mean(audio[: n * FRAME].reshape(n, FRAME) ** 2, axis=1))


def quiet_runs(level, threshold, min_frames):
    """(first, end) frame ranges where the level stays under threshold, at least min_frames long."""
    quiet = np.concatenate([[False], level < threshold, [False]])
    edges = np.flatnonzero(np.diff(quiet.astype(np.int8)))
    return [(a, b) for a, b in zip(edges[::2], edges[1::2]) if b - a >= min_frames]


JOINS = re.compile(rf"^\W*(?:no\W+)?(?:{CORRECTION}|second|third|fourth|next|lastly|finally)\b", re.I)
# "Three things for tomorrow." then "First, ...": the list goes with what announced it
LIST_START = re.compile(r"^\W*first(?:ly)?\b", re.I)
ANNOUNCES = re.compile(r"\b(?:two|three|four|five|six|a few|a couple of|some|\d+)\s+(?:\w+\s+)?"
                       r"(?:things|steps|items|points|ideas|questions|tasks|reasons|changes|options)\b[^.?!]*[.:?!]?\s*$", re.I)


class Unit:
    def __init__(self, raw):
        self.raw = raw
        self.version = 0
        self.text = commands.apply(strip_fillers(raw))  # until the cleanup is back
        self.how = "pending"


class Session:
    def __init__(self, models, recorder, on_live=None):
        self.models = models
        self.rec = recorder
        self.on_live = on_live
        self.units = []
        self.typed = 0  # units already typed into the field (all but the last can be)
        self.typed_text = ""
        # the field's text before the cursor when the dictation started (the daemon sets it;
        # None: it can't be seen), for the space the first words need (lead)
        self.before = ""
        self.partial = ""
        self.steady = ""  # the part of partial two passes agree on: what the field shows
        self.cut = 0  # samples before this are final
        self.heard = {}  # (cut, pause) -> what was said between them
        self.lock = threading.Lock()
        self.cleanups = queue.Queue()
        self.recording = True
        self.ended = threading.Event()  # key up (or cancel): nothing waits for the cleanup model after
        self.passes = 0
        self.slowest = 0.0  # the longest pass, seconds: the live text lags by about this
        self.loop = threading.Thread(target=self._listen, daemon=True)
        self.loop.start()
        self.cleaner = threading.Thread(target=self._clean, daemon=True)
        self.cleaner.start()

    # ── while recording ──
    def _listen(self):
        done = 0
        while self.recording:
            time.sleep(0.05)
            if not self.models.ready.is_set():
                continue
            have = self.rec.samples()
            if have - done < PASS_S * RATE:
                continue
            done = have
            self._pass(final=False)

    def _pass(self, final):
        began = time.monotonic()
        try:
            self._look(final)
        finally:
            self.slowest = max(self.slowest, time.monotonic() - began)

    def _look(self, final):
        audio = self.rec.audio()
        asr = self.models.asr
        self.passes += 1
        level = levels(audio)
        # the room's noise: the quietest tenth of everything so far, then some
        noise = float(np.percentile(level, 10)) if len(level) else 0.0
        threshold = min(max(noise * 3, 0.002), 0.02)
        window = level[self.cut // FRAME:]
        offset = self.cut // FRAME
        pauses = quiet_runs(window, threshold, int(PAUSE_S * 50))
        if not self._quick(len(window) / 50):
            pauses = pauses[-1:]
        pending = ""  # heard up to a pause, not final yet
        for first, end in pauses:
            if first == 0:
                continue  # quiet at the very start: nothing said before it
            mid = offset + (first + end) // 2
            key = (self.cut, mid)
            if key not in self.heard:  # the same stretch comes up again next pass
                self.heard[key] = asr(audio[self.cut: mid * FRAME])
            text = self.heard[key]
            pause_s = (end - first) / 50
            if not text:
                self.cut = mid * FRAME
                continue
            if text.rstrip().endswith((".", "?", "!")) or pause_s >= LONG_PAUSE_S or final:
                self._add(text)
                self.cut = mid * FRAME
                pending = ""
            else:
                pending = text
        rest = audio[self.cut:]
        if not final and len(rest) > FORCE_S * RATE:
            # one long run without a pause: cut at its quietest stretch, away from the end
            span = levels(rest)[: -RATE // FRAME]
            best = quiet_runs(span, float(np.percentile(span, 20)), 5) or [(int(np.argmin(span)),) * 2]
            first, end = max(best, key=lambda r: r[1] - r[0])
            mid = (first + end) // 2 * FRAME
            self._add(asr(rest[:mid]))
            self.cut += mid
            rest = audio[self.cut:]
        spoke = bool((levels(rest) >= threshold).any())  # by the same measure as the pauses
        if final:
            if spoke:
                self._add(asr(rest))
            self.partial = self.steady = ""
        elif not spoke and len(rest) > SILENCE_S * RATE:
            self.cut = len(audio) - RATE  # only silence: drop it, keeping the last second
        elif self._quick(len(rest) / RATE):
            heard = words.apply(asr(rest)) if len(rest) > RATE // 10 else ""
            if not heard and len(rest) > SILENCE_S * RATE:
                self.cut = len(audio) - RATE
            self._show(heard)
        elif pending:
            self._show(words.apply(pending))
        if self.on_live:
            self.on_live(self)

    def _quick(self, seconds):
        return self.models.asr.speed * seconds <= LIVE_BUDGET_S

    def _show(self, heard):
        """The words in progress, as the preedit gets them."""
        if needs_model(heard):
            self._want_cleaner()
        # Each pass reads the words in progress again and may change its mind: show only
        # the words two passes agree on (punctuation and capitals aside), without fillers,
        # and without the full stop at the end, which is a guess until the pause comes.
        before, now = self.partial.split(), heard.split()
        same = 0
        while same < min(len(before), len(now)) and bare(before[same]) == bare(now[same]):
            same += 1
        steady = strip_fillers(" ".join(now[:same])).rstrip(".?!")
        shown = [bare(w) for w in self.steady.split()]
        agreed = [bare(w) for w in steady.split()]
        # Fewer words agreed than last time, none of them different: only the newest
        # pass doubts the rest, and the two before it agreed on them. Keep them until two
        # passes agree on something else.
        if not (len(agreed) < len(shown) and shown[:len(agreed)] == agreed):
            self.steady = steady
        self.partial = heard

    def _add(self, raw):
        raw = words.apply(raw)  # the user's own words, before anything reads it
        if needs_model(raw):
            self._want_cleaner()
        if not raw:
            return
        with self.lock:
            # these words are a unit now: out of the words in progress, at once (the cleanup
            # thread shows units and steady together), so the rest of them keep their place
            n = len(raw.split())
            self.partial = " ".join(self.partial.split()[n:])
            self.steady = " ".join(self.steady.split()[n:])
            if self.units and (JOINS.search(raw) or (LIST_START.search(raw) and ANNOUNCES.search(self.units[-1].raw))):
                unit = self.units[-1]
                unit.raw = f"{unit.raw} {raw}"
                unit.version += 1
                unit.text = commands.apply(strip_fillers(unit.raw))
                unit.how = "pending"  # not typed before its new cleanup is back
            else:
                unit = Unit(raw)
                self.units.append(unit)
        self.cleanups.put(unit)

    def _want_cleaner(self):
        """A correction or a list was heard: the cleanup model starts loading if it isn't
        (only those need it; plain dictation never loads its 3.5 GB)."""
        want = getattr(self.models, "want_cleaner", None)
        if want:
            want()

    def _clean(self):
        while True:
            unit = self.cleanups.get()
            if unit is None:
                return
            with self.lock:
                raw, version = unit.raw, unit.version
            snippet = snippets.match(raw)
            if snippet is not None:
                text, how = snippet, "snippet"
            else:
                text, how = clean(raw, lambda: self.models.get_cleaner(until=self.ended))
                if how == "rules: no cleanup model" and settings.get("cleanup"):
                    how = "not loaded"
                text = words.apply(text)  # in case the cleanup respelled one
            with self.lock:
                if unit.version == version:  # not joined with a later one meanwhile
                    unit.text, unit.how = text, how
            if self.on_live:
                self.on_live(self)

    def live(self):
        """Everything said so far: the units (cleaned where that's back) and the words
        still in progress."""
        with self.lock:
            return join([u.text for u in self.units] + [self.partial])

    def said(self):
        """What's said so far as the field gets it: the units and the steady words (they
        only grow), not the in-progress guess that's still changing its mind."""
        with self.lock:
            return join([u.text for u in self.units] + [self.steady])

    def take_ready(self):
        """Finished, cleaned units that can be typed now, in order, as one string (with
        the space or line break before them). Never the last unit: a correction after a
        pause ("No, sorry, ...") still changes that one."""
        with self.lock:
            parts = []
            while self.typed < len(self.units) - 1 and self.units[self.typed].how != "pending":
                parts.append(self.units[self.typed].text)
                self.typed += 1
            text = self._lead(join(parts))
            self.typed_text += text
            return text

    def untyped(self):
        """What's said but not typed yet: shown in progress while talking, typed at the end."""
        with self.lock:
            return self._lead(join([u.text for u in self.units[self.typed:]] + [self.steady]))

    def _lead(self, text):
        """The space or line break text needs after what's already typed, or, for the first
        words, after what the field had before the cursor."""
        if text and self.typed_text:
            return sep(self.typed_text, text) + text
        return lead(self.before, text) + text

    def cancel(self):
        self.recording = False
        self.ended.set()
        self.loop.join()
        self.rec.stop()
        self.cleanups.put(None)

    # ── key up ──
    def finish(self):
        """Stop recording and finish every unit; returns a line for the log. What's left
        to type is untyped() then."""
        self.recording = False
        self.ended.set()
        self.loop.join()
        self.rec.stop()
        if not self.models.ready.wait(timeout=180):
            raise RuntimeError(f"models not ready: {self.models.error}")
        started = time.monotonic()
        self._pass(final=True)
        heard = time.monotonic()
        self.cleanups.put(None)
        self.cleaner.join()
        done = time.monotonic()
        hows = [u.how.split(":")[0] for u in self.units]
        summary = (f"{len(self.units)} units ({', '.join(hows)}), {self.passes} passes (slowest {1000 * self.slowest:.0f} ms); "
                   f"after key up: last words {1000 * (heard - started):.0f} ms, "
                   f"cleanup {1000 * (done - heard):.0f} ms")
        return summary


def bare(word):
    """A word without its punctuation or capitals: what it says, not how it's written."""
    return re.sub(r"[^\w']", "", word).lower()


def settle(shown, target):
    """What the field shows next, given what it shows now: target, except that a word already
    on screen stays as it is when target only writes it differently (punctuation, capitals),
    or just adds to its end ("setup" → "setup.sh"). Text in progress then only grows, and redraws from a
    word only when a different word was heard there. The final text goes in at commit."""
    old, new = re.findall(r"\s*\S+", shown), re.findall(r"\s*\S+", target)
    same = 0
    while same < min(len(old), len(new)) and bare(old[same]) == bare(new[same]):
        same += 1
    if same == len(old) - 1 and same < len(new) and bare(new[same]).startswith(bare(old[same])):
        same += 1  # the last word on screen only grew ("setup" → "setup.sh")
    kept = [n if n.startswith(o) else o for o, n in zip(old, new[:same])]
    return "".join(kept + new[same:])


OPENERS = "([{<“‘«/@#$"  # nothing goes between these and the word after them
# a dictation starting with these goes right after the text before it: ", and then ..."
CLOSERS = ".,;:!?)]}>”’»%"


def lead(before, text):
    """The space text needs to go after `before` (the field's text up to the cursor): " "
    after a word or a sentence, none at the start of the field or of a line, after a space
    or an opening bracket or quote, or when text itself starts with punctuation. None (it
    can't be seen): none; the dictation gets a space after it instead (trail)."""
    if not text or not before or before[-1].isspace() or text[0].isspace() or text[0] in CLOSERS:
        return ""
    last = before[-1]
    if last in OPENERS:
        return ""
    if last in "\"'`" and before.count(last) % 2:  # a straight quote that opens
        return ""
    return " "


def trail(before, text):
    """The space after a dictation where the text before the cursor can't be seen (VS Code
    and other Electron apps, terminals, pasting): the next one, or your own typing, then
    doesn't stick to it. Where it can be seen, the next dictation adds its own (lead)."""
    return " " if before is None and text.strip() and not text[-1].isspace() else ""


LIST_LINE = re.compile(r"(?m)^\s*(?:\d+[.)]|[-•*])\s")


def sep(out, part):
    """What goes between text and the part after it: nothing at a line break (a spoken "new
    line") or before punctuation (a spoken "comma"), a line break next to a list (it keeps
    its own lines), else a space."""
    if not out or not part or out[-1].isspace() or part[0].isspace() or part[0] in CLOSERS:
        return ""
    if LIST_LINE.search(part) or LIST_LINE.match(out.rsplit("\n", 1)[-1]):
        return "\n"
    return " "


def join(parts):
    out = ""
    for part in filter(None, parts):
        out += sep(out, part) + part
    return out
