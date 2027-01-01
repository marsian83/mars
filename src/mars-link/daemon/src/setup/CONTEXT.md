# Installing the app from the laptop

A phone without the app joins a short-lived network the laptop opens and gets the app through
Android's "Sign in to network" sheet. The root half is `/usr/lib/mars/root/hotspot setup USER`
(`mars-link-setup@USER.service`, see the helper's docstring for DNS and the nft table).

- `network.rs`: each run's name "mars-link setup XXXXX" (5 random hex digits) and a 12-letter
  passphrase, both fresh, so a phone that joined one never joins a stranger's on its own. They
  go to root in `setup.json` (0600, with the page's port) and to the UI as the Wi-Fi QR text
  (`WIFI:T:WPA;S:..;P:..;;`, `\ ; , : "` escaped).
- `portal.rs`: the page and the APK over HTTP on 10.42.0.1 at a port inside `LINK_PORTS` (the
  firewall already lets private addresses in; the nft table sends port 80 there). Bound with
  IP_FREEBIND before `ap0` has the address, so any interface that can route to it reaches it;
  the page carries the one-time pairing secret, so only the hotspot (10.42.0.0/24) and loopback
  are answered (`from_hotspot`), never a neighbour on the laptop's own Wi-Fi. Any Host but 10.42.0.1 gets a 302 to
  `http://10.42.0.1/` (that is what makes Android show the sheet); `/` is the page, `/mars-link.apk`
  the app (attachment). One request per connection. The page is `portal.html`, a template with
  `{{laptop}}`, `{{app}}`, `{{app_size}}` ("14.2 MB", or "" without the file) and
  `{{pairing_link}}` (the current pairing code, a `mars-link:` link the app opens), swapped
  whole when the page is redesigned. Plain HTML and CSS, nothing fetched, light or dark from
  the phone's setting. The app's version isn't shown: nothing reads it from the APK.
- The app is `$MARS_PREFIX/share/mars/link/mars-link.apk` (`MARS_PREFIX` unset: `/usr`), with
  `mars-link.apk.version` beside it. `make install` (and `install.sh` in dev mode) installs both
  from `../../../app/`, where they are committed (`../../../app/CONTEXT.md`), so every laptop has
  the app after an update. Missing: `StartSetup` fails with "the app isn't
  available on this laptop".
- `mod.rs`: a run. `StartSetup` refuses while the user's hotspot runs, keeps or opens a pairing
  window (and keeps one open for as long as setup runs: a window that ends without a new pair is
  opened again, and the change goes out as `PairingCodeChanged`, not `PairingEnded`), then
  starts the unit under reach's lock (it conflicts with the group's, which systemd stops first).
  It ends when a device not paired at the start appears (paired), after 10 minutes (timeout),
  on `StopSetup` (stopped), or when the helper gives up or the unit is gone (failed: the
  helper's last words in `detail`; the unit gets 20 s to come up). Only this user's
  state.json counts (`../root_state.rs`): another user's setup run owns the folder. A helper
  that gave up (`GaveUp`) ends the run on the next read with its reason; a unit found down
  whose main process started after the ask and exited 3 or 4 ends it at once, with the file's
  reason or the exit's own words (a same-kind refusal writes nothing of ours). The daemon holds
  a reference on the unit (`Unit.Ref`, taken at start) so systemd keeps that exit status after
  the unit goes inactive (`../CONTEXT.md`, "Gave up"). Ending closes
  a pairing setup opened, stops the unit, deletes `setup.json` and gives the card back to reach (the
  group returns if wanted). `StopSetup` answers before that is done; a start takes what the last run
  left (`ended`) down first, under the lock both hold, so a teardown never reaches a newer run. The
  helper stops itself after 630 s and the unit after 11 min, for a daemon that is gone; a
  daemon that starts stops a setup unit left running.
- Progress comes from the helper's `/run/mars-link-setup/state.json` (this user's, read every second:
  "on", its detail while not, `stations`) and from the page's sends. Logged: up, a phone
  joined, the app downloaded, closed and why. Never addresses, names or user agents.
