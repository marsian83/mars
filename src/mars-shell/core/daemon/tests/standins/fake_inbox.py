"""A stand-in inbox daemon (org.mars.Inbox.Demo) with made-up chats, to drive the shell's
inbox (panels/inbox) through every state without an account: pairing, connecting, signed
out, new messages, edits, deletions, reactions, a call that rings, connects and ends.

  python3 fake_inbox.py            runs it (any mars-shell with the inbox shows it: the dev host, or your own)
  python3 fake_inbox.py do WHAT    pair | connect | connecting | logout | ring | calling | active | endcall |
                                   message | edit | delete | open |
                                   typing | idle"""
import os, struct, subprocess, sys, time, zlib
from gi.repository import Gio, GLib

NAME, PATH, IFACE = "org.mars.Inbox.Demo", "/org/mars/Inbox", "org.mars.Inbox1"
XML = f"""<node><interface name="{IFACE}">
  <method name="ListChats"><arg direction="in" type="u"/><arg direction="in" type="s"/><arg direction="out" type="aa{{sv}}"/></method>
  <method name="GetChat"><arg direction="in" type="s"/><arg direction="out" type="a{{sv}}"/></method>
  <method name="ListMessages"><arg direction="in" type="s"/><arg direction="in" type="x"/><arg direction="in" type="u"/><arg direction="out" type="aa{{sv}}"/></method>
  <method name="Send"><arg direction="in" type="s"/><arg direction="in" type="s"/><arg direction="in" type="s"/><arg direction="out" type="s"/></method>
  <method name="SendText"><arg direction="in" type="s"/><arg direction="in" type="s"/><arg direction="in" type="s"/><arg direction="in" type="b"/><arg direction="out" type="s"/></method>
  <method name="ListArchived"><arg direction="in" type="u"/><arg direction="out" type="aa{{sv}}"/></method>
  <method name="Members"><arg direction="in" type="s"/><arg direction="out" type="a(ss)"/></method>
  <method name="Pin"><arg direction="in" type="s"/><arg direction="in" type="b"/></method>
  <method name="MuteStatus"><arg direction="in" type="s"/><arg direction="in" type="b"/></method>
  <method name="MutedStatuses"><arg direction="out" type="as"/></method>
  <method name="MuteChat"><arg direction="in" type="s"/><arg direction="in" type="x"/></method>
  <method name="Archive"><arg direction="in" type="s"/><arg direction="in" type="b"/></method>
  <method name="MarkUnread"><arg direction="in" type="s"/></method>
  <method name="Typing"><arg direction="in" type="s"/><arg direction="in" type="s"/></method>
  <method name="Edit"><arg direction="in" type="s"/><arg direction="in" type="s"/><arg direction="in" type="s"/></method>
  <method name="Delete"><arg direction="in" type="s"/><arg direction="in" type="s"/><arg direction="in" type="b"/></method>
  <method name="Forward"><arg direction="in" type="s"/><arg direction="in" type="s"/><arg direction="in" type="s"/><arg direction="out" type="s"/></method>
  <method name="Search"><arg direction="in" type="s"/><arg direction="in" type="s"/><arg direction="in" type="u"/><arg direction="out" type="a(sa{{sv}})"/></method>
  <method name="Star"><arg direction="in" type="s"/><arg direction="in" type="s"/><arg direction="in" type="b"/></method>
  <method name="Starred"><arg direction="in" type="u"/><arg direction="out" type="a(sa{{sv}})"/></method>
  <method name="Pins"><arg direction="in" type="s"/><arg direction="out" type="a(ss)"/></method>
  <method name="Played"><arg direction="in" type="s"/><arg direction="in" type="s"/></method>
  <method name="SendFile"><arg direction="in" type="s"/><arg direction="in" type="s"/><arg direction="in" type="s"/><arg direction="out" type="s"/></method>
  <method name="React"><arg direction="in" type="s"/><arg direction="in" type="s"/><arg direction="in" type="s"/></method>
  <method name="MarkRead"><arg direction="in" type="s"/></method>
  <method name="Viewing"><arg direction="in" type="s"/></method>
  <method name="Media"><arg direction="in" type="s"/><arg direction="in" type="s"/><arg direction="out" type="s"/></method>
  <method name="MediaAsked"><arg direction="in" type="s"/><arg direction="in" type="s"/><arg direction="out" type="s"/></method>
  <method name="MoreHistory"><arg direction="in" type="s"/></method>
  <method name="Logout"/>
  <method name="StartCall"><arg direction="in" type="s"/></method>
  <method name="Answer"/><method name="HangUp"/>
  <method name="Mute"><arg direction="in" type="b"/></method>
  <method name="Demo"><arg direction="in" type="s"/></method>
  <method name="ViewStatus"><arg direction="in" type="s"/></method>
  <method name="PostStatus"><arg direction="in" type="s"/><arg direction="in" type="u"/><arg direction="out" type="s"/></method>
  <method name="PostStatusFile"><arg direction="in" type="s"/><arg direction="in" type="s"/><arg direction="out" type="s"/></method>
  <method name="DeleteStatus"><arg direction="in" type="s"/></method>
  <method name="Vote"><arg direction="in" type="s"/><arg direction="in" type="s"/><arg direction="in" type="as"/></method>
  <method name="Press"><arg direction="in" type="s"/><arg direction="in" type="s"/><arg direction="in" type="u"/><arg direction="in" type="u"/><arg direction="out" type="s"/></method>
  <method name="SendPoll"><arg direction="in" type="s"/><arg direction="in" type="s"/><arg direction="in" type="as"/><arg direction="in" type="u"/><arg direction="out" type="s"/></method>
  <method name="SendContact"><arg direction="in" type="s"/><arg direction="in" type="s"/><arg direction="out" type="s"/></method>
  <method name="SendPlace"><arg direction="in" type="s"/><arg direction="in" type="d"/><arg direction="in" type="d"/><arg direction="in" type="s"/><arg direction="in" type="s"/><arg direction="out" type="s"/></method>
  <method name="ChatInfo"><arg direction="in" type="s"/><arg direction="out" type="a{{sv}}"/></method>
  <method name="Block"><arg direction="in" type="s"/><arg direction="in" type="b"/></method>
  <method name="Leave"><arg direction="in" type="s"/></method>
  <method name="InviteLink"><arg direction="in" type="s"/><arg direction="in" type="b"/><arg direction="out" type="s"/></method>
  <method name="SetExpiration"><arg direction="in" type="s"/><arg direction="in" type="u"/></method>
  <method name="ChangeMember"><arg direction="in" type="s"/><arg direction="in" type="s"/><arg direction="in" type="s"/></method>
  <method name="PinMessage"><arg direction="in" type="s"/><arg direction="in" type="s"/><arg direction="in" type="u"/></method>
  <method name="Record"><arg direction="in" type="s"/></method>
  <method name="StopRecording"><arg direction="in" type="b"/><arg direction="out" type="s"/></method>
  <method name="Password"><arg direction="in" type="s"/></method>
  <method name="StartVideoCall"><arg direction="in" type="s"/></method>
  <method name="Camera"><arg direction="in" type="b"/></method>
  <method name="ShareScreen"><arg direction="in" type="b"/></method>
  <method name="RaiseHand"><arg direction="in" type="b"/></method>
  <method name="CallReact"><arg direction="in" type="s"/></method>
  <method name="AddToCall"><arg direction="in" type="s"/></method>
  <method name="Folders"><arg direction="out" type="a(usu)"/></method>
  <method name="ViewingTopic"><arg direction="in" type="s"/><arg direction="in" type="u"/></method>
  <method name="MessageInfo"><arg direction="in" type="s"/><arg direction="in" type="s"/><arg direction="out" type="a(ssxxx)"/></method>
  <property name="State" type="s" access="read"/><property name="PairingCode" type="s" access="read"/>
  <property name="Account" type="s" access="read"/><property name="Unread" type="u" access="read"/>
  <property name="Call" type="a{{sv}}" access="read"/>
  <signal name="Message"><arg type="s"/><arg type="a{{sv}}"/></signal>
  <signal name="ChatChanged"><arg type="a{{sv}}"/></signal>
  <signal name="Status"><arg type="s"/><arg type="s"/><arg type="u"/></signal>
  <signal name="Deleted"><arg type="s"/><arg type="s"/></signal>
  <signal name="History"><arg type="s"/></signal>
  <signal name="Open"><arg type="s"/></signal>
  <signal name="Progress"><arg type="s"/><arg type="s"/><arg type="t"/><arg type="t"/></signal>
  <signal name="Activity"><arg type="s"/><arg type="a{{sv}}"/></signal>
</interface></node>"""

if len(sys.argv) > 2 and sys.argv[1] == "do":
    conn = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    conn.call_sync(NAME, PATH, IFACE, "Demo", GLib.Variant("(s)", (sys.argv[2],)), None, 0, 5000, None)
    sys.exit(0)

def clock():
    t = time.localtime()
    since_midnight = t.tm_hour * 3600 + t.tm_min * 60 + t.tm_sec
    return int(time.time()) + max(0, 7201 - since_midnight)


now = clock()
V = GLib.Variant
def chat_v(c): return {"id": V("s", c["id"]), "name": V("s", c["name"]), "group": V("b", c["group"]), "unread": V("u", c["unread"]),
                       "ts": V("x", c["ts"]), "last": V("s", c["last"]), "muted": V("b", c["muted"]), "archived": V("b", c.get("archived", False)), "picture": V("s", ""),
                       "pinned": V("b", c.get("pinned", False)), "marked": V("b", c.get("marked", False))}
def msg_v(m): return {"id": V("s", m["id"]), "sender": V("s", m["sender"]), "name": V("s", m["name"]), "me": V("b", m["me"]), "ts": V("x", m["ts"]),
                      "kind": V("s", m["kind"]), "text": V("s", m["text"]), "quoted": V("s", m.get("quoted", "")), "status": V("u", m.get("status", 1)), "media": V("s", m.get("media", "")), "reactions": V("s", m.get("reactions", "")),
                      "background": V("s", m.get("background", "")), "reacted": V("s", m.get("reacted", "")),
                      "album": V("s", m.get("album", "")), "latitude": V("d", m.get("latitude", 0.0)),
                      "longitude": V("d", m.get("longitude", 0.0)), "title": V("s", m.get("title", "")),
                      "starred": V("b", m.get("starred", False)), "topic": V("u", m.get("topic", 0)),
                      "gif": V("b", m.get("gif", False)), "thumb": V("s", m.get("thumb", "")),
                      "width": V("u", m.get("width", 0)), "height": V("u", m.get("height", 0))}
def m(i, who, me, ago, text, kind="text", **kw): return dict(id=f"m{i}", sender="" if me else who, name="" if me else who, me=me, ts=now - ago, kind=kind, text=text, **kw)
CHATS = [
    dict(id="alice@demo", name="Alice Smith", group=False, unread=2, ts=now - 60, last="Are we still on for Saturday?", muted=False),
    dict(id="trek@demo", name="Weekend Trek", group=True, unread=5, ts=now - 600, last="Dev: I'll bring the stove", muted=True),
    dict(id="bo@demo", name="Bo Lindqvist", group=False, unread=0, ts=now - 86400 * 2, last="You: Photo: the receipt", muted=False),
    dict(id="mum@demo", name="Mum", group=False, unread=0, ts=now - 86400 * 9, last="Voice message", muted=False),
]
MSGS = {
    "alice@demo": [m(1, "Alice Smith", False, 86400 + 4000, "Did you see the *forecast*?"), m(2, "", True, 86400 + 3900, "Yes. Rain till noon, then clear", status=3, reactions="👍 2 ❤️", reacted="👍"),
                  m(3, "Alice Smith", False, 86400 + 3800, "ok good"), m(4, "Alice Smith", False, 3700, "Photo", kind="image"),
                  m(5, "", True, 3600, "That ridge looks steep. Here's the route: https://example.org/routes/ridge_loop?v=2", status=3),
                  m(6, "", True, 3590, "😅", status=2), m(7, "Alice Smith", False, 200, "It's fine, _trust me_", quoted="That ridge looks steep. Here's the route"),
                  m(8, "Alice Smith", False, 60, "Are we still on for Saturday?")],
    "trek@demo": [m(1, "Dev", False, 900, "Who has the tent?", topic=1), m(2, "Grace Evans", False, 800, "Me. And the big tarp", topic=1), m(3, "Grace Evans", False, 790, "Voice message", kind="voice"),
                  m(4, "", True, 700, "I'll do food", status=2), m(5, "Dev", False, 600, "I'll bring the stove"),
                  m(6, "Grace Evans", False, 500, "Sticker", kind="sticker", quoted="I'll bring the stove"), m(7, "Dev", False, 400, "😂😂😂", quoted="Me. And the big tarp")],
    "bo@demo": [m(1, "Bo Lindqvist", False, 86400 * 2 + 100, "Can you send the receipt?"), m(2, "", True, 86400 * 2, "Photo: the receipt", kind="image", status=3)]
               + [m(10 + i, "Bo Lindqvist", False, 3000 - i, "Photo", kind="image", album="alb1") for i in range(5)]
               + [m(20, "", True, 2000, "Location", kind="location", status=3, latitude=28.6129, longitude=77.2295, title="India Gate")]
               + [m(21, "Bo Lindqvist", False, 1500, "GIF", kind="video", gif=True, width=480, height=360),
                  m(22, "", True, 1400, "Photo", kind="image", status=3, width=320, height=240)],
    "mum@demo": [m(1, "Mum", False, 86400 * 9, "Voice message", kind="voice"),
                 m(2, "Mum", False, 500, "Location", kind="location", latitude=18.9220, longitude=72.8347, title="Gateway of India")],
}
STATUS = "status@broadcast"
MUTED = set()
SEND_MS = 600

def png(w, h, rows):
    """An 8-bit RGB PNG from its rows of bytes (no Pillow needed)."""
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    raw = b"".join(b"\0" + row for row in rows)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))

def sample_photo():
    path = os.path.join(os.environ.get("XDG_RUNTIME_DIR", "/tmp"), "mars-inbox-demo-status.png")
    if not os.path.exists(path):
        w, h, cx, cy, r = 900, 1200, 450, 400, 150
        rows = []
        for y in range(h):
            row = bytearray(bytes((40 + y // 12, 90 + y // 20, 160 - y // 15)) * w)
            if abs(y - cy) <= r:
                half = int((r * r - (y - cy) ** 2) ** 0.5)
                row[3 * (cx - half):3 * (cx + half + 1)] = bytes((250, 200, 90)) * (2 * half + 1)
            rows.append(bytes(row))
        with open(path, "wb") as f:
            f.write(png(w, h, rows))
    return path
def sample_clip(kind):
    """A made-up moving test picture (ffmpeg's testsrc2): `mp4` a GIF as the apps send it
    (a silent H.264 video), `gif` a real GIF image, `thumb` the small preview that comes with one."""
    run = os.environ.get("XDG_RUNTIME_DIR", "/tmp")
    path = os.path.join(run, f"mars-inbox-demo-clip.{'jpg' if kind == 'thumb' else kind}")
    if not os.path.exists(path):
        size = "320x240" if kind == "gif" else "480x360"
        made = {"mp4": ["-c:v", "libx264", "-pix_fmt", "yuv420p", "-an"],
                "gif": ["-vf", "split[a][b];[a]palettegen[p];[b][p]paletteuse"],
                "thumb": ["-frames:v", "1", "-vf", "scale=40:-1"]}[kind]
        subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-f", "lavfi", "-i", f"testsrc2=size={size}:rate=20:duration=3", *made, path], check=True)
    return path
for clip in MSGS["bo@demo"]:
    if clip.get("gif"):
        clip.update(thumb=sample_clip("thumb"), media=sample_clip("mp4"))
    elif clip["id"] == "m22":
        clip.update(media=sample_clip("gif"))
MSGS[STATUS] = [
    dict(id="st1", sender="alice@demo", name="Alice Smith", me=False, ts=now - 5400, kind="text", text="Trek on Saturday! Who's in? 🥾", background="#5696ff"),
    dict(id="st2", sender="alice@demo", name="Alice Smith", me=False, ts=now - 1800, kind="image", text="Sunrise from the ridge", media=sample_photo()),
    dict(id="st3", sender="bo@demo", name="Bo Lindqvist", me=False, ts=now - 7200, kind="text", text="Back in Stockholm", background="#a62c71", status=3),
    dict(id="st4", sender="", name="", me=True, ts=now - 3000, kind="text", text="Packing list done ✅", background="#54c265"),
]
state = {"State": "connected", "PairingCode": "", "Account": "+00 demo", "call": {}}
conn = None

def props():
    unread = sum(c["unread"] for c in CHATS if not c["muted"])
    call = state["call"]
    call_v = {k: V({"incoming": "b", "video": "b", "muted": "b", "since": "x"}.get(k, "s"), v) for k, v in
              ({"id": "", "chat": "", "name": "", "picture": "", "state": "", "incoming": False, "video": False, "muted": False, "since": 0} | call).items()}
    return {"State": V("s", state["State"]), "PairingCode": V("s", state["PairingCode"]), "Account": V("s", state["Account"]),
            "Unread": V("u", unread), "Call": V("a{sv}", call_v)}

def changed(*names):
    p = props()
    conn.emit_signal(None, PATH, "org.freedesktop.DBus.Properties", "PropertiesChanged",
                     V("(sa{sv}as)", (IFACE, {n: p[n] for n in names}, [])))

def emit(signal, sig, *args): conn.emit_signal(None, PATH, IFACE, signal, V(sig, args))
def activity_v(person, name, what): return {"person": V("s", person), "name": V("s", name), "what": V("s", what)}
def chat(cid): return next(c for c in CHATS if c["id"] == cid)

def add(cid, message, unread=True):
    MSGS[cid].append(message); c = chat(cid)
    c["ts"], c["last"] = message["ts"], ("You: " if message["me"] else "") + message["text"]
    c["unread"] = 0 if message["me"] else c["unread"] + (1 if unread else 0)
    emit("Message", "(sa{sv})", cid, msg_v(message)); emit("ChatChanged", "(a{sv})", chat_v(c)); changed("Unread")

def set_call(**call): state["call"] = call; changed("Call")

def demo(what):
    if what == "pair": state.update(State="pairing", PairingCode="2@DEMOdemoDEMOdemo1234567890,abcdefghijklmnopqrstuvwxyz0123456789ABCDEFG=,HIJKLMNOPQRSTUVWXYZ0123456789abcdefghijk=,lmnop"); changed("State", "PairingCode")
    elif what == "connect": state.update(State="connected", PairingCode=""); changed("State", "PairingCode")
    elif what == "connecting": state.update(State="connecting", PairingCode=""); changed("State", "PairingCode")
    elif what == "logout": state.update(State="logged-out", PairingCode=""); changed("State")
    elif what == "ring": set_call(id="c1", chat="alice@demo", name="Alice Smith", state="ringing", incoming=True, since=clock())
    elif what == "calling": set_call(id="c1", chat="alice@demo", name="Alice Smith", state="calling", since=clock())
    elif what == "active": set_call(**(state["call"] | {"state": "active", "since": clock() - 133}))
    elif what == "endcall": set_call()
    elif what == "message": add("alice@demo", m(clock(), "Alice Smith", False, 0, "And bring the good coffee ☕"))
    elif what == "edit": mm = MSGS["alice@demo"][-1]; mm["text"] += " (edited)"; emit("Message", "(sa{sv})", "alice@demo", msg_v(mm))
    elif what == "delete": mm = MSGS["alice@demo"].pop(); emit("Deleted", "(ss)", "alice@demo", mm["id"])
    elif what == "open": emit("Open", "(s)", "alice@demo")
    elif what == "typing": emit("Activity", "(sa{sv})", "alice@demo", activity_v("alice@demo", "Alice Smith", "typing"))
    elif what == "idle": emit("Activity", "(sa{sv})", "alice@demo", activity_v("alice@demo", "Alice Smith", ""))
    elif what == "progress": emit("Progress", "(sstt)", "alice@demo", "m4", 50, 200)

def on_call(_c, _s, _p, _i, method, params, inv):
    a = params.unpack()
    out = None
    if method == "ListChats":
        q = a[1].lower()
        rows = sorted((c for c in CHATS if q in c["name"].lower() and not c.get("archived")),
                      key=lambda c: (not c.get("pinned"), -c["ts"]))[:a[0]]
        out = V("(aa{sv})", ([chat_v(c) for c in rows],))
    elif method == "GetChat":
        c = next((c for c in CHATS if c["id"] == a[0]), None)
        out = V("(a{sv})", (chat_v(c) if c else {},))
    elif method == "ListMessages":
        before = a[1] or 1 << 60
        rows = [x for x in MSGS.get(a[0], []) if x["ts"] <= before][-a[2]:]
        out = V("(aa{sv})", ([msg_v(x) for x in rows],))
    elif method == "ListArchived":
        out = V("(aa{sv})", ([chat_v(c) for c in CHATS if c.get("archived")][:a[0]],))
    elif method == "Members":
        out = V("(a(ss))", ([("dev@demo", "Dev"), ("grace@demo", "Grace Evans")] if chat(a[0])["group"] else [],))
    elif method in ("Pin", "Archive"):
        c = chat(a[0]); c["archived" if method == "Archive" else "pinned"] = a[1]
        emit("ChatChanged", "(a{sv})", chat_v(c))
    elif method == "MuteChat":
        c = chat(a[0]); c["muted"] = a[1] != 0; emit("ChatChanged", "(a{sv})", chat_v(c)); changed("Unread")
    elif method == "MarkUnread":
        c = chat(a[0]); c["marked"] = True; emit("ChatChanged", "(a{sv})", chat_v(c))
    elif method == "Edit":
        mm = next(x for x in MSGS[a[0]] if x["id"] == a[1]); mm["text"] = a[2]; emit("Message", "(sa{sv})", a[0], msg_v(mm))
    elif method == "Delete":
        mm = next(x for x in MSGS[a[0]] if x["id"] == a[1])
        if a[2]:
            mm.update(kind="deleted", text=""); emit("Message", "(sa{sv})", a[0], msg_v(mm))
        else:
            MSGS[a[0]].remove(mm); emit("Deleted", "(ss)", a[0], a[1])
    elif method == "Forward":
        mm = next(x for x in MSGS[a[0]] if x["id"] == a[1]); mid = f"w{int(time.time() * 1000)}"
        add(a[2], dict(mm, id=mid, sender="", name="", me=True, ts=clock(), status=1)); out = V("(s)", (mid,))
    elif method == "Search":
        q = a[1].lower()
        hits = [(cid, x) for cid, xs in MSGS.items() if cid != STATUS and (not a[0] or cid == a[0]) for x in xs if q in x["text"].lower()]
        out = V("(a(sa{sv}))", ([(cid, msg_v(x)) for cid, x in sorted(hits, key=lambda h: -h[1]["ts"])[:a[2]]],))
    elif method == "Starred":
        hits = [(cid, x) for cid, xs in MSGS.items() for x in xs if x.get("starred")]
        out = V("(a(sa{sv}))", ([(cid, msg_v(x)) for cid, x in hits][:a[0]],))
    elif method == "Star":
        mm = next(x for x in MSGS[a[0]] if x["id"] == a[1]); mm["starred"] = a[2]; emit("Message", "(sa{sv})", a[0], msg_v(mm))
    elif method == "Folders": out = V("(a(usu))", ([(1, "Trips", 5), (2, "Family", 0)],))
    elif method == "Press": out = V("(s)", (f"Pressed {a[2]},{a[3]}",))
    elif method in ("SendPoll", "SendContact", "SendPlace"):
        mid = f"{method[4].lower()}{int(time.time() * 1000)}"
        kind, text, extra = {"SendPoll": ("poll", "Poll", {"title": a[1] if method == "SendPoll" else ""}),
                             "SendContact": ("contact", "Contact", {}),
                             "SendPlace": ("location", "Location", {})}[method]
        if method == "SendPlace":
            extra = {"latitude": a[1], "longitude": a[2], "title": a[3]}
        add(a[0], dict(id=mid, sender="", name="", me=True, ts=clock(), kind=kind, text=text, status=1, **extra))
        out = V("(s)", (mid,))
    elif method == "ChatInfo":
        c = chat(a[0])
        members = [("dev@demo", "Dev", "admin", ""), ("grace@demo", "Grace Evans", "member", ""), ("me@demo", "You", "you owner", "")]
        info = {"id": V("s", c["id"]), "name": V("s", c["name"]), "group": V("b", c["group"]), "about": V("s", " Out on the hills "),
                "number": V("s", "" if c["group"] else "+00 5550 1234"), "picture": V("s", ""), "business": V("b", False),
                "blocked": V("b", c.get("blocked", False)), "expiration": V("u", c.get("expiration", 0)),
                "created": V("x", now - 86400 * 400 if c["group"] else 0), "creator": V("s", "Dev" if c["group"] else ""),
                "members": V("a(ssss)", members if c["group"] else []), "admin": V("b", c["group"]),
                "announce": V("b", False), "locked": V("b", False)}
        out = V("(a{sv})", (info,))
    elif method == "Block": chat(a[0])["blocked"] = a[1]
    elif method == "SetExpiration": chat(a[0])["expiration"] = a[1]
    elif method == "InviteLink": out = V("(s)", ("https://chat.example/invite/demo",))
    elif method == "StopRecording": out = V("(s)", (f"r{int(time.time() * 1000)}" if a[0] else "",))
    elif method == "Pins": out = V("(a(ss))", ([],))
    elif method in ("SendText", "Send") and a[1] == "!fail":
        return inv.return_dbus_error("org.mars.Inbox.Error", "not sent: made to fail")
    elif method in ("SendText", "Send"):
        mid = f"s{int(time.time() * 1000)}"
        q = next((x["text"] for x in MSGS[a[0]] if x["id"] == a[2]), "")
        GLib.timeout_add(SEND_MS, lambda c=a[0], d=dict(id=mid, sender="", name="", me=True, ts=clock(), kind="text",
                                                         text=a[1], status=1, quoted=q): add(c, d) and False)
        def tick(status, cid=a[0]):
            sent = next((x for x in MSGS[cid] if x["id"] == mid), None)
            if sent is not None:
                sent["status"] = status
            emit("Status", "(ssu)", cid, mid, status)
            return False
        GLib.timeout_add(900, tick, 2)
        GLib.timeout_add(2200, tick, 3)
        out = V("(s)", (mid,))
    elif method == "SendFile":
        mid = f"f{int(time.time() * 1000)}"
        add(a[0], dict(id=mid, sender="", name="", me=True, ts=clock(), kind="image", text=("Photo: " + a[2]) if a[2] else "Photo", status=1, media=a[1]))
        out = V("(s)", (mid,))
    elif method == "MuteStatus":
        (MUTED.add if a[1] else MUTED.discard)(a[0])
    elif method == "MutedStatuses": out = V("(as)", (sorted(MUTED),))
    elif method == "React":
        mm = next(x for x in MSGS[a[0]] if x["id"] == a[1]); mm["reacted"] = a[2]
        mm["reactions"] = (a[2] + " " + mm.get("reactions", "")).strip() if a[2] else mm.get("reactions", "")
        emit("Message", "(sa{sv})", a[0], msg_v(mm))
    elif method == "MarkRead":
        c = chat(a[0]); c["unread"] = 0; c["marked"] = False; emit("ChatChanged", "(a{sv})", chat_v(c)); changed("Unread")
    elif method in ("Media", "MediaAsked"):
        mm = next((x for x in MSGS.get(a[0], []) if x["id"] == a[1]), {})
        out = V("(s)", (mm.get("media") or (sample_photo() if mm.get("kind") == "image" else ""),))
    elif method == "ViewStatus":
        mm = next(x for x in MSGS[STATUS] if x["id"] == a[0]); mm["status"] = 3
        emit("Message", "(sa{sv})", STATUS, msg_v(mm))
    elif method == "PostStatus":
        mid = f"st{int(time.time() * 1000)}"
        add_status = dict(id=mid, sender="", name="", me=True, ts=clock(), kind="text", text=a[0], background=f"#{a[1]:06x}")
        MSGS[STATUS].append(add_status); emit("Message", "(sa{sv})", STATUS, msg_v(add_status))
        out = V("(s)", (mid,))
    elif method == "PostStatusFile":
        mid = f"st{int(time.time() * 1000)}"
        add_status = dict(id=mid, sender="", name="", me=True, ts=clock(), kind="image", text=a[1], media=a[0])
        MSGS[STATUS].append(add_status); emit("Message", "(sa{sv})", STATUS, msg_v(add_status))
        out = V("(s)", (mid,))
    elif method == "DeleteStatus":
        MSGS[STATUS] = [x for x in MSGS[STATUS] if x["id"] != a[0]]; emit("Deleted", "(ss)", STATUS, a[0])
    elif method == "MessageInfo":
        out = V("(a(ssxxx))", ([("alice@demo", "Alice Smith", now - 2000, now - 1900, 0), ("bo@demo", "Bo Lindqvist", now - 2500, now - 2400, 0)],))
    elif method == "StartCall":
        c = chat(a[0]); set_call(id="c2", chat=c["id"], name=c["name"], state="calling", since=clock())
        GLib.timeout_add(2500, lambda: state["call"] and set_call(**(state["call"] | {"state": "connecting"})) or False)
        GLib.timeout_add(4000, lambda: state["call"] and set_call(**(state["call"] | {"state": "active", "since": clock()})) or False)
    elif method == "Answer":
        set_call(**(state["call"] | {"state": "connecting"}))
        GLib.timeout_add(1200, lambda: state["call"] and set_call(**(state["call"] | {"state": "active", "since": clock()})) or False)
    elif method == "HangUp": set_call()
    elif method == "Mute": set_call(**(state["call"] | {"muted": a[0]}))
    elif method == "Logout": demo("logout")
    elif method == "Demo": demo(a[0])
    inv.return_value(out)

def on_get(_c, _s, _p, _i, name): return props()[name]

def on_bus(c, _name):
    global conn
    conn = c
    c.register_object(PATH, Gio.DBusNodeInfo.new_for_xml(XML).interfaces[0], on_call, on_get, None)

import os
open(os.environ["XDG_RUNTIME_DIR"] + "/mars-inbox-fake.pid", "w").write(str(os.getpid()))
Gio.bus_own_name(Gio.BusType.SESSION, NAME, 0, on_bus, None, lambda *_: sys.exit(1))
GLib.MainLoop().run()
