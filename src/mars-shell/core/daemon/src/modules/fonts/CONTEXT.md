# fonts (INTERFACE 3.1f)

The text and coding font for every app. Core installs the files and writes `[fonts.text]` /
`[fonts.code]` in settings.toml; mars-theme reads them and writes each app's font config
(fontconfig, gsettings, Ghostty, foot, VS Code).

## Topic `fonts`

```json
{
  "text": {"id": "geist", "family": "Geist", "file": null},
  "code": {"id": "geistmono", "family": "GeistMono Nerd Font", "file": null},
  "busy": null,
  "yours": {"text": [{"id": "file:3f2a…", "family": "Alice Sans", "file": "…/mars/fonts/text/3f2a….ttf"}], "code": []},
  "size": {
    "factor": 1.0,
    "shown": 1.0,
    "steps": [
      {"factor": 0.9, "name": "Smaller"},
      {"factor": 1.0, "name": "Default"},
      {"factor": 1.15, "name": "Large"},
      {"factor": 1.3, "name": "Larger"},
      {"factor": 1.5, "name": "Largest"}
    ]
  }
}
```

`size.factor` is the Text size in effect, including a profile being tried. `size.shown` is the preview
while a Settings slider is dragged, else `factor`. The shell scales its text by `shown`
everywhere except the bar: its height (the exclusive zone) and everything in it follow `factor`
only, so a drag never re-tiles windows nor overflows the bar. `steps` is the whole list, in order; the page draws it.
The bar grows at every step with no cap, and icons beside text grow with the text (owner's
choice over a capped bar).

## Text size

`fonts.size` writes `[fonts] size` (absent at 1) and asks a theme apply behind its answer, not
queued behind a font install. `fonts.size.preview` only changes `shown`, and only while the
Settings window is open (`unavailable` otherwise); the preview keeps that window's generation.
It ends at the next `fonts.size`, saved or refused (a dev core's `denied` too), or when
`settings.window` no longer shows that generation open (the window closed or crashed
mid-drag). The stops are a const table
(`theme/settings_file/text_size.rs`); a factor that isn't one reads as 1, in core and in mars-theme alike.

Text size multiplies only text; Arrangement > Size scales every pixel. They multiply, and
neither writes the other. Where it reaches:

| target | how | when |
|---|---|---|
| mars-shell | `size.shown` scales the text tokens | live, previews while dragging; the bar changes on release |
| GTK 3 / 4, libadwaita, Flatpak GTK | gsettings `text-scaling-factor` (mars-theme) | live |
| Ghostty | nothing of ours: GTK's factor scales its `font-size = 10` | new windows and the next resize |
| Zen, Chromium, Electron, VS Code | nothing of ours: they read GTK's factor as a device scale | the whole window grows |
| Qt 6 apps | the font size in mars-theme's `qt.json`, read by `src/mars-qt-theme` | live |
| Qt 5 apps | not covered: the plugin is Qt 6 only, and `QT_FONT_DPI` scales whole windows | never |
| XWayland apps | not covered: `Xft.dpi` is lost at reboot and scales whole windows | never |

With no `[fonts] size`, mars-theme leaves a `text-scaling-factor` set elsewhere alone and puts
back 1 only when the factor is one of the stops other than 1 (Mars set it).

The gsettings font sizes stay as they are (GTK multiplies them by the factor), and so does
Ghostty's `font-size`: setting either too would square the factor.

## Plain fonts, symbols by fallback

Coding fonts are the plain families from `google/fonts` (one variable TTF of ~60-700 KB), not
Nerd Font builds: those only ship as 5-7 MB release archives. Icons come from fontconfig falling
back to `Symbols Nerd Font Mono` / `Symbols Nerd Font` (packages.txt), which the generated
fontconfig file puts after the code family; Ghostty has the symbols built in. The defaults
(Geist, GeistMono Nerd Font) are packages, so they need no download and have no `file`.

## Yours: the font files you added

A file added under a kind is kept in `~/.local/share/mars/fonts/<kind>/SHA1.EXT`, as wallpapers
keep theirs in `yours/`: the install folder keeps a font only until the next login after it was
replaced, so without the kept copy, going back to a file meant finding it again. The kept folder is
outside `~/.local/share/fonts`, so fontconfig never lists a font that isn't in use. The folder is
the list (no settings.toml entry): newest first by mtime, and adding a kept file again only
touches it. The family comes from `fc-scan` when the list is read (at start and after an add).
A setting from before the folder (id `"file"`) is adopted at the first acting start: the
installed file is kept and the id rewritten to `file:SHA1`.

## Appearance profiles

Text, code and size share a trial file with the rest of the profile. The defaults are packaged.
For other catalog choices, every face must already be installed for
that kind and `fc-scan` must find the catalog family. A personal choice needs the installed file
with that content hash and takes its family from `fc-scan`. Profiles supply no paths and their
family labels never enter settings. If a font is missing, choose it in Settings > Fonts first.

The `fonts` topic follows `trial-settings.toml`, including a return to the saved settings on
Cancel. Save or cancel a trial that changes fonts before installing or removing a font or
saving a new size. Trying a profile changes only settings, so Cancel needs no reinstalls.

Saved profiles keep their fonts installed across later changes, so switching back works offline.
After a profile is deleted, the next login clears files only that profile needed.
Removing a personal font explicitly also removes its installed copies, even if an inactive
profile references them. That profile needs the file added again before it can be tried.

## Previews live in the Settings process

The page loads each row's `preview` URL with a QML `FontLoader`: Qt fetches it with no disk
cache and adds it from memory, so it is gone when the Settings window closes. A core-side fetch
would have to write the preview to a file.

## Files

- `~/.local/share/fonts/mars/text/` and `.../code/`: real folders (nothing in the repo provides
  `.local/share/fonts`, so stow never folds it). Each holds the files of the applied font
  of its kind, under their names in the repo (or a kept file's `SHA1.EXT`), and those of the
  fonts it replaced since login. The upright face is the catalog font's first file, or for a
  picked id the file the id names (`file:SHA1`; `file` is from when the folder held one).
- A replaced font stays until the next login, and going back to it leaves its file as it is.
  Programs that run keep the font list and the glyphs they read, by path: with the file deleted,
  Hyprland drew empty boxes, and Qt Quick (the bar) drew other letters once a file came back
  under the same path. A new path for each install is no way out: Qt then finds only some
  digits in the font that came back. The mark of a login is `replaced-fonts-removed` in core's
  dir, as for the login sound. A file of the applied font's own family goes at once:
  fontconfig could pick it over the applied one.
- Downloads land in `.NAME.incoming` files, so half a font never sits under its final name. A
  failed download is deleted; one cut short by a crash is swept by the next change. fontconfig
  (2.18) does scan names starting with a dot: the `fc-scan` check loads the font list, finds the
  folder changed and caches it with the incoming name in it. Until the `fc-cache` at the end, an
  app that starts can get that name.
- raw.githubusercontent.com answers 200 with the target path as text for a git symlink, and a
  wrong path gives a 404 page curl rejects; a file is a font only when its first four bytes are
  an sfnt tag (`00 01 00 00`, `OTTO`, `true`) and `fc-scan` names a family. `fc-scan` prints one
  line per named instance of a variable font, so the format ends in a newline and the first line
  counts.
- settings.toml is the point of no return, as in sounds: before it, a failure deletes the
  incoming files and changes nothing; after it, the files are moved in.
- `fc-cache --force` runs on the mars folder only. Without `--force`, fc-cache keeps a cache
  written in the same second as the folder's last change (it compares whole seconds), and a
  picked file is checked, moved in and refreshed inside one second: the cache kept the incoming
  name for good, and every app started afterwards drew empty boxes for the text font. The
  parent `~/.local/share/fonts` cache goes stale when `mars/` is first made, and fontconfig
  rescans that one folder by its mtime on its own.

## Dev core

A dev core reads the user's settings.toml and font folder to publish the state, and answers
`denied` to `fonts.set`, `fonts.choose`, `fonts.yours_remove` and `fonts.size`: they change the system.
`fonts.size.preview` touches only the topic, so a dev core does it too.
