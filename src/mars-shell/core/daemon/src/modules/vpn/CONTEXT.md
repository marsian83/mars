# vpn

`vpn` (INTERFACE 3.15) is mars-vpn: what the VPN is doing and how the bar and the
panel show it, the panel's and the CLI's verbs, and the background half that keeps the
tunnel up. `model/` is pure: `Files` is everything read at
one moment, `now` the clock. Golden-tested by `goldens/vpn.jsonl`.

## What it reads

- `/sys/class/net/*` in directory order: an interface is WireGuard when its `uevent` says
  `DEVTYPE=wireguard`. The tunnel is the first WireGuard interface the index names. Its
  received packets are `statistics/rx_packets`, counted only when all four of rx/tx bytes and
  packets read.
- `/var/lib/mars-vpn/profiles.json`: the root helper's index (`[]` when missing or unreadable).
- `~/.local/state/mars/vpn.json` (`{}` when missing or unreadable) and
  `vpn-places.json` (Mullvad hostname → `[cc, country, city]`). A dev core reads the real ones
  too: read, never written.
- `/run/mars-vpn/killswitch`: the kill switch's owner, stripped (none when missing or empty).
- `/run/mars-vpn/lan`: there while Local Network is in effect.
- `/usr/lib/mars/root/vpn-helper`: present means the helper is set up; missing gives NO_HELPER.
- All system paths sit under `MARS_SYSROOT` (default `/`); tests point it at a made-up tree.
  A release build ignores `MARS_SYSROOT` and always uses `/`, because `helper` is a `pkexec`
  target: the user's own service environment is writable, so honouring it in production would
  let a local process redirect the root prompt at a binary of its choosing.

Reading runs no wg, ip, nft, systemctl, journalctl, pkexec or network; only the acting verbs
and the keeper run programs (below).

## What wakes it (nothing polls at rest)

- A `SUBSYSTEM=net` uevent: an interface came or went (wg-quick up or down).
- inotify on the state dir (vpn.json, vpn-places.json: the live daemon's and the panel's
  writes), on `/var/lib/mars-vpn`, on `/run` (for `mars-vpn` coming or going) and on
  `/run/mars-vpn`. Directories that don't exist yet are tried again every 30 s.
- A tunnel that is up but hasn't received anything: its counters every 3 s, and the 12 s edge (after `up_since`) where "connecting" becomes
  "silent".
- While the panel shows: every second, for the hero's "Connected · 5:02" clock.

## Topics and commands

- `vpn`: kind, name, cli (`mars-vpn status`'s line), bar {glyph, class, alt, tooltip}, the
  panel's main page, exit, trusted, ssid (the name `wifi.bar` shows when connected),
  helper_missing; busy (the place being connected to, "" while disconnecting), killswitch_busy
  and error (8 s) from the acting verbs.
- `vpn.places` and `vpn.servers` (the panel's sub-pages' rows) are filled only while `vpn` or
  `launcher` is shown; the ui filters places by its search and folds cities. While no
  Cloudflare server is set up, `vpn.places` ends with the WARP offer (`offer/warp`, `offer`):
  `offer/` keys name no server, so the offer never collides with a server called `warp`.
- `vpn`'s `auto_*` fields (from `model::auto_connect`) and `warp` (`{place, action}`: the
  WARP page's button, "" while on WARP) are added outside
  `model::panel`, so the goldens (recorded before Auto-Connect had its own server) still hold.
- `lan` is whether Local Network is in effect (below).
- `vpn.status` answers {kind, text}. Acting verbs: see below; `denied` in observe mode.

## Acting (act.rs, tunnel.rs, state_file.rs)

`systemctl --no-ask-password start|stop
wg-quick@NAME` and `reload-or-restart|stop mars-vpn-killswitch@NAME` (the polkit rule lets
wheel at the seat do these without a password; another seat user only connects without one;
anyone off the seat is asked), `journalctl` for wg-quick's last words, `ping` for the
fastest of a place's servers (6 at most, in parallel), vpn.json written
(indent 1, an unreadable file moved aside to `vpn.json.unreadable-SECONDS`). A finished verb
asks the keeper to look again at once (the keeper wakes). up/down/toggle/pick hold `busy` (one at a
time; another answers `busy`), killswitch `killswitch_busy`; a failure answers `failed` with
the failure's words (`cancelled` for a dismissed password) and stands as `error` in `vpn` for 8 s. A refused kill switch is disarmed
again. `up {place}` and `auto_place {place}` take a bare server name too (`server/NAME`); `pick` stays put when already on one of the place's servers. A place chosen
by hand (`pick`, `up`, `toggle`) is saved as `location` and counted in `used` once the connect
went through (`busy` shows it meanwhile); an automatic connect changes neither. `remove` stops
the tunnel it removes under `OneChange`'s turn, but asks for the password outside it.
It runs `pkexec /usr/lib/mars/root/vpn-helper remove NAMES` (asks for the password: core's
polkit agent), "Cancelled" on 126/127, other failures also as a notification. A cancelled
password never stands as `error`.

## Local Network

While it's on, local addresses (other subnets behind the router, link-local, multicast: the
ranges in `root/etc/mars/vpn-lib.sh`) skip a tunnel that carries everything. The root side is
`/usr/lib/mars/root/vpn-lan` (its header says how): `mars-vpn-lan.service` is the switch, and a wg-quick@
drop-in redoes the routes after every tunnel start and stop, so a tunnel brought up by anything
gets them. Core only starts and stops the unit: `vpn.lan` (saved as `lan`, on unless false) and
the keeper's start (the unit is gone after a reboot, the setting isn't); `set_lan` also reloads
any active kill switch so it picks up the new mode at once. The panel's `lan` is the unit's mark
(`/run/mars-vpn/lan`), so it reads Off while the unit isn't installed or failed.

- The kill switch reads the same mark: while Local Network is on it lets the lan4/lan6 ranges
  through (as they go around the tunnel anyway); while it's off, or the mark can't be read, it
  allows only the attached subnet and rejects the other private ranges. Either way it rejects
  DNS and LLMNR (ports 53, 5355) to any local address except the profile's own DNS servers, so
  a down tunnel never leaks a lookup to the router's resolver.

- The attached subnet always skipped wg-quick's tunnel (its route in main wins over the
  tunnel's default); the switch adds the rest. Off is how it always was.
- Throw routes in the tunnel's own table, not ip rules: wg-quick adds its rules without a
  priority, so the kernel puts them ahead of the first rule there is (the hotspot's 5200, for
  one), and a rule of ours could end up behind them.
- The tunnel's DNS servers keep a route into the tunnel: Mullvad's 10.64.0.1 and Proton's
  10.2.0.1 are local addresses, so a throw would send DNS around the VPN.
- On by default: a server at home that hands out a full tunnel then no longer reaches the home
  LAN's other subnets from away. Turning it off is that case.

## Auto-Connect and WARP (warp.rs)

- Auto-Connect's server is `auto_place` in vpn.json: unset means "most-used" (the place
  counted most in `used`, else what Last Used gives), "last-used" is `Files::target`, any other
  place key counts while its servers exist; otherwise most-used is in effect and published as
  `auto_choice`. Most-used ties go to Last Used.
- Cloudflare WARP is free and needs no account. WARP is the server whose provider is
  Cloudflare, whatever its name. `up`/`pick` of `offer/warp` signs up when there is none:
  `wgcf register --accept-tos` then `wgcf generate` in a tmpfs work dir, one per call (the
  sign-up's key file never touches the disk and is deleted after; wgcf runs on the async side
  and is killed after 30 s), then `vpn-helper import NAME` with the config on stdin, NAME
  being `warp` or the first free `warp-N` (import replaces a config of the same name). Then it picks that server. The
  sign-up and the password run before the action takes `OneChange`'s turn, so the keeper
  isn't held up. A dismissed password leaves the registration unused, like a removed WARP.
- wgcf and not our own HTTP call: since 2026-09 Cloudflare answers 429 to sign-ups whose TLS
  hello isn't the Android app's, and wgcf keeps up with that. wgcf has no way to delete a
  device, so removing WARP only removes the config; the anonymous registration stays unused.
- The helper names a config "Cloudflare" by its endpoint (`engage.cloudflareclient.com`,
  162.159.192.0/22, 2606:4700:d0::/48). A Cloudflare server has no place: WARP exits near
  wherever you are, so the exit lookup's `seen` must not pin it to one country. Its title is
  "Cloudflare WARP" unless renamed.

`import {paths?}` (import.rs, importing.rs): without
`paths` (the panel's "Add Servers…") core opens the portal's FileChooser itself (several
files, the "WireGuard configs (.conf, .zip)" filter, starting in the XDG Downloads folder),
and says what went wrong in a notification; with `paths`
(mars-vpn import) it doesn't. Zips are opened with `bsdtar` (libarchive, which pacman needs,
so it is always there), only their `*.conf` entries, each config at most 64 KiB, into
`$XDG_RUNTIME_DIR/mars-vpn/import-PID` (tmpfs, 0700: the keys never touch the disk), removed
after. Names follow the profile name rule; one `pkexec vpn-helper import NAME...` for all of
them, the configs on its stdin in NAME order, separated by NUL bytes: root never opens a path the
user chose (its error messages could quote a root-only file). The helper refuses more than
64 KiB a config, hooks, `SaveConfig = true`, and an Endpoint, Address or AllowedIPs that isn't
an IP address (no zone id), host name or address with an optional `/N`. The kill switch builds
its nft rules only from `vpn-helper endpoints` (canonical addresses, names resolved there), so
the one validator is the helper's; `tools/vpnhelpercheck.py` (in `tools/check`) tests it. Mullvad names fetch Mullvad's relay list into vpn-places.json. The reply is
`{added, message, skipped}`; `skipped` is "Skipped N that weren't WireGuard
configs", which the CLI prints as its error.

## The keeper (keeper.rs, keeping.rs)

`Keeper` is a state machine over `Network` (keeper_tests.rs runs it on a
fake): auto-connect (to Auto-Connect's own server) on Wi-Fi that isn't trusted (and off again when an automatic one meets a
trusted network), a tunnel that drops, goes silent past 45 s, stops answering for 75 s or has
traffic going around it brought back with waits (10 s doubling to 5 min), a tunnel brought up outside adopted, a removed server forgotten. Only a core that may
act for vpn keeps it: a dev core logs that it doesn't.

- Jobs run one at a time on the blocking pool (they run systemctl, ip, journalctl); wakes
  that come meanwhile wait for it to come back.
- A job and an acting verb (all but `remove` and WARP's sign-up, which wait on a password) never run at once:
  both take `OneChange`'s turn. Otherwise the keeper's start or reconnect reads `profile`
  saved by `up` before wg-quick has the interface, and starts the unit a second time.
- Wakes: rtnetlink's link and IPv4/IPv6 rule groups (`ip monitor link rule`), `wifi.bar` changing (the
  network is `wifi.bar`'s name while its kind is `connected`, which includes iwd's roaming),
  a verb finishing, an exit lookup done, and its own timers.
- The network known at start is `wifi.bar` at that moment; when the wifi module hasn't
  published yet, the first one seen counts as arriving on it.
- The exit (where the internet sees you) is looked up with curl at start, on a new network and
  whenever the tunnel changes, and saved in vpn.json under `exit` (for this tunnel: `for`; null
  means your own connection) with `seen` for servers Mullvad's list doesn't name. Core shows
  the saved one at any age and marks `fresh`. A test core looks up nothing unless
  `MARS_CORE_VPN_EXIT_URLS` (comma-separated) says where.
- Notifications use the key "mars-vpn", critical for a dropped tunnel.
