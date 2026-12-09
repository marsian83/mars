"""Where things live. Models and the venv are per user, outside the repo (install.sh)."""
import os
from pathlib import Path

HOME = Path.home()
# Not ~/.local/share/mars: stow links that whole folder into the repo, and ~5 GB of models
# don't belong in the git tree
DATA =Path(os.environ.get("XDG_DATA_HOME") or HOME / ".local/share") / "mars-dictate"
MODELS = DATA / "models"
PARAKEET = MODELS / "parakeet-tdt-0.6b-v3"
QWEN = MODELS / "qwen3.5-4b-int4"
# Whether cleanup is quick enough on each device (device.py): its model is deleted on them
CLEANUP_VERDICTS = DATA / "cleanup-verdicts.json"
# Why cleanup is off, while it is: the Dictation window shows it (mars-core's dictate.setup)
CLEANUP_OFF = DATA / "cleanup-off"
# OpenVINO's compiled GPU kernels: the first load compiles for ~40 s, later ones read this
CACHE = Path(os.environ.get("XDG_CACHE_HOME") or HOME / ".cache") / "mars-dictate"
RUNTIME = Path(os.environ.get("XDG_RUNTIME_DIR") or "/tmp")
SOCKET = RUNTIME / "mars-dictate.sock"
CARET = RUNTIME / "mars-caret.sock"
