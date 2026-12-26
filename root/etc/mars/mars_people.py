"""Who the people of this computer are, for the root helpers that act on accounts. A helper
imports this from its own folder, as it does mars_socket (see there). It is never run on its own.

person(name): the account of someone who can sign in to a desktop, else None. The name is also a
systemd instance and a file name, so only plain ones count (no slash, never a leading dot or dash).

set_up(name): what every account needs before its first desktop: Mars's shell, and Wi-Fi's group for
who isn't an administrator (root/apply.sh and the installer do this for the first account).
"""

import grp
import os
import pwd
import re
import subprocess

NAME = re.compile(r"[A-Za-z_][A-Za-z0-9_.-]{0,31}")
UIDS = range(1000, 60000)
NO_SIGN_IN = ("nologin", "false")
ADMINS = "wheel"
OLD_SHELL = "bash"
MARS_SHELL = "/usr/bin/zsh"
WIFI = "network"
TRIPWIRE = "/usr/lib/mars/root/tripwire"


def told(*command: str) -> None:
    subprocess.run(command, check=True, stdout=subprocess.DEVNULL)


def account(name: str) -> pwd.struct_passwd | None:
    try:
        return pwd.getpwnam(name)
    except KeyError:
        return None


def person(name: str) -> pwd.struct_passwd | None:
    if not NAME.fullmatch(name):
        return None
    found = account(name)
    if found is None or found.pw_uid not in UIDS or os.path.basename(found.pw_shell) in NO_SIGN_IN:
        return None
    return found


def everyone() -> list[str]:
    return [entry.pw_name for entry in pwd.getpwall() if person(entry.pw_name) is not None]


def members(group: str) -> list[str]:
    try:
        return grp.getgrnam(group).gr_mem
    except KeyError:
        return []


def is_last_administrator(name: str) -> bool:
    administrators = [member for member in members(ADMINS) if person(member) is not None]
    return administrators == [name]


def set_up(name: str) -> None:
    found = person(name)
    if found is None:
        return
    if os.path.basename(found.pw_shell) == OLD_SHELL and os.access(MARS_SHELL, os.X_OK):
        told("usermod", "--shell", MARS_SHELL, name)
    if name not in members(ADMINS) + members(WIFI):
        told(TRIPWIRE, "add", name, WIFI)
