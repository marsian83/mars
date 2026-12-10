# gamemode

When a game is being played, and the switches for what the shell does then. The contract with
the modules that act on it is INTERFACE 3.1e.

## What counts as a game

The focused window, when Steam started it. A game started from the launcher counts: the
launcher starts it through Steam. Two ways to tell, either is enough:

- The window's class starts with `steam_app_`: what Proton gives every Windows game's windows
  (`steam_app_<appid>`).
- The window's process descends from a Steam launch. Steam starts every game under its
  `reaper` (`.../reaper SteamLaunch AppId=<appid> -- ...`), so an ancestor whose command line
  has the word `SteamLaunch` means Steam started it. That covers native games, and a game
  inside gamescope (the window is gamescope's, and `mars-game` runs under the reaper too).
  Steam's own windows don't descend from a reaper.
- A window's pid comes from Hyprland. For an XWayland window of a program inside a container
  it can be a pid from inside the container; then the ancestry finds nothing, and only the
  class can say it is a game.
- Decided against: the window's content type (`game`), which most games never set; any
  fullscreen window, which is also every video.

The ancestry is read from `/proc` (under `MARS_SYSROOT`) only when the focused window changes,
not on each new title.

## Why followers, not commands

Game mode never writes another module's state: no Do Not Disturb, no power mode remembered, no
sound choice changed. Each module that takes part follows the `gamemode` state and reads one
flag. So there is nothing to restore when the game loses focus, a crash of core in the middle
of a game leaves nothing switched, and a module that restarts reads the flag again.

Do Not Disturb in particular would have shown its pill over the game, saved itself to disk,
and made the inbox ask about pausing chats.

## Keeping the screen awake

A logind idle inhibitor (`Inhibit("idle", ..., "block")`, `util/idle_inhibitor.rs`, shared
with power's Stay Awake), held as the file descriptor logind
hands back and released by closing it; it also goes when core dies. hypridle honours those
("systemd idle inhibit active"), and it stops every listener: dim, lock, screen off, sleep.
A controller's buttons are no activity to the compositor, so without it a game played with one
idles out.

## The picture switches

`upscale`, `render_scale` and `overlay` are kept here and shown in Settings, but core does
nothing with them: `mars-game` (mars/.local/share/mars/bin) reads them when Steam starts a game
whose launch options are `mars-game %command%`, so they take effect at the game's next start.

Upscaling is GE-Proton's fullscreen FSR (`WINE_FULLSCREEN_FSR`, `_MODE`, `_STRENGTH`): Wine adds
one resolution, the screen's divided by 2, 1.5 or 1.3 (render scale 0.5, 0.67, 0.77), to the
game's list; the game draws at it in Fullscreen and Wine scales each frame up with FSR into the
game's own full-size window. One window, so the frames still go straight to the display.

- So it works only for Windows games running on GE-Proton, and only after the player picks that
  resolution in the game's settings. `_STRENGTH` must be given: without it the FSR pass is
  skipped.
- Decided against: gamescope nested in Hyprland. Measured on this panel: variable refresh came
  on, but gamescope draws through subsurfaces, so Hyprland composited every frame (no direct
  scanout) behind a second frame queue, and play felt worse than without it.
- GE-Proton is the AUR package `proton-ge-custom-bin`: Steam finds it in
  `/usr/share/steam/compatibilitytools.d/proton-ge-custom`, and the package renames the tool
  to `Proton-GE` in every release, so a game set to it survives updates. Its name is read from
  that folder's `compatibilitytool.vdf`.

## What is installed

`steam_installed`, `upscaler_installed` and `overlay_installed` are read at start, when the
focused window changes (a GE-Proton or MangoHud put in place by hand is no package) and each
time a pacman transaction ends: an inotify watch on `/var/lib/pacman` (under `MARS_SYSROOT`)
sees `db.lck` go. Steam is the
package named exactly `steam`: a folder `steam-<pkgver>-<pkgrel>` in pacman's local database
(`steam-native-runtime` is another package). Without the watch (no inotify), they follow focus changes only.

## Offering GE-Proton

- With Steam installed and GE-Proton not, one notification offers it and points at Settings >
  Play, which installs it through the Store. Asked at start and after each transaction.
- Once only: the flag `$XDG_STATE_HOME/mars/ge-proton-offered` is written after the post is
  accepted. Removing it brings the offer back.
- Not while the Store installs: a Store job holds an exclusive flock on `/run/mars-store/lock`
  from before its password prompt to its end, and installing Steam with GE-Proton takes several
  transactions over minutes. Each check takes a shared lock without waiting and lets it go;
  when the Store holds it, it asks again every 30 s, and only then is there a timer.

## How a game reaches the screen

Not core's: a Hyprland window rule (hypr/.config/hypr/windows.lua) makes `steam_app_*` windows
fully opaque and tags them as games. Opaque lets Hyprland hand their frames straight to the
display (`render:direct_scanout = 2`, games only); the tag switches variable refresh on
(`vrr = 3`), which XWayland games can't ask for. Native Linux games have classes of their own
and get neither.

## Every game's launch options

`gamemode.launch_options` puts `mars-game %command%` into the launch options of every installed
game (util/steam's launched apps), or takes it out.

- Launch options are per Steam account, in `userdata/<account id>/config/localconfig.vdf`:
  `UserLocalConfigStore > Software > Valve > Steam > apps > "<appid>" > "LaunchOptions"`. Steam
  matches KeyValues keys without regard to case. An app played once has a block there; one
  never touched may have none, so a block is added for it. Every account's file is changed.
- Steam keeps that file in memory and writes it when it exits, so a change made while it runs
  is lost. So a running Steam (a process whose `comm` is `steam`, under `MARS_SYSROOT`'s
  `/proc`) is closed with `steam -shutdown` first, and started again afterwards, the way the
  launcher starts an app. Nothing is changed while a game runs (a process with `SteamLaunch`
  in its command line), since closing Steam would end it.
- The file is edited in place: only the values and blocks that change are touched, the rest is
  copied byte for byte, escapes are kept as written. Before the first change of a file, a copy
  is kept beside it (`localconfig.vdf.mars-backup`), and never overwritten after.
- A file that doesn't parse stops the change before any file is written.
- Options without `%command%` are arguments Steam appends to the game's command, which is why
  they go after `mars-game %command%`.
- With GE-Proton installed the same job sets Steam's default Proton, in `config/config.vdf`
  (`InstallConfigStore > Software > Valve > Steam > CompatToolMapping`). Key `"0"` is the
  default for every game without its own choice (priority 75, what Steam writes for it); the
  others are games the player set in Properties (priority 250), and stay as they are, except
  those set to a hand-installed `GE-Proton*`, which move to the package. Native Linux games
  never read the default, so they keep their Linux build. Off removes key `"0"` when it names
  GE-Proton; a default chosen before is not brought back (the backup has it). Steam writes
  this file on exit too, which is why it changes under the same closed Steam.
- The job runs beside the module's loop (focus changes and other commands go on), one at a time;
  `steam.busy` is up meanwhile, and the reply comes after the recount is published.
