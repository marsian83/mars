# mars-shell

The resident desktop shell (bar, panels, launcher, lock screen, Settings, Files) and the apps
built on its design system, such as the Store and the Calculator. Words that belong to all of
Mars (Mars, Update, Feature, Extension) are defined here too.

## Mars

**Mars**:
The operating system this repo builds on Arch Linux: the desktop shell, the apps, the system
setup and the way they update together.
_Avoid_: the dotfiles (the repo's origin), the distro (in UI text)

**Update**:
Bringing a machine current: `git pull` plus SUPER+SHIFT+R (`setup.sh`), or `mars-update`, which
also upgrades the system's packages first. A change reaches a machine only this way.
_Avoid_: upgrade (that is pacman's), sync, deploy

**Mars's defaults**:
What the repo holds, which an update may replace. What is the machine's or the user's
(`monitors.lua`, `user.lua`, `settings.toml`) is a real file an update never writes into.
_Avoid_: config (alone), template, factory settings

**Feature**:
A part of Mars that is switched on and off as a whole with a switch in Activity, such as
Dictation or Devices. A feature that another needs refuses to go off unless the dependents go
off too; a feature that is off costs nothing.
Code: its services and core modules are listed in `features.toml`.
_Avoid_: service (a feature may have several), module (core's), plugin, add-on

**Extension**:
Something a person chooses to install that adds to Mars itself: it uses core's topics and
commands and the shell's design system, so it looks and moves like the rest of the shell and
costs nothing while unused. Mars ships without it and never installs one unasked. An **App**
is a separate program Mars only launches; a **Feature** comes with Mars and is switched off,
not removed.
_Avoid_: plugin (that is Hyprland's), add-on, app, integration

**Manifest**:
The file in an extension's package that names its program, its UI files, its topics, the core
commands it may use, and how it wakes. Core refuses anything the manifest does not list.
_Avoid_: plugin.json, descriptor

**Trigger**:
Something core watches on an extension's behalf (for now, a path changing) that starts the
extension when it happens. An extension wakes on triggers, runs while it is on, or runs while a
Bluetooth device of its own is connected.
_Avoid_: activation event, hook

**Hook**:
A core event sent to a running extension before it happens, which the extension may let pass,
cancel, or ask to wait (for example a notification arriving). Listed in its manifest; no answer
in time lets it pass.
_Avoid_: callback, filter, quieter (for the general idea)

**Inhibitor**:
A hold a client has on sleep, and with "lid" on a shut lid too (`power.inhibit`), with why
("2 sessions at work"). It ends when released or when its client goes. Core honours it within
its limits (battery, hours held, heat) and the lock screen shows why, with the holder's icon
when it names one.
_Avoid_: awake lock, keep-awake, busy file

**Kit**:
The public, versioned part of the design system that an extension's UI may use (`Mars.Kit`);
the rest of the shell's QML is out of its reach.
_Avoid_: SDK, API (on its own)

**Off list**:
The features the user switched off. An update never turns them back on.
_Avoid_: disabled list, blocklist

**Optional app**:
An app Mars installs that people may remove in the Store (an `optional:` line in
`packages.txt`); every other package Mars installs shows in the Store as part of Mars.
_Avoid_: extra, bundled app, bloat

**Multilib**:
Arch's repository of 32-bit packages (Steam, Wine). On by default; `mars-multilib off` turns it
off, and is refused while anything from it is installed.
_Avoid_: lib32, 32-bit repo

**Root helper**:
A program under `root/etc/mars/` that does one job as root for a user process (the firewall,
the hotspot, Store installs), and trusts nothing the caller names. Rules:
`docs/PRIVILEGE-RULES.md`.
_Avoid_: sudo script, daemon (it is not resident unless the rules allow it), privileged process

## People

**Desktop**:
One person's session: their Hyprland, shell and apps, on a terminal of its own. Several can run at
once; one is in front.
_Avoid_: seat (the screen and keyboard they share), login

**Behind**:
A desktop that runs while another person's is in front. It is always locked.
_Avoid_: background (that is for tasks), inactive

## Core

**Core**:
`mars-core`, the daemon that holds every piece of system logic, in modules. The UI, the lock
screen and scripts talk to it; the UI shows and asks, and decides nothing about the system.
_Avoid_: backend, server

**Module**:
One area of the system core owns, such as `audio`, `wifi` or `notify`. It fails and restarts
on its own, and never calls another module: it reads their topics and sends them commands.
_Avoid_: plugin, service, bar module (that is a **Bar item**)

**Hub**:
The part of core that holds every topic's current value and every client, and passes each
change to the clients that follow it.
_Avoid_: bus, broker, store (that is the Store app)

**Topic**:
A named value core publishes (`audio`, `notify.list`, `hypr.bar/eDP-1`): a state, a list, a
stream that keeps only the newest value, or a series of events. A follower first receives the
whole current value, then each change.
_Avoid_: channel, signal, property, subject

**Follow**:
To subscribe to a topic. A topic with arguments (`calendar.events/DATE/DATE`) exists only while
someone follows it, so nothing is worked out for a panel nobody has open.
_Avoid_: listen, watch (that is a file watcher), subscribe (the wire's `sub`)

**Command**:
A request the UI or a script sends to a module (`wifi.connect`). One with an id
gets exactly one reply; one without (a slider, typing) is replaced by a newer one still waiting.
_Avoid_: request, RPC, action; command for what a person types (that is a **Typed command**)

**Acting command**:
A command that changes the system. A dev core refuses it.
_Avoid_: write, mutation

**Dev core**:
A second core beside the live one, with its own sockets, that answers every topic and refuses
every acting command (observe mode), so it can run without touching the live desktop.
_Avoid_: test core (the `test` profile tests start), sandbox core

**Front door**:
The socket key bindings, `setup.sh` and scripts write plain words to (`toggle calendar`);
core turns each into a command or a UI event. `mars-shell-send` writes to it.
_Avoid_: control socket, IPC

**Prompt** (core's):
Something core waits on the user for: an administrator prompt, a keyring password, a Wi-Fi
passphrase, a Bluetooth pairing code. A restarted UI shows it again; it never holds a secret.
_Avoid_: dialog (how the UI draws one), popup, request (what asks, not what is shown);
prompt alone where the terminal's **Prompt** could be meant

**Build slot**:
A kept private copy of the repo for builds and tests (`src/mars-shell/tools/slot claim
LABEL`), so nothing half-made lands in the tree people deploy from.
_Avoid_: slot alone (that is a fingerprint's), worktree (it is one underneath), scratch copy

**Rig**:
A dev core and a slot's `mars-ui` running offscreen, for stills and clips. There is no
compositor behind it, so no blur, wallpaper or frame pacing.
_Avoid_: test harness, headless mode

## Surfaces

**mars-ui**:
The one resident Qt Quick process that draws the bar, every panel, the launcher, Settings, the
lock screen and the apps on the design system. Each of those is a surface in it, not a program.
_Avoid_: the frontend, the GTK shell (the retired first shell)

**Surface**:
Anything mars-ui puts on a screen: a **Layer** (the bar, panels, sheets, the lock screen) or an
ordinary window (Inbox, Files). Its window exists only while it is shown, unless it is kept warm.
_Avoid_: window (one kind of surface)

**Layer**:
A surface the compositor draws above or below ordinary windows and keeps in place, not one the
user moves or resizes: the bar, panels, sheets, the lock screen.
_Avoid_: overlay, popup

**Panel**:
A card that opens from a bar item or a key and closes again (Wi-Fi, Sound, Calendar, Media,
Devices), anchored under the item that opened it. It is made on first open and let go a minute
after it closes.
_Avoid_: popup, dropdown, flyout, widget, menu, popover (the design part a panel is built on)

**Warm**:
A surface kept after closing so the next open is instant, such as the launcher or the OSD.
Panels are not warm: they are let go a minute after they close.
_Avoid_: cached, preloaded, resident (everything in mars-ui is)

**Sheet**:
A card centred on the screen over a frost, closed by a press outside it: the Welcome, the
password sheet, confirmations. In Settings, only a task that ends in a decision (adding an
account, changing a password, confirming) is a sheet; a place to look around is a **Subpage**.
_Avoid_: modal, dialog, overlay

**Frost**:
The full-screen blurred layer a sheet sits on. The sheet's card enters only once the frost is
up.
_Avoid_: scrim (a plain dim), backdrop (what is behind a surface), blur layer

## Design system

**Design system**:
`ui/qml/design/`: every control, surface and motion the shell's panels and apps are built from.
A panel uses only its parts.
_Avoid_: component library, toolkit, theme (that is colours)

**One place**:
The rule that a look or a motion is written once, in the design system, and opted into; a panel
never writes its own shadow, blur, radius, colour, fade, slide or spring. The second panel that
wants one moves it there.
_Avoid_: shared styles, DRY

**Tokens**:
Every size, duration, alpha and glyph a design part may use, in one place, so one change, such as
Text size or the bar's size, applies everywhere at once.
_Avoid_: constants, variables, theme (the colours)

**Scheme**:
A named set of colours that colours the shell, apps, terminal and browser, picked on
Settings > Theme as "Colour scheme". The accent is a separate pick on top.
_Avoid_: theme (the page, and the pointer's and sounds' own themes), palette (a scheme's list of
colours), skin, dark mode (a scheme is dark or light, not a switch)

**Accent**:
The one colour the user may pick to replace a scheme's own accent, everywhere. The wallpaper
may follow it.
_Avoid_: highlight colour, primary, tint

**mars-theme**:
The script that writes the scheme, accent, fonts, corners and prompt into every app's own files
and brings running apps onto them without a restart.
_Avoid_: theme engine, restyler

**Glass**:
The material of every floating surface: see-through and blurred, with a hairline and a shadow.
Menus and tips inside a window use it opaque, since nothing blurs there.
_Avoid_: acrylic, blur (alone), translucent; frosted
(Frosted is one of the window glass looks in [hypr](../hypr/GLOSSARY.md))

**Hairline**:
The one-pixel edge drawn over a glass surface's tint so its rim reads crisp.
_Avoid_: border, stroke, outline

**Corner**:
One of four rounding sizes (window, card, control, small) set in Settings and shared with
Hyprland, so shell and windows round alike.
_Avoid_: radius (a corner's size), rounding, border-radius

**Squircle**:
The shape every corner has: a superellipse whose curve meets the straight edge smoothly, the
same in the shell and in Hyprland.
_Avoid_: rounded rectangle, smooth corners, circular corners

**Icon tile**:
The squircle every app's icon is drawn in, filled by the icon itself or by a color behind it.
_Avoid_: icon background, icon plate, icon mask

**Icon colour**:
The Settings > Theme pick for app icons: Original (their own colors) or Tinted (the accent's).
_Avoid_: icon theme, monochrome icons, icon style

**Tinted icons**:
The one-color app icons Tinted draws, downloaded as one set (mars-tinted-icons). An app not in the set keeps its own icon, shaded in the accent.
_Avoid_: logo pack, icon pack

**Concentric**:
Corners nested so the inner corner is the outer corner minus the gap between them, which keeps
the two edges parallel all the way round.
_Avoid_: nested radius, inner radius

**Corner level**:
The one Corners pick in Settings > Theme (Sharp, Default, Rounder) that scales every corner
from the four sizes by its share: windows, panels and controls each by their own.
_Avoid_: corner style, roundness, radius preset

**Pill limit**:
How round a corner may get against the side it sits on, as a share of that side: Rounder
holds a corner short of making a box a capsule, Default and Sharp leave it alone.
_Avoid_: max radius, clamp

**Pill corner**:
The corner of a chip, tag, text pill, count or badge: a full capsule, or the small corner in Sharp.
_Avoid_: pill radius, height / 2

**Preset**:
A named set of values a page can go back to (Camera, Sound): **built-in**, Mars's own and fixed, or
**yours**, saved, updated, renamed and deleted by the person. Changing a value afterwards makes it
**edited**; values that are no preset's are **custom**.
_Avoid_: profile, mine, forget (in text for people: delete)

## Motion

**Feel**:
A named motion preset (`ENTER`, `LEAVE`, `GLIDE`, `SNAP`, `POP`, and others in `ui/feels.json`),
picked by what the motion means, not by looks. Each is a **Spring** with a set response and
damping. The Hyprland plugins compile the same ones in, so a window and a card settle alike.
_Avoid_: easing, curve, animation preset, transition

**Spring**:
The motion itself: a value pulled toward its target, which keeps its speed when the target
changes mid-way, so a motion can be caught and turned around. A **Feel** is a named one.
_Avoid_: tween, animation

**Overshoot**:
How far a spring passes its target before settling: quick and big enough to see, used where a
motion has force (arriving, toggling, letting go), never on leaving.
_Avoid_: bounce, elastic (the rubber edge of a scroll)

**Presence**:
How a surface or card enters and leaves: it starts small at where it came from (a panel at its
bar item, a menu at the point asked), scaling up as it fades in, and can be caught mid-way.
The opposite of **Grow**, which opens room in a layout.
_Avoid_: transition, animator, appear

**Glide**:
A value moving to its place with no overshoot (the `GLIDE` feel), such as an item scrolled into
view.
_Avoid_: smooth scroll, ease; the pointer's **Pointer glide** (hypr's)

**Grow**:
Opening room in a layout on a glide, clipping what is inside as it does; one of the few motions
allowed to change size.
_Avoid_: expand (a page opening out of an item), accordion

**Reduce motion**:
The one switch under which nothing travels, bounces or loops for show: things fade or are simply
there. What tells of progress or work goes on.
_Avoid_: reduced motion, no animations, accessibility mode

**Same sound**:
Both ears get all of a stereo sound, half of each side: for hearing with one ear, or one earbud.
_Avoid_: mono, downmix, same in both

**Flash**:
One wash of colour over every screen that tells of a notification or a ring without a sound.
_Avoid_: blink, strobe, visual bell, alert

**Reduce transparency**:
The one switch under which every **Glass** is Solid, the launch card's too. What
was picked is kept and comes back when it goes off.
_Avoid_: reduced transparency, solid mode, opaque

## Store

**Store**:
The Mars app that finds, installs, updates and removes software from the Arch repos and the
AUR.
_Avoid_: installer, app center, software center, package manager

**App**:
Something a person launches: it has an icon, a name and a window. The Store browses apps.
_Avoid_: program, application (in UI text)

**Package**:
One pacman or AUR package. An app is installed as a package, but most packages (libraries,
fonts, command-line tools) are not apps; search reaches them too.

**System package**:
An installed package that the Installed page does not list as an app: neither a catalog app's
package nor an AUR or other foreign package installed on purpose. Installed folds its waiting updates
into one line; Update all updates them with the apps.
_Avoid_: library (many are tools or data), dependency (some were installed on purpose)

**Variant**:
One of several packages of the same app (`localsend`, `localsend-bin`, `localsend-git`). The
app's page lists the others as "Other versions".
_Avoid_: flavour, alternative, fork

**Service start**:
What an install does beyond installing: it starts the app's system services and adds the person
to the app's own groups, in the same password prompt, because Arch packages never do. A curated
`[[service]]` entry names them per package; the person logs out and back in for a group to count.
_Avoid_: autostart, enable

**Catalog**:
The one file, built daily from the Arch AppStream catalog, Flathub's content, the AUR and the
curated files, that gives the Store its pictures and text. It describes apps; it never decides
what gets installed.
_Avoid_: index, database, feed

**Curated files**:
The hand-edited files in `mars/.local/share/mars/store/curated/` that the daily catalog build
reads: the decisions no rule can make. One file per kind of app (`browsers.toml`, `chat.toml`,
...), and any entry may go in any of them; the build reads them all as one.
_Avoid_: allowlist (when meaning the whole folder), config, curated.toml

**Written app**:
An app whose page a curated file writes itself, for a package no catalog describes: its text,
icon and screenshots come from its own metainfo file, from fields written in the curated file,
or both. It has no release notes.
_Avoid_: custom app, manual entry

**Update all**:
The Store's only way to update packages: every repo package together (`pacman -Syu`), then the
AUR updates selected in its sheet. Arch can't update one app safely on its own. Firmware updates are never part of it.
_Avoid_: upgrade, per-app update

**Marked update**:
An AUR update whose package scripts changed in more than version numbers and checksums, or can't
be compared with the installed version. Its mark says how ("New install script"), and it isn't
selected until the person selects it. Code calls the others routine.
_Avoid_: suspicious, unsafe, risky (nothing was judged, only compared)

**Firmware update**:
A newer version of a device's own firmware (system firmware, embedded controller, SSD, dock,
receiver, the Secure Boot revocation list) that its maker published to LVFS and fwupd installs.
On Installed, one row per device under Updates, with its own Update button; some finish at the
next restart. Not to be confused with the firmware files a driver loads (Drivers' "firmware
missing") or with the machine's firmware as Secure Boot speaks of it. UI text always says
"firmware update" in full or names the device.
_Avoid_: BIOS update, device update, firmware (alone, in UI text)

**Skipped**:
What people read for a held package (see **Held package** in [mars-undo](../mars-undo/GLOSSARY.md)):
a version an undone update brought, which Update all leaves out until a newer one is out, or a
package the user told pacman to ignore (`IgnorePkg`), or a firmware update that failed twice on
a device, until a newer release is out. On Installed, a skipped app is a row under
Updates with a "Skipped" pill, and Install Anyway in its menu when an undo is why; a skipped
system package is a line in the system packages fold. Code says `held`.
_Avoid_: blocked, ignored, pinned (in UI text)

**Plan**:
What an install or Update all will do, worked out before the password prompt: packages,
download size, free space, whether a restart is needed.
_Avoid_: preview, summary, dry run

**Installed**:
The Store page listing installed apps, with Update all.
_Avoid_: Library, My apps, Updates

**Today**:
The Store's front page, filled anew each day: App of the Day, Apps of the Week, list cards and
Recently updated.
_Avoid_: Home, Discover, Featured

**Category**:
One of the Store's eight sidebar groups (Graphics & Photography, Audio & Video, Games, Office,
Internet & Chat, Developer Tools, Education & Science, Utilities), each a fixed set of
freedesktop main categories. An app belongs to every category its metadata names.
_Avoid_: section, genre, Browse

**Subcategory**:
A finer freedesktop category inside a category (Photography, Raster graphics, Web browser),
shown as a chip on the category page and named in sentence case.
_Avoid_: tag, filter

**Lockup**:
An app's icon, name and summary drawn together; the one way a row or a card names an app.
_Avoid_: tile, badge

**List card**:
A Today card with a title over a few app rows (each with its small button).
_Avoid_: shelf, collection

**Popularity**:
The share of Arch computers that report having a package (pkgstats). It only orders category
pages and breaks ties in search; the Store never shows it.
_Avoid_: downloads, installs, rank

## Calculator

**Calculator**:
The Mars app for arithmetic, scientific functions, units, matrices and equations, on the
libqalculate engine.

**Keypad**:
The set of keys the Calculator shows: the Simple keypad or the Scientific keypad. One switch
flips between them.
_Avoid_: mode, layout

**Arrangement** (Calculator):
How the keypad and display are laid out for the window's size: Stacked, Side by side or Full
board. Not the screens' Arrangement page in Settings.
_Avoid_: layout, shape, orientation

**Stacked**:
The Calculator's arrangement for a tall window: the display on top and one block of keys under
it; second functions sit behind Shift.
_Avoid_: shape, layout, orientation, portrait

**Side by side**:
The Calculator's arrangement for a wide window: function keys on the left, the number pad on
the right.
_Avoid_: shape, layout, orientation, landscape

**Full board**:
The Calculator's arrangement for a large window: every function shown in labelled groups, no
Shift, history in a side column.
_Avoid_: expanded, shape, layout

**Echo line**:
The line above the input that draws the expression as the engine read it, as real math.
_Avoid_: reading, interpretation, preview

**Live result**:
The greyed result shown while typing, before `=`. Empty while the input is incomplete or wrong.

**Blank**:
A ▢ inside an inserted function (∫, Σ, lim) that Tab moves between.
_Avoid_: slot, placeholder

**Second function**:
What a key does with Shift, labelled above the key.
_Avoid_: 2nd, alt

**Variable**:
A name holding a number, a complex number or a matrix, saved across restarts. M, the memory
behind M+ and M−, is one variable.
_Avoid_: memory, named matrix

## Overview

**Pinch**:
Four or five fingers drawn together on the touchpad: the live desktop shrinks into the workspace
overview under the fingers.
_Avoid_: zoom out, pinch gesture

**Spread**:
Fingers drawn apart with the overview open: it zooms into the card under the pointer.
_Avoid_: pinch out, expand

**Hand-off**:
The moment during a pinch when the Hyprland plugin, which drew the first frames, stops and the
shell's overview draws the same picture and carries on.
_Avoid_: takeover, switch-over

**Pinch mode**:
The overview while a pinch or spread drives it: it follows the fingers instead of easing on
its own.

## Pointer

**Pointer**:
The arrow, hand or other shape that follows the mouse or touchpad on screen. The blinking mark
where typed text goes is not a pointer.
_Avoid_: cursor, mouse cursor

**Pointer theme**:
A named set of pointer shapes drawn by one author, such as Bibata Modern Classic (the default)
or another named theme. Settings > Pointer lists the ones Mars offers; the default comes first.
_Avoid_: cursor theme, pointer style, cursor set

**Custom colours**:
A fill and an outline the user picks for a pointer theme whose drawings can be recoloured, in
place of one of the colours its author ships. Shown as the Custom dot under the theme's card.
_Avoid_: own colours, user colours

## Fonts

**Text size**:
The one factor all text is drawn at, in the shell and in apps, picked from five stops on
Settings > Fonts. It grows text and the boxes that hold it, not pictures or spacing.
_Avoid_: zoom (a window's own Ctrl+=), scale (Arrangement > Size), font size

## Wallpaper

**Collection**:
A GitHub repo, or a folder in one, whose pictures Settings offers as wallpapers for a theme.
_Avoid_: catalog (that is the Store's file)

**Made for** (a scheme):
A picture inside one of that scheme's collections. It keeps its own colours when picked, unless
the wallpaper follows a chosen accent; every other picture is recoloured.
_Avoid_: native, matching

**Default wallpaper** (of a scheme):
The picture a scheme ships inside Mars (code: shipped), with its depth map, shown while no
picture is picked. It counts as made for its scheme. Settings offers it as the "Default" tile,
first under "Made for"; picking it clears the pick rather than copying the file.
_Avoid_: stock, built-in, fallback wallpaper

**Depth map**:
The stored picture beside a wallpaper that says how near each point of it is: bright is near.
Worked out once per wallpaper by a small model, on the machine.
_Avoid_: depth (alone), heightmap, z-map

**Flat**:
A wallpaper whose depth map Mars doesn't trust, usually flat art the model reads as a bowl
(edges near, middle far). No depth effect uses it. The rule that decides it is the **flat
check**.
_Avoid_: bowl, gated, the gate, 2D

**Depth effects**:
The feature that works out depth maps and lets the wallpaper (and later the lock screen) use
them. On by default; off means nothing runs, and the model is deleted after a day.
_Avoid_: parallax (that is one effect), 3D wallpaper

**Parallax**:
The depth effect on the desktop wallpaper: for a moment after a workspace switch, a three-finger
swipe, an unlock or while the overview zooms, near things in the picture move against far ones,
then it rests as the plain picture.
_Avoid_: tilt, 3D effect

**Music wallpaper**:
The desktop wallpaper moving with the music that plays, through its depth map, turned on from the
Now Playing card until the song stops. Its one look so far is **breathing**: near things push
toward you with the bass and each beat.
_Avoid_: visualizer (that is the card's wave), dancing wallpaper, beat mode

**Still plane**:
The depth that doesn't move in the parallax: the far background. Nearer things move more.
_Avoid_: focus, anchor plane

**Nudge**:
The parallax after a workspace switch: out the way the windows go and back.
_Avoid_: bump, kick

**Step back**:
The parallax while something covers the desktop: near things spread out from the centre, as if
the picture had come toward you. The lock steps it back at once, hidden; the overview's cards
step back as they shrink into the grid and stay back while a picked one grows.
_Avoid_: zoom (that is the overview's camera)

**Settle**:
The stepped-back wallpaper coming forward to rest in one glide, when the lock or the overview
goes.
_Avoid_: snap back, return

**Covered**:
The desktop while the overview or the lock screen is over it. A workspace switch made while it
is covered doesn't nudge the wallpaper; it settles when the cover goes.
_Avoid_: hidden, obscured

## VPN

**Auto-Connect**:
The VPN turning itself on when the computer joins Wi-Fi that isn't trusted, and off again on
Wi-Fi that is. It uses its own server (Most Used, Last Used, or one place chosen), never changed by
connecting somewhere by hand.
_Avoid_: Connect on Demand, on-demand (the old name)

**Place**:
What the Server list offers: a country, a city, or one server. Connecting to a place picks
its fastest server.
_Avoid_: location (in UI text; `location` is the saved key of the place last chosen by hand)

**Cloudflare WARP**:
Cloudflare's free VPN, offered in the Server list before it is set up. It hides your traffic
from the Wi-Fi you're on, but not your country.
_Avoid_: WARP alone in UI text, free VPN

**App VPN**:
A VPN another app runs, such as NordVPN, Mullvad's own app or Cloudflare's WARP app, seen while
its tunnel carries all traffic. The panel and bar show it and open its app, but never drive it;
one whose app can't be told is "another VPN" in UI text.
_Avoid_: foreign tunnel, third-party VPN, external VPN

**Local Network**:
The VPN option that lets private addresses (the home or office network, other subnets behind
its router) skip the VPN. On unless turned off. The VPN's own DNS server stays inside it.
_Avoid_: LAN passthrough, split tunnel (that is choosing per app or per address)

## Shortcuts

**Shortcut**:
A saved list of steps that does a job in one go, run by hand or by an automation. Built in the
Shortcuts feature; kept per machine, never shipped with Mars.
_Avoid_: keyboard shortcut (that is a **Keyboard Shortcut**), routine, flow, macro, workflow

**Keyboard Shortcut**:
A key combination bound to something, listed on Settings > Shortcuts.
_Avoid_: shortcut alone, keybind (in UI text)

## Settings

**In effect**:
What the system uses now: the scheme, prompt, font or pointer look. A tried one is in effect
until it is saved or put back.
_Avoid_: current, settled (that is a slider let go)

**Saved look**:
The scheme, accent and wallpaper settings.toml holds while another choice is tried: the "Saved"
side of the Theme preview, drawn live beside the one in effect.
_Avoid_: before, old theme, original (that is a wallpaper's kept picture)

**Held pick**:
What the user just picked, shown as chosen (with a spinner) from the click until it is in
effect or the pick fails. A newer pick takes its place.
_Avoid_: pending, asked, waiting

**Settings index**:
Every page and every row or header title of Settings, with the words people type for each
(`ui/qml/settings/index.json`). Settings' search and the launcher find settings through it.
_Avoid_: search index, registry, catalog

**Row link**:
A page plus a row's title as shown (`settings.open {page, row}`): Settings opens the page,
scrolls the row into view and flashes it once.
_Avoid_: deep link, anchor, URL

**Page** (of Settings):
One entry of Settings' sidebar, under one of six headings: Look & Feel, Desktop,
Devices, Security, System, Learn.
_Avoid_: tab, pane, section (a header inside a page)

**Subpage**:
A page opened from a row ending in › inside a Settings page (Theme › Wallpaper effects). It
slides in from the right in place of the page, with ‹ and the page's name to go back. Anything
you look through or adjust is a subpage, never a sheet.
_Avoid_: nested menu, detail page, drill-down, sheet (a task that ends)

**Revealed rows**:
The one or two rows that open under a switch while it is on (Throw's options), and close
again when it is turned off. More than two is a subpage.
_Avoid_: expander, accordion, disclosure, expand (a page opening out of an item)

**Explainer**:
The large card an ⓘ next to a setting opens while the pointer rests on it (or the ⓘ has keyboard
focus), saying what it does, with an animation where one helps. It holds no control, so it
closes as soon as the pointer leaves the ⓘ, or on Escape. A choice best seen before it is picked
opens the same card while the pointer is on it.
_Avoid_: tooltip, popover, help, info popup

**Trying**:
A Settings choice shown on the real desktop but not yet saved, with Save and Cancel. Closing
Settings puts the saved choice back.
_Avoid_: preview (the Theme page's picture), draft, pending; trial (a screen change's or a
driver's, defined in their own sections)

**Open at login**:
An app the session starts when the user logs in: an XDG autostart entry
(`~/.config/autostart`, `/etc/xdg/autostart`) the session would start, listed on Settings >
Apps. Mars's own daemons are not; they are switched in Activity.
_Avoid_: startup apps, autostart, login items (search words only)

**Update History**:
Settings > About's list of the undo points mars-undo keeps (see **Undo point** in
[mars-undo](../mars-undo/GLOSSARY.md)), newest first. A row undoes its update, or every update
since it, at the next restart; only the system changes, never the home folder. Its Undo and
Redo are the words of the automatic "Your update was undone". **Redo** here is undoing to the
point **Before you undid it**, not Finish Update's last step.
_Avoid_: restore, rollback, revert, go back (search words only)

**Before you undid it**:
The undo point taken just before an undo from Update History, so the system as it was can come
back: its row offers "Redo Update…" / "Redo N Updates…".
_Avoid_: restore point, backup, previous state

## Bar

**Bar item**:
One thing on the bar: the Mars logo, the workspace strip, or a status item such as the
calendar, Wi-Fi or the battery.
_Avoid_: module (that is a part of core), widget, applet, icon (some items show text)

**Mars logo**:
The bar item that opens notifications. It sits at the far left or the far right of the bar,
as the user picks.
_Avoid_: notifications button, start button, menu button

**Workspace strip**:
The bar item that shows the workspaces. It sits in the left, middle or right bar place, as the
user picks, always as an item group of its own.
_Avoid_: workspaces bar, workspace switcher, pager

**Bar place**:
The left, the middle or the right of the bar: the left starts at the bar's left edge, the right
ends at its right edge, the middle is centred. Each holds item groups in reading order, or none.
_Avoid_: place alone (that is the VPN's), side, section, zone; arrangement for where the bar's
items sit (Arrangement is the screens' page in Settings)

**Item group**:
Bar items drawn side by side as one run. With the Islands bar shape each group sits on its own
glass pill.
_Avoid_: island (that is the pill drawn under a group), cluster, section

**Item run**:
The bar items before the workspace strip (the start run) or after it (the end run), in the
order the user dragged them into. With the strip at a side the two runs join into one item
group. The Mars logo and the strip are in no run.
_Avoid_: section, side (a run is not a bar place)

**Bar shape**:
Settings > Bar's choice of how the bar is drawn: Full bar (one strip across the screen), Islands
(a glass pill under each item group, the wallpaper itself between them) or Floating (the bar
set apart from the screen's edges).
_Avoid_: bar background, bar style, layout; opaque, glass, islands (the words of the saved file)

**Solid bar**:
The Settings > Bar switch that draws the bar in the scheme's plain background colour instead of
glass, whatever its shape. The glass choices below it (Solid, Frosted, Clear, Custom, or Follow
windows) are the window glass settings, defined in
[hypr](../hypr/GLOSSARY.md) (see **Solid**, **Frosted**, **Clear**, **Custom**).
_Avoid_: opaque bar

**Workspace numbers**:
Where the bar's workspace numbers start: at 0 (the first workspace is workspace 0, Super+0
goes there) or at 1 (Super+1 goes to the first, Super+0 to the tenth). The keys always match the
labels.
_Avoid_: numbering offset, index, zero-based

**Workspace 0**:
The first workspace while numbers start at 0. The bar shows it as the icon the user picked
(the book unless changed; the digit 0 is one of the choices).
_Avoid_: home workspace (the default icon is a book, not a house), zeroth workspace

## Power

**Sleep culprit**:
The one device, driver or process the kernel names as the reason a sleep failed or a wake was
slow. Power shows it as a line such as "X wouldn't pause for sleep"; Mars never guesses one from
the hardware. The label is a code word.
_Avoid_: blocker, offender, blame

**Sleep lock**:
An app's request to the system not to sleep, held until the app lets go (systemd's block
inhibitor on sleep). Mars names who holds one when it stops a sleep. A code word: the UI shows
the app's name. **Stay Awake** is Mars's own.
_Avoid_: wake lock, inhibitor (in UI text)

## Firewall

**Firewall**:
The rules that decide which connections from other computers may reach this one; Settings >
Firewall turns it on and off. Underneath it is ufw: incoming is denied unless allowed, outgoing
is allowed.
_Avoid_: ufw (in UI text)

**Allowance**:
A rule in ufw that lets something in, by name: an app profile (Mars Link, Hotspot, LocalSend), a
rule's comment, or its port. A code word: the UI says an app or a port is allowed.
_Avoid_: exception, hole, open port

**Trusted network**, **public network**:
The two kinds of network, chosen by the person. On a trusted one other devices reach more apps, and
Auto-Connect VPN stays off. Every network is public until it is trusted; one without a password,
or that Mars can't recognise again, always is. The firewall and the VPN share the one list.
_Avoid_: home network, private network, safe network

**Shut out**:
Running and waiting for connections, with no row in the firewall's list to let any in.
_Avoid_: blocked app

**Block all**:
"Block all incoming connections", which Settings no longer turns on: one rule above every allowance that shuts them all out
without removing them; turning it off brings them back as they were.
_Avoid_: shields up, lockdown

## Secure Boot

**Secure Boot**:
The firmware starting only boot images signed with keys it trusts. Mars's keys are made by the
installer and put into the firmware from the Welcome or Settings > Secure Boot; turning it on is
`secureboot` in code.
_Avoid_: UEFI security, verified boot

**Setup Mode**:
The firmware's state with its keys cleared, the only one in which new keys can go in. The
person reaches it in the firmware's own settings; Mars only restarts into them.
_Avoid_: key reset (in UI text, except to quote the firmware's own option)

**Restart pending**:
Mars's keys went into the firmware during this boot and Secure Boot isn't on yet: a restart
finishes it, on firmware that turns it on by itself; on the rest it becomes Almost on. Never
shown as done. `pending` in code; enrolling keys is `enroll`
in code only.
_Avoid_: enrolled, enrol (in UI text)

**Almost on**:
Mars's keys went into the firmware in an earlier boot, and Secure Boot is still off: the
firmware didn't turn it on by itself, so the person turns it on in the firmware settings.
`switch_off` in code. Never shown as done.
_Avoid_: pending (for this state), enrolled

**Unfinished**:
Mars's keys went into the firmware, but a boot file Mars signs isn't signed, or isn't listed for
sbctl to sign again after updates: restarting then wouldn't start, or the next update would
leave it unsigned. Try again finishes it without putting the keys in again. `unfinished` in
code; finishing is `enroll` too.
_Avoid_: half-enrolled, partial

## Update History

**Update History**:
Settings > About's list of the undo points mars-undo keeps, newest first, each the system as it
was before an update, an install or a removal. A row undoes its update, or every update since
it, at the next restart. `history` in code; the newest point has the undo entry (see **Undo
point** in [mars-undo](../mars-undo/GLOSSARY.md)).
_Avoid_: restore, rollback, revert, go back, snapshots (in UI text)

**Before you undid it**:
The point taken just before an undo from Update History: the system as it was then. Its row
offers Redo. `undid` in code (a point's kind), `before` in `undoing`.
_Avoid_: backup, restore point

**Redo** (in Update History):
Undoing to a Before you undid it point, which brings back what an undo took away. It is not
mars-undo's `redo` verb, which is Finish Update's last step. `redo` in an `undone` notice.
_Avoid_: reapply, roll forward

**Blocked** (Update History):
Why no undo can start now, one reason at a time: an older system, a start that failed its check,
an undo not finished, a system not yet proven since its last update, an update running. The
list shows the reason with no buttons. `blocked` in code.
_Avoid_: disabled, unavailable (in UI text)

## Fingerprint

**Fingerprint**:
A saved print with the name given to it; until named it is "Fingerprint N", N its slot's place.
_Avoid_: print, template

**Reader**:
The fingerprint device fprintd talks to.
_Avoid_: sensor, scanner

**Slot**:
One of fprintd's ten storage places for a person's prints. Never shown, and never the finger
that was used: names say that.
_Avoid_: finger name

**Adding a fingerprint**:
Touching the reader until fprintd has the whole print. `enrol` stays the code's word.
_Avoid_: enrol, register (in UI text)

**Touch**:
One press or swipe on the reader.
_Avoid_: scan, stage

**Administrator prompt**:
The sheet that asks before something changes the system (polkit's).
_Avoid_: polkit (in UI text)

**Fingerprint step**:
The part of an administrator prompt that waits for a touch (`touching`).

**Touch offer**:
A one-time permission, given by the root side, for the next administrator prompt to have a
fingerprint step (`offer-touch`). Without one the prompt asks the password.
_Avoid_: password chosen (the old skip flag, turned around)

## Welcome

**Welcome**:
The window a machine new to Mars opens at its first login: four keys, the setup rows, apps.
Later it is the one page "Finish setting up".
_Avoid_: onboarding, tour, first-run wizard

**Setup row**:
One thing to set up on the Welcome's setup page, "Make it yours" at first and "Finish setting
up" later (Your phone, Fingerprint), listed only
where it applies; done, hidden, or left.
_Avoid_: task, step, checklist item

**Try** ("Try it", then "Try again"):
The Welcome stepping aside so the real launcher, overview, lens or Settings > Shortcuts
opens; it is tried once the thing opened.
_Avoid_: demo (that is the Shortcuts page's animation)

## Files

**Files**:
The Mars file manager: windows that browse folders, drives, servers, archives, Recents and the
Trash. The code calls it the explorer.
_Avoid_: explorer (in UI text), file manager (the role Files fills)

**File picker**:
The window an app gets when it asks to open or save a file, drawn by the shell instead of the
app's toolkit: the same browser as Files, with a footer to accept or cancel.
_Avoid_: file chooser (the portal's name for the request), open dialog, save dialog

**Browser** (of files):
The one folder-browsing part both Files and the file picker are made of: the views, path bar,
sidebar and preview pane. A new way to look at a folder goes here, not into one of the two.
_Avoid_: file list, view (one of its three arrangements); browser alone where the web
browser could be meant

**Filter**:
A named set of file types an app gives the file picker. Files that don't match stay listed but
dimmed, and can't be chosen.
_Avoid_: hide (nothing is hidden by a filter)

**Choices** (in the file picker):
Extra options an app puts in the picker's footer beside the filters, such as an encoding.
_Avoid_: options, preferences

**Sidebar**:
The left column of the browser: Recent, Places, Pinned and Devices, with Network after them in
Files. Pinned is always there; the others show only when they have rows.
_Avoid_: places panel, favourites

**Places**:
The sidebar section of Home and the user's standard folders.
_Avoid_: bookmarks (those are Pinned), locations

**Standard folder**:
One of the user's named folders (Desktop, Documents, Downloads, Music, Pictures, Videos). It has
its own glyph and comes first in Home.
_Avoid_: special folder (the code's key), user dir, XDG folder

**Pinned** (folders):
Folders the user put in the sidebar with "Pin to the sidebar".
_Avoid_: bookmarks (the code's file), favourites, starred

**Recents**:
The view of files opened lately, from no folder at all. The sidebar's Recent section lists
folders; Recents lists files.
_Avoid_: history, recent files

**List**, **Grid**, **Columns**:
The three views the browser can show a folder in. Columns shows one column per folder down the
path, all open at once.
_Avoid_: icons view, details view, tree

**Path bar**:
The crumbs above the browser. A click on its empty space, Ctrl+L, or typing `/` or `~/` turns it
into Go to Path.
_Avoid_: address bar, location bar, breadcrumbs

**Go to Path**:
The field where a path or a server address is typed, with Tab completion.
_Avoid_: path jump (the code's name), location entry

**Preview pane**:
The side column showing the chosen file's picture, the start of its text or its first frame,
and its details.
_Avoid_: details pane, inspector

**Quick look**:
The large preview of the chosen file that Space opens over the browser and Space or Escape
closes.
_Avoid_: preview pane (the side column), viewer, peek (the Inbox's)

**Thumbnail**:
A small picture of a file, taken from the thumbnail cache other programs fill; core never makes
one.
_Avoid_: icon (a glyph by file kind), preview (the pane)

**File kind**:
The class a file's type puts it in (folder, image, video, audio, pdf, document, spreadsheet,
slides, text, code, archive, other). It picks the glyph and the Kind sort.
_Avoid_: file type (that is the MIME type), extension

**Walk**:
How the file explorer searches: every name below a folder is read once and kept only while the
search is open, with no index on disk. A list cut short says so.
_Avoid_: crawl, scan, index

**Open with**:
The menu of apps that can open the chosen file: the default first, then the recommended and
related ones, then "Other app...".
_Avoid_: open in, send to

**Default app**:
The app a file's type opens with on a double click. A downloaded program or `.desktop` file
has none, so it never runs from a double click.
_Avoid_: handler (the code's module), preferred app, association

**Came with other apps**:
An app nobody asked for: its package was installed because another one needs it. It waits in the
closed row at the end of Settings > Apps until it is used (default app, open at login, in the dock).
_Avoid_: dependency, system app, hidden app

**Always open with**:
Opening a file with another app and keeping that app as the default for its type.
_Avoid_: remember, set as default (the Settings and Properties verb)

**Role**:
A row of Default apps in Settings > Apps (web pages, terminal, text files, images...) whose
default app covers a whole set of file types at once.
_Avoid_: category (that is the Store's), kind

**Show in folder**:
A behaviour with no label of its own: opening a file no app can open makes Files open its folder
with the file chosen.
_Avoid_: reveal (the code's word for scrolling a row into view)

**Job**:
One long file operation (copy, move, trash, delete, restore, extract, compress, rename...) with
progress, pause and cancel, listed in Files and told by a notification when it ends.
_Avoid_: task, transfer (that is a device's, mars-link's word), operation (in UI text)

**Lane**:
The pair of drives a job reads from and writes to. One job runs per lane; the others wait,
saying "Waiting for another job on these drives".
_Avoid_: queue, slot

**Clash**:
A file about to land on a name already taken. Core finds every clash before writing anything and
asks once: Replace, Keep both or Skip. A folder meeting a folder merges and is no clash.
_Avoid_: conflict, collision, duplicate

**Keep both**:
The answer that puts the new file under a free name beside the old one. When the names clash
only because the drive can't hold them as they are, it reads "Change names".
_Avoid_: rename, keep

**Replace**:
The answer that puts the new file in the old one's place; the old one goes to the Trash first, so
Undo brings it back.
_Avoid_: overwrite

**Undo** (in Files):
Ctrl+Z in a Files window: takes back that window's last job while its items are still as the job
left them, for a few minutes.
_Avoid_: revert, rollback, Undo Update (mars-undo's, a whole system update)

**Trash**:
Where Delete puts a file so it can come back: the home trash and one on each drive, shown as one
Trash. Servers have none; deleting there is Delete Forever.
_Avoid_: bin, recycle bin, rubbish

**Delete Forever**:
Removing a file with no Trash and no Undo, always confirmed first.
_Avoid_: permanently delete, purge (the job's name), erase

**Restore**:
Putting a trashed item back in the folder it came from.
_Avoid_: put back, undelete

**Empty Trash**:
Deleting everything in every trash at once, confirmed first.
_Avoid_: clear

**Devices** (sidebar section):
The sidebar section of drives, card readers and phones, each with Eject. Connected servers are
listed apart, under Network.
_Avoid_: volumes, mounts; a device alone (mars-link's)

**Network** (sidebar section):
The last section of the Files sidebar: the connected servers, and the "Connect to Server..." row,
which is always there.
_Avoid_: shares, remote places

**Server**:
A network share (`sftp://`, `smb://`...) connected from "Connect to Server..." or typed into Go to
Path, listed under Network while connected, each with Disconnect.
_Avoid_: remote, network drive, mount

**Safely remove**:
What the Eject button does to a drive: unmount, lock, eject and power it off, naming the apps
that keep it busy.
_Avoid_: unplug, unmount (one step of it); eject alone (the button's label for the whole act)

**Archive**:
A zip, 7z or tar file that Files opens like a folder. Only Extract unpacks it, and nothing inside
it can be renamed or trashed.
_Avoid_: compressed folder, package (the Store's)

**Extract**:
Unpacking an archive: "Extract here" beside it, or "Extract to..." somewhere chosen.
_Avoid_: unzip, decompress

**Rename many**:
What "Rename N Items..." opens with two or more files chosen: a rule built from pieces (text, number, date,
case...) with the new names shown live, applied as one job and one Undo.
_Avoid_: batch rename, bulk rename

**Carrying**:
Dragging files with the pointer: the rows lift, folders and places light up as targets, and the
drop copies or moves.
_Avoid_: grab

**Kept selection**:
Files copied in Files that stay on the clipboard after its last window closes, until another
app copies something.
_Avoid_: clipboard history (that is another thing), leftover copy

## Launcher

**Launcher**:
The search card opened from the keyboard. It reads what is typed (apps, windows, projects,
settings, devices, sums, timers, colours, the web) and runs the chosen row on Enter.
_Avoid_: run dialog, app menu, search (alone)

**Row** (in the launcher):
One answer in the launcher, saying what Enter does. Shift+Enter does its other thing (a new
window, Open in Calculator).
_Avoid_: result, entry, item

**Thing**:
A part of the machine the launcher offers to control in plain words: "Turn Wi-Fi Off",
"Connect VPN to France", "Next track".
_Avoid_: quick action, command, toggle

**Confirm row**:
A launcher row for something hard to undo (Restart, Shut down, Log out, cancelling a timer):
the first Enter shows what it will do, the second does it.
_Avoid_: dangerous row

**Timer**:
A countdown or reminder set by typing it in the launcher. It rings as a notification that shows in every quiet time,
with Snooze and shows in the calendar.
_Avoid_: alarm

## Lens

**Lens**:
SUPER+A (listed as "Circle to search"): the screen holds still and the user circles or taps something on it to read its text,
copy, translate, save or search it.
_Avoid_: screenshot tool, OCR, snip; mars-glass's **Glass lens** (hypr's)

**Choice** (in the lens):
What the user circled or tapped in the lens: an area, or a run of words.
_Avoid_: selection (core's name for it), region

**Results sheet**:
The sheet under the choice with its text, what was found in it (links, emails, phone numbers,
codes) and Copy, Translate and Search. Its text can be edited.
_Avoid_: panel, popup

**Screen translation**:
The lens laying the translated text over the held screen in place.
_Avoid_: overlay translation, live translate

## Notifications

**Notification**:
A note an app or Mars posts: summary, body, maybe actions, a picture or a one-time code.
_Avoid_: alert, message (that is the Inbox's), popup

**Toast**:
A notification shown for a moment in the corner by the Mars logo, held while the pointer is
over it.
_Avoid_: banner, popup, bubble

**Notifications panel**:
The panel the Mars logo opens, titled Notifications: every kept notification, grouped by app, with Do Not Disturb at
its head. The code calls it the center.
_Avoid_: notification centre (in UI text), tray, history

**Quiet time**:
Any time new notifications wait in the panel with no toast and no sound: Do Not Disturb, the night, a game, a screen
shared, recorded or mirrored. Mars's own warnings and timers still show.
_Avoid_: focus, focus mode, silent mode

**Hold**:
One reason it is quiet now (core's word). Several can be there at once.
_Avoid_: using it in UI text

**Do Not Disturb**:
The quiet time the user switches on by hand, for a while or until switched off.
_Avoid_: DND (in UI text), silent mode, quiet mode

**Turn Off for Now**:
Ends the quiet that is there now and nothing after it: this share, this game, this night.
_Avoid_: snooze, pause

**Quiet** (an app's choice):
Its notifications go straight to the panel, with no toast and no sound. **Off**: they are not kept at all.
_Avoid_: mute, block

**Inline reply**:
Answering a notification by typing in its own card, in a toast or in the Notifications panel.
_Avoid_: quick reply

## Dock

**Kept app**:
An app the user keeps in the dock: it stays in the row, in the user's order, when it has no window.
The settings file calls them `pinned`; the menu says "Keep in dock" and "Remove from dock".
_Avoid_: pinned (in UI text), favourite

**Lifted icon**:
The dock icon while it is dragged: a copy drawn above the slab in a surface of its own, following
the pointer, while the icon's place in the row waits for it.
_Avoid_: ghost, floating icon

**Gap**:
The room the others make in the dock's row where a dragged icon would land.
_Avoid_: hole, slot (that is an icon's place in the row)

**Pull out**:
Dragging an icon out of the dock onto the screen, to open its app there.
_Avoid_: tear off, launch drag

**Place**:
Where a pulled-out app opens: a half, a quarter, the whole screen, or around the pointer.
_Avoid_: target, zone, snap area

## Window switcher

**Window switcher**:
What Alt+Tab shows while Alt is held: the windows of this workspace, last used first, one of them
picked.
_Avoid_: task switcher, cycler, Alt+Tab panel

**Picked window**:
The one the switcher goes to when Alt is let go.
_Avoid_: selected, focused (nothing is focused until then)

**Still**:
A small copy of one frame of a window, shown in the switcher for every window but the picked one.
_Avoid_: thumbnail, screenshot

**Dock**, **Orbit**, **Pictures**:
The switcher's three designs: the windows in a dock with the picked one above it, the picked one in
the middle with the others circling it, or all of them side by side. **None** in Settings is no
switcher: Alt+Tab goes straight to the next window.
_Avoid_: style names of other systems, themes

## Bar panels

**Privacy indicator**:
The bar item that shows while an app uses a camera, a microphone or the screen, and its panel,
which names each app and what it uses, stops a capture, turns the camera off and mutes the
microphone. Only apps light it; Mars's own captures, previews and microphone readers never do.
_Avoid_: recording dot, screen share icon, privacy dot

**Screen capture**:
An app reading the screen's pixels through the compositor: a picture (one frame) or a recording
or share (frames until it stops).
_Avoid_: screencast (Hyprland's word for its event), screenshare, screen grab

**Share picker**:
What shows when an app asks to share the screen: the desktop itself, where a click on a window
shares that window, Whole screen shares the screen and a drag shares part of it, with the
workspace strip to look at other workspaces. It captures nothing itself.
_Avoid_: screen share dialog, source picker

**Workspace strip** (in the share picker):
The row of workspace numbers at the bottom of the share picker, a dot under each for every window
there. Choosing one shows that workspace behind the picker; the one shown before comes back when
the picker closes.
_Avoid_: workspace tray, workspace switcher

**Mars's own capture**:
A screen capture by a process mars-core started for it (the PRINT keys, the color picker,
Lens's shot) or by a child of one, or by mars-ui's own process (the overview's cards). Told by
who started the process, never by its name or its unit's.
_Avoid_: system capture, trusted capture

**Clawd**:
The pixel crab on the Claude extension's bar item (`src/extensions/claude`). It hops when a Claude Code session asks something and
stays orange until it is answered.
_Avoid_: Claude icon, mascot

**Remote Control folder**:
A folder the Claude extension keeps open to new Claude Code sessions from the Claude app (its server runs as a
user unit). It joins by Claude running in it, and has a switch in the Claude panel.
_Avoid_: phone folder, remote folder (that is a folder on another machine)

**Claude pop-up**:
The card (a `BarCard`) that comes down from the Claude extension's bar item when a session needs the user, naming the
sessions that wait.
_Avoid_: toast, notification

**Stay Awake**:
The Power panel switch that keeps the computer from dimming, locking or sleeping until it is
turned off or its time ends. The battery shows a coffee cup while it is on.
_Avoid_: caffeine, keep awake, inhibit (an app's is a **Sleep lock**)

**Now Playing**:
What the Media bar item and its panel show: the chosen player's track, its time, lyrics and a
live wave.
_Avoid_: music widget, player

**Lyrics**:
The words of the playing track, shown plain, line by line or word by word as they are sung.
_Avoid_: karaoke, subtitles, captions

**Shift** (of lyrics):
A nudge to the lyrics' timing in half-second steps ([ and ]), saved per track.
_Avoid_: offset (the saved file's name), sync, delay

**Wave**:
The moving bands behind the cover while a track plays.
_Avoid_: visualiser, spectrum, equaliser

**Detach**:
Dragging the Media card off the bar so it stays where it was dropped.
_Avoid_: pin, undock, float

**Now Bar**:
The lock screen's player: the cover, title and lyrics of what plays, shown without unlocking.
_Avoid_: lock screen widget, mini player

## Prompts

**Password sheet**:
The one sheet that asks for a password, for administrator prompts and keyrings alike, headed by
the app that asks ("Ghostty wants administrator access").
_Avoid_: auth dialog, polkit dialog, keyring dialog, password prompt

**Keyring**:
Where apps' saved passwords are kept, locked until the password is given.
_Avoid_: wallet, password manager, secret service (in UI text)

**Tripwire**:
Mars's watch on the groups people's accounts are in: every group an account gains is put to
its owner as a **Group change**, on a sheet over every screen. A name for code and docs only;
the sheet says "Was this you?".
Code: `/etc/mars/tripwire` (root), core's `tripwire` module, `ui/qml/tripwire`.
_Avoid_: tripwire in UI text, alert, security notification (it is a question, not a notice)

**Group change**:
One group an account was added to, waiting for its owner to answer Confirm (it was them) or
Undo (the account leaves the group; what already started with it keeps it until logout), or
set aside with Later while the system can't take the answer. Leaving a group is never asked.
_Avoid_: permission (that is an app's), privilege escalation, group request, keep (the old
wire word for Confirm)

## Lock and idle

**Lock screen**:
Mars's own and only locker, on every screen. It is also the first screen after boot: there is no
separate login (docs/adr/0002).
_Avoid_: lockscreen, greeter, login screen

**Veil**:
What covers the desktop just before a lock and just after an unlock, so locking and unlocking
can move.
_Avoid_: cover, curtain, overlay

**Idle steps**:
The waits Settings > Lock & Sleep sets before the screen dims, locks, turns off and the
computer sleeps.
_Avoid_: timeouts, screensaver

**On battery** / **On charger**:
The two sets of idle steps, one for each power source; a machine without a battery has only
the charger set.
_Avoid_: on AC, plugged in, mains (in UI text)

**Once locked**:
How long the lock screen stays lit after the last input, apart from the idle steps.
_Avoid_: lock timeout

**Session sheet**:
The sheet CTRL+ALT+DELETE opens: Lock, Sleep, Log out, Restart, Shut down, and Activity. Lock
comes first so an Enter pressed at once does no harm. The shortcut list calls its binding
"Power menu".
_Avoid_: shutdown dialog, logout menu

## Clipboard and emoji

**Clipboard history**:
The list of what was copied (text, pictures, files, colours), searched by words; Enter pastes
into the app that was focused.
_Avoid_: clipboard manager, clips

**Emoji picker**:
The card that opens at the caret to type an emoji or kaomoji into the focused app. Skin tones are
remembered per emoji.
_Avoid_: emoji panel, character map

**Emoji Kitchen**:
The picker's tab that mixes two emoji into a sticker, pasted as a picture.
_Avoid_: mix, mashup

## Theme and terminal

**Prompt** (terminal):
The look of the terminal's command line, picked on Settings > Terminal. Each shell keeps its own
pick.
_Avoid_: PS1, ZSH_THEME (the code's key), prompt theme; core's **Prompt**

**Typed command**:
A script or alias people type in a terminal, listed with its summary and usage on
Settings > Commands.
_Avoid_: command alone (core's **Command**), shortcut (a **Shortcut**), alias (one kind)

## Sounds

**Sound event**:
One thing that can make a sound: a message arriving, a warning, a key press, a click. Each has
one sound from the chosen sound theme, which can be changed per event.
_Avoid_: alert (the Alerts group of events), effect

**Sound theme**:
A set of sounds for every event, picked on Settings > Sounds and downloaded when applied; GTK
apps get it too.
_Avoid_: sound scheme, sound pack (a variant of key or click sounds inside one theme)

**Mars theme** (sounds):
Mars's own sound theme, Mars · Belén: the default, and what every event plays when the chosen
theme has no sound for it. Installed with Mars, never downloaded on apply. Later Mars themes
are named Mars · and a name.
_Avoid_: fallback theme, default sounds

**Notifications volume** / **System volume**:
The two volumes under System sounds in the Sound panel: Notifications covers messages, warnings, calls and alarms;
System covers every other event.
_Avoid_: master volume (the output's), alert volume

## Arrangement

**Arrangement**:
The Settings page for where the screens sit and how each is used (resolution, scale, rotation,
colour, what the lid does), drawn as a picture of the screens to drag.
_Avoid_: Displays, monitor layout, screen layout

**Screen**:
One output the arrangement knows: the laptop's panel or an external monitor, used as the main
screen, an extended screen, a mirror, or off.
_Avoid_: monitor, output (the compositor's word), display

**Main screen**:
The one screen that holds the bar, chosen by dragging the bar to it.
_Avoid_: primary, primary display

**Extended screen**:
A screen that adds space beside the main one.
_Avoid_: secondary, second screen

**Mirror**:
A screen that shows what another screen shows instead of adding space.
_Avoid_: clone, duplicate

**Set of screens**:
The screens connected together right now. Mars remembers an arrangement per set, so plugging in
the same dock brings back its layout.
_Avoid_: profile, configuration

**Trial** (of a screen change):
A screen change that goes back by itself unless the user chooses Keep; Go back returns it at
once.
_Avoid_: preview, test; **Trying** (a Settings choice not yet saved)

**Night Light**:
The screen warming at night, set on Settings > Arrangement; see **Night Light** in
[mars-nightlight](../mars-nightlight/GLOSSARY.md).
_Avoid_: blue light filter, night shift

## Wi-Fi and hotspot

**Hotspot**:
The computer sharing its connection as a Wi-Fi network of its own, with a name, a password, a QR
code and the list of devices on it.
_Avoid_: access point, tethering; the direct group (mars-link's)

**Guest pass**:
A password for the hotspot that works for one device only, the first that joins with it;
removing it sends that device off.
_Avoid_: guest password, voucher, invite

**Approve New Devices**:
The hotspot setting that makes a device joining with the main password wait until the user
allows or blocks it. Guest passes skip the wait.
_Avoid_: approval mode, MAC filter

**Doorbell**:
The notification, with Allow and Block, for a device waiting to be approved.
_Avoid_: join request, approval prompt

## Activity

**Activity**:
The Settings page of what is running, what it costs (CPU, memory, GPU, energy) and what can be
quit or switched off. It measures only while someone looks.
_Avoid_: task manager, system monitor, processes (in UI text)

**Row** (in Activity):
One line of Activity: a feature, an app or a system item, with its costs and children (its
windows and heavy processes), grouped as Mars, Apps and System.
_Avoid_: process (a row is often several), task

**Mars services**:
Mars's own daemons, switched in Activity rather than in Open at login.
_Avoid_: background services, startup items, daemons (in UI text)

**Counted in Mars core**:
The line under a feature with no process of its own: its work is part of core's, so its costs
show a dash.
_Avoid_: built in, free

**Energy level**:
Low, Medium or High, shown in a row instead of watts because a row's share of power is only an
estimate. The measured total keeps watts.
_Avoid_: power draw, watts (in a row)

**Idle floor**:
What the machine draws with nothing running. It belongs to no row.
_Avoid_: baseline, base load

**Quit** / **Force Quit**:
Quit asks an app's windows to close; Force Quit ends the whole app at once, after a confirm.
_Avoid_: kill (in UI text), end task, close (a window's own button)

**Memory kill**:
An app or task the system stopped when memory ran out, told afterwards by a notification
naming it and what it was using.
_Avoid_: crash, OOM (in UI text)

## Drivers

**Driver trial**:
Trying a graphics or network driver until the next restart, which asks whether to keep it; if a
session fails, the built-in driver comes back. Keep or Go back ends it.
_Avoid_: test, preview, rollback

**Built-in driver**:
The driver that comes with Mars's kernel, the way back from any other.
_Avoid_: default driver, open-source driver

**Driver catalog**:
The data that maps hardware ids to the packages that make that hardware work where stock Arch
doesn't (`drivers.toml`), shipped with Mars and refreshed daily from the Store's data repo.
_Avoid_: driver database, hardware list, quirks (fixes for one machine are not drivers)

**Driver offer**:
The one notification per device, ever, saying the driver Settings > Drivers recommends for it can
be installed ("A driver is available for your ..."), which opens that page: a driver catalog entry,
NVIDIA's driver or Broadcom's, never processor microcode.
_Avoid_: driver suggestion, driver alert, prompt

## Video

**Video encoder**:
What this computer turns screen and camera frames into H.264 video with, for screen
recordings, camera clips and a phone used as a display. A **GPU encoder** (through VA-API or
NVENC) when one works, otherwise the **software encoder** on the processor. Chosen by a trial
encode, never by what is merely listed.
_Avoid_: codec, encoder tier, hardware acceleration

## Play

**Game**:
A Steam game: a window Steam started. While one is focused, Settings > Games's switches apply: notifications
held, the screen kept awake, key and click sounds muted, performance mode on battery.
_Avoid_: fullscreen app (a video is one too), game mode

## Users

**Administrator**:
An account that may change the system, adding and removing people included. For anyone else
those controls are off, with a line saying an administrator can.
_Avoid_: admin (in UI text), root, sudo user

## Bluetooth devices

**Product**:
The model a Bluetooth device is (Pixel Buds Pro 2, Emberton II), from the mars-devices list: its
name, maker, kind and picture. Kept apart from the device's own name, which the person may have
changed.
_Avoid_: model (in code), SKU

**Decoder**:
The code that reads one scheme's advert (Fast Pair, Samsung, Apple) into that scheme's product key
and whether the device is in pairing mode.
_Avoid_: parser, handler

**Twin**:
The classic-Bluetooth device behind a pairing advert sent from another address: the one that is
paired and plays the audio.
_Avoid_: alias, companion

**Pair tag**:
The two bytes both Galaxy Buds of one pair send in their adverts: the end of the pair's Bluetooth
address. The bud whose address it ends is the one paired.
_Avoid_: set id, group id

**Nearby card**:
The card under the Bluetooth item that offers to connect a device in pairing mode close by.
_Avoid_: popup, half sheet, Fast Pair card

**Generic picture**:
The drawing of a category (earbuds, speaker...) shown when a product has no picture of its own
or it hasn't arrived.
_Avoid_: placeholder, fallback image
