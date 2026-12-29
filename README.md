<div align="center">

<img src="mars/.local/share/mars/brand/mars-mark.svg" width="96" alt="The Mars mark: a rust-coloured planet">

# Mars

**A desktop operating system on Arch Linux and Hyprland, with its own shell, apps and compositor plugins.**

[![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-f47a4d)](LICENSE)
![Arch Linux](https://img.shields.io/badge/base-Arch%20Linux-1793d1)
![Hyprland](https://img.shields.io/badge/compositor-Hyprland-58e1ff)

Website at [getmars.dev](https://getmars.dev)

[Features](#features) · [How it's built](#how-its-built) · [Building](#building) · [License](#license)

<img src="docs/images/hero.webp" width="880" alt="Files showing a folder of Mars pictures, over the Olympus Mons wallpaper">

</div>

## Features

<table>
<tr>
<td colspan="2" width="100%"><img src="docs/images/theme.webp" alt="Theme: Pick a wallpaper and the whole desktop takes its colours."><br><b>Theme</b><br>Pick a wallpaper and the whole desktop takes its colours.</td>
</tr>
<tr>
<td width="50%"><img src="docs/images/store.webp" alt="Store: Install, update and remove apps, with screenshots of each."><br><b>Store</b><br>Install, update and remove apps, with screenshots of each.</td>
<td width="50%"><img src="docs/images/inbox.webp" alt="Inbox: Telegram, Gmail, Slack and WhatsApp in one window."><br><b>Inbox</b><br>Telegram, Gmail, Slack and WhatsApp in one window.</td>
</tr>
<tr>
<td width="50%"><img src="docs/images/launcher.webp" alt="Launcher: Apps, files, sums, conversions and web search from one box."><br><b>Launcher</b><br>Apps, files, sums, conversions and web search from one box.</td>
<td width="50%"><img src="docs/images/files.webp" alt="Files: A preview of whatever you select, beside the folder."><br><b>Files</b><br>A preview of whatever you select, beside the folder.</td>
</tr>
<tr>
<td colspan="2" width="100%"><img src="docs/images/overview.webp" alt="Overview: Every desk and window at a glance."><br><b>Overview</b><br>Every desk and window at a glance.</td>
</tr>
<tr>
<td colspan="2" width="100%"><img src="docs/images/panels.webp" alt="Panels: Calendar, Wi-Fi, sound, Bluetooth, power and VPN, one click from the bar."><br><b>Panels</b><br>Calendar, Wi-Fi, sound, Bluetooth, power and VPN, one click from the bar.</td>
</tr>
</table>

This is the short list. Use Mars for a day and you'll keep running into small things someone already thought of.

## What Mars does

- **Shell.** Bar, panels, launcher, overview, dock, notifications and the lock screen are all one Qt Quick program.
- **Windows.** Tiling, Scrolling or Floating per desk. Thrown windows glide and settle, and swipes follow your fingers.
- **Apps.** Files, Store, Settings, Activity, an image and PDF viewer, a calculator, and Inbox for Telegram, Gmail, Slack and WhatsApp.
- **Phone.** Mars Link moves files and audio between the phone and the computer, and the phone's camera works as a webcam.
- **Privacy.** A bar indicator names whatever uses the camera, microphone or screen, and the camera runs behind a system service apps can't get around.
- **Dictation.** Hold a key and talk, and speech is turned into text locally. Off until you turn it on.
- **Undo.** Every upgrade takes a snapshot first. If the system won't start afterwards, it goes back by itself.

## How it's built

**The shell** (`src/mars-shell`)

| Part | What it is |
|---|---|
| `core/` | **mars-core**, the Rust daemon behind everything: Wi-Fi, sound, power, VPN, the Store, password prompts. Each part is its own crate, and the UI talks to it over a Unix socket. |
| `ui/` | **mars-ui**, the Qt Quick process that draws the bar, panels, launcher, lock screen, Settings and the apps. |

**Hyprland plugins** (`src/hypr/plugins`), written in C++

| Plugin | What it does |
|---|---|
| `mars-float` | Floating desks: windows remember where they sat, minimize into the dock |
| `mars-fling2snap` | A thrown window glides on a spring and stops where the throw carries it |
| `mars-swipe` · `mars-pinch` | Workspace swipe that follows the fingers, and a pinch that shrinks the desk into the overview |
| `mars-resize` | Windows resize without showing a half-drawn frame |
| `mars-glass` | The glass behind windows and panels |
| `mars-press` | A window bends in slightly where it's clicked or tapped |
| `mars-hyprskeleton` | A card holds a window's place from launch until it appears |
| `mars-capture` | Tells the shell who is capturing the screen, and stops it on request |
| `mars-clicks` | Tells the shell that a key or button was pressed, never which key, for typing and click sounds |
| `mars-shake` · `mars-glide` | Shake to find the pointer, and the pointer glides when focus moves it |
| `mars-fonts` | Text Hyprland draws itself follows the fonts when they change, instead of turning into boxes |
| `mars-scanout` | Fullscreen games keep their frame rate when the screen can't show their frames directly |
| `mars-zoom` | Keys that zoom the screen go on from where it is, a pinch included |

**Services and system parts** (`src/`)

| Project | What it is |
|---|---|
| `mars-inbox` | The chat accounts behind Inbox, one Rust process each |
| `mars-link` | Phone link: a Rust daemon and the [Android app](https://github.com/marsian83/mars-link), sharing one core |
| `mars-camera` | `mars-camerad`, one loopback camera per real one, so every app sees the same camera and the light can't be bypassed |
| `mars-dictate` | Hold-to-talk speech to text with an optional cleanup pass |
| `mars-undo` | Snapshots before each upgrade, and rolls back if the new system won't start |
| `mars-installer` | The installer and its repair mode. Sets up an encrypted Btrfs disk |
| `mars-iso` | The live ISO, with Secure Boot |
| `mars-qt-theme` · `mars-plymouth` · `mars-nightlight` | Qt apps in the Mars look, the boot splash and passphrase screen, night light |

Outside `src/`: `hypr/` is the Hyprland config, written in Lua, `mars/` holds the desktop's scripts and defaults, and `root/` the system files.

## Status

Mars 1.0 Beta is out. Download the live ISO from [getmars.dev](https://getmars.dev): it needs a 64-bit PC with UEFI.

## Building

Every project under `src/` builds on its own and installs with `make install`, which honours `PREFIX` and `DESTDIR`. The root Makefile installs the desktop's files and any set of projects into one tree:

```sh
make install PREFIX=/usr DESTDIR="$pkgdir" PROJECTS=all
```

Each project ships as its own pacman package, from the recipes in [mars-packages](https://github.com/marsian83/mars-packages).

Where every file goes: [docs/INSTALL-LAYOUT.md](docs/INSTALL-LAYOUT.md)

## Other repositories

| Repository | What it holds |
|---|---|
| [mars-link](https://github.com/marsian83/mars-link) | The Android app for phones and tablets |
| [mars-packages](https://github.com/marsian83/mars-packages) | The pacman repositories Mars installs from, and the recipes that build and sign them |

## License

GPL-3.0, see [LICENSE](LICENSE) and [NOTICE.md](NOTICE.md). The Olympus Mons wallpaper is from [mars-wallpapers](https://github.com/marsian83/mars-wallpapers), CC BY 4.0.
