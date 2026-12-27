# wifi

`wifi` (INTERFACE 3.6) reads iwd's objects from its object manager on the system bus
(`util/objmgr.rs`), as the bar's Network source and the Wi-Fi panel show them, and the
hotspot's state as its root helper writes it. `view.rs` holds the formatters, the panel's
rows and lists, the details and saved pages, the hotspot summary and the bar's Network source.
Golden-tested by `goldens/wifi.jsonl` (made-up iwd objects).

`internet` (internet.rs) is a module of its own beside `wifi`, on a cable too: `util/online.rs`'s
answer as a topic, watched only while someone follows it.
That is systemd-networkd's `OnlineState`, which Mars's links all go through (iwd only joins
Wi-Fi): a link has an address and a route, not that a given server answers. No networkd counts as
online, so nothing locks for want of a signal. The Store, Drivers and Depth use the same helper.

## What it calls (a reader of iwd; the network settings below write through a root helper)

- GetManagedObjects, with NO_AUTO_START: asking never starts iwd.
- While the panel shows: `Station.GetOrderedNetworks` (signal levels, in 100ths of a dBm) when
  the panel first sees a station and after each scan iwd does by itself, and
  `StationDiagnostic.GetDiagnostics` (the joined network's numbers) every 6 s, every 2 s while
  `wifi.details` shows. An empty diagnostics answer counts as none.
- The joined network's addresses come from `ip -j addr`, `ip -j route` and
  `resolvectl dns IFNAME`. A join can precede DHCP, so each link tick reads them until one
  read lands after the first 20 seconds. Opening the panel or its details refreshes them,
  and while open the next tick after 30 seconds checks for a changed lease. No extra timer
  runs. Leaving the joined state clears the addresses even with the panel closed, since iwd
  can reuse the network path on reconnect. resolvectl may print a server as `IP#name` or
  with a `%ifname` scope; `live.servers` drops both so the DNS page can send them back, the
  shown `dns` line keeps them.
- The hotspot: `/run/mars-hotspot/state.json` (`MARS_HOTSPOT_STATE` in tests) through inotify on
  its folder, missing reads as `{"state": "off"}`. The folder is made at boot
  (`root/etc/tmpfiles.d/mars-hotspot.conf`) and the helper empties it, never removes it, so the
  watch is normally taken once. One that can't be taken (the folder isn't there yet: a first
  deploy before apply.sh ran tmpfiles) or that ends (IN_IGNORED) is taken again every 30 s
  (`REWATCH`) while it is missing, rather than a watch on `/run` itself, whose churn would wake
  the module all day. A run
  that ended itself leaves `"failed"` with the reason in `detail` and when in `since` (the
  helper's docstring). `HotspotState` is the one typed read of the file: the state as shown,
  the reason of a run that gave up (shown as `"off"`), and who holds the card. The folder is the
  machine's, not a user's: a state whose `user` names someone else (the helper writes the name
  core knows as `$USER`) is another user's run, read as `"off"` with no reason, since that run
  owns the folder and a refused run of this user leaves nothing there. The name from
  `~/.config/mars/hotspot.json` (never its password); `iw dev ap0 station dump` for who is on
  it, while it's on and the panel shows. Whether the card can host at all is iwd's
  `Adapter.SupportedModes` holding "ap", read for the shown device's card; mars-link's Direct Wi-Fi
  link is the same kind of access point, so Settings hides its row by the same field.

## iwd facts

- Bitrates come in units of 100 kbit/s.
- `LastConnectedTime` is ISO 8601 with a `Z`; `wifi.saved` publishes it as `joined_at` (ms) and
  the guest passes publish `joined_at` from the hotspot's `at`; the ui words them with
  `Format.joined`.
- The panel's list keeps its order until the set of networks, or the set that has a signal
  level, changes; then it sorts again strongest first.

## Acting (actions.rs, agent.rs)

Only a core that may act (`--allow wifi`, or not observing) exports the password agent at
`/com/marslinux/shell/wifi_agent`, registers it each time iwd appears (`AlreadyExists` is fine),
and scans as the panel opens. iwd asks the agent of whoever called Connect, so a dev core's joins
ask core while the live shell's ask the live shell.

- `wifi.join` answers when Connect does (up to 180 s, typing included), so it has no mailbox
  timer. A wrong password (Failed, Aborted or Timeout after one was given) joins again with the
  note "That password didn't work. Try again.", under the same reply. Aborted, Canceled,
  InProgress and Busy without a password given end quietly. Other failures put iwd's reason on
  the row for 8 s; the reply is `{joined, error?}`, never `failed`, because the ui shows `failed`
  replies on the panel's line and join failures show only on the row.
- A passphrase is asked for (`wifi.passphrase` prompt) only while the panel shows and no other
  network is joining; otherwise iwd gets `Canceled "not now"`. The panel closing, the ui going,
  another join, or iwd's Cancel take the prompt away.
- Switch, disconnect, forget and Auto-Join failures answer `failed` and also stand as `error` in
  the state for 8 s. The messages are iwd's own text, without GDBus's `GDBus.Error:NAME:` prefix.
- While core is joining a network (`acting.joining`), the state's `sub` says "Joining NAME…"
  whatever iwd's state, so a rejoin's Disconnect never shows as "Not connected".

`wifi.join_hidden {name, password}`: Station.ConnectHiddenNetwork; the password goes to iwd's agent
call (no password: Canceled and "That network needs a password."); failures answer `failed` with
its own texts.

`wifi.join_code {text}` joins from the text of a Wi-Fi QR code (`join_code.rs` reads the format the
hotspot page writes; `actions/code_join.rs` joins). It answers when Connect does, and every refusal is
`failed` with a sentence the page shows as it comes, or `aborted` when another join took over.

- iwd is answered from the code, never by a prompt, whether or not the panel shows.
- The network must be of the kind the code names: an open network with the name of one the code
  has a password for is refused, since anyone can put up that name.
- iwd joins a saved network with its saved password without asking. When that fails in the
  handshake it asks on the next Connect (`network_connect_failed`, iwd's network.c), so a failure
  before any password was given is tried once more, and the code's password replaces the old one.
- iwd's list is only as fresh as its last scan, and a phone's hotspot has often just been turned on.
  A network that isn't listed is scanned for (two scans, 20 s at most) and joined as soon as it is
  heard, before it is called out of range. Another join meanwhile ends the search with `aborted`.
- A code marked hidden (`H:true`) whose network isn't listed goes the `wifi.join_hidden` way.
- `joining` in the `wifi` state is the name of the network core is joining, hidden ones too.

`wifi.wps {on}`: SimpleConfiguration PushButton (130 s) answers once done
(`aborted` when stopped, no error shown) or Cancel for `on: false`. `wifi.signin` opens
http://neverssl.com through `spawn.open` (needs `--allow spawn`).

## A saved network's settings (settings.rs, root_half.rs)

The Private Address switch, the saved password and Configure IP/DNS live in root's files (iwd's
network file under /var/lib/iwd, networkd's under /etc/systemd/network), so every read and
change goes to `/usr/lib/mars/root/wifi-network` over `/run/mars/wifi-network.sock` (`util/root_socket.rs`),
as the firewall module does: one request per line, the network named by its SSID as lowercase
hex of iwd's `Name` bytes plus iwd's `Type`, the helper checking every word and asking polkit
about the caller. Core passes the helper's refusal text through as `failed`; it checks only that
each value is one word and that a manual DNS list isn't empty, so no value can add words to the
request line, and answers those as `failed` sentences too (the ui shows every `failed` on the
page's line; `bad_request` is for a malformed command). Waits are root_socket's shared ones.
`status` carries `dns.max`, how many servers the helper takes, which the topic passes on so the
ui needs no limit of its own.

- Reads, changes and password asks run in `JoinSet`s owned by the module's loop, one change and
  one password ask at a time (another answers `busy`). Each network has a generation that a
  landed change moves on, with the change's own read after it; a read begun under an older
  generation is dropped when it lands, so it never puts pre-change values back. A task that
  stops (a panic) reads every open page that has none yet again. A page opened before iwd lists
  the network (core start, iwd restart) shows as not saved and is read once iwd's objects list
  it. The password ask's failures are fixed sentences (`root_socket::told_secret`), never the
  helper's text, so a misformed answer can't put the password in an error. Polkit lets only
  the seat's user read `status`; a `denied` read, like a helper that isn't set up, is
  `configurable: false` with nothing shown. A read that met silence or a broken connection (`Unread::ForNow`) is tried once
  more after `READ_AGAIN_AFTER` before the page settles on `configurable: false`.
- A changed hardware address applies only at the next join (iwd reads it on Connect), so a
  change to the joined network disconnects and joins again, held as `acting.rejoining` (shown
  through `joining`). A person's Disconnect, Wi-Fi off, Forget of that network or another join
  (hidden and WPS included) ends it quietly, so its Connect is never sent or its end isn't
  shown. The Connect ends quietly where a join without a password would; other failures of
  either step stand as `error` ("Couldn't rejoin: …"). networkd applies ip/dns itself on the
  helper's `networkctl reload`, but DHCP and resolved settle after it, so the joined link's
  addresses are read on every link tick until one read lands after `ADDRESSES_SETTLE`: a change
  made while the panel was closed is still read at its next tick.
- Settings of networks iwd no longer has saved are dropped by the root side itself (a path unit
  on /var/lib/iwd), whoever forgot them; core plays no part.

## The bar's signal bars (signal.rs)

A core that may act serves iwd's SignalLevelAgent at `/com/marslinux/shell/bar_signal` and
registers it with the joined station (floors -60, -67, -74, -81 dBm; `AlreadyExists` is fine),
again after iwd restarts or releases it. iwd calls `Changed(station, level)` only when the
signal crosses a floor; level 0 is the strongest band, so bars are 4 minus the level. Nothing
polls: until iwd first says, and in a dev core, a joined network shows 4 bars.

## A cable in the bar (uplink.rs)

The bar's Network source shows a cable when a cable carries the traffic: the link holding the
cheapest default route in the main table (networkd's metrics: 100 for a cable, 600 for Wi-Fi;
wg-quick's default sits in its own table, so a VPN keeps showing what is under it). A cable to
a machine with no gateway has no default route, so Wi-Fi stays the one shown. A cable is a
link of `Type` `ether` with no `Kind` (bridges, veth and other virtual links have one).
networkd decides addresses and routes, so it is what is asked: `Manager.Describe`
(NO_AUTO_START, so a machine without networkd never starts it), again on every
`PropertiesChanged` under `/org/freedesktop/network1` (what is already queued is one ask).
Only `glyph` and `tooltip` of `wifi.bar` change; `kind`, `name` and `bars` stay Wi-Fi's own,
because `vpn` and the launcher read them as Wi-Fi's state. The hotspot's glyph still comes first.

zbus can't check a well-known sender on its side, so networkd's signals reach every match rule
on the same connection. `objmgr::mirror` keeps only what iwd's current owner sent.

## The doorbell (doorbell.rs)

While approval is on, a device that joins with the main password waits in state.json's
`pending` (the root helper's nft set). A core that may act rings for each one with a
notification on the session bus (`org.freedesktop.Notifications`, so core's own notify module
when it serves the name) with Allow and Block, keyed `mars-hotspot-MAC` so a name that DHCP
gives later replaces the same card. Allow or Block edits hotspot.json as the panel's buttons do;
a card closed by hand isn't rung again while that device waits; a device that stops waiting
has its card closed. The raw `pending` list is used (the panel's list hides those already decided).

## The captive-portal check (portal.rs)

While the panel shows and a network is joined, `link()` asks `http://nmcheck.gnome.org/
check_network_status.txt` through `mars_fetch::http::Http` (curl, redirects followed; the same
`MARS_CORE_HTTP_REPLAY` replay applies), once per joined network and again after 300 s. The
answer comes back through a channel, so a slow one never holds the loop; 5 s and it counts as
unknown. A body that isn't `NetworkManager is online` (first 200 bytes, trimmed) is a portal:
the state `wifi` gets `portal: true` (the ui shows "Sign-in required" and the sign-in row).
Any other result (offline, non-200) clears it. Leaving the joined state or
`wifi.signin` forgets the result, so the next link tick asks again. A dev core with no
recording answers "offline", so it never shows a portal.

## The hotspot (hotspot.rs)

The hub routes `hotspot.*` here. Topic `hotspot` is the page as the panel shows it, with
the password (5.4). `hotspot.power` runs `systemctl start|stop --no-block
mars-hotspot@USER.service` (the polkit rule allows it for the user at the seat) and answers once
state.json agrees, or after 8 s: `failed` "Couldn't start" for a start, `{}` for a stop;
meanwhile `running` and the subtitle follow the ask. A `"failed"` state is fresh when written
since the last start core asked for, or since core started following (whoever started that run:
core, mars-link, a terminal); an older one is an earlier run's. A fresh one's reason is the
topic's `error` until the next run writes its own state, and a start ask answers `failed` with it
("No Wi-Fi adapter", or "Install hostapd and dnsmasq in the Store first": they are optional
packages, and the helper checks for them before it touches the card) as soon as it shows. While another user's run holds the card, a start
answers `failed` "In use by NAME's hotspot" at once: the helper turns it away (exit 3) without
writing anything this user could read. Settings edits re-read
`~/.config/mars/hotspot.json` first (the doorbell writes it too), made with the machine's
name and a new password on first use, written 0600 through a temp file; the root side picks
them up. Devices come from `iw dev ap0 station dump` with `/run/mars-hotspot/leases` and
`/var/lib/mars-hotspot/USER.json`, polled with the link numbers while the panel shows.
`hotspot.qr` (`qrencode -t ASCII -m 0 -l M`, one character per module) and
`hotspot.random_password` change nothing, so they answer in observe mode too.
