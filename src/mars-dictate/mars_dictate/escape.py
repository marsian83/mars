"""The Esc grab: Esc cancels while a dictation is on, and is the app's again after."""
import queue
import subprocess
import threading

from . import insert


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

