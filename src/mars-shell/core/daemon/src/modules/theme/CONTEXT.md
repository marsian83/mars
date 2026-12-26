# theme (INTERFACE 3.1)

## colors.css

The colours mars-theme writes to `$XDG_CONFIG_HOME/mars/theme/colors.css`, as
`{mtime, dark, colors}`. mars-theme replaces the file, so the directory is watched; a burst of
events is read once after 40 ms, and a missing directory (mars-theme never ran) is looked for
again every 30 s.

Parsing: the fallback first, then the file; split on `;` and
newlines; `@define-color NAME VALUE`; the last definition wins. VALUE is the rest of the
statement, as GTK's CSS reads it, so `border_glow`'s `rgba(136, 192, 208, 0.682)` is kept.
`dark` is the luminance of `bg` under 0.5.

## settings.toml: core writes, mars-theme reads

`$XDG_CONFIG_HOME/mars/settings.toml` is the machine's own choice (untracked). Core is its only
writer: `[theme]` from `theme.set`, `[wallpaper]` from the wallpaper module, `[apps]`, `[browser]` and
`[browser.site]` from the apps module, `[fonts] size`, `[fonts.text]` and `[fonts.code]` from the fonts
module, `[terminal]` from the terminal module, `[corners]` from the corners module, `[pointer]` from the
pointer module, `[clock]` from the region module. mars-theme (Python, `mars/.local/share/mars/bin/mars-theme`) only reads `[theme] scheme,
accent`, `[wallpaper] file`, `[apps]`, `[browser]`, `[fonts]`, `[terminal]` and `[corners]` and renders every app's colours and fonts. Tables core doesn't know stay as they are,
comments included (toml_edit, not a re-serialised map). A write takes an flock on the
`~/.config/mars` folder (the file itself is replaced by rename, so its inode can't carry the
lock), so the theme and wallpaper modules never lose each other's table. A file that doesn't
parse is never overwritten: the command fails and says where.

## Schemes

One file per scheme in `$MARS_PREFIX/share/mars/theme/schemes/` (the repo's `theme/`,
installed), over `theme/base.toml`. With no theme folder there (Mars's data not installed) the
modules that read it log it once and show nothing. Both the
schemes folder and the theme folder (for base.toml) are watched, so a file added, edited or
deleted shows at once; a file that doesn't parse or lacks a role is skipped and logged.
`palette` in `theme.schemes` is the scheme's own; the accent choice replaces index 8 only in
`theme`'s `palette` (the one in effect, which the recolour and Settings' preview shader use).
An optional `[accents]` table lists swatches in display order. Each key names a hex colour
in the scheme's `[colors]`, and the value is its display name. This lets a scheme offer
extra colours such as Flamingo and label an existing role such as `orange` as Peach.
Keys use ASCII letters, digits and underscores so mars-theme can resolve them by name.
`accent` is reserved for the scheme's own colour. Extra colours never extend the 17 roles.
The folder layout (`base.toml`, `schemes/*.toml`) and the two collection lists (base's
`recolour`, a scheme's `wallpapers`) are read through `mars-wallpaper-collections`
(`core/collections`), because the thumbnail job on GitHub reads the same files without core.
A scheme's `default_wallpaper` (`owner/repo/path`) is the picture before one is picked:
`root/apply.sh` downloads it to `/usr/share/mars/wallpapers/<owner/repo/path>` (an image built
from the repo carries it, so a new machine needs no network), and mars-theme links it while
`[wallpaper] file` is empty; a scheme without one keeps the picture shown. The download is
pinned (`default_wallpaper_commit`, `default_wallpaper_sha256`), and its depth map,
`NAME-depth.png` beside it (`default_wallpaper_depth_sha256`), comes the same way. Core reads the key
of the scheme chosen, not the link (which shows the trial while one is on): the wallpaper
state's `origin` is that path, its `file` the picture. With no scheme chosen, base's `default` is in
effect (`mars`). Catppuccin Latte is light and keeps the existing wallpaper until one is
picked. The same background luminance that chooses GTK's light or dark appearance sets
the browser, Zed and VS Code template hints.

## Automatic switching

`theme.schedule` is a state topic and an acting command. The command accepts any of
`mode` (off, sunset, custom), `day` and `night` (scheme ids), `from` and `to` (different
local HH:MM times bounding the day). It tries the schedule and the current period's scheme
in a single edit of `[theme]`. The topic adds `phase` (day or night), `next` (epoch seconds)
and `error` (all nullable). Defaults are off, Catppuccin Latte and Mocha, 07:00 to 19:00.
Turning it off retains both schemes and times. A zone without a place can't use sunset.

The saved `[theme]` keys are `schedule`, `day`, `night`, `from`, `to` and `period_start`.
That last epoch second identifies the period already applied, so a manual choice survives
a core restart until the next edge. Automatic changes use the same compatible-accent rule
and coalesced apply as a manual scheme change without a wallpaper pick. They never write a
trial. Save, Cancel and closing recheck the time before showing the settled choice.

The Night Light daemon publishes solar times only on its own sunset schedule. Its read-only
`mars-nightlight --scheme-times` command works independently, shares its time zone and
daylight-saving rules, and switches at sunrise itself. A one-shot absolute realtime timerfd
catches clock steps and missed edges during suspend. Changes of `/etc/localtime` trigger a
fresh calculation. Off needs no timer, time-zone watch or helper.

## theme.set: instant, then applied once

- The new `theme` state is computed in core the way mars-theme computes colors.css (base +
  scheme `[colors]`/`[terminal]` merged, a key in both is an error, names resolve through
  references (`name/AA` is that colour at an alpha), the accent choice replaces `accent`
  by reference, and the in-between shades (`fg_2`, `fg_3`, `fg_4`, `faint`, `bg_deep`,
  `bg_deepest`) mix as mars-theme's `in_between` does, Python's half-to-even rounding included;
  `.css` writes `#RRGGBB` or `rgba(r, g, b, a)` with a printed to 3 significant digits), rendered from the repo's own
  `templates/colors.css` and parsed by the same parser as the file. So the published colours
  equal what colors.css will hold, and the read-back is a no-op (`Shown` drops a state equal
  but for `mtime`). A test runs the real mars-theme (`render`, HOME in a temp dir) to hold this.
- mars-theme reads settings.toml when it starts, so two overlapping runs end on whichever
  finishes last, not the last asked for. Every run goes through one applier task: requests that
  arrive while it runs are folded into exactly one more run. While runs are queued or running,
  colors.css events are ignored (an older run's file would flicker back); when the applier goes
  idle the file is read once.
- An apply first lets the wallpaper follow (`wallpaper::following`): when the wallpaper
  module's rule says the picture in effect is recoloured and `[wallpaper] made_for`
  (`HEX,...@STRENGTH`, what the current file was made with) differs from what it should be now
  (the chosen palette when `follow` is on, else the palette it was made for; `[wallpaper]
  strength` either way), the kept original is recoloured; when the rule says it isn't and it
  was, the original is shown again; when the rule can't be asked, nothing changes. Either is written back only if `original` is still the
  same (a `wallpaper.set` may have replaced it meanwhile). The replaced file is deleted after
  mars-theme succeeded. Then mars-theme runs, once for both.
- `wallpaper.set` asks `theme.apply` and replies when that run is done.

## Trying before saving

settings.toml is the saved choice; a tried one lives in `<core dir>/trial-settings.toml`
(`trial.rs`), so it is gone after a reboot and both modules (and mars-theme, through
`MARS_THEME_SETTINGS`) see the same choice. Every read of "the choice" is of the file in effect
(the trial when there is one). Each apply gives mars-theme a snapshot of it
(`applying-settings.toml`): `settings.save` removes the trial file and must not pull it out
from under a run already reading it. A file in the wallpaper folder is kept while either file
names it. The theme module watches the core dir for the trial file, so a trial started by the
wallpaper module shows `trying` too. The theme module reverts a trial when `settings.window`'s
generation changes, as a window starts or ends (a trial from before a window opened is left over, as `theme.try` from
`mars-core-ctl` leaves one), and at its start when a trial file outlived its window.
A pending window change takes priority over a queued theme command. Otherwise cleanup for
the previous window could discard the first preview of the new one.
Revert first cancels pending pointer work. An import or build can still be preparing
the first trial when the user leaves the page or closes the window.

## Appearance profiles

Settings > Theme > Profiles stores a look in `$XDG_DATA_HOME/mars/profiles/NAME.mars-profile`.
The first line is a versioned JSON header (at most 16 KiB, including its newline). The rest
holds the exact number of PNG or JPEG bytes named by the header, up to 40 MiB. Listing reads
only headers. A profile stores a snapshot of the displayed picture, including any recolouring.
On restore that copy is a local picture with Follow off. With no picked picture, the scheme
supplies its own and keeps the original Follow choice. Export writes a new file to Downloads.
Neither import nor export replaces an existing file.

The header carries scheme, accent, pointer choice, text and code font IDs and families, text
size, darken and blur. It excludes unrelated settings, schedule, saved picture paths and
personal collections. Import uses the Settings file picker, validates the choices locally
and stores a profile without applying it. Try checks the choices again. Names, schemes,
colours and text sizes have the same limits as their Settings controls. The local font
catalog or installed font supplies the family used during a trial. Fonts and pointer themes
must be available on the receiving computer. Removing a local resource can make Try fail.

Save current look and Try both wait for any active trial to end. Try prepares a copy of the
picture in the normal wallpaper folder and edits only the chosen fields in a copy of the
saved settings. A single rename publishes the trial, so the theme, fonts, wallpaper and pointer
modules all read a complete settings file. The ordinary Save and Cancel paths keep or discard
the trial, including its picture. Deleting a profile leaves an applied picture intact.

## Wire shapes (theme, wallpaper, settings)

What core sends and accepts, exactly; INTERFACE.md 3.1/3.1a has the summary.

The settings process says hello with role **`ctl`**: it may subscribe and send commands, it never
replaces the shell's ui, and it needs nothing a `ctl` can't do (it doesn't follow `ui`, doesn't
send `ui.shown`, answers no prompts).

Process:
- Core starts `mars-ui --app settings --profile live|dev --socket SOCKET` (dev for a dev or test
  core; SOCKET is core's own `core.sock`), in a session of its own, stdio on /dev/null, without
  `LD_PRELOAD`/`PYTHONPATH`/activation tokens.
- Running = core's child is alive, or `settings.pid` in the socket's directory (the `--socket`
  path's parent) is `flock`ed by someone. So the settings process takes an exclusive flock on
  `<socket dir>/settings.pid` (pid inside, as `ui.pid`) for its whole life; a core restarted
  while Settings is open still finds it there.
- Events channel **`settings.events`** (kind `events`; subscribe like a topic):
  `settings.raise {}` (show and focus the window) and `settings.close {}` (close it; the process
  exits). Nothing else is sent there.
- `mars-shell open|close|toggle settings` (front door) and commands `settings.open {}`,
  `settings.close {}`, `settings.toggle {}` → `{}`:
  - open: not running → start it; running → `settings.raise`.
  - close: running → `settings.close`; else nothing.
  - toggle: not running → start; running and focused (`hypr.active.class` is
    `com.marslinux.settings`) → `settings.close`; running, not focused → `settings.raise`.
  - These don't act on the system, so a dev core does them too.

Topics:
- `theme` (state): `{"mtime": ts, "dark": b, "colors": {name: "#rrggbb"|"rgba(...)"},
  "scheme": "nord", "accent": "", "palette": ["#RRGGBB" ×17]}`. `accent` is the chosen role
  name, `""` for the scheme's own. `palette` is what the recolour uses: the scheme in effect in
  the role order below, the chosen accent at index 8 (absent when the scheme file can't be read).
  `theme.set` publishes the new state at once, rendered from the scheme files and
  `theme/templates/colors.css` exactly as mars-theme will write it, so the shell recolours in
  one frame; colors.css changing afterwards is then a no-op. While applies are queued or running
  colors.css is not read back (no flicker to an older run's file); after the last it is, once.
- `theme.schemes` (state): `{"schemes": [{"id": "nord", "name": "Nord", "colors": {role:
  "#RRGGBB"}, "palette": ["#RRGGBB" ×17], "wallpapers": ["owner/repo"]}], "recolour":
  ["owner/repo"]}`, sorted by name. `colors` has exactly the 17 roles. `palette` is the scheme's
  own colours in the role order (bg bg_alt surface overlay fg fg_alt fg_bright teal accent
  accent_alt accent_dim comment red orange yellow green purple); the accent choice is NOT applied
  (`theme`'s `palette` has it). `wallpapers` is `[]` when the file has none. Hex is upper case, always 7 chars.
  `"accents": [{"role": s, "name": s, "colour": "#RRGGBB"}]` in display order,
  `[]` for Settings' usual eight swatches.
  `"tags": [s]` (`[]` when none), `"syntax": {"keyword", "function", "string",
  "number", "type", "operator", "parameter": "#RRGGBB"}` (the TOML's own names, only those the
  file has; `{}` without a `[syntax]` table), `"ansi": ["#RRGGBB" ×16]` (color0..color15 as
  mars-theme resolves them for ghostty; absent if one doesn't resolve).
- `wallpaper` (state): `"file": path` — the in-effect wallpaper picture (the tried one
  during a trial, else the saved one; recoloured when it is), changing the moment either settings
  file changes; with nothing ever set through Settings, the target of
  `~/.config/mars/theme/wallpaper`; absent if neither exists. Pictures live in
  `$XDG_STATE_HOME/mars/wallpaper` (see the wallpaper module).
- `wallpaper` (state): `{"origin": s|null, "name": s|null, "recolour": b, "follow": b,
  "busy": b, "bytes": i}`. `origin` as in settings.toml (`owner/repo/path/in/repo.png`, or
  `file:/abs/path` for "Yours": the kept copy's path, see `yours` below; or the URL for any other https picture); `name` readable from the
  file stem (`-`/`_` → spaces); both absent from the state (a merge patch drops nulls) when no
  wallpaper was set from Settings. `recolour`: whether the picture shown is a recolour
  (`[wallpaper] made_for` is set), so it changes when an apply recolours it or brings the
  original back (the rule in "Recolour or not", wallpaper CONTEXT.md). `follow`
  defaults to true. `busy` is true while a `wallpaper.set` or a follow-recolour runs. `bytes`
  = what is kept on disk (original + current, once if they are the same file).
  `"strength": r` (0..1, `[wallpaper] strength` in settings.toml, 0.85 when absent), the
  strength of the picture in effect; `"default_strength": r`, what a set without one is placed at.
  `"depth": {"file": path|null, "verdict": "ready"|"flat"|"working"|"failed"}|null` (INTERFACE
  3.1a; the wallpaper module's CONTEXT.md).
  `"favourites": {scheme id: [{"url": s, "name": s, "origin": s, "made_for": [scheme id]}]}`,
  newest first, `{}` when none; `name`, `origin` and `made_for` as the catalog gives them.
  `"darken": n, "blur": n`: the wallpaper effects, 0 (off) to 100 (`[wallpaper] darken`/`blur`,
  absent while 0), drawn by the UI over the picture; core never renders them.
  `"yours": [{"path": s, "name": s}]`: the pictures the person chose, newest first, `[]` when
  none (`[wallpaper] yours`, the wallpaper module's CONTEXT.md, "Yours"). The picture in effect
  is the one whose `"file:" + path` equals `origin`; `name` is the stem, as words, of the file it was first chosen from.
  The topic's own `name` is `[wallpaper] name` when set (a picture of yours, kept with `origin`
  so it outlives a remove), else read from `origin`.
  `"recolours": {"made_for_scheme": b, "other": b}`: whether a picture picked now
  (`wallpaper.set`/`try`, or the scheme's own pick) is recoloured, for one made for the scheme
  in effect and for any other; Settings shows its tiles by it. The rule is the wallpaper
  module's (its CONTEXT.md, "Recolour or not").
  `"shipped": {"scheme": id, "origin": s, "made_for": [id], "shown": b}|null`: the picture the
  scheme in effect ships (null when it ships none or its file is missing); `shown` is
  `Shipped::picture_shown_by`, true while no picture is picked or this scheme's own shipped
  picture is shown recoloured; another scheme's shipped picture left in effect is not it.
  Not in `saved`.

Trying and saving:
- settings.toml holds only the saved choice. While Settings tries something, core keeps the
  choice in effect in `<core dir>/trial-settings.toml` (a copy of settings.toml with the tried
  `[theme]`/`[wallpaper]` changes; tmpfs, core's own). Every apply hands mars-theme that choice
  through `MARS_THEME_SETTINGS` (a per-run snapshot); a plain `mars-theme` (setup.sh) still
  reads settings.toml.
- `theme` gains `"trying": b` (true while a tried choice is in effect). `theme` and `wallpaper`
  always show the choice in effect; while trying, each also carries `saved`, the same fields for
  the saved choice (the theme's rendered from the scheme files with `rendering::colors_css`, not
  read from mars-theme's output, which holds the trial), so Settings draws both looks at once.
- `theme.try` and `theme.set` take `"wallpaper": true` (the UI sends it when a scheme card
  is picked). The colours publish at once as always; core then picks the scheme's wallpaper:
  its first favourite, else the one it ships (`[wallpaper]` loses its picture, so the default
  shows, with no download, recoloured by the same rule), else the first picture of its first collection in catalog order (cache,
  or one fetch), recoloured or not by the same rule as a picture picked by hand, else nothing (the current one stays, following as before). A picture already in effect is
  kept. The picture is downloaded, then ONE coalesced apply does colours and wallpaper together,
  so the screen changes once. A task of the theme module waits for that, so its commands keep
  flowing while a picture downloads.
  The reply comes when the wallpaper is decided and placed: `{"wallpaper": "changed"|"kept"|
  "unavailable"}`; `unavailable` (offline, GitHub refusing, a failed download) means only the
  colours changed, for an inline note. Without the flag the reply stays `{}`. Save and revert
  treat it as any other tried change. (Core-internal: `wallpaper.for_scheme {scheme, try}`.)
- `theme.try {"scheme"?, "accent"?}` → `{}`: everything `theme.set` does (instant publish,
  coalesced apply, follow-recolour) but writes only the trial. `theme.set` stays: it saves
  (and, during a trial, changes the trial too).
- `wallpaper.try {"url"|"path", "strength"?}` → `{}`: as `wallpaper.set`, showing
  system-wide, not saved. `wallpaper.strength` and `wallpaper.follow` take `"try": true` for the
  same. `wallpaper.favourite` always saves.
- `settings.save {}` → `{}`: the trial's `[theme]`, `[wallpaper]`, `[terminal]` and `[pointer]` tables replace settings.toml's
  (other tables kept), wallpaper files the saved choice no longer uses are deleted, then the
  trial ends (`trying` false). Nothing re-applies (it is already in effect).
- `settings.revert {}` → `{}`: the trial ends, the saved choice shows at once and is applied
  (coalesced); the tried wallpaper files are deleted after that apply. Nothing when not trying.
- When the Settings process exits (F1, the window closed, a crash) with a trial on, core
  reverts by itself; a core that starts with a trial file and no Settings process does too.
  a Settings process that outlived a core restart is found again through
  `settings.pid` (its lock and the pid in it) and watched the same way; and whenever core finds
  no Settings process (open, toggle, close) while a trial is on, it reverts first, so a trial
  never outlives its window.
- The saved wallpaper's files are never deleted while a trial uses them or settings.toml does.

Commands (every one replies once; errors use the usual codes):
- `theme.set {"scheme"?: id, "accent"?: role|""}` → `{}` as soon as settings.toml is written and
  the `theme` topic shows the new colours (it no longer waits for mars-theme).
  `"accent": ""` or `"accent"` clears the override (the scheme's own). Applying to the other
  apps (mars-theme, plus the follow-recolour of the wallpaper) runs behind it, coalesced: never
  two at once; requests that arrive during a run make exactly one more run, with the latest
  settings. Unknown scheme → `not_found`. An explicit accent must be one of the 17 roles
  or a role in that scheme's `accents`, else `bad_request`. A scheme change keeps the
  chosen role where available and clears it elsewhere. A set during a trial checks the
  saved and tried choices separately before writing either. Acting (a dev core answers
  `denied`).
- `wallpaper.catalog {"repo": "owner/repo"}` → `{"pictures": [{"name": s, "url": s,
  "bytes": i|null, "origin": s, "made_for": [scheme id]}]}` in the
  repo's path order (`bytes` null for a Git LFS picture: its size isn't in the listing).
  `origin` is what `wallpaper`'s
  `origin` will be once it is set; `made_for` every scheme whose collections hold it (worked
  out at each answer, not cached, so an edited scheme file shows at once). Not acting (it only reads GitHub and its cache).
  GitHub's answer when it refuses (rate limit), asked again signed in when the person has a
  GitHub token, and still refused → the kept listing however old, else `failed` "GitHub is
  busy. Try again later."; no network → the kept listing however old, else `unavailable`.
- `wallpaper.set {"url": "https://…"} | {"path": "/abs/file"}, "strength"?: r` →
  `{}` (`strength` optional, 0..1, the placed picture's strength, 0.85 when not sent whatever
  the picture before it had; recoloured as `recolours` says,
  a path never being made for a scheme) once the
  new wallpaper is showing (mars-theme ran). Only .jpg/.jpeg/.png (checked by content too).
  A second set while one runs waits its turn. Acting. Timeout 180 s.
  `{"shipped": true}` (with no `url`, `path` or `strength`, else `bad_request`) places the
  scheme in effect's own picture as a scheme pick does: `[wallpaper]` loses its picture, or the
  shipped picture is recoloured at the default strength when the rule says so; nothing when it
  is already shown; `not_found` when the scheme ships none. `wallpaper.try` takes it too.
- `wallpaper.follow {"on": b}` → `{}`. Acting. Turning it on applies (recolours to the current
  scheme if needed); turning it off applies only when that stops a recolour (a picture made
  for the scheme, recoloured for an accent, goes back to its original).
- `wallpaper.favourite {"scheme": id, "url": "https://…", "on": b}` → `{}`: adds the
  URL at the front of that scheme's list (moving it there if it was already in) or takes it
  out. Only the reference is kept, in `[wallpaper.favourites]` `<scheme> = ["url", ...]`;
  nothing is downloaded. A "Yours" picture (a path, or anything not https) → `bad_request`.
  Acting.
- `wallpaper.save {"url": "https://…"}` → `{"path": "/abs/file"}`: a copy of the original in
  `$XDG_DOWNLOAD_DIR/wallpapers` (`~/Downloads` when user-dirs.dirs names none), named after the
  URL's file with the extension its content says, numbered beside a name already there
  (`util::free_name`). It downloads into a hidden `.mars-save-*.part` beside the saved files and
  lands it with a rename that never replaces (`RENAME_NOREPLACE`; where a filesystem has none,
  the name is first claimed with `create_new`), so two saves never land on one file. The kept
  original is copied when there is one, else downloaded within `DOWNLOAD_WITHIN`; the verb's
  timeout (`SAVE_TIMEOUT`) is that plus a minute, so it never answers "timeout" while the save
  still goes on. A part is removed on failure; one left by a stopped core is swept by the next
  save once older than `SAVE_TIMEOUT`. Off the module's loop. Acting.
- `wallpaper.strength {"value": r}` (0..1) → `{}` once settings.toml has it and the `wallpaper`
  topic shows it. Then the kept original is recoloured at that strength in the same
  coalesced apply as theme changes (with the current scheme when following, else with the
  palette the current file was made for). Outside 0..1 → `bad_request`. Acting.
- `wallpaper.effects {"darken"?: n, "blur"?: n}` → `{}` (whole numbers 0..100, at least one,
  else `bad_request`):
  always saves them, during a trial too (as `wallpaper.favourite`): effects are not part of a
  theme, so a reverted trial keeps them. No apply, no picture touched. Acting.
- `wallpaper.yours_remove {"path": s}` → `{}`: takes a `yours` path out of the list (saved and
  tried) and deletes the kept copy, both under the settings folder lock, so a pick at the same
  time can't list it again. A path outside the yours folder → `bad_request`; one already gone is
  done (`{}`). The picture on screen stays: its `STAMP-original` is a second link to
  the same file, and it keeps its `name`. Acting.
- `wallpaper.choose {}` → `{"path": "/abs/file"}` or `{"path": null}` when cancelled. The
  portal's chooser, one picture, filter *.jpg *.jpeg *.png. No timeout (waits on the user).
- `wallpaper.thumb {"url": "https://…"}` → `{"path": "/abs/….jpg"}`. Core looks the URL's
  git blob sha up in its kept listing of the URL's repo (none when that repo was never listed),
  and fetches the made-ahead thumbnail itself when there is a sha and the URL's origin lies in
  a collection offered by default; otherwise, or when that isn't there, the picture is
  downloaded (same curl limits as `wallpaper.set`) and shrunk by `mars-recolour --cover 480x300`
  (aspect kept, never enlarged, no recolouring). Kept as
  `$XDG_CACHE_HOME/mars/wallpapers/thumbs/<sha>.jpg` (`<sha1 of url>.jpg` without a sha) and
  bounded by mars-cleanup (wallpaper/CONTEXT.md "Thumbnails"). Eight downloads at a time, the
  rest wait in order; asks for the same picture share one download. Not acting (a dev core
  makes them in its scratch cache). Timeout 120 s.
  `wallpaper.thumb {"scheme": id}` → the same, for the picture that scheme ships, shrunk from
  the install's copy (nothing downloaded), kept as `shipped-<sha1 of origin, size and mtime>.jpg`
  so a picture changed by an update gets a new thumb. A scheme that ships none → `not_found`.
- Core-internal: `theme.apply {}` (the wallpaper asks it;
  clients get `denied`) and `wallpaper.reread {}` (republishes `wallpaper`).
- `syntax` keys are the TOML's long names, not `kw`/`fn`/...

