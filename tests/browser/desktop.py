"""The world a browser is tested in: a hidden Hyprland (src/hypr/plugins/shared/rig) with Mars's
window rules, Zen with a new profile and this checkout's hook, a web server with the
test pages, and a stand-in for mars-core. Nothing of the person's own is read or written."""

import json
import os
import shlex
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from marionette import Marionette

REPO = Path(__file__).resolve().parents[2]
RIG = REPO / "src/hypr/plugins/shared/rig/rig"
HOOK = REPO / "mars/.local/share/mars/browser"
PLAYER_LUA = REPO / "hypr/.config/hypr/picture-in-picture.lua"
POP_UPS_LUA = REPO / "hypr/.config/hypr/pop-ups.lua"
ZEN = "/opt/zen-browser-bin/zen-bin"
SCREEN = (1920, 1080)
SHOTS = os.environ.get("BROWSER_TEST_SHOTS")
# the add-ons and mods Zen starts with are downloads, and open pages of their own
PREFS = {
    "app.update.enabled": False,
    "datareporting.policy.dataSubmissionEnabled": False,
    "mars.extensions.seeded": "uBlock0@raymondhill.net sponsorBlocker@ajay.app",
    "mars.mods.seeded": "a6335949-4465-4b71-926c-4a52d34bc9c0",
    "media.autoplay.default": 0,
    "zen.welcome-screen.seen": True,
    # the video sites are played by our own server, which has no https
    "network.dns.localDomains": "www.youtube.com,vimeo.com,www.twitch.tv,accounts.bank.example.vimeo.com",
    "dom.securecontext.allowlist": "vimeo.com,accounts.bank.example.vimeo.com",
    "network.stricttransportsecurity.preloadlist": False,
    "dom.security.https_first": False,
    "dom.security.https_first_schemeless": False,
}


class Pages(SimpleHTTPRequestHandler):
    """The files of a folder. stalled.webm starts and never goes on, as a video that buffers."""

    # a page of a video site has no ending
    extensions_map = {**SimpleHTTPRequestHandler.extensions_map, "": "text/html"}

    def log_message(self, *_):
        pass

    def end_headers(self):
        # tests write other pages under the same name, and the browser would show the one it kept
        self.send_header("Cache-Control", "no-store")
        super().end_headers()

    def do_GET(self):
        time.sleep(self.server.waits)
        if self.path != "/stalled.webm":
            super().do_GET()
            return
        self.send_response(200)
        self.send_header("Content-Type", "video/webm")
        self.send_header("Content-Length", "9000000")
        self.end_headers()
        self.server.over.wait()


class Core:
    """Answers as mars-core does for the devices linked, and keeps what it is asked to send."""

    def __init__(self, path: Path):
        path.parent.mkdir(mode=0o700, exist_ok=True)
        path.unlink(missing_ok=True)
        self.path = path
        self.devices: list[dict] = []
        self.locked = self.playing = False
        self.sent: list[dict] = []
        self.code: dict = {"code": None}
        self.read: list[bytes] = []
        self.words = ""
        self.refusal: str | None = None
        self.clients: list[socket.socket] = []
        self.door = socket.socket(socket.AF_UNIX)
        self.door.bind(str(path))
        self.door.listen()
        threading.Thread(target=self._serve, daemon=True).start()

    def stop(self) -> None:
        # a socket being waited on stays open until it is shut down
        for opened in (self.door, *self.clients):
            opened.shutdown(socket.SHUT_RDWR)
        self.door.close()
        self.path.unlink()

    def link(self, *names: str) -> None:
        self.devices = [{"key": f"key-{name}", "name": name, "link": "wifi"} for name in names]
        self.devices.append({"key": "key-away", "name": "Away", "link": ""})
        self._tell("link")

    def lock(self, locked: bool) -> None:
        self.locked = locked
        self._tell("session")

    def play(self, playing: bool) -> None:
        self.playing = playing
        self._tell("gamemode")

    def tell_code(self, code: str | None, **about) -> None:
        self.code = {"code": code, "domain": None, "app": "Mail", "from": "Example", "ts": time.time_ns(), "hidden": False} | about
        self._tell("notify.code")

    def _topic(self, name: str) -> dict:
        topics = {"link": {"devices": self.devices}, "session": {"locked": self.locked}, "gamemode": {"on": self.playing},
                  "notify.code": self.code}
        return topics[name]

    def _tell(self, topic: str) -> None:
        for client in self.clients:
            self._say(client, {"t": "set", "topic": topic, "data": self._topic(topic)})

    @staticmethod
    def _say(client: socket.socket, message: dict) -> None:
        client.sendall(json.dumps(message).encode() + b"\n")

    def _serve(self) -> None:
        while True:
            try:
                client, _ = self.door.accept()
            except OSError:
                return
            threading.Thread(target=self._hear, args=(client,), daemon=True).start()

    def _hear(self, client: socket.socket) -> None:
        with client:
            self._answer(client)
        if client in self.clients:
            self.clients.remove(client)

    def _answer(self, client: socket.socket) -> None:
        for line in client.makefile():
            message = json.loads(line)
            match message["t"]:
                case "hello":
                    self._say(client, {"t": "welcome", "proto": 1})
                case "sub":
                    if client not in self.clients:
                        self.clients.append(client)
                    for topic in message["topics"]:
                        self._say(client, {"t": "snap", "topic": topic, "data": self._topic(topic)})
                case "cmd" if self.refusal:
                    self._say(client, {"t": "err", "id": message["id"], "code": "failed", "msg": self.refusal})
                case "cmd" if message["do"] == "lens.read_picture":
                    self.read.append(Path(message["args"]["path"]).read_bytes())
                    self._say(client, {"t": "ok", "id": message["id"], "data": {"text": self.words}})
                case "cmd":
                    self.sent.append(message["args"])
                    self._say(client, {"t": "ok", "id": message["id"], "data": {}})


class Desktop:
    def __init__(self, **prefs):
        self.prefs = {**PREFS, **prefs}
        # short names: Hyprland's sockets go in here, and a socket's path has room for 107 bytes
        self.folder = Path(tempfile.mkdtemp(prefix="mb-", dir="/tmp"))
        self.runtime = self.folder / "r"
        self.home = self.folder / "home"
        self.state = self.home / ".local/state/mars/picture-in-picture"
        self.pages = self.folder / "pages"
        self.pages.mkdir()
        self.browser: Marionette | None = None
        self.zen: subprocess.Popen | None = None
        self.bus: subprocess.Popen | None = None
        self.server: ThreadingHTTPServer | None = None
        try:
            self._start()
        except BaseException:
            self.close()
            raise

    def _start(self) -> None:
        self._start_screen()
        self.start_core()
        self._make_videos()
        self.server = ThreadingHTTPServer(("127.0.0.1", 0), partial(Pages, directory=str(self.pages)))
        self.server.daemon_threads = True
        self.server.over = threading.Event()
        self.server.waits = 0
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self._start_zen()

    def start_core(self) -> None:
        self.core = Core(self.runtime / "mars/core.sock")

    def rig(self, *args: str, words: str | None = None) -> str:
        env = {**os.environ, "RIG_RT": str(self.runtime), "RIG_WALLPAPER": "/nonexistent"}
        done = subprocess.run([RIG, *args], env=env, input=words, capture_output=True, text=True, timeout=120)
        return done.stdout.strip()

    def _start_screen(self) -> None:
        self.state.parent.mkdir(parents=True)
        # it tells when fingers leave the touchpad
        subprocess.run(["make", "-s", "-C", REPO / "src/hypr/plugins/mars-swipe"], check=True, capture_output=True)
        self.rig("start", "mars-swipe")
        rules = self.folder / "player.lua"
        rules.write_text(f"local os = {{ getenv = function() return nil end }}\n{PLAYER_LUA.read_text()}\n"
                         "function mars_test_quiet() return by_itself ~= nil end"
                         .replace('os.getenv("HOME")', json.dumps(str(self.home))))
        for file in (rules, POP_UPS_LUA):
            answer = self.rig("h", "eval", f"dofile({json.dumps(str(file))})")
            if answer != "ok":
                raise RuntimeError(f"Hyprland didn't take the rules in {file.name}: {answer}")

    def _make_videos(self) -> None:
        for name, size in (("wide", "1280x720"), ("wide-small", "640x360"), ("tall", "720x1280")):
            subprocess.run(
                ["ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i", f"testsrc2=s={size}:r=10", "-t", "20",
                 "-c:v", "libvpx", "-b:v", "500k", str(self.pages / f"{name}.webm")],
                check=True,
            )  # fmt: skip
        # with sound and long enough for the browser to open a player for it by itself
        subprocess.run(
            ["ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=s=640x360:r=5:d=90", "-f", "lavfi",
             "-i", "sine=d=90", "-c:v", "libvpx", "-b:v", "200k", "-deadline", "realtime", "-cpu-used", "8",
             "-c:a", "libopus", "-b:a", "24k", str(self.pages / "film.webm")],
            check=True,
        )  # fmt: skip
        subprocess.run(
            ["ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i", "color=0x008000:s=640x360", "-frames:v", "1",
             "-pix_fmt", "rgb24", str(self.pages / "green.png")],
            check=True,
        )  # fmt: skip
        subprocess.run(
            ["ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=s=200x200", "-frames:v", "1",
             str(self.pages / "red planet.png")],
            check=True,
        )  # fmt: skip

    def _start_zen(self) -> None:
        profile = self.home / "profile"
        profile.mkdir(parents=True)
        with socket.socket() as probe:
            probe.bind(("127.0.0.1", 0))
            port = probe.getsockname()[1]
        prefs = {**self.prefs, "marionette.port": port}
        lines = [f"user_pref({json.dumps(name)}, {json.dumps(value)});" for name, value in prefs.items()]
        (profile / "user.js").write_text("\n".join(lines))
        prefix = self.folder / "prefix/share/mars"
        prefix.mkdir(parents=True)
        shutil.copytree(HOOK, prefix / "browser")
        self.log = self.folder / "zen.log"
        self.env = env = {
            "HOME": str(self.home),
            "PATH": "/usr/bin",
            "LANG": "C.UTF-8",
            "XDG_RUNTIME_DIR": str(self.runtime),
            "WAYLAND_DISPLAY": "wayland-1",
            "HYPRLAND_INSTANCE_SIGNATURE": next((self.runtime / "hypr").iterdir()).name,
            "MARS_PREFIX": str(self.folder / "prefix"),
            "MOZ_CRASHREPORTER_DISABLE": "1",
            "MOZ_REMOTE_ALLOW_SYSTEM_ACCESS": "1",
        }
        command = [ZEN, "--no-remote", "--profile", str(profile), "--marionette", "--remote-allow-system-access"]
        with self.log.open("w") as log:
            self.zen = subprocess.Popen(command, env=env, stdout=log, stderr=subprocess.STDOUT)
        # a machine busy with builds takes most of a minute to start it
        self.browser = Marionette(port, timeout=90)

    def start_bus(self) -> None:
        """A second Zen finds the one that runs over a bus. This one starts no programs."""
        address = f"unix:path={self.runtime}/bus"
        settings = self.folder / "bus.conf"
        settings.write_text(
            f"<busconfig><type>session</type><listen>{address}</listen><auth>EXTERNAL</auth>"
            '<policy context="default"><allow send_destination="*"/><allow receive_sender="*"/><allow own="*"/></policy></busconfig>'
        )
        self.bus = subprocess.Popen(["dbus-daemon", f"--config-file={settings}", "--nofork"], env={"XDG_RUNTIME_DIR": str(self.runtime)})
        self.env["DBUS_SESSION_BUS_ADDRESS"] = address

    def launchers(self) -> list[Path]:
        return sorted((self.home / ".local/share/applications").glob("*.webapp-*.desktop"))

    def launch(self, launcher: Path) -> subprocess.Popen:
        """As the dock and the launcher start an app."""
        (command,) = [line[5:] for line in launcher.read_text().splitlines() if line.startswith("Exec=")]
        with self.log.open("a") as log:
            return subprocess.Popen(shlex.split(command), env=self.env, stdout=log, stderr=log)

    def apply_settings(self, text: str) -> None:
        """What a change in Settings leads to: settings.toml, then mars-theme, which writes the
        browser's file and asks a running one to read it again. The commands it would reach other
        programs with do nothing here."""
        (self.home / ".config/mars").mkdir(parents=True, exist_ok=True)
        (self.home / ".config/mars/settings.toml").write_text(text)
        prefix, commands = self.folder / "theme-prefix", self.folder / "commands"
        if not prefix.exists():
            (prefix / "share/mars").mkdir(parents=True)
            (prefix / "share/mars/theme").symlink_to(REPO / "theme")
            (prefix / "share/mars/feels.json").symlink_to(REPO / "src/mars-shell/ui/feels.json")
            commands.mkdir()
            for name in ("pkill", "pgrep", "systemctl", "gsettings", "hyprctl", "gtk-update-icon-cache"):
                (commands / name).symlink_to("/usr/bin/false")
        env = {
            "HOME": str(self.home),
            "PATH": str(commands),
            "LANG": "C.UTF-8",
            "XDG_RUNTIME_DIR": str(self.runtime),
            "MARS_PREFIX": str(prefix),
        }
        subprocess.run([sys.executable, REPO / "mars/.local/share/mars/bin/mars-theme"], env=env, check=True,
                       capture_output=True, timeout=120)  # fmt: skip

    def page(self, name: str, body: str, host: str = "127.0.0.1") -> str:
        (self.pages / name).parent.mkdir(parents=True, exist_ok=True)
        (self.pages / name).write_text(f"<!doctype html><meta charset=utf-8><title>{name}</title>{body}")
        return f"http://{host}:{self.server.server_port}/{name}"

    @staticmethod
    def _script(lines: tuple[str, ...], at: tuple[int, int]) -> str:
        # it has to move before a window takes its scrolling
        x, y = at
        return "\n".join([f"a {x - 5} {y}", "s 50", f"a {x} {y}", "s 50", *lines]) + "\n"

    def pointer(self, *lines: str, at: tuple[int, int] = (900, 600)) -> None:
        self.rig("pointer", words=self._script(lines, at))

    @contextmanager
    def fingers_down(self, *lines: str, at: tuple[int, int] = (900, 600)) -> Iterator[None]:
        """The fingers stay on the touchpad after the last of lines, and are lifted at the end."""
        env = {**os.environ, "RIG_RT": str(self.runtime)}
        with subprocess.Popen([RIG, "pointer"], env=env, stdin=subprocess.PIPE, text=True) as touchpad:
            touchpad.stdin.write(self._script(lines, at))
            touchpad.stdin.flush()
            try:
                yield
            finally:
                touchpad.stdin.write("f 0 1 1 1\n")

    def ask_hook(self, request: str) -> dict:
        """What Mars's part in the browser answers on its own socket, as to mars-core."""
        with socket.socket(socket.AF_UNIX) as asked:
            asked.settimeout(60)
            asked.connect(str(next((self.runtime / "mars-browser/zen").iterdir())))
            asked.sendall(f"{request}\n".encode())
            return json.loads(asked.makefile().readline())

    def windows(self) -> list[dict]:
        return json.loads(self.rig("h", "-j", "clients"))

    def players(self) -> list[dict]:
        return [window for window in self.windows() if window["initialTitle"] == "Picture-in-Picture"]

    def active(self) -> str | None:
        """The address of the window that has the keyboard."""
        return json.loads(self.rig("h", "-j", "activewindow") or "{}").get("address")

    def shot(self, name: str) -> None:
        if SHOTS:
            time.sleep(0.6)  # past whatever is still arriving
            self.rig("shot", str(Path(SHOTS) / f"{name}.png"))

    def film(self, seconds: float, at: tuple[int, int, int, int], happens: Callable[[], None]) -> list[int]:
        """How bright a part of the screen (x, y, width, height) is, 60 times a second, from 0 to
        255, while something happens."""
        reel = self.folder / "film.mkv"
        env = {**os.environ, "RIG_RT": str(self.runtime)}
        with subprocess.Popen([RIG, "record", str(reel), str(seconds)], env=env):
            time.sleep(0.7)  # until it records
            happens()
        x, y, width, height = at
        look = f"fps=60,crop={width}:{height}:{x}:{y},scale=1:1:flags=area,format=gray"
        shown = subprocess.run(["ffmpeg", "-loglevel", "error", "-i", reel, "-vf", look, "-f", "rawvideo", "-"],
                               check=True, capture_output=True)  # fmt: skip
        return list(shown.stdout)

    def close(self) -> None:
        if self.server:
            self.server.over.set()
            self.server.shutdown()
        if self.browser:
            self.browser.link.close()
        if self.zen:
            self.zen.terminate()
            try:
                self.zen.wait(20)
            except subprocess.TimeoutExpired:
                self.zen.kill()
        if self.bus:
            self.bus.terminate()
            self.bus.wait()
        self.rig("stop")
        shutil.rmtree(self.folder, ignore_errors=True)
