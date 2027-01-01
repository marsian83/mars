"""The personal word list: what the recognizer keeps getting wrong for this user, and what
they meant ("Judie" → "Judy", "G V" → "GB").

It's learned from the fixes the user makes right after a dictation: mars-caret can read the
text around the cursor, so the field's text is compared with what was typed, and a word
swapped for one that sounds like it is learned (learn()). It can also be added by hand:
`mars-dictate words add "Judie" "Judy"`.

Kept in ~/.local/share/mars-dictate/words.tsv, one "heard<TAB>meant" per line: plain text,
editable by hand (or in the Dictation window), per person (not in the repo), and read
again when it changes. Applied to everything the recognizer
hears (apply()), before cleanup, so the cleanup and its check see the right word already.

Not every fix is a word to learn. A fix is learned only when:
- it's short (up to 3 words each side) and there are only a few in the dictation (more is
  a rewrite, not a fix);
- it sounds like what was heard (a changed mind, "Tuesday" → "Friday", doesn't);
- it isn't a number or a negation (those are what was said, decided differently);
- one side isn't all everyday words. "there" → "their" or "Tuesday" → "Wednesday" depend on
  the sentence, and would be wrong everywhere else. "Everyday" means one whole token in the
  recognizer's own vocabulary: frequent words are, names and jargon aren't.
"""
import difflib
import re
import threading

from .paths import DATA, PARAKEET

FILE = DATA / "words.tsv"
MAX_WORDS = 3  # per side of one fix
MAX_FIXES = 3  # in one dictation; more is a rewrite
SOUNDS_LIKE = 0.5  # sound() similarity a fix needs
NEVER = {"no", "not", "never", "don't", "dont", "can't", "cant", "won't", "isn't", "didn't",
         "doesn't", "yes", "always"}

_lock = threading.Lock()
_entries = None  # [(heard, meant)], heard lowercase
_mtime = None  # the file's, when _entries was read: a change (the Dictation window, a hand edit) reads it again
_pattern = None
_common = None


def _mtime_now():
    try:
        return FILE.stat().st_mtime_ns
    except OSError:
        return None


def _stale():
    return _entries is None or _mtime_now() != _mtime


def _load():
    global _entries, _pattern, _mtime
    _mtime = _mtime_now()
    entries = {}
    try:
        for line in FILE.read_text(encoding="utf-8").splitlines():
            heard, _, meant = line.partition("\t")
            if heard.strip() and meant.strip() and not line.startswith("#"):
                entries[heard.strip().lower()] = meant.strip()
    except OSError:
        pass
    _entries = sorted(entries.items(), key=lambda e: -len(e[0]))  # longest first
    _pattern = re.compile(
        "|".join(rf"(?<![\w'-]){_loose(h)}(?![\w'-])" for h, _ in _entries), re.I) if _entries else None


def _loose(heard):
    """A pattern for heard that lets the recognizer vary the punctuation and spacing between
    its words ("G V", "G. V.", "G-V")."""
    parts = [re.escape(w) for w in re.findall(r"[\w']+", heard)]
    if not parts:
        return re.escape(heard)
    tail = ""
    if len(parts[-1]) == 1:  # a spelled letter's full stop ("G. V. of"), not a sentence's
        tail = r"(?:\.(?=\s+(?-i:[a-z])))?"
    return r"[\s.,-]*".join(parts) + tail


def entries():
    with _lock:
        if _stale():
            _load()
        return list(_entries)


def steering():
    """The words the recognizer leans toward (asr.Steer), sorted: what the user meant, but
    only names, acronyms and the like ("Judy", "GB", "setup.sh": a capital, a digit or a
    symbol). A plain word ("hard coding") would pull other words its way; the list still
    fixes those after."""
    out = set()
    for _, meant in entries():
        for word in meant.split():
            word = word.strip(".,?!;:")
            if any(c.isupper() or c.isdigit() for c in word) or re.search(r"\w[.\-_]\w", word):
                out.add(word)
    return sorted(out)


def apply(text):
    """Text with the user's words put in."""
    with _lock:
        if _stale():
            _load()
        pattern, table = _pattern, dict(_entries)
    if not pattern or not text:
        return text

    def put(m):
        said = re.sub(r"[^\w']+", " ", m.group(0)).strip().lower()
        meant = table.get(said) or next((v for k, v in table.items() if _same(k, said)), m.group(0))
        return meant

    return pattern.sub(put, text)


def _same(a, b):
    return re.findall(r"[\w']+", a) == re.findall(r"[\w']+", b)


def _save(table):
    global _entries
    FILE.parent.mkdir(parents=True, exist_ok=True)
    lines = ["# mars-dictate: what's heard <TAB> what's meant. Learned from your fixes, or",
             "# added with `mars-dictate words add HEARD MEANT`. Edit freely."]
    lines += [f"{h}\t{m}" for h, m in sorted(table.items())]
    tmp = FILE.with_suffix(".tmp")
    tmp.write_text("\n".join(lines) + "\n", encoding="utf-8")
    tmp.replace(FILE)
    _entries = None  # reloaded on next use


def _as_kept(heard):
    return " ".join(heard.lstrip("# \t").split()).lower()


def add(heard, meant):
    """Writes meant for heard from now on. False if there is nothing to hear: a line of the file
    that starts with # is a comment, so heard goes in without it."""
    key, meant = _as_kept(heard), " ".join(meant.split())
    if not key or not meant:
        return False
    with _lock:
        if _stale():
            _load()
        _save({**dict(_entries), key: meant})
        return True


def forget(heard):
    """Removes heard (or every entry meaning it). True if anything went."""
    with _lock:
        if _stale():
            _load()
        key = _as_kept(heard)
        table = {h: m for h, m in _entries if h != key and m.lower() != heard.strip().lower()}
        if len(table) == len(_entries):
            return False
        _save(table)
        return True


# ── learning from a fix ──

def _common_words():
    global _common
    if _common is None:
        _common = set()
        try:
            for line in open(PARAKEET / "vocab.txt", encoding="utf-8"):
                token = line.rsplit(" ", 1)[0]
                if token.startswith("▁") and token[1:].isalpha() and token[1:].islower():
                    _common.add(token[1:])
        except OSError:
            pass
    return _common


def _everyday(words):
    """All of them frequent words, written plainly (capitals at the start aside: "There" is
    as everyday as "there", "GB" or "iPhone" isn't)."""
    common = _common_words()
    for w in words:
        w = w.strip(".,?!;:")
        if (len(w) > 1 and w.isupper()) or not w[1:].islower() and len(w) > 1 or w.lower() not in common:
            return False
    return True


def sound(text):
    """A rough key for how text sounds: letters only, vowels and h/w/y dropped after the
    first letter, a few letters that sound alike merged."""
    s = re.sub(r"[^a-z]", "", text.lower())
    if not s:
        return ""
    for a, b in (("ph", "f"), ("ck", "k"), ("c", "k"), ("q", "k"), ("x", "ks"), ("z", "s"), ("v", "b")):
        s = s.replace(a, b)
    s = s[0] + re.sub(r"[aeiouhwy]", "", s[1:])
    return re.sub(r"(.)\1+", r"\1", s)


def _bare(word):
    return re.sub(r"[^\w']", "", word).lower()


def fixes(typed, now):
    """[(heard, meant)]: the words the user swapped in what was typed, as it reads in the
    field now (now: the text around the cursor, which may hold more than the dictation).
    None when the dictation isn't there (any more), or was rewritten rather than fixed."""
    a = typed.split()
    b = now.split()
    if not a or not b:
        return None
    m = difflib.SequenceMatcher(None, [_bare(w) for w in a], [_bare(w) for w in b], autojunk=False)
    blocks = [blk for blk in m.get_matching_blocks() if blk.size]
    if not blocks or sum(blk.size for blk in blocks) < 0.6 * len(a):
        return None  # gone, or rewritten
    # the stretch of the field that is the dictation: matched words, plus as many words
    # before and after them as the dictation has unmatched there
    first, last = blocks[0], blocks[-1]
    start = max(0, first.b - first.a)
    end = min(len(b), last.b + last.size + (len(a) - last.a - last.size))
    region = b[start:end]
    m = difflib.SequenceMatcher(None, [_bare(w) for w in a], [_bare(w) for w in region], autojunk=False)
    out = []
    for op, i1, i2, j1, j2 in m.get_opcodes():
        if op == "equal":
            continue
        if op != "replace":
            continue  # words added or removed: an edit, not a misheard word
        heard, meant = a[i1:i2], region[j1:j2]
        out.append((heard, meant))
    if len(out) > MAX_FIXES:
        return None
    return [(" ".join(h), " ".join(m)) for h, m in out if _learnable(h, m)]


def _learnable(heard, meant):
    if len(heard) > MAX_WORDS or len(meant) > MAX_WORDS:
        return False
    words = [_bare(w) for w in heard + meant]
    if any(w in NEVER or any(c.isdigit() for c in w) for w in words):
        return False
    h, m = " ".join(heard).strip(".,?!;:"), " ".join(meant).strip(".,?!;:")
    if _bare(h) == _bare(m) or not m:
        return False  # only punctuation or capitals: how it's written, not a misheard word
    if _everyday(heard) and _everyday(meant):
        return False
    a, b = sound(h), sound(m)
    return bool(a and b) and difflib.SequenceMatcher(None, a, b).ratio() >= SOUNDS_LIKE


def fix_for(typed, selected):
    """(heard, meant): the words in typed that the user's selected words fix, found by how
    they sound (the user fixed a word, selected the fix and asked to learn it). None if no
    words in typed sound like it, or it's already written that way."""
    meant = selected.strip().strip(".,?!;:")
    n = len(meant.split())
    if not meant or n > MAX_WORDS or "\n" in meant:
        return None
    a = typed.split()
    best, score = None, SOUNDS_LIKE
    for size in range(1, MAX_WORDS + 1):
        for i in range(len(a) - size + 1):
            heard = " ".join(a[i:i + size]).strip(".,?!;:\"'()")
            if _bare(heard) == _bare(meant):
                return None  # it's in there as it is: nothing to fix
            a_sound, b_sound = sound(heard), sound(meant)
            ratio = difflib.SequenceMatcher(None, a_sound, b_sound).ratio()
            spelling = difflib.SequenceMatcher(None, heard.lower(), meant.lower()).ratio()
            if a_sound != b_sound and spelling < 0.3:
                continue  # short sound keys match too easily ("V" and "banana")
            ratio += 0.01 * spelling  # a closer spelling breaks ties between sound-alike spans
            if ratio > score:
                best, score = (heard, meant), ratio
    return best


def learn(found):
    """Learns fixes (from fixes()); returns them."""
    learned = [(h.strip(".,?!;:"), m.strip(".,?!;:")) for h, m in found or []]
    for heard, meant in learned:
        add(heard, meant)
    return learned
