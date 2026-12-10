"""What the root helpers in /usr/lib/mars/root share for their state: a file written whole, and one
change at a time.

A helper imports this from its own folder, as it does mars_socket (see there). It is never run on
its own.

written(path, data, mode, owner): DATA (bytes, or text as UTF-8) at PATH, all of it or none. The
temp file is made by mkstemp beside it, a new name each time and created exclusively, so neither a
link planted there nor a temp file a crash left behind is ever written through or collided with.
It is given MODE (and OWNER, a (uid, gid), when one is named), synced, renamed over PATH, and the
folder is synced so the rename outlasts a power cut. A write that fails removes its temp file.

locked(folder, mode): an flock on FOLDER itself (made with MODE when missing; a link there is
refused) held while the block runs: one change at a time across every process that takes it.
"""

import contextlib
import fcntl
import os
import tempfile


def written(path, data: bytes | str, mode: int, owner: tuple[int, int] | None = None) -> None:
    folder, name = os.path.split(os.fspath(path))
    if isinstance(data, str):
        data = data.encode("utf-8", "surrogateescape")
    fd, temp = tempfile.mkstemp(dir=folder or ".", prefix=f".{name}.", suffix=".tmp")
    try:
        with open(fd, "wb") as out:
            out.write(data)
            out.flush()
            os.fchmod(out.fileno(), mode)
            os.fsync(out.fileno())
        if owner is not None:
            os.chown(temp, *owner)
        os.replace(temp, path)
    except BaseException:
        with contextlib.suppress(OSError):
            os.unlink(temp)
        raise
    synced(folder or ".")


def synced(folder: str) -> None:
    fd = os.open(folder, os.O_RDONLY | os.O_DIRECTORY | os.O_CLOEXEC)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


@contextlib.contextmanager
def locked(folder, mode: int = 0o755):
    os.makedirs(folder, mode=mode, exist_ok=True)
    fd = os.open(folder, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX)
        yield
    finally:
        os.close(fd)
