import os
import shutil
import subprocess
import tempfile
from pathlib import Path


HERE = Path(__file__).resolve().parent
BUILD = Path(os.environ["MARS_UI_BUILD_DIR"])
CORE = Path(os.environ["CARGO_TARGET_DIR"]) / "debug/mars-core"
TIMEOUT = 30


def check(root):
    qml = root / "qml"
    shutil.copytree(HERE.parent / "qml", qml, ignore=shutil.ignore_patterns("ExplorerApp.qml"))
    shutil.copyfile(HERE / "FileBrowserCheck.qml", qml / "panels/explorer/ExplorerApp.qml")
    home = root / "home"
    downloads = home / "Downloads"
    downloads.mkdir(parents=True)
    for name in ["alpha.txt", "report.txt"]:
        (downloads / name).write_text(name)
    config = home / ".config"
    config.mkdir()
    (config / "user-dirs.dirs").write_text('XDG_DOWNLOAD_DIR="$HOME/Downloads"\n')
    runtime = root / "run"
    runtime.mkdir(mode=0o700)
    env = {
        "PATH": os.environ["PATH"],
        "HOME": str(home),
        "XDG_CONFIG_HOME": str(config),
        "XDG_RUNTIME_DIR": str(runtime),
        "DBUS_SESSION_BUS_ADDRESS": f"unix:path={runtime}/no-bus",
        "DBUS_SYSTEM_BUS_ADDRESS": f"unix:path={runtime}/no-system-bus",
        "MARS_UI_QML_DIR": str(qml),
        "QT_QPA_PLATFORM": "offscreen",
        "QT_QUICK_BACKEND": "software",
        "TMPDIR": str(root),
    }
    core = [CORE, "--profile", "dev", "--dir", runtime, "--modules", "files"]
    ui = [BUILD / "mars-ui", "--profile", "dev", "--socket", runtime / "core.sock", "--app", "files"]
    with subprocess.Popen(core, env=env) as daemon:
        try:
            run = subprocess.run(ui, env=env, timeout=TIMEOUT, text=True,
                                 stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
            if run.returncode or "Files navigation checks passed" not in run.stdout:
                raise SystemExit(run.stdout or "The Files test did not finish")
        finally:
            daemon.terminate()


if "MARS_UI_RIG:STRING=on" not in (BUILD / "CMakeCache.txt").read_text():
    raise SystemExit("Use the slot's rig build of mars-ui")
with tempfile.TemporaryDirectory(prefix="mars-browser-") as folder:
    check(Path(folder))
