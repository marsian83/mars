"""Other sound, lowered while you dictate, when it plays out loud: the mic hears speakers,
and a podcast or a song's words would be written down as if you said them. Headphones
don't need it.

Out loud or not is endpoints.py's call, the same one the Sound panel's icons make, so the
two agree: the laptop's speaker and HDMI are out loud, its headphone jack isn't, and a
Bluetooth device goes by the kind it says it is (one that doesn't say counts as out loud: lowering costs little).

The setting "lower": "speakers" (the default), "always" or "never". Each app playing goes
to LOWER_TO of its own level, never the output's (no volume OSD on every dictation), after
the key has been held DELAY_S (a tap never dips), and comes back when the key goes up.
An app whose level the user changed meanwhile keeps theirs.

Apps make new streams as they go (Zen: one per song), so while the key is held a watcher
(pw-mon, silent until something is added) lowers the ones that start playing too.

WirePlumber remembers each app's level (by application.id, else its name: formKey in its
node/state-stream.lua) and gives it to the app's next stream. So when an app's stream ends
while lowered, it remembers the lowered level: noted in `remembered`, and its next stream,
whenever it comes, starts lowered: in a dictation it's taken as already lowered, after one
it's put back to the app's level. All of it is in STATE, so a daemon that died with sound
lowered puts it back when it starts again (recover), and outlives a reboot as
WirePlumber's memory does.
"""
import json
import subprocess
import threading
import time

from . import endpoints, settings
from .paths import DATA

LOWER_TO = 0.4  # of each app's level, on wpctl's cubic scale: about -24 dB
DELAY_S = 0.3   # held this long before anything is lowered (a shorter press is a tap)
DOWN_S, UP_S, STEPS = 0.12, 0.4, 5  # the fades
CHANGED = 0.02  # an app's level this far from where we put it: the user changed it
# After pw-mon ends by itself (PipeWire restarts), before it's started again: twice as long
# each time, up to AGAIN_MOST_S, until one has stayed up STAYED_S
AGAIN_S, AGAIN_MOST_S, STAYED_S = 2, 60, 10
SETTLE_S = 0.15  # after something's added, for the rest of it (a stream, then its links)
STATE = DATA / "lowered.json"
ENV = None  # set from insert.ENV on first use (no LD_PRELOAD in children)


def _env():
    global ENV
    if ENV is None:
        from .insert import ENV as env
        ENV = env
    return ENV


def _run(*argv):
    try:
        return subprocess.run(argv, capture_output=True, text=True, timeout=2, env=_env())
    except (OSError, subprocess.TimeoutExpired):
        return None


def get_volume(node):
    """(volume, muted) on wpctl's scale, or None (gone)."""
    r = _run("wpctl", "get-volume", str(node))
    if not r or r.returncode != 0 or not r.stdout.startswith("Volume:"):
        return None
    parts = r.stdout.split()
    try:
        return float(parts[1]), "[MUTED]" in parts
    except (IndexError, ValueError):
        return None


def set_volume(node, volume):
    _run("wpctl", "set-volume", str(node), f"{max(0.0, volume):.4f}")


def near(a, b):
    return abs(a - b) <= CHANGED


def app_of(p):
    """What WirePlumber remembers a stream's level by (its formKey)."""
    if p.get("media.role") == "Notification":
        return "media.role:Notification"
    for key in ("application.id", "application.name", "media.name", "node.name"):
        if p.get(key):
            return f"{key}:{p[key]}"
    return None


def streams(mode):
    """[(node id, object.serial, app, whether to lower it for mode)]: every app's stream,
    the last True when it plays into an output that mode lowers for."""
    r = _run("pw-dump")
    if not r or r.returncode != 0:
        return []
    try:
        objects = json.loads(r.stdout)
    except ValueError:
        return []
    by_id = {o.get("id"): o for o in objects}
    props = lambda o: ((o or {}).get("info") or {}).get("props") or {}
    into = {}  # stream -> the nodes it plays into
    for o in objects:
        if o.get("type") == "PipeWire:Interface:Link":
            info = o.get("info") or {}
            into.setdefault(info.get("output-node-id"), set()).add(info.get("input-node-id"))
    loud = {}

    def out_loud(sink_id):
        if sink_id not in loud:
            p = props(by_id.get(sink_id))
            device = by_id.get(int(p.get("device.id", -1))) if str(p.get("device.id", "")).isdigit() else None
            dp = props(device)
            routes = (((device or {}).get("info") or {}).get("params") or {}).get("Route") or []
            loud[sink_id] = endpoints.is_out_loud(p, dp, endpoints.route_for(p, routes))
        return loud[sink_id]

    out = []
    for o in objects:
        p = props(o)
        if p.get("media.class") != endpoints.STREAM:
            continue  # not an app's sound
        sinks = [s for s in into.get(o["id"], ()) if props(by_id.get(s)).get("media.class") == endpoints.SINK]
        lower = bool(sinks) and mode in ("speakers", "always") and (mode == "always" or any(map(out_loud, sinks)))
        out.append((o["id"], p.get("object.serial"), app_of(p), lower))
    return out


def _fade(changes, seconds):
    """changes: {node: (from, to)}, all moved together."""
    for step in range(1, STEPS + 1):
        for node, (a, b) in changes.items():
            set_volume(node, a + (b - a) * step / STEPS)
        if step < STEPS:
            time.sleep(seconds / STEPS)


# ── what's lowered (one at a time: a dictation's Lowering is `active` while it lowers) ──

_lock = threading.RLock()
_active = None    # the Lowering lowering now, or None
_lowered = {}     # serial -> [node, app, original, ours]: streams at our level
_remembered = {}  # app -> [original, ours]: apps WirePlumber may remember at ours
_watcher = None   # pw-mon, while there's something to watch for
_leaving = False  # the daemon's exiting: no new pw-mon


def _save():
    try:
        if _lowered or _remembered:
            STATE.parent.mkdir(parents=True, exist_ok=True)
            STATE.write_text(json.dumps({"lowered": _lowered, "remembered": _remembered}))
        else:
            STATE.unlink(missing_ok=True)
    except OSError:
        pass


def _scan():
    """Each stream not yet seen to: lower it (in a dictation, playing out loud), or put an
    app WirePlumber started at our level back (after one)."""
    with _lock:
        down, up = {}, {}
        mode = settings.get("lower") if _active else None
        for node, serial, app, lower in streams(mode):
            if str(serial) in _lowered:
                continue
            got = None
            if app in _remembered or (_active and lower):
                got = get_volume(node)
            if not got:
                continue
            original, ours = _remembered.get(app, (None, None))
            if ours is not None and near(got[0], ours):  # WirePlumber started it at ours
                if _active and lower:
                    _lowered[str(serial)] = [node, app, original, got[0]]
                else:
                    up[node] = (got[0], original)
                    del _remembered[app]
                continue
            if not _active:
                _remembered.pop(app, None)  # it started at some other level: not ours to fix
            elif lower and not got[1] and got[0] > 0:
                ours = got[0] * LOWER_TO
                _lowered[str(serial)] = [node, app, got[0], ours]
                _remembered[app] = [got[0], ours]
                down[node] = (got[0], ours)
        _save()  # before the change: a crash mid-fade still puts it back
        _fade(down, DOWN_S)
        _fade(up, UP_S)
        _watch()


def _watch(again=AGAIN_S):
    """pw-mon runs while a dictation lowers or an app is remembered at our level; each
    time something's added, a scan."""
    global _watcher
    wanted = not _leaving and (_active is not None or bool(_remembered))
    if wanted and (_watcher is None or _watcher.poll() is not None):
        try:
            _watcher = subprocess.Popen(["pw-mon", "-N"], stdout=subprocess.PIPE,
                                        stderr=subprocess.DEVNULL, env=_env(), text=True)
        except OSError:
            return
        threading.Thread(target=_follow, args=(_watcher, again), daemon=True).start()
    elif not wanted and _watcher is not None:
        _watcher.terminate()
        _watcher = None


def _follow(proc, again):
    started = time.monotonic()
    added = threading.Event()

    def read():
        # Only a node (a stream) or a link (where it plays) is news. Not a client: each scan's
        # own pw-dump and wpctl connect as one, so waking on clients made every scan start the
        # next, a pw-dump every 0.6 s for as long as an app stayed remembered (~3% of a core).
        fresh = False
        for line in proc.stdout:
            if line.startswith("added:"):
                fresh = True
            elif fresh and line.lstrip().startswith("type:"):
                fresh = False
                if "Interface:Node" in line or "Interface:Link" in line:
                    added.set()
        proc.stdout.close()
        added.set()  # ended

    threading.Thread(target=read, daemon=True).start()
    while proc.poll() is None:
        if not added.wait(1):  # (the timeout only notices pw-mon has gone)
            continue
        time.sleep(SETTLE_S)  # pw-mon's first burst, or a stream and then its links
        added.clear()
        if proc.poll() is None and proc is _watcher:
            _scan()
    if time.monotonic() - started >= STAYED_S:
        again = AGAIN_S
    time.sleep(again)
    with _lock:
        if proc is _watcher:  # not stopped by _watch, nor started again by it meanwhile
            _watch(min(again * 2, AGAIN_MOST_S))


def _restore():
    """Every stream lowered back to its level, unless gone (its app stays remembered) or
    the user set one themselves."""
    up = {}
    for node, app, original, ours in _lowered.values():
        got = get_volume(node)
        if got:  # back at original, or the user's level: WirePlumber remembers that now
            _remembered.pop(app, None)
            if near(got[0], ours):
                up[node] = (got[0], original)
    _lowered.clear()
    _fade(up, UP_S)
    _save()
    _watch()


class Lowering:
    """One dictation's: start() when the key goes down, restore() when it's over."""

    def __init__(self, still_on):
        self.still_on = still_on  # whether the dictation is still going
        self.done = False

    def start(self):
        threading.Thread(target=self._lower, daemon=True).start()
        return self

    def _lower(self):
        global _active
        time.sleep(DELAY_S)
        with _lock:
            if self.done or not self.still_on() or settings.get("lower") not in ("speakers", "always"):
                return
            _active = self  # a dictation before this one still lowering hands its streams on
            _watch()  # first: a stream added during the scan is seen too
            _scan()

    def restore(self):
        self.done = True
        threading.Thread(target=self._restore, daemon=True).start()

    def _restore(self):
        global _active
        with _lock:
            if _active is self:
                _active = None
                _restore()


def recover():
    """At daemon start: what a daemon before this one left lowered or remembered. Only
    streams still there, with the same serial and app (ids and serials are reused)."""
    try:
        state = json.loads(STATE.read_text())
        lowered, remembered = dict(state["lowered"]), dict(state["remembered"])
    except (OSError, ValueError, KeyError, TypeError):
        return
    now = {str(serial): (node, app) for node, serial, app, _ in streams(None)}
    with _lock:
        _remembered.update(remembered)
        for serial, entry in lowered.items():
            if now.get(serial) == (entry[0], entry[1]):
                _lowered[serial] = entry
        _restore()
        _scan()  # an app's stream that started at our level since


def shutdown():
    """The daemon's leaving: sound back up, and pw-mon goes too (STATE keeps the rest)."""
    global _active, _leaving
    with _lock:
        _active, _leaving = None, True
        _restore()  # and its _watch() stops pw-mon
