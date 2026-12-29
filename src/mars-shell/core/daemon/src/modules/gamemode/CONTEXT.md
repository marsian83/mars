# gamemode

When a game is being played, and the switches for what the shell does then. The contract with
the modules that act on it is INTERFACE 3.1e.

## What counts as a game

The focused window, when Steam started it. A game started from the launcher counts: the
launcher starts it through Steam. Heroic's and Lutris's games count too, told by the variables
those set (`HEROIC_APP_NAME`, `LUTRIS_GAME_UUID`), but only for the switches: `playing`, below, is
Steam's alone. Two ways to tell Steam's, either is enough:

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

## The open game

`playing` is the game Steam has open, whatever has the focus (`open_game.rs`): Settings > Games's
card, and Activity's line leaves its processes out. It is found from the focused window, from
`/proc` at start, and when the page opens; it goes when the launch process ends, which a pidfd
tells (`process_end.rs`), so nothing is polled. Its name is Steam's, without the trademark signs.
Back to Game goes to the window of it that last had the focus, so a game core has only seen in
`/proc` offers no way back until it is focused once. `hypr.clients` can't tell: it is read only
while a connected client follows it, and a module isn't one.

`mars-game` leaves a record of what it started a game with (`$XDG_RUNTIME_DIR/mars/games/APPID.json`:
its pid, that process's start time, the picture, whether MangoHud is in it). `started_with.rs`
believes it only while that very process runs, and `waits` compares it with what is chosen now.
It is read when the game is found and again when a window of it takes the focus: a page opened while
the game starts, or a restart, finds the launch before `mars-game` has written its record. Until
then nothing waits for a restart.

Restarting (`restart.rs`): everything below the launch gets SIGTERM, 8 s later SIGKILL; the launch
process itself (Steam's `reaper`) ends by itself once they are gone, so Steam sees a game that
quit. Then `steam://rungameid/APPID` as the launcher does. The window isn't asked to close: games
answer that with a question of their own, or not at all.

## The picture

`Picture` in INTERFACE: kept in `[game_mode]`, and what one game does differently in
`[game_mode.games.APPID]`. Core keeps and shows it; `mars-game` (mars/.local/share/mars/bin) reads
it when Steam starts a game whose launch options are `mars-game %command%`. It has tests of its own:
`tests/mars-game/run`. The switches from before the levels (`upscale = true` with `render_scale`,
`overlay = true`) still count.

- **Upscale** is GE-Proton's fullscreen FSR (`WINE_FULLSCREEN_FSR`, `_MODE`, `_STRENGTH`): Wine adds
  one resolution, the screen's divided by 2, 1.5 or 1.3, to the game's list; the game draws at it
  in Fullscreen and Wine scales each frame up with FSR into the game's own full-size window. One
  window, so the frames still go straight to the display. So it works only for Windows games
  running on GE-Proton, and only after the player picks that resolution in the game's settings.
  `_STRENGTH` must be given: without it the FSR pass is skipped.
  Decided against: gamescope nested in Hyprland. Measured on this panel: variable refresh came
  on, but gamescope draws through subsurfaces, so Hyprland composited every frame (no direct
  scanout) behind a second frame queue, and play felt worse than without it.
- **Latest DLSS** has NVIDIA's own updater replace the game's DLSS files as it starts. Online
  games may take that for tampering, which is why it is off and says so.
- **Frame limit and overlay** are MangoHud's. It is loaded only when one of them is on as the game
  starts, since it sits in every frame. Loaded, it watches its config file, so both change at
  once: `mars-game --refresh APPID` writes that file in place (a file put in its place would lose
  the watch). A reload starts from MangoHud's defaults, so the file is always written whole. The
  player's own MangoHud.conf is only read: its look is kept, its list of figures only under All Stats.
- **Graphics chip** only shows on a laptop with two, and is the dedicated one until chosen.
  `DRI_PRIME=VENDOR:DEVICE!` for OpenGL and Vulkan on Mesa, NVIDIA's offload variables on its
  driver. `mars-game` looks again at each start: a chip without a driver or a render node (switched
  off, given to a virtual machine), or NVIDIA's driver without its libraries, and nothing is set, so
  the game starts on the chip Steam would use.
- What the player put in a game's launch options wins: the levels, the DLSS and the chip variables
  there are kept. Only the frame limit and the overlay chosen here come before MangoHud options typed
  there, since the page says what is on; the rest of those options is kept.

GE-Proton is the package `proton-ge-custom-bin`: Steam finds it in
`/usr/share/steam/compatibilitytools.d/proton-ge-custom`, and the package renames the tool to
`Proton-GE` in every release, so a game set to it survives updates. Its name is read from that
folder's `compatibilitytool.vdf`.

## What is installed

`steam_installed`, `upscaler_installed` and `overlay_installed` are read at start, when the
focused window changes (a GE-Proton or MangoHud put in place by hand is no package) and each
time a pacman transaction ends: an inotify watch on `/var/lib/pacman` (under `MARS_SYSROOT`)
sees `db.lck` go. Steam is the
package named exactly `steam`: a folder `steam-<pkgver>-<pkgrel>` in pacman's local database
(`steam-native-runtime` is another package). Without the watch (no inotify), they follow focus changes only.

MangoHud is not part of Mars (packages.txt): Settings > Games installs it through the Store when
a frame limit or the overlay is first turned on, and `overlay_installed` follows it in after that
transaction. `gamemode.set` takes both without it; `mars-game` then starts the game as it is.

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

Where the game runs on another chip than the one that drives the screen (NVIDIA beside AMD), the
screen may refuse those frames. Hyprland composites them then, and mars-scanout
(src/hypr/plugins/mars-scanout) stops it from trying each refused frame again, which cost the
game half its frame rate or more.

## The games

`gamemode.games` is read when the page opens, after each change of Steam's files, each transaction
and each time a game ends; closed, nothing is kept or watched. Which apps are games, their
systems and the Protons Steam offers come from `util/steam` (its CONTEXT.md). Covers are the
pictures Steam already keeps in `appcache/librarycache`; nothing is fetched.

## Changing Steam's files

`gamemode.change_steam` (`steam_change.rs`) changes two of them:

- Launch options, per Steam account, in `userdata/<account id>/config/localconfig.vdf`:
  `UserLocalConfigStore > Software > Valve > Steam > apps > "<appid>" > "LaunchOptions"`. Steam
  matches KeyValues keys without regard to case. An app played once has a block there; one
  never touched may have none, so a block is added for it. Every account's file is changed.
  Options without `%command%` are arguments Steam appends to the game's command, which is why
  they go after `mars-game %command%`. Nothing takes `mars-game` out again: with everything off
  it starts the game as if it weren't there.
- What runs a game, in `config/config.vdf` (`InstallConfigStore > Software > Valve > Steam >
  CompatToolMapping`). Key `"0"` is the default for every game without its own choice (priority
  75, what Steam writes for it), the others are single games (priority 250). Native Linux games
  never read the default, so they keep their Linux build.

How:

- Steam keeps both in memory and writes them when it exits, so a change made while it runs
  is lost. So a running Steam (a process whose `comm` is `steam`, under `MARS_SYSROOT`'s
  `/proc`) is closed with `steam -shutdown` first, and started again afterwards, the way the
  launcher starts an app, also when the change failed. Nothing is changed while a game runs (a
  process with `SteamLaunch` in its command line), since closing Steam would end it.
- The file is edited in place: only the values and blocks that change are touched, the rest is
  copied byte for byte, escapes are kept as written. Before the first change of a file, a copy
  is kept beside it (`*.vdf.mars-backup`), and never overwritten after.
- What to write is worked out before Steam is closed, so a file that doesn't parse, or files that
  say it already, leave Steam open; and again once it has closed, since it writes them as it goes.
- Steam gets 2 minutes to close: it finishes downloads and cloud saves first. Longer than that is an
  error with nothing written, and Steam isn't started again, as it may still be closing. Core
  stopping in between leaves it closed too.
- The job runs beside the module's loop (focus changes and other commands go on), one at a time
  (`jobs.rs`); `changing` is up meanwhile, and the reply comes after the games are read again.
