"""Speech to text and cleanup models, loaded and dropped on their own, and the RAM they are held under."""
import gc
import threading
import time

from . import settings
from .device import tell_off
from .paths import CACHE

LOW, CRITICAL, RELOAD = 0.12, 0.06, 0.20  # shares of RAM available (MemAvailable)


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

    def loaded(self, timeout):
        """Whether speech to text is loaded, once a load under way is over: at most timeout
        seconds, and no longer than it takes to fail (error says why)."""
        with self.lock:
            loading = self.loading
        if loading:
            loading.join(timeout)
        return self.ready.is_set()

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
