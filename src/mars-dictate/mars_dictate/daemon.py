"""The daemon: records while the key is held, works on it as it comes (session.py), and
types the result when the key comes up.

Messages arrive as datagrams on $XDG_RUNTIME_DIR/mars-dictate.sock: "start" (key down),
"stop" (key up), "toggle" (a press of a key that can't be held: hands-free on, or typed it),
"cancel" (Esc, bound only while a dictation is on: esc()), "again" (Ctrl + the key: the
last dictation that typed something, typed again where the user is now; kept in memory only),
"learn" (Ctrl+Alt + the key: the selected words are a fix to the last dictation, see learn()).
And for other programs, "hear ID PATH": the words in a recording and when each was said
or sung, answered to the sender (hear.py; mars-shell's lyrics sync with it). One at a
time, each after any dictation in progress, with the speech to text already loaded.

Hold the key and talk, or double-tap it for hands-free: it keeps listening after the key
comes up, until the next press (types it) or Esc (drops it).

While the user talks, finished sentences are typed into the focused field as they're done,
and the one in progress shows there as preedit (insert.py), when the field takes
input-method text. Otherwise everything is typed at key up.

After a dictation typed into a field, the field is looked at for LEARN_S: a word the user
swaps for one that sounds like it ("Judie" → "Judy") goes into their word list (words.py),
and is written their way from then on. The pill says so, with Undo (the plain OSD: a
notification).

What it does is the user's choice (settings.py, the Dictation window): typing while they
talk, hands-free, the cleanup model, learning, the pill, history (history.py), and how
soon speech to text leaves memory. Each is read as it's needed, so a change counts from
the next dictation.

Memory (measured: speech to text ~1.0–1.3 GB, cleanup 2.3 GB; the GPU uses system RAM):
- Speech to text loads when the daemon starts, and goes after the settings' unload_after
  minutes with no dictation and no hear request (lyrics sync). A key press brings it back (~3 s, while the user
  talks: recording starts at once).
- Cleanup loads once a correction or a list word is heard (session.py), while the user
  talks, and goes after CLEANUP_IDLE without a dictation (it reloads in ~2 s). Only those
  need it. A unit waits for a load under way only until key up: then whatever isn't
  cleaned goes in with the rules alone ("not loaded" in the log), and the load goes on
  for the next dictation. None starts below LOW.
- Nothing asks for memory back (a game just fills RAM and the kernel starts compressing
  idle memory into swap, ours included), so the daemon watches how much is free and gets
  out of the way early: cleanup goes below LOW, everything below CRITICAL. Speech to text
  comes back once there's room again (RELOAD).
"""
import gc
import json
import queue
import signal
import socket
import subprocess
import sys
import threading
import time

from . import history, indicator, insert, lower, settings, words
from .audio import Recorder, mic_muted
from .device import any_kept_off, tell_off
from .session import Session, lead, settle, trail
from .paths import CACHE, SOCKET

CLEANUP_IDLE = 3 * 60  # seconds without a dictation before the cleanup model goes
LOW, CRITICAL, RELOAD = 0.12, 0.06, 0.20  # shares of RAM available (MemAvailable)
TAP = 0.3  # a press shorter than this is a slip, not a dictation
DOUBLE_TAP = 0.4  # a press this soon after a tap starts hands-free
HEAR_WAIT = 60  # s a hear request waits for a dictation to end, or the model to load
HANDS_FREE_MIN = 0.5  # a press sooner than this after hands-free started doesn't end it (a bounce)
LEARN_S = 60  # how long after a dictation the user's fixes to it are learned
LOOK_S = 1  # how often the field is looked at meanwhile


def log(*parts):
    print(*parts, flush=True)


def available():
    """Share of RAM available, 0..1. MemTotal and MemAvailable are /proc/meminfo's first and
    third lines: no need to read the other fifty."""
    with open("/proc/meminfo") as f:
        total, _, avail = (int(f.readline().split()[1]) for _ in range(3))
    return avail / total


class Models:
    """Speech to text and cleanup, each loaded and dropped on its own."""

    def __init__(self):
        self.lock = threading.Lock()
        self.ready = threading.Event()  # speech to text
        self.cleaner_ready = threading.Event()
        self.asr = self.cleaner = None
        self.loading = self.cleaner_loading = None
        self.error = None
        self.cleanup_off = None  # why cleanup can't run on this machine (device.py)
        self.core = None
        self.device = None

    def _core(self):
        if self.core is None:
            import openvino as ov
            from .device import pick
            core = ov.Core()
            core.set_property({"CACHE_DIR": str(CACHE)})
            self.device = pick(core)
            self.core = core
            log(f"models run on the {self.device}")
        return self.core

    def ensure(self):
        """Start loading speech to text if it isn't loaded or loading. Doesn't wait."""
        with self.lock:
            if self.ready.is_set() or (self.loading and self.loading.is_alive()):
                return
            self.error = None
            self.loading = threading.Thread(target=self._load_asr, daemon=True)
            self.loading.start()

    def _load_asr(self):
        started = time.monotonic()
        try:
            from .asr import Transcriber
            core = self._core()
            asr = Transcriber(core, self.device)
            asr.warm()  # every window length a session uses: none waits for the GPU to prepare
        except Exception as e:  # missing models, no GPU runtime: say so, keep running
            self.error = str(e)
            log(f"loading speech to text failed: {e}")
            return
        self.asr = asr
        self.ready.set()
        log(f"speech to text ready in {time.monotonic() - started:.1f} s")

    def want_cleaner(self):
        """Start loading the cleanup model if it isn't loaded or loading (and the user wants
        it, and there's room: not below LOW). Doesn't wait."""
        if not settings.get("cleanup") or available() < LOW or self.cleanup_off:
            return
        with self.lock:
            if self.cleaner_ready.is_set() or (self.cleaner_loading and self.cleaner_loading.is_alive()):
                return
            self.cleaner_loading = threading.Thread(target=self._load_cleaner, daemon=True)
            self.cleaner_loading.start()

    def _load_cleaner(self):
        started = time.monotonic()
        try:
            from .cleanup import load_cleaner
            cleaner, off = load_cleaner(self._core(), self.device)
        except Exception as e:
            log(f"loading the cleanup model failed: {e}")
            return
        tell_off(off)
        if off:
            self.cleanup_off = off
            log(f"cleanup is off: {off}")
            return
        self.cleaner = cleaner
        self.cleaner_ready.set()
        log(f"cleanup ready in {time.monotonic() - started:.1f} s")

    def get_cleaner(self, until=None):
        """The cleanup model, or None (the rules alone): it's turned off, or not loaded.
        Not loaded, it starts loading for next time (want_cleaner), and a load under way is
        waited for only until `until` (an Event: key up) is set. Never waits without one."""
        if not settings.get("cleanup"):
            return None
        self.want_cleaner()
        while until is not None and not until.is_set() and not self.cleaner_ready.is_set():
            loading = self.cleaner_loading
            if not (loading and loading.is_alive()):
                break
            self.cleaner_ready.wait(0.05)
        return self.cleaner if self.cleaner_ready.is_set() else None

    def drop_cleaner(self, why):
        with self.lock:
            if not self.cleaner_ready.is_set():
                return
            self.cleaner_ready.clear()
            self.cleaner = None
        gc.collect()
        log(f"cleanup model dropped ({why})")

    def drop_asr(self, why):
        with self.lock:
            if not self.ready.is_set():
                return
            self.ready.clear()
            self.asr = None
        gc.collect()
        log(f"speech to text dropped ({why})")


class Daemon:
    def __init__(self, sock=None):
        self.sock = sock  # to answer hear requests on
        self.hearing = queue.Queue()
        self.models = Models()
        self.models.ensure()  # ready before the first key press
        self.dropped_for_memory = False
        self.session = None
        self.tapped = 0.0  # when the last tap (a press shorter than TAP) came up
        self.ending = False  # the press that ended hands-free: its release is no key up
        self.dictations = 0
        self.last = ""  # the last dictation that typed something: "again" types it
        self.working = 0  # sessions between key up and typed
        self.jobs = queue.Queue()
        self.last_used = time.monotonic()  # the last dictation
        self.last_heard = time.monotonic()  # the last dictation or hear request
        threading.Thread(target=self._work, daemon=True).start()
        threading.Thread(target=self._watch_memory, daemon=True).start()
        threading.Thread(target=self._hear, daemon=True).start()

    def handle(self, msg, sender=None):
        if msg.startswith("hear "):
            if sender:
                self.hearing.put((msg, sender))
        elif msg == "start":
            self.start()
        elif msg == "stop":
            self.stop()
        elif msg == "toggle":
            self.toggle()
        elif msg == "cancel":
            self.cancel()
        elif msg == "learn":
            threading.Thread(target=self.learn, daemon=True).start()
        elif msg == "again":
            threading.Thread(target=self.again, daemon=True).start()

    def start(self, hands_free=False):
        if self.session:
            if self.session.hands_free and self.session.rec.held() > HANDS_FREE_MIN:
                self.ending = True
                self._finish()
            return
        hands_free = hands_free or (time.monotonic() - self.tapped < DOUBLE_TAP and settings.get("hands_free"))
        self.tapped = 0.0
        self.models.ensure()
        session = Session(self.models, Recorder(on_level=indicator.level), on_live=self._live)
        session.into_field = settings.get("live") and insert.field_active()
        session.before = insert.before_cursor()  # for the space before the first words
        session.shown = ""  # the preedit in the field now
        session.handed = ""  # typed live but not taken by the field (focus moved): type at the end
        session.live_lock = threading.Lock()
        session.hands_free = hands_free
        self.dictations += 1
        self.session = session
        session.lowering = lower.Lowering(lambda: self.session is session).start()
        esc(True)
        # whether the mic is muted (wpctl, ~10 ms) is asked while it already records
        threading.Thread(target=self._check_mic, args=(session,), daemon=True).start()
        self._keep_showing(session)

    def toggle(self):
        """A press of a Copilot key whose firmware sends the press and the release at once
        (copilot-key.lua): with no key up to wait for, every dictation is hands-free, and the
        next press types it."""
        if not self.session:
            self.start(hands_free=True)
        elif self.session.rec.held() > HANDS_FREE_MIN:
            self._finish()

    def _check_mic(self, session):
        if mic_muted() and self.session is session:
            self.cancel()
            indicator.show("muted")

    def _live(self, session):
        """A unit finished or the words in progress changed (session threads)."""
        said = session.said()
        if said != getattr(session, "told", None):  # the pill shows them too
            session.told = said
            indicator.live(said)
        if not getattr(session, "into_field", False):  # set just after the session starts
            return
        with session.live_lock:
            if not session.recording:
                return  # key up: _work types the rest
            ready = session.take_ready()
            if ready:
                if not insert.commit(ready, session.before is None):
                    session.into_field = False  # focus left the field: the rest at key up
                    session.handed += ready
                    return
                session.shown = ""  # a commit clears the preedit
            rest = settle(session.shown, session.untyped())
            if rest != session.shown and insert.preedit(rest):
                session.shown = rest

    def _keep_showing(self, session):
        """Shows listening; the OSD stand-in leaves 1.5 s after its last message, so for
        it, repeats it."""
        if self.session is session:
            indicator.show("loading" if not self.models.ready.is_set() else
                           "hands-free" if session.hands_free else "listening")
        elif self.working:
            indicator.show("working")
        else:
            return
        if indicator.repeats() or not self.models.ready.is_set():  # (loading -> listening)
            threading.Timer(1.0 if indicator.repeats() else 0.2, self._keep_showing, (session,)).start()

    def stop(self):
        """Key up."""
        session = self.session
        if self.ending:
            self.ending = False  # the press that ended hands-free coming up
            return
        if not session or session.hands_free:
            return  # hands-free: listening goes on
        if session.rec.held() < TAP:
            self.session = None
            session.lowering.restore()
            session.cancel()
            esc(False)
            self.tapped = time.monotonic()  # one more press soon: hands-free
            indicator.hide()
            return
        self._finish()

    def _finish(self):
        """The dictation's over: type it."""
        session, self.session = self.session, None
        session.lowering.restore()
        esc(False)
        self.working += 1
        indicator.show("working")
        self.jobs.put(session)

    def cancel(self):
        session, self.session = self.session, None
        if session:
            session.lowering.restore()
            esc(False)
            session.cancel()
            if session.into_field and session.shown:
                insert.preedit("")
        indicator.hide()

    def _work(self):
        while True:
            try:
                session = self.jobs.get(timeout=30)
            except queue.Empty:
                now = time.monotonic()
                if not self.busy() and self.hearing.empty():
                    if not settings.get("cleanup"):
                        self.models.drop_cleaner("turned off")
                    elif now - self.last_used > CLEANUP_IDLE:
                        self.models.drop_cleaner("not used for a while")
                    idle = settings.get("unload_after") * 60
                    if idle > 0 and now - max(self.last_used, self.last_heard) > idle:
                        self.models.drop_asr("not used for a while")
                continue
            stopped = time.monotonic()
            try:
                summary = session.finish()
                with session.live_lock:
                    rest = session.untyped()
                    rest += trail(session.before, session.typed_text + session.handed + rest)
                    if session.into_field and insert.commit(rest, session.before is None):
                        via = "the field, live" if session.typed else "the field"
                        typed = session.typed_text + rest
                        self.last = typed.strip() or self.last
                        self._keep(typed)
                        if settings.get("learn"):
                            threading.Thread(target=self._learn, args=(typed, self.dictations), daemon=True).start()
                    else:
                        text = session.handed + rest
                        via = insert.type_text(text, session.before is None) if text.strip() else "nothing heard"
                        if text.strip() and via:
                            self.last = text.strip()
                            self._keep(text)
            except Exception as e:
                log(f"dictation failed: {e}")
                text, via, summary = "", None, ""
            self.working -= 1
            if not via:
                indicator.show("failed")
            elif via == "nothing heard":
                indicator.hide()
            else:
                indicator.done()
            self.last_used = time.monotonic()
            # Timings only: what was said stays out of the journal.
            log(f"{session.rec.held():.1f} s held: {summary}; typed via {via} "
                f"{1000 * (time.monotonic() - stopped):.0f} ms after key up")


    @staticmethod
    def _keep(text):
        """Into the history (history.py), with the window it went to; off the typing path."""
        def keep():
            try:
                history.add(text, insert.focused_class())
            except OSError as e:
                log(f"history: {e}")
        threading.Thread(target=keep, daemon=True).start()

    def _hear(self):
        """hear requests, one at a time (handle())."""
        from .hear import hear_file
        while True:
            msg, sender = self.hearing.get()
            _, rid, path = (msg.split(" ", 2) + ["", ""])[:3]
            answer = {"id": rid}
            waited = time.monotonic()
            while self.busy() and time.monotonic() - waited < HEAR_WAIT:
                time.sleep(0.2)  # dictation first
            if self.dropped_for_memory:
                answer["error"] = "unavailable: speech to text was dropped for memory"
            else:
                self.models.ensure()
                if not self.models.ready.wait(HEAR_WAIT) or self.models.asr is None:
                    answer["error"] = f"unavailable: {self.models.error or 'not loaded'}"
                else:
                    try:
                        answer["words"] = hear_file(self.models.asr, path)
                    except (OSError, ValueError) as e:
                        answer["error"] = str(e)
            self.last_heard = time.monotonic()
            try:
                self.sock.sendto(json.dumps(answer).encode(), sender)
            except OSError as e:
                log(f"hear: couldn't answer: {e}")

    def again(self):
        """Types the last dictation again, where the user is now."""
        if self.session:
            return
        if not self.last:
            indicator.show("nothing-yet")
            return
        before = insert.before_cursor()
        via = insert.type_text(lead(before, self.last) + self.last + trail(before, self.last), before is None)
        log(f"last dictation typed again via {via}")
        if not via:
            indicator.show("failed")

    def learn(self):
        """The user fixed a word in the last dictation, selected the fix and pressed Ctrl+Alt
        + the key: learn it. For apps that don't let the fix be seen (_learn): VS Code and
        other Electron apps. The selection is read as the primary selection, which any
        selected text is, without touching the clipboard."""
        r = subprocess.run(["wl-paste", "--primary", "--no-newline"], capture_output=True, text=True,
                           timeout=2, env=insert.ENV)
        found = words.fix_for(self.last, r.stdout) if self.last and r.returncode == 0 else None
        if not found:
            log("nothing to learn from the selection")
            subprocess.Popen(["notify-send", "-a", "Dictation", "-i", "audio-input-microphone",
                              "Nothing to learn", "Select the word you fixed in your last dictation, "
                              "then press Ctrl+Alt+Copilot"], env=insert.ENV)
            return
        words.learn([found])
        log("learned a word")
        self._tell_learned(*found)

    def _learn(self, typed, which):
        """Watches the field for LEARN_S after dictation `which` (or until the next one) and
        learns the fixes the user made to it, as the field last showed them."""
        found = None
        end = time.monotonic() + LEARN_S
        while time.monotonic() < end and self.dictations == which and not self.session:
            time.sleep(LOOK_S)
            now = insert.around()
            if now is not None:
                result = words.fixes(typed, now)
                if result is not None:  # the dictation is in this text: what it reads now
                    found = result
        for heard, meant in words.learn(found):
            log("learned a word")  # not which: what was said stays out of the journal
            threading.Thread(target=self._tell_learned, args=(heard, meant), daemon=True).start()

    @staticmethod
    def _tell_learned(heard, meant):
        """The pill says so, and its Undo forgets it (mars-shell edits words.tsv); the plain
        OSD can't take a click, so a notification does."""
        if indicator.learned(heard, meant):
            return
        r = subprocess.run(["notify-send", "-a", "Dictation", "-i", "audio-input-microphone",
                            "--action=undo=Undo", "--wait", "Learned a word",
                            f"“{heard}” is written “{meant}” from now on"],
                           capture_output=True, text=True, env=insert.ENV)
        if r.stdout.strip() == "undo":
            words.forget(heard)
            log("unlearned a word")

    def busy(self):
        return bool(self.session or self.working)

    def _watch_memory(self):
        while True:
            time.sleep(2)
            self.check_memory(available())

    def check_memory(self, free):
        """free: share of RAM available. Never drops a model mid-dictation."""
        if self.busy():
            return
        if free < CRITICAL and self.models.ready.is_set():
            self.models.drop_cleaner(f"{free:.0%} of RAM free")
            self.models.drop_asr(f"{free:.0%} of RAM free")
            self.dropped_for_memory = True
        elif free < LOW and self.models.cleaner_ready.is_set():
            self.models.drop_cleaner(f"{free:.0%} of RAM free")
        elif free > RELOAD and self.dropped_for_memory and not self.models.ready.is_set():
            self.dropped_for_memory = False
            log(f"{free:.0%} of RAM free again: loading speech to text")
            self.models.ensure()


_esc_calls = queue.Queue()


_ESC_ON = ('mars_dictate_esc = mars_copilot_key == nil and "SUPER + SHIFT + Escape" or mars_copilot_key.escape'
           ' hl.bind("Escape", hl.dsp.exec_cmd("mars-dictate cancel"), { description = "Cancel dictation" })'
           ' if mars_dictate_esc then hl.bind(mars_dictate_esc, hl.dsp.exec_cmd("mars-dictate cancel")) end')
_ESC_OFF = ('hl.unbind("Escape")'
            ' if mars_dictate_esc then hl.unbind(mars_dictate_esc) end mars_dictate_esc = nil')


def esc(on):
    """Esc cancels while a dictation is on, and is the app's again after. Done by one thread,
    in order (a tap binds and unbinds within ms), so the key press isn't held up by hyprctl.
    While the Copilot key is held the firmware holds its modifiers too (Super+Shift), so Esc
    arrives as Super+Shift+Esc then: that chord is bound as well, as copilot-key.lua names it
    (mars_copilot_key.escape), and kept in Hyprland's mars_dictate_esc for the unbind. No other
    Esc chord (Super+Esc and the like keep their own binds)."""
    _esc_calls.put(_ESC_ON if on else _ESC_OFF)


def _esc_worker():
    while True:
        subprocess.run(["hyprctl", "eval", _esc_calls.get()], stdout=subprocess.DEVNULL,
                       stderr=subprocess.DEVNULL, env=insert.ENV)


threading.Thread(target=_esc_worker, daemon=True).start()


def esc_left_bound():
    """Whether a daemon before this one died with Esc bound (it's never bound otherwise)."""
    try:
        import json
        out = subprocess.run(["hyprctl", "binds", "-j"], capture_output=True, text=True, timeout=2, env=insert.ENV)
        return any(b.get("key") == "Escape" and b.get("description") == "Cancel dictation" for b in json.loads(out.stdout))
    except (OSError, ValueError, subprocess.TimeoutExpired):
        return False


def bind():
    """The socket, or None if another daemon already has it."""
    sock = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)
    try:
        sock.bind(str(SOCKET))
        return sock
    except OSError:
        probe = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)
        try:
            probe.connect(str(SOCKET))
            return None  # someone's listening
        except OSError:
            SOCKET.unlink(missing_ok=True)  # left behind by one that died
            sock.bind(str(SOCKET))
            return sock


def run():
    sock = bind()
    if sock is None:
        log("already running")
        return 0

    def leave(*_):
        SOCKET.unlink(missing_ok=True)
        lower.shutdown()  # stopped mid-dictation: other sound back up
        sys.exit(0)

    signal.signal(signal.SIGTERM, leave)
    signal.signal(signal.SIGINT, leave)
    if not any_kept_off():  # a reason no kept verdict holds is found again at the next load
        tell_off(None)
    if esc_left_bound():
        esc(False)
    threading.Thread(target=lower.recover, daemon=True).start()
    settings.ensure()
    history.prune()
    daemon = Daemon(sock)
    log(f"listening on {SOCKET}")
    while True:
        data, sender = sock.recvfrom(4096)
        daemon.handle(data.decode(errors="replace").strip(), sender)
