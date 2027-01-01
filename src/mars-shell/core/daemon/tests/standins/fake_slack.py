"""A stand-in Slack daemon with a made-up workspace, to drive the shell's inbox through
Slack's pieces without an account: replies (a followed one with something new, one not
followed, one also sent to the channel), the Threads and Activity rows, custom emoji in words
and reactions, named links, a channel mention, the workspace sign-in, people's availability
(told only for the people watched) and your own status; channels to browse, join and make,
scheduled messages, a huddle, and each chat's new replies in followed threads.

It takes the bus name a Slack account has, so it only runs on a private session bus
(`dbus-run-session`), never on yours, where a real core would show it as an account.

  dbus-run-session -- python3 fake_slack.py      runs it (with a core started in the same bus)
  MARS_FAKE_SLACK=Slack2 python3 fake_slack.py   a second workspace (its Account is taken)
  python3 fake_slack.py do WHAT                  sign-in | sign-in-none | connect | reply |
                                                 broadcast | message | mention | open-replies |
                                                 typing | idle | alice-away | huddle
                                                 (MARS_FAKE_SLACK picks which one is told)"""
import os, struct, sys, time, zlib
from gi.repository import Gio, GLib

SERVICE = os.environ.get("MARS_FAKE_SLACK", "Slack")
NAME, PATH, IFACE = f"org.mars.Inbox.{SERVICE}", "/org/mars/Inbox", "org.mars.Inbox1"
S, B, U, X = "s", "b", "u", "x"
METHODS = {
    "ListChats": ("us", "aa{sv}"), "GetChat": ("s", "a{sv}"), "ListMessages": ("sxu", "aa{sv}"),
    "ListReplies": ("ssxu", "aa{sv}"), "SendText": ("sssb", "s"), "SendReply": ("sssb", "s"),
    "SendReplyFile": ("ssssb", "s"), "SendFile": ("sss", "s"), "MarkRead": ("s", ""),
    "MarkRepliesRead": ("ss", ""), "Viewing": ("s", ""), "ViewingReplies": ("ss", ""),
    "Follow": ("ssb", ""), "Typing": ("ss", ""), "React": ("sss", ""), "Reactors": ("ss", "a(sas)"),
    "Edit": ("sss", ""), "Delete": ("ssb", ""), "Media": ("ss", "s"), "MediaAsked": ("ss", "s"),
    "MoreHistory": ("s", ""), "Pins": ("s", "a(ss)"), "Members": ("s", "a(ss)"),
    "Folders": ("", "a(usu)"), "ListFolder": ("uu", "aa{sv}"), "ListArchived": ("u", "aa{sv}"),
    "Workspaces": ("", "a(ssss)"), "ChooseWorkspace": ("s", ""), "Logout": ("", ""), "Demo": ("s", ""),
    "ChatInfo": ("s", "a{sv}"), "Watch": ("as", ""), "Availability": ("as", "a{sa{sv}}"),
    "SetPresence": ("b", ""), "PauseNotifications": ("u", ""), "SetStatus": ("ssx", ""),
    "StatusChoices": ("", "a(sssx)"), "EmojiFile": ("s", "s"),
    "Browse": ("su", "aa{sv}"), "Join": ("s", ""), "CreateChannel": ("sbs", "s"), "Leave": ("s", ""),
    "DescribeGroup": ("sss", ""), "ChangeMember": ("sss", ""), "ScheduleSend": ("sssx", "s"),
    "Reschedule": ("sx", ""), "HuddleLink": ("s", "s"), "FindChats": ("su", "aa{sv}"),
}
SIGNALS = {"Message": "sa{sv}", "ChatChanged": "a{sv}", "Status": "ssu", "Deleted": "ss", "History": "s",
           "Open": "s", "OpenReplies": "ss", "Activity": "sa{sv}", "Availability": "sa{sv}"}


def xml():
    def args(sig, direction):
        out, types = [], GLib.Variant.split_signature(f"({sig})") if sig else []
        for t in types:
            out.append(f'<arg direction="{direction}" type="{t}"/>' if direction else f'<arg type="{t}"/>')
        return "".join(out)
    methods = "".join(f'<method name="{n}">{args(i, "in")}{args(o, "out")}</method>' for n, (i, o) in METHODS.items())
    signals = "".join(f'<signal name="{n}">{args(sig, "")}</signal>' for n, sig in SIGNALS.items())
    props = "".join(f'<property name="{n}" type="{t}" access="read"/>' for n, t in PROPS.items())
    return f'<node><interface name="{IFACE}">{methods}{signals}{props}</interface></node>'


PROPS = {"State": "s", "PairingCode": "s", "Account": "s", "Unread": "u", "Call": "a{sv}", "Title": "s", "Picture": "s",
         "Me": "a{sv}"}

if len(sys.argv) > 2 and sys.argv[1] == "do":
    conn = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    conn.call_sync(NAME, PATH, IFACE, "Demo", GLib.Variant("(s)", (sys.argv[2],)), None, 0, 5000, None)
    sys.exit(0)

bus = os.environ.get("DBUS_SESSION_BUS_ADDRESS", "")
if bus in ("", f"unix:path=/run/user/{os.getuid()}/bus"):
    sys.exit("fake_slack.py runs only on a private bus: dbus-run-session -- python3 fake_slack.py")

RUN = os.environ.get("XDG_RUNTIME_DIR", "/tmp")


def png(path, w, h, colour, round_=False):
    if os.path.exists(path):
        return path
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    rows = []
    for y in range(h):
        row = bytearray()
        for x in range(w):
            inside = not round_ or (x - w / 2 + 0.5) ** 2 + (y - h / 2 + 0.5) ** 2 <= (w / 2) ** 2
            row += bytes(colour if inside else (255, 255, 255))
        rows.append(b"\0" + bytes(row))
    data = (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(b"".join(rows))) + chunk(b"IEND", b""))
    with open(path, "wb") as f:
        f.write(data)
    return path


def picture(name, colour, size=64, round_=False):
    return png(os.path.join(RUN, f"mars-fake-slack-{name}.png"), size, size, colour, round_)


PARROT = picture("partyparrot", (220, 60, 160), 32, True)
SHIPIT = picture("shipit", (60, 160, 90), 32)
MADEUP_ICON = picture("madeup", (90, 50, 120))
OTHER_ICON = picture("othercorp", (40, 110, 170))
PHOTO = picture("photo", (200, 170, 90), 320)
FACES = {"U0ALICE": ("Alice Smith", picture("alice", (230, 140, 90), 64, True)),
         "U0FRANK": ("Frank Miller", picture("frank", (90, 140, 230), 64, True)),
         "U0GRACE": ("Grace Evans", picture("grace", (120, 200, 140), 64, True))}
EMOJI = [(":partyparrot:", PARROT), (":shipit:", SHIPIT)]
WORKSPACES = [("T0MADEUP", "Made-up Works", "madeup.slack.com", MADEUP_ICON),
              ("T0OTHER", "Other Corp", "othercorp.slack.com", OTHER_ICON)]
mine = WORKSPACES[1] if SERVICE != "Slack" else WORKSPACES[0]
state = {"State": "connected", "Account": mine[2], "Title": mine[1], "Picture": mine[3], "workspaces": WORKSPACES}

def clock():
    t = time.localtime()
    since_midnight = t.tm_hour * 3600 + t.tm_min * 60 + t.tm_sec
    return int(time.time()) + max(0, 7201 - since_midnight)


now = clock()
V = GLib.Variant
count = [0]


def ts(ago):
    count[0] += 1
    return f"{now - ago}.{count[0]:06d}"


def chat(cid, name, kind, ago, last, unread=0, mentioned=False, person="", pinned=False, muted=False, loud=False,
         about="", members=0):
    return dict(id=cid, name=name, kind=kind, group=kind not in ("dm",), ts=now - ago, last=last, unread=unread,
                mentioned=mentioned, person=person, pinned=pinned, muted=muted, loud=loud,
                picture=FACES[person][1] if person else "", about=about, members=members, huddle=False)


CHATS = [
    chat("~threads", "Threads", "threads", 30, "Frank: I'll take the second half", unread=1, pinned=True),
    chat("~activity", "Activity", "activity", 40, "Alice mentioned you in #design", unread=1, pinned=True),
    chat("~scheduled", "Scheduled", "scheduled", 50, "You: Standup notes are in the doc", pinned=True),
    chat("C0GENERAL", "general", "channel", 30, "Frank: I'll take the second half", unread=2, members=3),
    chat("C0DESIGN", "design", "channel", 40, "Alice: @you can you look at the icons?", unread=1, mentioned=True),
    chat("G0LEADS", "leads", "private", 7200, "Grace: Minutes are up", unread=1, loud=True),
    chat("D0ALICE", "Alice Smith", "dm", 300, "Lunch at one?", unread=1, person="U0ALICE"),
    chat("D0FRANK", "Frank Miller", "dm", 86400, "You: Thanks!", person="U0FRANK"),
    chat("G0MPIM", "Alice, Frank", "group-dm", 86400 * 3, "Frank: works for me"),
]


UNJOINED = [
    chat("C0RANDOM", "random", "channel", 9000, "Grace: Cake in the kitchen", about="Anything goes", members=42),
    chat("C0RELEASE", "release", "channel", 20000, "Frank: v2 is out", about="Release talk", members=7),
]


def msg(sender, ago, text, **kw):
    made = dict(id=ts(ago), sender=sender, name=FACES.get(sender, ("",))[0], me=sender == "", ts=now - ago,
                kind="text", text=text)
    made.update(kw)
    return made


def summary(parent, replies):
    people = []
    for r in reversed(replies):
        who = FACES.get(r["sender"], ("You", ""))
        if who not in people:
            people.append(who)
    parent.update(replies=len(replies), repliers=people[:5], last_reply=replies[-1]["ts"] if replies else 0)


launch = msg("U0GRACE", 5400, "Launch checklist is in the doc :partyparrot: who takes QA?", emoji=EMOJI,
             reactions=":partyparrot: 3 👍 2", reacted=":partyparrot:", yours=[":partyparrot:", "👍"],
             following=True, unread_replies=1)
notes = msg("U0ALICE", 3600, "See the release notes before Friday", links=[("release notes", "https://example.org/notes")])
moved = msg("U0FRANK", 1800, "Icons moved to #design, ship it :shipit:", mentions=["design"],
            mention_ids=["C0DESIGN"], emoji=EMOJI, following=False, unread_replies=0)
REPLIES = {
    launch["id"]: [msg("U0FRANK", 5000, "I can take the first half"),
                   msg("", 4000, "Great, I'll do the rest"),
                   msg("U0ALICE", 30, "I'll take the second half then", in_chat=True)],
    moved["id"]: [msg("U0GRACE", 1500, "Looks good")],
}
for parent_id, replies in REPLIES.items():
    for r in replies:
        r["parent"] = parent_id
summary(launch, REPLIES[launch["id"]])
summary(moved, REPLIES[moved["id"]])
broadcast = REPLIES[launch["id"]][-1]
design_ask = msg("U0ALICE", 40, "@you can you look at the icons?", mentions=["you"], mention_ids=["U0YOU"])
MSGS = {
    "C0GENERAL": [launch, notes, moved, broadcast],
    "C0DESIGN": [msg("U0GRACE", 7000, "New icon set is up", kind="image", media=PHOTO), design_ask],
    "G0LEADS": [msg("U0GRACE", 7200, "Minutes are up")],
    "D0ALICE": [msg("U0ALICE", 600, "Hi!"), msg("", 500, "Hey"),
               msg("U0ALICE", 400, "", kind="voice", clip=True, seconds=14, length="0:14",
                   transcript="Quick one: the vendor call moved to Thursday, can you bring the numbers?"),
               msg("U0ALICE", 300, "Lunch at one?", org="Northwind Partners")],
    "D0FRANK": [msg("U0FRANK", 86400 + 60, "Sent the numbers"), msg("", 86400, "Thanks!")],
    "G0MPIM": [msg("U0FRANK", 86400 * 3, "works for me")],
}


def elsewhere(m, origin, **kw):
    return dict(m, origin=origin, origin_name="#" + chat_of(origin)["name"], **kw)


def chat_of(cid):
    return next(c for c in CHATS + UNJOINED if c["id"] == cid)


SCHEDULED = [elsewhere(msg("", 50, "Standup notes are in the doc"), "C0GENERAL", scheduled=clock() + 86400)]


def listed():
    MSGS["~threads"] = [elsewhere(launch, "C0GENERAL")]
    MSGS["~scheduled"] = SCHEDULED
    MSGS["~activity"] = [
        elsewhere(dict(design_ask, id="a-" + design_ask["id"]), "C0DESIGN", activity="mention"),
        elsewhere(dict(notes, id="a-" + notes["id"], reactions="✅", text="See the release notes before Friday"),
                  "C0GENERAL", activity="reaction"),
        elsewhere(dict(broadcast, id="a-" + broadcast["id"]), "C0GENERAL", activity="reply"),
    ]


listed()

AVAILABILITY = {
    "U0ALICE": dict(presence="active"),
    "U0FRANK": dict(presence="away", status_emoji=":shipit:", status_emoji_file=SHIPIT, status_text="In a meeting",
                   status_until=now + 3600),
    "U0GRACE": dict(presence="active", paused=True),
}
ME = dict(presence="active", away_by_hand=False, paused_until=0, emoji="", emoji_file="", text="", until=0)
CHOICES = [("📅", "In a meeting", "1 hour", 3600), (":shipit:", "Shipping", "Today", 5000)]
watched = []
pauses_to_refuse = []
AVAILABILITY_TYPES = {"presence": S, "paused": B, "huddling": B, "status_emoji": S, "status_emoji_file": S,
                      "status_text": S, "status_until": X}
ME_TYPES = {"presence": S, "away_by_hand": B, "paused_until": X, "emoji": S, "emoji_file": S, "text": S, "until": X}


def availability_v(person):
    known = AVAILABILITY.get(person, {})
    return {k: V(t, known.get(k, {S: "", B: False, X: 0}[t])) for k, t in AVAILABILITY_TYPES.items()}


def me_changed(**fields):
    ME.update(fields)
    changed("Me")

TYPES = {"replies": U, "unread_replies": U, "last_reply": X, "status": U, "following": B, "in_chat": B, "me": B,
         "ts": X, "scheduled": X, "clip": B, "seconds": U, "repliers": "a(ss)", "emoji": "a(ss)", "links": "a(ss)", "yours": "as", "mentions": "as",
         "mention_ids": "as"}


def msg_v(m):
    out = {k: V(TYPES.get(k, S), v) for k, v in m.items()}
    for key, kind in (("parent", S), ("in_chat", B), ("status", U), ("quoted", S), ("reactions", S),
                      ("reacted", S), ("media", S), ("origin", S), ("origin_name", S), ("activity", S)):
        out.setdefault(key, V(kind, {S: "", B: False, U: 1}[kind]))
    return out


def new_replies(cid):
    waiting = [p for p in MSGS.get(cid, []) if p.get("following") and p.get("unread_replies") and not p.get("origin")]
    theirs = [r for p in waiting for r in REPLIES.get(p["id"], []) if not r["me"]]
    newest = max(theirs, key=lambda r: r["ts"], default=None)
    if newest is None:
        return {"replies_unread": V(U, 0), "replies_ts": V(X, 0), "replies_line": V(S, ""), "replies_parent": V(S, "")}
    return {"replies_unread": V(U, sum(p["unread_replies"] for p in waiting)), "replies_ts": V(X, newest["ts"]),
            "replies_line": V(S, f"{newest['name']}: {newest['text']}"), "replies_parent": V(S, newest["parent"])}


def chat_v(c):
    out = {"id": V(S, c["id"]), "name": V(S, c["name"]), "kind": V(S, c["kind"]), "group": V(B, c["group"]),
           "unread": V(U, c["unread"]), "ts": V(X, c["ts"]), "last": V(S, c["last"]), "muted": V(B, c["muted"]),
           "mentioned": V(B, c["mentioned"]), "pinned": V(B, c["pinned"]), "picture": V(S, c["picture"]),
           "person": V(S, c["person"]), "archived": V(B, False), "marked": V(B, False), "loud": V(B, c["loud"]),
           "about": V(S, c["about"]), "members": V(U, c["members"]), "huddle": V(B, c["huddle"])}
    out.update(new_replies(c["id"]))
    return out


conn = None


def props():
    unread = sum(1 for c in CHATS if c["unread"] and not c["muted"])
    return {"State": V(S, state["State"]), "PairingCode": V(S, ""), "Account": V(S, state["Account"]),
            "Unread": V(U, unread), "Call": V("a{sv}", {}), "Title": V(S, state["Title"]),
            "Picture": V(S, state["Picture"]), "Me": V("a{sv}", {k: V(t, ME[k]) for k, t in ME_TYPES.items()})}


def changed(*names):
    p = props()
    conn.emit_signal(None, PATH, "org.freedesktop.DBus.Properties", "PropertiesChanged",
                     V("(sa{sv}as)", (IFACE, {n: p[n] for n in names}, [])))


def emit(signal, *args):
    conn.emit_signal(None, PATH, IFACE, signal, V(f"({SIGNALS[signal]})", args))


def find(cid, mid):
    for m in MSGS.get(cid, []):
        if m["id"] == mid:
            return m
    for replies in REPLIES.values():
        for r in replies:
            if r["id"] == mid:
                return r
    return None


def came(cid, m):
    c = chat_of(cid)
    c["ts"], c["last"] = m["ts"], ("You: " if m["me"] else f"{m['name']}: ") + m["text"]
    if not m["me"]:
        c["unread"] += 1
    emit("Message", cid, msg_v(m))
    emit("ChatChanged", chat_v(c))
    changed("Unread")


def reply_came(cid, parent_id, m):
    m["parent"] = parent_id
    REPLIES.setdefault(parent_id, []).append(m)
    parent = find(cid, parent_id)
    summary(parent, REPLIES[parent_id])
    if not m["me"] and parent.get("following"):
        parent["unread_replies"] = parent.get("unread_replies", 0) + 1
    emit("Message", cid, msg_v(m))
    emit("Message", cid, msg_v(parent))
    if m.get("in_chat"):
        MSGS[cid].append(m)
        came(cid, m)
    else:
        emit("ChatChanged", chat_v(chat_of(cid)))
    listed()
    emit("Message", "~threads", msg_v(MSGS["~threads"][0]))


def page(rows, before, limit):
    top = before or 1 << 60
    rows = sorted((r for r in rows if r["ts"] <= top), key=lambda r: r["ts"])
    return rows[-limit:] if limit else rows


def activity_v(parent, what):
    return {key: V(S, value) for key, value in dict(
        parent=parent, person="U0FRANK", name="Frank Miller", what=what).items()}


def demo(what):
    if what == "sign-in":
        state.update(State="sign-in", workspaces=WORKSPACES); changed("State")
    elif what == "sign-in-none":
        state.update(State="sign-in", workspaces=[]); changed("State")
    elif what == "connect":
        state.update(State="connected"); changed("State"); emit("History", "")
    elif what == "reply":
        reply_came("C0GENERAL", launch["id"], msg("U0FRANK", 0, "Done with my half :shipit:", emoji=EMOJI))
    elif what == "broadcast":
        reply_came("C0GENERAL", launch["id"], msg("U0GRACE", 0, "QA is done for everyone", in_chat=True))
    elif what == "message":
        m = msg("U0ALICE", 0, "Back from lunch"); MSGS["D0ALICE"].append(m); came("D0ALICE", m)
    elif what == "mention":
        m = msg("U0FRANK", 0, "@you see the new list", mentions=["you"], mention_ids=["U0YOU"])
        MSGS["C0DESIGN"].append(m); came("C0DESIGN", m)
    elif what == "open-replies":
        emit("Open", "C0GENERAL"); emit("OpenReplies", "C0GENERAL", launch["id"])
    elif what == "typing":
        emit("Activity", "C0GENERAL", activity_v("", "typing"))
    elif what == "idle":
        emit("Activity", "C0GENERAL", activity_v("", ""))
    elif what == "reply-typing":
        emit("Activity", "C0GENERAL", activity_v(launch["id"], "typing"))
    elif what == "reply-idle":
        emit("Activity", "C0GENERAL", activity_v(launch["id"], ""))
    elif what == "huddle":
        c = chat_of("C0GENERAL"); c["huddle"] = not c["huddle"]; emit("ChatChanged", chat_v(c))
    elif what == "paused-6h":
        me_changed(paused_until=int(time.time()) + 6 * 3600)
    elif what == "refuse-a-pause":
        pauses_to_refuse.append(True)
    elif what == "alice-away":
        AVAILABILITY["U0ALICE"].update(presence="away", paused=True)
        if "U0ALICE" in watched:
            emit("Availability", "U0ALICE", availability_v("U0ALICE"))


def sent(cid, text, parent="", in_chat=False, kind="text", media=""):
    m = msg("", 0, text, kind=kind, media=media, status=1)
    if parent:
        m["in_chat"] = in_chat
        GLib.timeout_add(500, lambda: reply_came(cid, parent, m) and False)
    else:
        MSGS[cid].append(m)
        GLib.timeout_add(500, lambda: came(cid, m) and False)
    return m["id"]


def react(cid, mid, emoji):
    m = find(cid, mid)
    yours = list(m.get("yours", []))
    (yours.remove if emoji in yours else yours.append)(emoji)
    counts = {}
    for word in m.get("reactions", "").split():
        if word.isdigit() and counts:
            counts[list(counts)[-1]] = int(word)
        else:
            counts[word] = 1
    was = emoji in m.get("yours", [])
    counts[emoji] = counts.get(emoji, 0) + (-1 if was else 1)
    m["reactions"] = " ".join(f"{e} {n}" if n > 1 else e for e, n in counts.items() if n > 0)
    m["yours"], m["reacted"] = yours, yours[0] if yours else ""
    emit("Message", cid, msg_v(m))


def on_call(_c, _s, _p, _i, method, params, inv):
    a = params.unpack()
    out = None
    connected = state["State"] == "connected"
    if method == "ListChats":
        q = a[1].lower()
        rows = [c for c in CHATS if q in c["name"].lower()] if connected else []
        rows.sort(key=lambda c: (not c["pinned"], -c["ts"]))
        out = [chat_v(c) for c in rows[:a[0]]]
    elif method == "GetChat":
        c = next((c for c in CHATS if c["id"] == a[0]), None)
        out = chat_v(c) if c else {}
    elif method == "ListMessages":
        rows = [m for m in MSGS.get(a[0], []) if not m.get("parent") or m.get("in_chat") or m.get("origin")]
        out = [msg_v(m) for m in page(rows, a[1], a[2])]
    elif method == "ListReplies":
        replies = page(REPLIES.get(a[1], []), a[2], a[3])
        parent = find(a[0], a[1])
        first = REPLIES.get(a[1], [None])[0]
        reaches_the_first = not replies or replies[0] is first
        out = [msg_v(m) for m in ([parent] if parent and reaches_the_first else []) + replies]
    elif method in ("SendText", "SendReply"):
        if method == "SendText":
            out = sent(a[0], a[1])
        else:
            out = sent(a[0], a[2], parent=a[1], in_chat=a[3])
    elif method == "SendReplyFile":
        out = sent(a[0], a[3] or "Photo", parent=a[1], in_chat=a[4], kind="image", media=a[2])
    elif method == "SendFile":
        out = sent(a[0], a[2] or "Photo", kind="image", media=a[1])
    elif method == "MarkRead":
        c = chat_of(a[0]); c["unread"] = 0; emit("ChatChanged", chat_v(c)); changed("Unread")
    elif method == "MarkRepliesRead":
        parent = find(a[0], a[1])
        if parent and parent.get("unread_replies"):
            parent["unread_replies"] = 0; emit("Message", a[0], msg_v(parent))
            emit("ChatChanged", chat_v(chat_of(a[0])))
    elif method == "Follow":
        parent = find(a[0], a[1]); parent["following"] = a[2]; emit("Message", a[0], msg_v(parent))
        emit("ChatChanged", chat_v(chat_of(a[0])))
    elif method in ("Browse", "FindChats"):
        q = a[0].lower()
        pool = UNJOINED if method == "Browse" else CHATS
        out = [chat_v(c) for c in pool if q in c["name"].lower() or q in c["about"].lower()][:a[1]]
    elif method == "Join":
        c = next((c for c in UNJOINED if c["id"] == a[0]), None)
        if c is None:
            return inv.return_dbus_error("org.mars.Inbox.Error", "no such channel to join")
        UNJOINED.remove(c); CHATS.append(c); MSGS.setdefault(c["id"], []); emit("ChatChanged", chat_v(c))
    elif method == "CreateChannel":
        cid = ("G0" if a[1] else "C0") + a[0].upper().replace("-", "")[:8]
        c = chat(cid, a[0], "private" if a[1] else "channel", 0, "", about=a[2], members=1)
        CHATS.append(c); MSGS[cid] = []; emit("ChatChanged", chat_v(c))
        out = cid
    elif method == "Leave":
        c = chat_of(a[0]); CHATS.remove(c); UNJOINED.append(c); emit("History", "")
    elif method == "DescribeGroup":
        c = chat_of(a[0])
        c.update(name=a[1] or c["name"], about=a[2]); emit("ChatChanged", chat_v(c))
    elif method == "ChangeMember":
        c = chat_of(a[0]); c["members"] += 1 if a[2] == "add" else -1; emit("ChatChanged", chat_v(c))
    elif method == "ScheduleSend":
        m = elsewhere(dict(msg("", 0, a[2]), parent=a[1]), a[0], scheduled=a[3])
        SCHEDULED.append(m); listed(); emit("Message", "~scheduled", msg_v(m))
        out = m["id"]
    elif method == "Reschedule":
        m = next((m for m in SCHEDULED if m["id"] == a[0]), None)
        if m is None:
            return inv.return_dbus_error("org.mars.Inbox.Error", "no such scheduled message")
        if a[1] <= time.time():
            SCHEDULED.remove(m); emit("Deleted", "~scheduled", m["id"])
            sent(m["origin"], m["text"], parent=m.get("parent", ""))
        else:
            m["scheduled"] = a[1]; emit("Message", "~scheduled", msg_v(m))
    elif method == "HuddleLink":
        out = f"https://app.slack.com/huddle/{mine[0]}/{a[0]}"
    elif method == "React":
        react(a[0], a[1], a[2])
    elif method == "Reactors":
        m = find(a[0], a[1]) or {}
        out = [(e, ["Alice Smith", "you"] if e in m.get("yours", []) else ["Frank Miller"])
               for e in m.get("reactions", "").split() if not e.isdigit()]
    elif method == "Edit":
        m = find(a[0], a[1]); m["text"] = a[2]; emit("Message", a[0], msg_v(m))
    elif method == "Delete":
        if a[0] == "~scheduled":
            SCHEDULED[:] = [m for m in SCHEDULED if m["id"] != a[1]]
        MSGS[a[0]] = [m for m in MSGS.get(a[0], []) if m["id"] != a[1]]; emit("Deleted", a[0], a[1])
    elif method in ("Media", "MediaAsked"):
        out = (find(a[0], a[1]) or {}).get("media", "")
    elif method in ("Pins", "Members"):
        out = [] if method == "Pins" else [(k, v[0]) for k, v in FACES.items()]
    elif method == "Folders":
        out = [(1, "Channels", 2), (2, "Direct messages", 1)] if connected else []
    elif method == "ListFolder":
        kinds = ("channel", "private") if a[0] == 1 else ("dm", "group-dm")
        out = [chat_v(c) for c in CHATS if c["kind"] in kinds][:a[1]]
    elif method == "ListArchived":
        out = []
    elif method == "Workspaces":
        out = state["workspaces"] if state["State"] == "sign-in" else []
    elif method == "ChooseWorkspace":
        chosen = next((w for w in state["workspaces"] if w[0] == a[0]), None)
        if chosen is None:
            return inv.return_dbus_error("org.mars.Inbox.Error", "no such workspace")
        state.update(State="connecting", Account=chosen[2], Title=chosen[1], Picture=chosen[3])
        changed("State", "Account", "Title", "Picture")
        GLib.timeout_add(600, lambda: demo("connect") or False)
    elif method == "Logout":
        state.update(State="sign-in"); changed("State")
    elif method == "Demo":
        demo(a[0])
    elif method == "ChatInfo":
        members = [(k, v[0], "", v[1]) for k, v in FACES.items()]
        out = {"name": V(S, chat_of(a[0])["name"]), "group": V(B, True), "members": V("a(ssss)", members)}
    elif method == "Watch":
        watched[:] = a[0]
    elif method == "Availability":
        out = {person: availability_v(person) for person in a[0]}
    elif method == "SetPresence":
        me_changed(presence="away" if a[0] else "active", away_by_hand=a[0])
    elif method == "PauseNotifications" and pauses_to_refuse:
        pauses_to_refuse.pop()
        return inv.return_dbus_error("org.mars.Inbox.Error", "the network is unreachable")
    elif method == "PauseNotifications":
        me_changed(paused_until=int(time.time()) + a[0] * 60 if a[0] else 0)
    elif method == "SetStatus":
        me_changed(emoji=a[0], text=a[1], until=a[2])
    elif method == "StatusChoices":
        out = CHOICES
    elif method == "EmojiFile":
        out = dict(EMOJI).get(a[0], "")
    returns = METHODS[method][1]
    inv.return_value(V(f"({returns})", (out,)) if returns else None)


def on_get(_c, _s, _p, _i, name):
    return props()[name]


def on_bus(c, _name):
    global conn
    conn = c
    c.register_object(PATH, Gio.DBusNodeInfo.new_for_xml(xml()).interfaces[0], on_call, on_get, None)


with open(os.path.join(RUN, f"mars-fake-slack-{SERVICE}.pid"), "w") as f:
    f.write(str(os.getpid()))
Gio.bus_own_name(Gio.BusType.SESSION, NAME, 0, on_bus, None, lambda *_: sys.exit(1))
GLib.MainLoop().run()
