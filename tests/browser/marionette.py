"""A small client of Marionette, the remote control built into every browser of the Firefox
family: enough to run JavaScript in the browser's own scope or a page's."""

import json
import socket
import time
from collections.abc import Callable, Iterator
from contextlib import contextmanager


class ScriptError(Exception):
    pass


def eventually(happens: Callable, what: str, seconds: float = 20):
    """What happens() gives, once it gives something."""
    end = time.monotonic() + seconds
    while not (value := happens()):
        if time.monotonic() > end:
            raise AssertionError(f"never happened: {what}")
        time.sleep(0.05)
    return value


class Marionette:
    def __init__(self, port: int, timeout: float = 30):
        self.link = self._connected(port, timeout)
        self.link.settimeout(timeout)
        self.pending = b""
        self.sent = 0
        self._message()
        self.call("WebDriver:NewSession", {"capabilities": {"alwaysMatch": {"acceptInsecureCerts": True}}})

    @staticmethod
    def _connected(port: int, timeout: float) -> socket.socket:
        end = time.monotonic() + timeout
        while True:
            try:
                return socket.create_connection(("127.0.0.1", port), 1)
            except OSError:
                if time.monotonic() > end:
                    raise
                time.sleep(0.1)

    def _message(self):
        while b":" not in self.pending:
            self._read()
        length, self.pending = self.pending.split(b":", 1)
        while len(self.pending) < int(length):
            self._read()
        body, self.pending = self.pending[: int(length)], self.pending[int(length) :]
        return json.loads(body)

    def _read(self) -> None:
        data = self.link.recv(1 << 16)
        if not data:
            raise ConnectionError("the browser closed the connection")
        self.pending += data

    def call(self, name: str, params: dict | None = None):
        self.sent += 1
        body = json.dumps([0, self.sent, name, params or {}]).encode()
        self.link.sendall(b"%d:%s" % (len(body), body))
        _, _, error, result = self._message()
        if error:
            raise ScriptError(f"{error['error']}: {error['message']}\n{error.get('stacktrace', '')}")
        return result

    def _run(self, context: str, script: str, args: tuple):
        self.call("Marionette:SetContext", {"value": context})
        wrapped = f"const done = arguments[arguments.length - 1]; (async () => {{ {script} }})().then(value => done({{value}}), error => done({{error: `${{error}}\\n${{error?.stack}}`}}));"
        answer = self.call("WebDriver:ExecuteAsyncScript", {"script": wrapped, "args": list(args), "sandbox": "system"})["value"] or {}  # nothing comes back from a page that is being replaced
        if "error" in answer:
            raise ScriptError(answer["error"])
        return answer.get("value")

    def browser(self, script: str, *args):
        return self._run("chrome", script, args)

    def page(self, script: str, *args):
        return self._run("content", script, args)

    def open(self, url: str) -> None:
        """Show url in a new tab and drive that one. The tab Zen starts on is a placeholder it
        never draws, so a page opened there gets no input."""
        before = self.tabs()
        self.browser("gBrowser.selectedTab = gBrowser.addTrustedTab(arguments[0]);", url)
        opened = eventually(lambda: self.tabs() - before, "a new tab")
        self.call("WebDriver:SwitchToWindow", {"handle": opened.pop()})
        self.until(
            "return location.href === arguments[0] && document.readyState !== 'loading';", url, page=True, what=f"{url} opened"
        )

    @contextmanager
    def frame(self, number: int) -> Iterator[None]:
        """What is asked of the page in here is asked of a frame in it."""
        self.call("Marionette:SetContext", {"value": "content"})
        self.call("WebDriver:SwitchToFrame", {"id": number})
        try:
            yield
        finally:
            self.call("Marionette:SetContext", {"value": "content"})
            self.call("WebDriver:SwitchToFrame", {"id": None})

    def press(self, kind: str, button: int, *path: tuple[int, int]) -> None:
        """A mouse button or a finger (kind "mouse" or "touch") put down on the page at the
        first point, moved along the others and let go."""
        move = lambda point: {"type": "pointerMove", "x": point[0], "y": point[1], "duration": 16}
        steps = [move(path[0]), {"type": "pointerDown", "button": button}]
        steps += [move(point) for point in path[1:]] + [{"type": "pointerUp", "button": button}]
        self.call("Marionette:SetContext", {"value": "content"})
        source = {"type": "pointer", "id": kind, "parameters": {"pointerType": kind}, "actions": steps}
        self.call("WebDriver:PerformActions", {"actions": [source]})
        self.call("WebDriver:ReleaseActions")

    def type(self, text: str) -> None:
        """Types on the keyboard, into whatever has the focus."""
        keys = [{"type": kind, "value": key} for key in text for kind in ("keyDown", "keyUp")]
        self.call("Marionette:SetContext", {"value": "content"})
        self.call("WebDriver:PerformActions", {"actions": [{"type": "key", "id": "keyboard", "actions": keys}]})

    def question(self) -> str | None:
        """The words of the question the browser asks over the page, if it asks one."""
        try:
            return self.call("WebDriver:GetAlertText")["value"]
        except ScriptError:
            return None

    def tabs(self) -> set[str]:
        self.call("Marionette:SetContext", {"value": "content"})  # in the browser's scope it lists windows
        return set(self.call("WebDriver:GetWindowHandles"))

    def until(self, script: str, *args, what: str = "", page: bool = False):
        run = self.page if page else self.browser
        return eventually(lambda: run(script, *args), what or script)
