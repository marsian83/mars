#!/usr/bin/env python3
import json
import os
import re
import socket
import statistics
import sys
import time

USAGE = """usage: firstopen.py --front SOCK --log UI_LOG --pid PID [--rounds 5] [--release-wait S]
                    [--mode cold|warm|both] [--hold S] PANEL...   -> JSON on stdout"""

ARGS = sys.argv[1:]


def opt(name, default=None):
    if name in ARGS:
        i = ARGS.index(name)
        v = ARGS[i + 1]
        del ARGS[i:i + 2]
        return v
    return default


FRONT = opt("--front")
LOG = opt("--log")
PID = opt("--pid")
ROUNDS = int(opt("--rounds", "5"))
RELEASE_WAIT = float(opt("--release-wait", "3.5"))
MODE = opt("--mode", "both")
HOLD = float(opt("--hold", "0.8"))
PANELS = ARGS
if not FRONT or not LOG or not PANELS:
    sys.exit(USAGE)


def mem(pid):
    out = {}
    try:
        for line in open(f"/proc/{pid}/smaps_rollup"):
            k, _, v = line.partition(":")
            if k in ("Pss", "Private_Clean", "Private_Dirty", "Rss"):
                out[k] = int(v.split()[0]) / 1024
    except OSError:
        return None
    return {"pss": round(out["Pss"], 1), "private": round(out["Private_Clean"] + out["Private_Dirty"], 1)}


def hypr_events():
    s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    s.connect(f"{os.environ['XDG_RUNTIME_DIR']}/hypr/{os.environ['HYPRLAND_INSTANCE_SIGNATURE']}/.socket2.sock")
    return s


def wait_layer(sock, kind, ns, timeout):
    end = time.monotonic() + timeout
    buf = b""
    while True:
        left = end - time.monotonic()
        if left <= 0:
            return None
        sock.settimeout(left)
        try:
            chunk = sock.recv(65536)
        except socket.timeout:
            return None
        now = time.monotonic()
        buf += chunk
        *lines, buf = buf.split(b"\n")
        for line in lines:
            k, _, data = line.decode(errors="replace").partition(">>")
            if k == kind and data == ns:
                return now


def drain(sock):
    sock.settimeout(0.02)
    try:
        while sock.recv(65536):
            pass
    except (socket.timeout, BlockingIOError):
        pass


def send(*words):
    s = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)
    s.sendto("\0".join(words).encode(), FRONT)
    s.close()


def first_log_match_after(pos, pattern, timeout=3.0):
    end = time.monotonic() + timeout
    rx = re.compile(pattern)
    while time.monotonic() < end:
        with open(LOG, "rb") as f:
            f.seek(pos)
            data = f.read().decode(errors="replace")
        for line in data.splitlines():
            m = rx.search(line)
            if m:
                return m
        time.sleep(0.01)
    return None


def log_size():
    return os.path.getsize(LOG)


def one(sock, panel, ns):
    drain(sock)
    pos = log_size()
    t0 = time.monotonic()
    if panel == "osd":
        send("send", "osd", "show", "keyboard-brightness-symbolic", "Keyboard light off")
    else:
        send("open", panel)
    mapped = wait_layer(sock, "openlayer", ns, 5)
    r = {"mapped_ms": round((mapped - t0) * 1000, 2) if mapped else None}
    time.sleep(0.25)
    with open(LOG, "rb") as f:
        f.seek(pos)
        data = f.read().decode(errors="replace")
    ts = [float(x) for x in re.findall(rf"timing {re.escape(ns[5:])} present1 ([0-9.]+)", data)]
    r["presented_ms"] = round((min(ts) - t0) * 1000, 2) if ts else None
    for what in ("open", "swap1"):
        m = re.search(rf"timing {re.escape(ns[5:])} {what} ([0-9.]+)", data)
        r[f"{what}_ms"] = round((float(m.group(1)) - t0) * 1000, 2) if m else None
    made = first_log_match_after(pos, rf"timing {re.escape(panel)} made [0-9.]+ ([0-9.]+)ms", timeout=0.05)
    r["made_ms"] = float(made.group(1)) if made else None
    time.sleep(HOLD)
    r["mem_open"] = mem(PID) if PID else None
    drain(sock)
    if panel != "osd":
        send("close", panel)
    wait_layer(sock, "closelayer", ns, 3)
    return r


def stats(rows, key):
    v = [r[key] for r in rows if r.get(key) is not None]
    if not v:
        return None
    return {"median": round(statistics.median(v), 1), "worst": round(max(v), 1), "best": round(min(v), 1), "n": len(v)}


def main():
    sock = hypr_events()
    out = {"when": time.strftime("%Y-%m-%d %H:%M:%S"), "rounds": ROUNDS, "panels": {}}
    out["mem_start"] = mem(PID) if PID else None
    for panel in PANELS:
        ns = "mars-" + panel
        res = {}
        if MODE in ("cold", "both"):
            cold = []
            for _ in range(ROUNDS):
                time.sleep(RELEASE_WAIT)
                cold.append(one(sock, panel, ns))
            time.sleep(RELEASE_WAIT)
            res["cold"] = {"mapped": stats(cold, "mapped_ms"), "presented": stats(cold, "presented_ms"),
                           "made": stats(cold, "made_ms"), "raw": cold}
            res["mem_released"] = mem(PID) if PID else None
        if MODE in ("warm", "both"):
            warm = []
            one(sock, panel, ns)
            for _ in range(ROUNDS):
                time.sleep(0.4)
                warm.append(one(sock, panel, ns))
            res["warm"] = {"mapped": stats(warm, "mapped_ms"), "presented": stats(warm, "presented_ms"), "raw": warm}
        out["panels"][panel] = res
        print(panel, json.dumps({k: v for k, v in res.items() if k != "raw"}), file=sys.stderr, flush=True)
    print(json.dumps(out, indent=1))


if __name__ == "__main__":
    main()
