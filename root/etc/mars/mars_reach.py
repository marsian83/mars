"""What other devices can reach here, on trusted networks and on public ones, for
/usr/lib/mars/root/firewall: the choices kept in CHOICES and the nftables table they make.

A helper imports this from its own folder, as mars_socket.py (beside this file) says. It is never
run on its own.

ufw has no notion of a network: a rule is for an address or an interface, and wlan0 is home in the
morning and a café at noon. So ufw keeps every allowance that is on for either kind of network,
and TABLE, in front of it, takes away what isn't for the network an interface is on. It only ever
closes: an accept in it ends its own chain and leaves the packet to ufw, a drop is final.

  chain input     what answers this computer's own connections passes, and lo; the interfaces of
                  trusted networks and those that are this computer's own (mars_networks.py: its
                  hotspot, a VPN, a container's bridge) go to "trusted", and every other one, one
                  that just appeared too, to "public"
  trusted, public everything open on that kind of network first, passed to ufw, then everything
                  closed on it, dropped: a port two rows share is open where either is

The table is replaced whole in one transaction, so nothing is let in between.

CHOICES is root's alone (0600): the names of the networks a person trusts are no other account's
business. {"trusted": [{"id", "name"}], "apps": {PROFILE: {"trusted", "public"}}, "ports": [{"id",
"name", "ports", "protocol", "trusted", "public"}], "rules": {ROW: {"trusted", "public"}}} (rules
added in a terminal, by the id of their row). No file means nobody chose yet: a machine
from before networks were told apart, which stays as it was until the first sign-in trusts what it
should ("seed"). One that can't be read is an error, never "nobody chose": no table would be made.
"""

import ipaddress
import json
import re
import subprocess
from collections.abc import Iterable
from pathlib import Path
from typing import NamedTuple

import mars_files

CHOICES = "/var/lib/mars/firewall-choices.json"
TABLE = "inet mars_firewall"
TRUSTED, PUBLIC = "trusted", "public"
PLACES = (TRUSTED, PUBLIC)
PROTOCOLS = ("tcp", "udp")
BOTH = "both"
HIGHEST_PORT = 65535
NAME_LENGTH = 60
INTERFACE = re.compile(r"[A-Za-z0-9_.:@-]{1,15}")
PORTS = re.compile(r"[0-9]{1,5}([:-][0-9]{1,5})?")
OTHER_PROTOCOLS = ("ah", "esp", "gre", "igmp", "ipv6")


class Choices(NamedTuple):
    trusted: dict[str, str]             # network id: its name
    apps: dict[str, dict[str, bool]]    # app profile: {trusted, public}
    ports: list[dict]                   # {id, name, ports, protocol, trusted, public}
    rules: dict[str, dict[str, bool]]   # a row of rules added in a terminal: {trusted, public}


class Opening(NamedTuple):
    """One thing let in: ports of a protocol, from a source, as nftables words it."""
    ports: str = ""         # "22", "41000-41255", "" for every one
    protocol: str = ""      # tcp, udp, "" for both
    source: str = ""
    destination: str = ""
    interface: str = ""
    family: str = ""        # IPv4 or IPv6 alone, "" for both


def empty() -> Choices:
    return Choices({}, {}, [], {})


def switches(entry: object) -> dict[str, bool]:
    return {place: entry[place] is True for place in PLACES}


def read() -> Choices | None:
    """The choices kept, None while nobody chose. ValueError when they can't be made sense of."""
    try:
        text = Path(CHOICES).read_text(encoding="utf-8")
    except FileNotFoundError:
        return None
    try:
        kept = json.loads(text)
        return Choices({entry["id"]: entry["name"] for entry in kept["trusted"]},
                       {app: switches(entry) for app, entry in kept["apps"].items()},
                       [{**{key: str(entry[key]) for key in ("id", "name", "ports", "protocol")},
                         **switches(entry)} for entry in kept["ports"]],
                       {row: switches(entry) for row, entry in kept["rules"].items()})
    except (KeyError, TypeError, AttributeError) as error:
        raise ValueError(f"{CHOICES}: {error}") from error


def write(choices: Choices) -> None:
    kept = {"trusted": [{"id": key, "name": name} for key, name in sorted(choices.trusted.items())],
            "apps": choices.apps, "ports": choices.ports, "rules": choices.rules}
    Path(CHOICES).parent.mkdir(parents=True, exist_ok=True)
    mars_files.written(CHOICES, json.dumps(kept, ensure_ascii=False, indent=1), 0o600)


def port_range(text: str) -> tuple[int, int] | None:
    """The first and last port of "8088", "27015:27030" or "27015-27030", else None."""
    if not PORTS.fullmatch(text):
        return None
    first, _, last = text.replace("-", ":").partition(":")
    low, high = int(first), int(last or first)
    return (low, high) if 1 <= low <= high <= HIGHEST_PORT else None


def of_profile(listed: str) -> list[Opening]:
    """The openings of a ufw app profile's ports= line: "41000:41255/tcp|53", "80,443/tcp"."""
    found = []
    for part in listed.split("|"):
        ports, _, protocol = part.strip().partition("/")
        found += [Opening(one.replace(":", "-"), protocol)
                  for one in ports.split(",")
                  if port_range(one) and protocol in ("", *PROTOCOLS)]
    return found


def address(text: str) -> str:
    """text as an nftables match on an address, "" for one that isn't an address."""
    try:
        network = ipaddress.ip_network(text, strict=False)
    except ValueError:
        return ""
    return "" if network.prefixlen == 0 else str(network)


def matches(opening: Opening) -> list[str]:
    parts = []
    if opening.interface:
        parts.append(f'iifname "{opening.interface}"')
    for direction, text in (("saddr", opening.source), ("daddr", opening.destination)):
        if text:
            parts.append(f"{'ip6' if ':' in text else 'ip'} {direction} {text}")
    if opening.family and not (opening.source or opening.destination):
        parts.append(f"meta nfproto {opening.family.lower()}")
    if opening.ports:
        protocols = opening.protocol or f"{{ {', '.join(PROTOCOLS)} }}"
        parts.append(f"meta l4proto {protocols} th dport {{ {opening.ports} }}")
    elif opening.protocol:
        parts.append(f"meta l4proto {opening.protocol}")
    return parts


def rule(opening: Opening, verdict: str) -> str:
    return " ".join([*matches(opening), verdict])


def names(interfaces: Iterable[str]) -> str:
    """The interfaces nftables can name, for a set. One it can't stays out, so is public."""
    return ", ".join(f'"{name}"' for name in sorted(interfaces) if INTERFACE.fullmatch(name))


def table(trusted: Iterable[str],
          entries: list[tuple[Opening, dict[str, bool]]]) -> str:
    """TABLE as nft reads it, replacing the one there. entries: what ufw lets in, and where."""
    chains = {place: [rule(opening, "accept") for opening, reached in entries if reached[place]]
              + [rule(opening, "drop") for opening, reached in entries if not reached[place]]
              for place in PLACES}
    first = ["type filter hook input priority filter - 5; policy accept;",
             "ct state established,related accept", 'iifname "lo" accept']
    if names(trusted):
        first.append(f"iifname {{ {names(trusted)} }} goto {TRUSTED}")
    first.append(f"goto {PUBLIC}")
    chains["input"] = first
    lines = [removal(), f"table {TABLE} {{"]
    for name, rules in chains.items():
        lines += [f"  chain {name} {{", *(f"    {text}" for text in rules), "  }"]
    return "\n".join([*lines, "}", ""])


def removal() -> str:
    """Creating it first makes deleting one that isn't there no error."""
    return f"table {TABLE} {{ }}\ndelete table {TABLE}"


def loaded(script: str) -> str:
    """ "ok", or what nft said went wrong."""
    run = subprocess.run(["nft", "-f", "-"], input=script, capture_output=True, text=True,
                         check=False)
    if run.returncode == 0:
        return "ok"
    said = [line for line in run.stderr.splitlines() if line.strip()]
    return said[0] if said else "nft failed"
