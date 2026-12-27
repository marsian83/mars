import ctypes
import os
import shutil
import subprocess
import sys
from pathlib import Path

CONFIG = (
    "autostart",
    "dconf",
    "fontconfig",
    "gtk-3.0",
    "gtk-4.0",
    "hypr",
    "mars/arrangement.toml",
    "mars/camera.conf",
    "mars/cleanup.toml",
    "mars/settings.toml",
    "mars/shortcuts.lua",
    "mars/shortcuts.toml",
    "mars/theme",
    "*mimeapps.list",
    "systemd/user",
    "user-dirs.dirs",
    "user-dirs.locale",
    "*xdg-terminals.list",
)
GRAPHICS = ("/dev/dri", "/dev/nvidia0", "/dev/nvidiactl", "/dev/nvidia-modeset", "/dev/nvidia-uvm")
X_SOCKETS = "/tmp/.X11-unix"
BUS = """<busconfig>
  <type>session</type>
  <listen>{address}</listen>
  <auth>EXTERNAL</auth>
  <standard_session_servicedirs/>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
  <limit name="service_start_timeout">120000</limit>
  <limit name="auth_timeout">240000</limit>
</busconfig>
"""

PR_SET_NO_NEW_PRIVS = 38
LANDLOCK_CREATE_RULESET = 444
LANDLOCK_RESTRICT_SELF = 446
LANDLOCK_SCOPE_ABSTRACT_UNIX_SOCKET = 1
LANDLOCK_SCOPE_SIGNAL = 2


class LandlockRuleset(ctypes.Structure):
    _fields_ = [("files", ctypes.c_uint64), ("network", ctypes.c_uint64), ("scoped", ctypes.c_uint64)]


def config_home():
    return Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config")


def copy_config(rig):
    users, private = config_home(), rig / "config"
    private.mkdir(mode=0o700)
    for pattern in CONFIG:
        for source in users.glob(pattern):
            if not source.exists():
                continue
            target = private / source.relative_to(users)
            target.parent.mkdir(parents=True, exist_ok=True)
            if source.is_dir():
                shutil.copytree(source, target, symlinks=True)
            else:
                shutil.copy2(source, target)


def bus_address(rig):
    return f"unix:path={rig / 'bus'}"


def on_its_own_bus(rig, command):
    settings = rig / "bus.conf"
    settings.write_text(BUS.format(address=bus_address(rig)))
    return ["dbus-run-session", f"--config-file={settings}", "--", *command]


def mounted_in(folder):
    places = [line.split()[4] for line in Path("/proc/self/mountinfo").read_text().splitlines()]
    return [place for place in places if place.startswith(folder + "/")]


def boxed(rig, command, outlives_its_starter=False):
    if shutil.which("bwrap") is None:
        sys.exit("the rig runs inside bubblewrap, so it can't write your files: install bubblewrap")
    home = str(Path.home())
    if in_the_way := mounted_in(home):
        sys.exit(f"the rig can't cover a home folder with a drive mounted in it: unmount {', '.join(in_the_way)}")
    sessions = sorted({os.environ["XDG_RUNTIME_DIR"], f"/run/user/{os.getuid()}"})
    slot = [os.environ[name] for name in ("TREE", "CARGO_TARGET_DIR", "MARS_UI_BUILD_DIR")]
    return [
        "unshare", "--user", "--map-current-user", "--mount", "--propagation", "private",
        "bwrap",
        *([] if outlives_its_starter else ["--die-with-parent"]),
        "--ro-bind", "/", "/",
        "--dev", "/dev",
        *(word for device in GRAPHICS for word in ("--dev-bind-try", device, device)),
        "--tmpfs", "/tmp",
        "--ro-bind-try", X_SOCKETS, X_SOCKETS,
        "--tmpfs", "/var/tmp",
        "--overlay-src", home, "--tmp-overlay", home,
        *(word for folder in sessions for word in ("--tmpfs", folder)),
        *(word for folder in slot for word in ("--ro-bind-try", folder, folder)),
        "--bind", str(rig), str(rig),
        "--bind", str(rig / "config"), str(config_home()),
        "--setenv", "XDG_RUNTIME_DIR", str(rig),
        "--chdir", home,
        "--", *command,
    ]


def start(command, **options):
    try:
        return subprocess.Popen(command, preexec_fn=keep_signals_inside, start_new_session=True, **options)
    except subprocess.SubprocessError:
        sys.exit("the kernel can't keep the rig's signals inside it: it needs Linux 6.12 or later, with Landlock")


def keep_signals_inside():
    libc = ctypes.CDLL(None, use_errno=True)
    scope = LandlockRuleset(scoped=LANDLOCK_SCOPE_SIGNAL | LANDLOCK_SCOPE_ABSTRACT_UNIX_SOCKET)
    ruleset = libc.syscall(LANDLOCK_CREATE_RULESET, ctypes.byref(scope), ctypes.sizeof(scope), 0)
    if (
        ruleset < 0
        or libc.prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0
        or libc.syscall(LANDLOCK_RESTRICT_SELF, ruleset, 0) != 0
    ):
        raise OSError(ctypes.get_errno(), "Landlock")
    os.close(ruleset)
