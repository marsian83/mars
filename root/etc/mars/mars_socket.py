"""What the root helpers systemd hands one socket connection each share (firewall, locale, power,
fingerprint, wifi-network, tripwire in /usr/lib/mars/root): the one request line they read, the one
answer line they write, who is asking and whether polkit lets them.

A helper imports this from its own folder (/usr/lib/mars/root, root's; the checkout's root/etc/mars
when root/apply.sh check runs one as the user), which it appends to sys.path itself since
`python3 -I` leaves the script's folder out. It is never run on its own.

The request: one line of at most the helper's limit of bytes, sent within
REQUEST_WITHIN_SECONDS (or the helper's own, shorter WITHIN), or SIGALRM ends the process with no
answer. A helper that needs the whole line reads one cut short or too long as "".

The caller is the process at the socket's other end. SO_PEERCRED names its pid and uid and
SO_PEERPIDFD (Linux 6.5+) hands over a pidfd for it. Its start time and real uid (/proc/PID/
status, not the entry's owner: a process that isn't dumpable shows root as that) are read by
pid, then the pidfd is checked to still be the same pid and alive: a pid can't be reused while
its process lives, so what was read was the caller's. pkcheck asks polkit about it by pid,
start time and uid, and polkit's ask goes to the caller's session agent (mars-core's own). A
caller that can't be named so is denied. While pkcheck waits (on a password), the caller's
pidfd is watched too: a caller that exits first is denied and pkcheck is ended, so polkit
takes its ask down instead of leaving it up until the unit times out. A helper that has work
to finish after the ask gives it a deadline (within): an ask still open then is denied and
ended the same way. A helper that answers by account alone (tripwire) never asks polkit and
takes only the uid (peer_uid).
"""

import os
import select
import signal
import socket
import struct
import subprocess
import sys
from collections.abc import Callable
from typing import NamedTuple

STARTTIME_FIELD = 19            # /proc/PID/stat's 22nd field, counted after the ") "
SO_PEERPIDFD = getattr(socket, "SO_PEERPIDFD", 77)
REQUEST_WITHIN_SECONDS = 5


class Caller(NamedTuple):
    pid: int
    uid: int
    pidfd: int


def request(limit: int, whole_line: bool = False, within: int = REQUEST_WITHIN_SECONDS,
            encoding: str = "ascii") -> str:
    """The request line from stdin, the connection systemd handed over."""
    signal.alarm(within)
    line = sys.stdin.buffer.readline(limit)
    signal.alarm(0)
    if whole_line and not line.endswith(b"\n"):
        return ""
    return line.decode(encoding, "replace")


def serve(answer: Callable[[str], str], limit: int, whole_line: bool = False,
          within: int = REQUEST_WITHIN_SECONDS, encoding: str = "ascii") -> None:
    """An asker that stopped waiting and hung up is no failure of the helper: what it asked for is
    done, and stdout is turned away so that Python's own flush at exit doesn't fail either."""
    said = answer(request(limit, whole_line, within, encoding))
    try:
        print(said, flush=True)
    except ConnectionError:
        nowhere = os.open(os.devnull, os.O_WRONLY)
        os.dup2(nowhere, sys.stdout.fileno())
        os.close(nowhere)


def start_time(pid: int) -> str:
    with open(f"/proc/{pid}/stat", encoding="ascii") as stat:
        return stat.read().rpartition(")")[2].split()[STARTTIME_FIELD]


def proc_field(path: str, wanted: str) -> str:
    """The value of a "Key:\tvalue" line of a /proc file, or ""."""
    with open(path, encoding="utf-8", errors="replace") as listed:
        for line in listed:
            key, _, value = line.partition(":")
            if key == wanted:
                return value.strip()
    return ""


def pid_of(pidfd: int) -> int:
    return int(proc_field(f"/proc/self/fdinfo/{pidfd}", "Pid") or -1)


def real_uid(pid: int) -> int:
    """Uid: lists the real, effective, saved and filesystem uids."""
    return int(proc_field(f"/proc/{pid}/status", "Uid").split()[0])


def alive(pidfd: int) -> bool:
    """A pidfd polls readable once its process has exited."""
    poller = select.poll()
    poller.register(pidfd, select.POLLIN)
    return not poller.poll(0)


def subject(caller: Caller) -> str | None:
    """pkcheck's PID,START,UID for the caller, or None when what /proc says may not be its."""
    try:
        if pid_of(caller.pidfd) != caller.pid:
            return None
        start = start_time(caller.pid)
        uid = real_uid(caller.pid)
    except (OSError, IndexError, ValueError):
        return None
    if uid != caller.uid or not alive(caller.pidfd):
        return None
    return f"{caller.pid},{start},{caller.uid}"


def answered_first(check: subprocess.Popen, caller_pidfd: int, within: float | None) -> bool:
    """Waits until pkcheck or the caller exits, or within seconds pass: True when pkcheck
    exited first (its answer stands)."""
    own = os.pidfd_open(check.pid)
    try:
        poller = select.poll()
        poller.register(own, select.POLLIN)
        poller.register(caller_pidfd, select.POLLIN)
        ready = {fd for fd, _ in poller.poll(None if within is None else within * 1000)}
    finally:
        os.close(own)
    if own in ready:
        check.wait()
        return True
    return False


def authorized(action: str, caller: Caller, interactive: bool = True,
               within: float | None = None, **details: str) -> bool:
    """polkit's answer for the caller; interactive lets it ask for a password, which is
    denied when not answered within seconds (None: as long as the unit lives). details fill the
    $(name)s in the policy's message, so the person asked reads what the password is for."""
    named = subject(caller)
    if named is None:
        return False
    argv = ["pkcheck", "--action-id", action, "--process", named]
    for name, value in details.items():
        argv += ["--detail", name, value]
    if interactive:
        argv.append("--allow-user-interaction")
    with subprocess.Popen(argv, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                          stderr=subprocess.DEVNULL) as check:
        if not answered_first(check, caller.pidfd, within):
            check.terminate()
            return False
        return check.returncode == 0


def peer_uid() -> int:
    """The uid of the process at the other end of stdin, for a helper that answers by account
    alone and never asks polkit: SO_PEERCRED only, so no pidfd to close and no 6.5 kernel needed."""
    with socket.socket(fileno=os.dup(sys.stdin.fileno())) as connection:
        creds = connection.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, struct.calcsize("3i"))
    return struct.unpack("3i", creds)[1]


def peer() -> Caller:
    """The process at the other end of stdin, the connection systemd handed over."""
    with socket.socket(fileno=os.dup(sys.stdin.fileno())) as connection:
        creds = connection.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, struct.calcsize("3i"))
        pidfd = connection.getsockopt(socket.SOL_SOCKET, SO_PEERPIDFD)
    pid, uid, _ = struct.unpack("3i", creds)
    return Caller(pid, uid, pidfd)
