"""Where the models run, and whether this machine is quick enough for cleanup.

Speech to text runs on the GPU when OpenVINO finds one, and on the CPU otherwise: OpenVINO
reaches only Intel GPUs, and of those only Gen12 and newer with the runtime Mars installs.
A 2-core i5-7Y54 hears a sentence in a third of the time it took to say, every word right,
so every machine gets speech to text.

Cleanup is decided by measuring it. The first time it loads on a device (or after OpenVINO
changes), the model reads a few tokens and writes a few (Cleaner.probe), and a typical
cleanup's time is worked out from that. Over LIMIT_S, cleanup stays off on that device and
its model isn't loaded there again. Verdicts are kept in VERDICTS, one per device name and
OpenVINO version, and only from a run on a machine not busy with something else (a setup
run's builds would make a borderline one look slow for good): a busy one counts for this
load only. The i5-7Y54 would take ~17 s; an Arc GPU well under one.
"""
import json
import os

from .paths import CACHE

VERDICTS = CACHE / "cleanup-verdicts.json"
LIMIT_S = 2.0
# Tokens of a typical cleanup after the fixed instructions: the dictation with its turn's
# markup read, and about as many written back
TYPICAL_READ, TYPICAL_WRITTEN = 30, 20


def pick(core):
    return "GPU" if any(d.startswith("GPU") for d in core.available_devices) else "CPU"


def _key(core, device):
    import openvino as ov
    return f"{device} {core.get_property(device, 'FULL_DEVICE_NAME')} {ov.__version__}"


def _kept():
    try:
        kept = json.loads(VERDICTS.read_text())
    except (OSError, ValueError):
        return {}
    return kept if isinstance(kept, dict) else {}


def measured(core, device):
    """Seconds a typical cleanup takes on this device, as kept; None if not measured yet."""
    return _kept().get(_key(core, device))


def keep(core, device, seconds):
    """Keep a measurement, unless the machine was busy while it ran."""
    if os.getloadavg()[0] > (os.cpu_count() or 1) / 2:
        return
    kept = _kept()
    kept[_key(core, device)] = round(seconds, 2)
    VERDICTS.parent.mkdir(parents=True, exist_ok=True)
    tmp = VERDICTS.with_suffix(".tmp")
    tmp.write_text(json.dumps(kept))
    os.replace(tmp, VERDICTS)


def cleanup_off(seconds):
    """Why cleanup stays off when a typical one takes `seconds`; None if that's quick enough."""
    if seconds <= LIMIT_S:
        return None
    return f"too slow on this machine: a correction would take about {seconds:.0f} s"
