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
- App VPNs (below): each interface's `flags` (IFF_UP), `tun_flags` (IFF_TUN; a TAP, such as a
  VM's, never counts) and `ifindex`; the routes over netlink; the curated folder and pacman's
  local db.
- All system paths sit under `MARS_SYSROOT` (default `/`); tests point it at a made-up tree.
  A release build ignores `MARS_SYSROOT` and always uses `/`, because `helper` is a `pkexec`
  target: the user's own service environment is writable, so honouring it in production would
  let a local process redirect the root prompt at a binary of its choosing.

Reading runs no wg, ip, nft, systemctl, journalctl, pkexec or network; only the acting verbs
and the keeper run programs (below).

## App VPNs (app_tunnel.rs, vpn_apps.rs, full_routes.rs)

An app VPN is a tunnel another VPN app runs (NordVPN, Mullvad's app, WARP's warp-svc...): a
WireGuard or TUN interface our index doesn't name, up, whose routes in any routing table cover at
least half the IPv4 or IPv6 space once merged: a `/0`, both `/1` halves as OpenVPN adds them, or
WARP's app's dozens of routes around the private ranges in its own table. Status order: our tunnel, our
kill switch (`blocked`), an app VPN (`app`), `wait`, `off`. While ours is up too, ours leads and
`vpn.app` still names the other one.

- The route decides, not the name or the device type: NordVPN keeps `nordlynx` up for meshnet
  with no VPN, and `nordlynx`, `wg0-mullvad` and Windscribe's `utun420` are TUN or kernel
  WireGuard depending on the app's code path. Proton's kill switch adds dummy interfaces
  (`pvpnksintrf0`, `ipv6leakintrf0`), never WireGuard or TUN. A tunnel that carries only some
  addresses (Tailscale without an exit node, a route-based split tunnel) isn't one, so the panel
  never claims everything is protected. `/proc/net/route` can't tell: it lists only the main
  table, and these apps put their default in their own table behind an ip rule.
- Our WARP offer ("Add and Connect") checks for an app VPN before it asks for a password: the
  import runs as root, and the connect after it would be refused anyway.
- Proton's Linux app and CLI need NetworkManager (python-proton-vpn-api-core depends on libnm and
  networkmanager-openvpn), which Mars doesn't run: its app opens but can't connect here.
- Received packets are not asked for, unlike ours: the route is only there once the app is
  connected, and counting would need a poll while the app VPN is silent.
- The routes are dumped (`RTM_GETROUTE`, both families, every table; no program runs) only when
  some foreign tunnel interface is up. The VPN apps are read again only when the curated folder,
  a curated file or pacman's local db changed since the last read (their times; `vpn_apps.rs`
  keeps one read), so a read costs a few `stat`s.
- `vpn.apps` lists them for the panel's VPN Apps page, named and drawn from the shared desktop
  index (`desktop::installed_apps`, translated `Name`, `Icon`); `vpn.app` and the status name use the
  entry's untranslated `Name=`, read from the package's own file so goldens need no index.
- The name: a curated `[[service]]` table with an `interface` key
  (`mars/.local/share/mars/store/curated/vpn.toml`) is a VPN app; installed when pacman's local
  db has its package; named by the `Name=` of the first `usr/share/applications/*.desktop` its
  `files` list holds (`desktop` is that file's id, for opening the app). `interface = []` is a
  VPN app whose interface can't be told (ExpressVPN's and Surfshark's are kernel-assigned or
  undocumented). An unmatched interface is "another VPN". The names were checked in each app's
  source on 2026-12-18 (NordVPN `daemon/vpn/nordlynx/nordlynx.go`, `openvpn/config.go`; Mullvad
  `talpid-wireguard/src/config.rs`; PIA `daemon/src/wireguardbackend.cpp`; Mozilla VPN
  `src/daemon/wireguardutils.h`; IVPN `platform_linux_release.go`; Windscribe
  `src/helper/linux/tunnel_interface_names.h`; Proton `protocol/wireguard/wireguard.py`), WARP's
  in Cloudflare's client-architecture docs. PIA's and IVPN's OpenVPN use a kernel-assigned
  `tun*`, so they read "another VPN".
- The curated files are read by the Store too (`store/src/plan/planner/services.rs`, `start`
  and `join`); `[[service]]` never reaches the catalog, so the laptop reads the installed
  folder.
- While an app VPN is up, `tunnel::connect` (every verb and the keeper go through it) and arming
  the kill switch answer "Disconnect NordVPN first". The keeper doesn't auto-connect, reconnect
  or raise the kill switch for ours meanwhile, and goes on once it is gone.
- The kill switch blocks an app VPN outright: nftables runs every table's base chains, and a
  reject in `inet mars_vpn` wins over any accept in the app's table. Its handshake leaves over
  Wi-Fi, not through our interface, so an app can't connect while ours is armed and down
  (`blocked`). With ours up the app's handshake goes through our tunnel (nested, allowed). So
  core refuses to arm while an app VPN is up, and the panel tells people to disconnect ours
  first.

## What wakes it (nothing polls at rest)

- A `SUBSYSTEM=net` uevent: an interface came or went (wg-quick up or down).
- rtnetlink's link and IPv4/IPv6 route groups: an app VPN's route coming or going.
- inotify on the state dir (vpn.json, vpn-places.json: the live daemon's and the panel's
  writes), on `/var/lib/mars-vpn`, on `/run` (for `mars-vpn` coming or going) and on
  `/run/mars-vpn`. Directories that don't exist yet are tried again every 30 s.
- A tunnel that is up but hasn't received anything: its counters every 3 s, and the 12 s edge (after `up_since`) where "connecting" becomes
  "silent".
- Our server dropped while an app VPN is up: every 5 min, for an app whose going is not a link or
  rule change.
- While the panel shows: every second, for the hero's "Connected · 5:02" clock.

## Topics and commands

- `vpn`: kind (`app` for an app VPN, `name` then its title), app (`{name, interface, package,
  desktop}` of an app VPN, null without one), name, cli (`mars-vpn status`'s line), bar {glyph, class, alt, tooltip}, the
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
(indent 1, a file that can't be read or parsed moved aside to `vpn.json.unreadable-SECONDS` once
the new one is written). A finished verb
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
  Cloudflare, whatever its name. `up`/`pick` of `offer/warp` signs up when there is none
  (warp_sign_up.rs): one POST through mars-fetch's curl, the profile built in memory from the
  reply, then `vpn-helper import NAME` with it on stdin, NAME being `warp` or the first free
  `warp-N` (import replaces a config of the same name). Then it picks that server. The
  sign-up and the password run before the action takes `OneChange`'s turn, so the keeper
  isn't held up. A dismissed password leaves the registration unused, like a removed WARP.
- The sign-up is wgcf's (github.com/ViRb3/wgcf at de6bba7147dc, v2.3.1:
  `cloudflare/api.go`, `cmd/register/register.go`, `cmd/generate/generate.go`,
  `wireguard/profile.go`); diff against those when Cloudflare starts refusing. `POST
  https://api.cloudflareclient.com/v0a5641/reg` as the Android app (User-Agent `1.1.1.1/6.38.9-5641
  (Android 16.0.0)`, `CF-Client-Version: a-6.38.9-5641`, `Content-Type: application/json;
  charset=UTF-8`, `Connection: Keep-Alive`, no Accept), body `{fcm_token: "", install_id: "",
  key: PUBLIC_KEY, locale: "en_US", model: "PC", tos: RFC 3339 now, serial_number: "",
  os_version: "16.0.0", key_type: "curve25519", tunnel_type: "wireguard"}`. The profile is
  wgcf generate's: `config.interface.addresses` v4/32 and v6/128, Cloudflare's DNS, MTU 1280,
  `config.peers[0].public_key`, AllowedIPs everything, Endpoint `endpoint.host` when it is a name with a port, else
  (missing, empty, bracketed or anything else) the first of v4/v6 that is an address (port
  dropped) on `ports[0]` or 2408. wgcf reads the config with a second,
  signed-in GET of the device; the sign-up reply carries the same `config`, so core doesn't,
  and keeps neither the token nor the device id: nothing later uses the account.
- Since 2026-09 Cloudflare answers 429 to a sign-up whose TLS hello isn't the Android app's
  (wgcf issue 626). wgcf builds that hello with uTLS: TLS 1.2 only, two ciphers
  (ECDHE-ECDSA/RSA-AES256-GCM-SHA384), X25519/P-256/P-384, the app's signature algorithms,
  ALPN http/1.1, plus status_request, padding and the renegotiation_info extension and no
  session id. curl over OpenSSL is pinned to the same version, ciphers, groups, signature
  algorithms and HTTP/1.1, but OpenSSL sends its own extension set (encrypt_then_mac, the
  renegotiation SCSV, no padding or status_request), so the hello is close, not identical.
  A refusal shows as "HTTP 429"; the next step then is a Rust TLS stack that can shape the
  hello. Any status but 200 is logged (warn) with the first 512 bytes of Cloudflare's reply,
  escaped onto one line, so a stale client version or hello shows what Cloudflare said; the
  user sees only "HTTP N". A refusal carries no keys; a successful reply is never logged.
- The reply is checked before it becomes a config root will run: the addresses parse as IPs,
  the peer key is canonical 32-byte base64, the endpoint is a name or IP with a port, so no
  field can add a line (a hook) to the profile. The private key never leaves core but on
  the helper's stdin, and stays in `Zeroizing` memory (wiped on drop) from its base64 until
  then; the profile is built at its exact size so no reallocation leaves a copy behind. The
  posted body (only the public key) goes on curl's stdin, not its arguments.
- Cloudflare's API can't be asked to delete an anonymous device without its token, so
  removing WARP only removes the config; the registration stays unused.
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

## Trusted networks (trusted_networks.rs)

The firewall and the VPN share one list, and root's is the source
(`/var/lib/mars/firewall-choices.json`, through `/run/mars/firewall.sock`): the firewall acts on it
before anyone signs in. `vpn.json`'s `trusted` is this person's copy, so the keeper never waits on
root. It is read again when root's file changes. A core in observe mode does neither: it sends no list
and keeps its copy as it is.

- `vpn.trust` and `vpn.untrust` ask root first and copy only what it took. Trusting opens apps, so
  it may bring an admin's password ask; that is why they wait for no `OneChange` turn meanwhile.
  So root may hold a network this copy doesn't have yet, and a list read before the turn may be
  older than the copy: following root reads its list again inside the turn before it writes. That
  read waits 2 s at most, since other VPN changes wait behind it. A firewall that didn't answer is
  asked again after 5 s, then at growing gaps up to 5 minutes.
- The first time, root has no choices: this module sends its list (`seed`), and the network joined
  now with it unless Auto-Connect is in use, since trusting it would turn the VPN off there. With no
  network joined yet, root waits for one, and so does this.
- Without the root half (an older system, or a machine that isn't set up) the list is this copy
  alone, as before.
- The VPN trusts by name. The firewall also needs a password on the Wi-Fi: anyone can make an open
  network with the same name.

## The keeper (keeper.rs, keeping.rs)

`Keeper` is a state machine over `Network` (keeper_tests.rs runs it on a
fake): auto-connect (to Auto-Connect's own server) on Wi-Fi that isn't trusted (and off again when an automatic one meets a
trusted network), a tunnel that drops, goes silent past 45 s, stops answering for 75 s or has
traffic going around it brought back with waits (10 s doubling to 5 min), a tunnel brought up outside adopted, a removed server forgotten. Only a core that may
act for vpn keeps it: a dev core logs that it doesn't.

- Jobs run one at a time on the blocking pool (they run systemctl, ip, journalctl); wakes
  that come meanwhile wait for it to come back.
- A job and an acting verb (all but `remove`, `trust` and WARP's sign-up, which wait on a password) never run at once:
  both take `OneChange`'s turn. Otherwise the keeper's start or reconnect reads `profile`
  saved by `up` before wg-quick has the interface, and starts the unit a second time.
- Wakes: rtnetlink's link and IPv4/IPv6 rule groups (`ip monitor link rule`), `wifi.bar` changing (the
  network is `wifi.bar`'s name while its kind is `connected`, which includes iwd's roaming),
  a verb finishing, an exit lookup done, and its own timers.
- The network known at start is `wifi.bar` at that moment; when the wifi module hasn't
  published yet, the first one seen counts as arriving on it.
- The exit (where the internet sees you) is looked up with curl at start, on a new network and
  whenever our tunnel or an app VPN comes or goes, and saved in vpn.json under `exit` with `for`:
  our tunnel's name, an app VPN's interface, or null for your own connection. An exit saved for
  another `for` is never shown, so an app VPN never shows the address from before it connected.
  `seen` keeps places for our servers Mullvad's list doesn't name. Core shows
  the saved one at any age and marks `fresh`. A test core looks up nothing unless
  `MARS_CORE_VPN_EXIT_URLS` (comma-separated) says where.
- Notifications use the key "mars-vpn", critical for a dropped tunnel.
