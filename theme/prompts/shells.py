import os
import shlex
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path

import repogit
from screen import EARLIER, SUGGESTION_MARK

REPO = Path(__file__).resolve().parents[2]
FOLDER = "please-work"
USER = "alice"
HOST = "laptop"
FISH = os.environ.get("FISH", "fish")


def zsh(home: Path, prompt: str) -> list[str]:
    mark = "#" + "".join(f"{part:02X}" for part in SUGGESTION_MARK)
    (home / ".oh-my-zsh").symlink_to(Path.home() / ".oh-my-zsh")
    put(home / ".zsh_history", f": 1700000000:0;{EARLIER}\n")
    put(home / ".zshrc", (REPO / "zsh/.zshrc").read_text())
    put(home / ".config/mars/theme/zsh",
        f"ZSH_THEME={prompt}\nZSH_AUTOSUGGEST_HIGHLIGHT_STYLE='fg={mark}'\n")
    return ["zsh", "-i"]


def fish(home: Path, prompt: str) -> list[str]:
    put(home / ".config/fish/config.fish", "set -g fish_greeting\n")
    put(home / ".local/share/fish/fish_history", f"- cmd: {EARLIER}\n  when: 1700000000\n")
    if prompt != "default":
        put(home / ".local/share/fish/vendor_functions.d/fish_prompt.fish",
            f"status get-file prompts/{prompt}.fish | source\n")
    return [FISH, "-i"]


def bash(home: Path, prompt: str) -> list[str]:
    put(home / ".bashrc", Path("/etc/skel/.bashrc").read_text())
    if prompt == "bash":
        return ["bash", "-i"]
    put(home / ".config/mars/theme/bash", f"{prompt}\n")
    script = shlex.quote(str(REPO / "bash/prompt.bash"))
    return ["env", f"PROMPT_COMMAND=_mars_status=$?; . {script}", "bash", "-i"]


@dataclass(frozen=True)
class Shell:
    file: str
    default: str
    picks: list[str]
    prepare: Callable[[Path, str], list[str]]


SHELLS = {
    "zsh": Shell("prompts.json", "robbyrussell", [
        "robbyrussell", "afowler", "agnoster", "arrow", "bira", "clean", "cypher", "daveverwer",
        "dstufft", "evan", "fishy", "fwalch", "gallifrey", "garyblessington", "gentoo",
        "geoffgarside", "gianu", "gnzh", "gozilla", "jaischeema", "jreese", "kafeitu", "kardan",
        "kennethreitz", "kolo", "lambda", "lukerandall", "macovsky", "mgutz", "michelebologna",
        "miloshadzic", "minimal", "mrtazz", "oldgallois", "philips", "pygmalion", "refined",
        "risto", "sammy", "simple", "sorin", "strug", "suvash", "terminalparty", "theunraveler",
        "wezm", "ys", "zhann",
    ], zsh),
    "fish": Shell("fish.json", "default", [
        "default", "arrow", "astronaut", "minimalist", "scales", "terlar", "informative_vcs",
        "pythonista", "informative",
    ], fish),
    "bash": Shell("bash.json", "bash", [
        "bash", "arrow", "chevron", "stacked", "frame", "blocks", "quiet",
    ], bash),
}


def put(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)


def demo_repo(home: Path) -> Path:
    repo = home / FOLDER
    put(repo / "Cargo.toml", '[package]\nname = "please-work"\nversion = "0.1.0"\n')
    put(repo / "README.md", "# please work\n")
    put(repo / "src/main.rs", 'fn main() {\n    println!("it works");\n}\n')
    alice = ["-c", "user.name=Alice", "-c", "user.email=alice@example.com", "-c", "commit.gpgsign=false"]
    repogit.git(repo, "init", "-q", "-b", "main")
    repogit.git(repo, "add", ".")
    repogit.git(repo, *alice, "commit", "-q", "-m", "first")
    put(repo / "notes.txt", "try again tomorrow\n")
    return repo


def opened(shell: str, prompt: str, root: Path) -> tuple[str, Path]:
    """The command that opens SHELL with PROMPT as USER on HOST, and the folder to open it in."""
    home = root / "home"
    folder = demo_repo(home)
    argv = SHELLS[shell].prepare(home, prompt)
    put(root / "passwd", f"{USER}:x:{os.getuid()}:{os.getgid()}::{home}:/usr/bin/{shell}\n")
    env = {
        "HOME": str(home), "USER": USER, "TERM": "xterm-256color", "LANG": "C.UTF-8",
        "PATH": "/usr/bin", "GIT_PAGER": "cat", "GIT_CONFIG_GLOBAL": "/dev/null",
        "ZSH_CACHE_DIR": str(home / ".cache/oh-my-zsh"), "DISABLE_AUTO_UPDATE": "true",
    }
    box = ["bwrap", "--dev-bind", "/", "/", "--ro-bind", str(root / "passwd"), "/etc/passwd",
           "--unshare-user", "--unshare-uts", "--hostname", HOST]
    return shlex.join(["env", "-i", *(f"{k}={v}" for k, v in env.items()), *box, *argv]), folder
