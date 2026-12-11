"""Where the models run, and whether this machine is quick enough for cleanup.

Speech to text runs on the GPU when OpenVINO finds one, and on the CPU otherwise: OpenVINO
reaches only Intel GPUs, and of those only Gen12 and newer with Intel's compute runtime, which
the Dictation window offers to install.
A 2-core i5-7Y54 hears a sentence in a third of the time it took to say, every word right,
so every machine gets speech to text.

Cleanup is decided by measuring it (Cleaner.probe): the model reads a few tokens and writes a
few, best of three, and a typical cleanup's time is worked out from that. Over LIMIT_S,
cleanup is off. A verdict is kept in VERDICTS, one per device, so the model isn't loaded to
be measured again, and with a kept "off" install.sh deletes its model (3 GB) and doesn't
download it again. A busy or slowed machine only looks slower than it is (an Arc GPU that
cleans up in 1 s measured 3 s under a build), so a wrong "off" is the one to avoid:
- Quick enough: on, and kept.
- Over LIMIT_S, twice that on battery (power saving can halve the speed) and twice again
  when other programs used more than BUSY of the processor while it was measured (a setup
  run's builds): off for this load.
- Kept off only past SURE_S, on mains power, with nothing else busy. Only the processor's
  load is seen: a game on the GPU isn't, and SURE_S is its margin.
- Anything else: on for this load, nothing kept, measured again at the next.
The i5-7Y54 takes ~17 s, an Arc GPU about one. `mars-dictate retest` forgets every verdict.
Why cleanup is off is left in CLEANUP_OFF for the Dictation window, which offers the retest.
"""
import json
import os
import tempfile
from pathlib import Path

from .paths import CLEANUP_OFF, CLEANUP_VERDICTS as VERDICTS

LIMIT_S = 2.0
SURE_S = 2 * LIMIT_S
BUSY = 0.25  # share of all the processor's time
# Tokens of a typical cleanup after the fixed instructions: the dictation with its turn's
# markup read, and about as many written back
TYPICAL_READ, TYPICAL_WRITTEN = 30, 20


def pick(core):
    return "GPU" if any(d.startswith("GPU") for d in core.available_devices) else "CPU"


def _key(core, device):
    return f"{device} {core.get_property(device, 'FULL_DEVICE_NAME')}"


def _kept():
    try:
        kept = json.loads(VERDICTS.read_text())
    except (OSError, ValueError):
        return {}
    return kept if isinstance(kept, dict) else {}


def measured(core, device):
    """Seconds a typical cleanup takes on this device, as kept; None if not kept."""
    seconds = _kept().get(_key(core, device))
    return seconds if isinstance(seconds, (int, float)) else None


def others_meter():
    """Start measuring how much of the processor other programs use; call the result for
    their share of it since (0-1). This process's own work isn't counted."""
    def now():
        with open("/proc/stat") as f:
            ticks = [int(v) for v in f.readline().split()[1:9]]
        idle = ticks[3] + ticks[4]  # idle and waiting on the disk
        own = os.times()
        return sum(ticks) - idle, sum(ticks), own.user + own.system

    hz = os.sysconf("SC_CLK_TCK")
    began = now()

    def share():
        busy, total, own = (b - a for a, b in zip(began, now()))
        return max(0.0, busy / hz - own) / (total / hz) if total else 0.0
    return share


def _on_battery():
    for supply in Path("/sys/class/power_supply").glob("*"):
        try:
            if (supply / "type").read_text().strip() != "Battery":
                continue
            # a mouse's or a phone's battery says nothing about this machine's power
            if (supply / "scope").exists() and (supply / "scope").read_text().strip() == "Device":
                continue
            if (supply / "status").read_text().strip() == "Discharging":
                return True
        except OSError:
            continue
    return False


def verdict(seconds, others):
    """(why cleanup is off, None if it's on; whether the measurement is sure enough to keep),
    from a measurement just made while other programs used `others` of the processor (the
    module's docstring)."""
    if seconds <= LIMIT_S:
        return None, True
    busy, battery = others > BUSY, _on_battery()
    if seconds > LIMIT_S * (2 if battery else 1) * (2 if busy else 1):
        return cleanup_off(seconds), seconds > SURE_S and not busy and not battery
    return None, False


def _write_whole(path, text):
    """Written beside it and renamed over it: a reader never sees half (the daemon and
    install.sh's prepare may both write, each its own file; mars-core reads CLEANUP_OFF)."""
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp = tempfile.mkstemp(dir=path.parent, prefix=f".{path.name}-")
    with os.fdopen(fd, "w") as f:
        f.write(text)
    os.replace(tmp, path)


def keep(core, device, seconds):
    kept = _kept()
    kept[_key(core, device)] = round(seconds, 2)
    _write_whole(VERDICTS, json.dumps(kept))


def tell_off(why):
    """Leave why cleanup is off for the Dictation window; None: it isn't."""
    if why is None:
        CLEANUP_OFF.unlink(missing_ok=True)
    else:
        _write_whole(CLEANUP_OFF, why)


def forget():
    VERDICTS.unlink(missing_ok=True)
    CLEANUP_OFF.unlink(missing_ok=True)


def cleanup_off(seconds):
    """Why cleanup stays off when a typical one takes `seconds`; None if that's quick enough."""
    if seconds <= LIMIT_S:
        return None
    return f"too slow on this machine (about {seconds:.0f} s a correction)"


def any_kept_off():
    """Whether a kept verdict says off on some device: without one, kept_off is false
    without OpenVINO loading."""
    return any(isinstance(s, (int, float)) and cleanup_off(s) for s in _kept().values())


def kept_off(core):
    """Whether a kept verdict says cleanup is off on the device this machine would use."""
    seconds = measured(core, pick(core))
    return seconds is not None and cleanup_off(seconds) is not None
